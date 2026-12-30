//! Files on disk: what they are, and their pictures one by one, decoded by the graphics card when it can.
use anyhow::{anyhow, bail, Context as _, Result};
use ffmpeg_next as ff;
use ff::ffi;
use std::path::Path;
use std::ptr;
use std::sync::OnceLock;
use vidiem_core::model::{new_id, Source, SourceKind};

pub fn init() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| { let _ = ff::init(); unsafe { ffi::av_log_set_level(ffi::AV_LOG_FATAL) } });
}

/// Opens a file on this computer and nothing else. Without this, a project or playlist made by somebody else
/// could make FFmpeg load an address from the internet, or read from a pipe that never ends.
pub fn open(path: &str) -> Result<ff::format::context::Input> {
    init();
    if !std::fs::metadata(path)?.is_file() { bail!("not a file"); }
    let mut o = ff::Dictionary::new();
    o.set("protocol_whitelist", "file");
    // A photo called "a%03d.png" is one photo, not a series
    o.set("pattern_type", "none");
    Ok(ff::format::input_with_dictionary(&format!("file:{path}"), o)?)
}

/// The longest side of a picture in pixels; 8K video still fits
const SIDE: f64 = 8192.0;
const PICTURES: [&str; 11] = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "avif", "heic", "jxl", "svg"];

pub fn seconds(ts: i64, base: ff::Rational) -> f64 { ts as f64 * f64::from(base.numerator()) / f64::from(base.denominator()) }

fn rotation(s: &ff::format::stream::Stream) -> i32 {
    unsafe {
        let p = (*s.as_ptr()).codecpar;
        let d = ffi::av_packet_side_data_get((*p).coded_side_data, (*p).nb_coded_side_data, ffi::AVPacketSideDataType::AV_PKT_DATA_DISPLAYMATRIX);
        if d.is_null() || (*d).size < 36 { return 0; }
        let a = ffi::av_display_rotation_get((*d).data as *const i32);
        if a.is_finite() { ((-a / 90.0).round() as i32 * 90).rem_euclid(360) } else { 0 }
    }
}

/// Picture and sound both count from here, so that they stay together
pub fn file_start(i: &ff::format::context::Input) -> f64 { let t = unsafe { (*i.as_ptr()).start_time }; if t == ffi::AV_NOPTS_VALUE { 0.0 } else { t as f64 / 1e6 } }

/// Files in which a longer stretch could not be decoded
static DAMAGED: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
pub fn is_damaged(path: &str) -> bool { DAMAGED.lock().is_ok_and(|d| d.contains(path)) }
/// Unreadable packets in a row after which a file is given up. A graphics card is given up much sooner: the processor takes over.
const GIVE_UP: usize = 3000;

/// Where a file stops, if that is clearly earlier than it says, as after a download that was cut off. Only places in the file are read, no pictures.
pub fn stops_early(path: &str) -> Option<f64> {
    let mut i = open(path).ok()?;
    let (whole, guessed) = unsafe { let c = &*i.as_ptr(); (c.duration as f64 / 1e6, c.duration_estimation_method == ffi::AVDurationEstimationMethod::AVFMT_DURATION_FROM_BITRATE) };
    // A length that was only guessed from the size proves nothing
    if whole < 1.0 || guessed { return None; }
    let start = file_start(&i);
    let begin = std::time::Instant::now();
    // The end of the last whole packet after a jump to `t`; `all`: up to the end of the file
    let mut after = |t: f64, all: bool| -> Option<f64> {
        if unsafe { ffi::av_seek_frame(i.as_mut_ptr(), -1, ((t + start) * 1e6) as i64, ffi::AVSEEK_FLAG_BACKWARD as i32) } < 0 { return None; }
        let mut end: Option<f64> = None;
        let mut p = ff::Packet::empty();
        for n in 0.. {
            if p.read(&mut i).is_err() || begin.elapsed().as_secs() >= 5 { break; }
            if p.is_corrupt() || p.size() == 0 { continue; }
            let Some(s) = i.stream(p.stream()) else { continue };
            if !matches!(s.parameters().medium(), ff::media::Type::Video | ff::media::Type::Audio) || s.disposition().contains(ff::format::stream::Disposition::ATTACHED_PIC) { continue; }
            if let Some(ts) = p.pts().or(p.dts()) { let e = seconds(ts + p.duration().max(0), s.time_base()) - start; end = Some(end.map_or(e, |x| x.max(e))); }
            if !all && (end.is_some_and(|e| e > t) || n > 2000) { break; }
        }
        end
    };
    let enough = whole - (whole * 0.02).clamp(0.5, 5.0);
    let mut best = after((whole - 2.0).max(0.0), true).unwrap_or(0.0);
    if best >= enough { return None; }
    // Halving finds the last place that can still be read
    let (mut a, mut b) = (best.max(0.0), whole);
    while b - a > 1.0 { let m = (a + b) / 2.0; match after(m, false) { Some(e) if e > m => { a = m; best = best.max(e); } _ => b = m } }
    best = after(a, true).map_or(best, |e| e.max(best));
    // A slow disk is no proof
    (best < enough && begin.elapsed().as_secs() < 5).then_some(best.max(0.0))
}

/// Looks into a file and says what it is.
pub fn probe(path: &Path) -> Result<Source> {
    init();
    let size = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?.len();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let input = open(path.to_str().ok_or_else(|| anyhow!("{name}: the name is not readable"))?).map_err(|e| anyhow!("{name}: {e}"))?;
    let mut s = Source { id: new_id(), kind: SourceKind::Audio, name, path: path.to_string_lossy().into_owned(), duration: 0.0, width: 0, height: 0, fps: 0.0, has_audio: false, size };
    let length = if input.duration() > 0 { input.duration() as f64 / 1e6 } else { 0.0 };
    s.has_audio = input.streams().best(ff::media::Type::Audio).is_some();
    let video = input.streams().best(ff::media::Type::Video).filter(|v| !v.disposition().contains(ff::format::stream::Disposition::ATTACHED_PIC));
    if let Some(v) = video {
        let (w, h, sar) = unsafe { let p = (*v.as_ptr()).codecpar; ((*p).width as u32, (*p).height as u32, (*p).sample_aspect_ratio) };
        if w == 0 || h == 0 { bail!("{}: no picture size", s.name); }
        let w = if sar.num > 0 && sar.den > 0 { (w as f64 * sar.num as f64 / sar.den as f64).round() as u32 } else { w };
        (s.width, s.height) = if rotation(&v) % 180 == 90 { (h, w) } else { (w, h) };
        let still = PICTURES.contains(&ext.as_str());
        let rate = v.avg_frame_rate();
        s.kind = if still { SourceKind::Image } else { SourceKind::Video };
        if !still {
            s.fps = if rate.denominator() > 0 && rate.numerator() > 0 { f64::from(rate) } else { 30.0 };
            s.duration = if v.duration() > 0 { seconds(v.duration(), v.time_base()) } else { length };
            if s.duration <= 0.0 { bail!("{}: unknown length", s.name); }
        }
    } else if s.has_audio { s.duration = length; if length <= 0.0 { bail!("{}: unknown length", s.name); } } else { bail!("{}: neither picture nor sound", s.name); }
    Ok(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout { /** Y, then U and V together */ Semi, /** Y, U, V */ Planar, /** Straight, not multiplied with alpha */ Rgba }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve { Sdr, Pq, Hlg }

/// One picture in main memory. The planes are borrowed from the decoder's own buffer, so nothing is copied.
pub struct Frame {
    inner: ff::frame::Video,
    pub time: f64,
    /// It is shown until this second, as far as is known; endless for the last one
    pub until: f64,
    pub layout: Layout,
    /// More than 8 bits: two bytes per number
    pub deep: bool,
    /// Multiply a 16-bit number with this to get 0-1
    pub scale: f32,
    pub full_range: bool,
    /// Kr and Kb of the colour matrix
    pub matrix: (f32, f32),
    pub wide: bool,
    pub curve: Curve,
    /// Clockwise degrees to turn it upright
    pub turn: i32,
}
// The picture is never written to after it was made.
unsafe impl Send for Frame {}
unsafe impl Sync for Frame {}
pub struct Plane<'a> { pub data: &'a [u8], pub stride: usize, pub width: u32, pub height: u32 }

impl Frame {
    pub fn width(&self) -> u32 { self.inner.width() }
    pub fn height(&self) -> u32 { self.inner.height() }
    pub fn planes(&self) -> usize { match self.layout { Layout::Semi => 2, Layout::Planar => 3, Layout::Rgba => 1 } }
    pub fn plane(&self, i: usize) -> Plane<'_> {
        let (w, h) = (self.inner.width(), self.inner.height());
        let (width, height) = if i == 0 { (w, h) } else { unsafe {
            let d = &*ffi::av_pix_fmt_desc_get((*self.inner.as_ptr()).format.into_format());
            (w.div_ceil(1 << d.log2_chroma_w), h.div_ceil(1 << d.log2_chroma_h))
        } };
        unsafe {
            let f = &*self.inner.as_ptr();
            let stride = f.linesize[i].unsigned_abs() as usize;
            Plane { data: std::slice::from_raw_parts(f.data[i], stride * height as usize), stride, width, height }
        }
    }
    pub fn bytes(&self) -> usize { (0..self.planes()).map(|i| { let p = self.plane(i); p.stride * p.height as usize }).sum() }
}
trait IntoFormat { fn into_format(self) -> ffi::AVPixelFormat; }
impl IntoFormat for i32 { fn into_format(self) -> ffi::AVPixelFormat { unsafe { std::mem::transmute::<i32, ffi::AVPixelFormat>(self) } } }

/// The shared connection to the graphics card's decoder
struct Card(*mut ffi::AVBufferRef, ffi::AVHWDeviceType, ffi::AVPixelFormat);
unsafe impl Send for Card {}
unsafe impl Sync for Card {}
fn cards() -> &'static Vec<Card> {
    static CARDS: OnceLock<Vec<Card>> = OnceLock::new();
    CARDS.get_or_init(|| {
        if std::env::var_os("VIDIEM_NO_HW").is_some() { return vec![]; }
        use ffi::{AVHWDeviceType::*, AVPixelFormat::*};
        [(AV_HWDEVICE_TYPE_CUDA, AV_PIX_FMT_CUDA), (AV_HWDEVICE_TYPE_VAAPI, AV_PIX_FMT_VAAPI)].into_iter().filter_map(|(kind, format)| unsafe {
            let mut c = ptr::null_mut();
            (ffi::av_hwdevice_ctx_create(&mut c, kind, ptr::null(), ptr::null_mut(), 0) >= 0).then_some(Card(c, kind, format))
        }).collect()
    })
}
unsafe extern "C" fn choose(c: *mut ffi::AVCodecContext, list: *const ffi::AVPixelFormat) -> ffi::AVPixelFormat {
    unsafe {
        let want = (*c).opaque as isize as i32;
        let mut p = list;
        while *p != ffi::AVPixelFormat::AV_PIX_FMT_NONE { if *p as i32 == want { return *p; } p = p.add(1); }
        // The card cannot do this file after all
        let mut p = list;
        while *p != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
            if (*ffi::av_pix_fmt_desc_get(*p)).flags & ffi::AV_PIX_FMT_FLAG_HWACCEL as u64 == 0 { return *p; }
            p = p.add(1);
        }
        ffi::AVPixelFormat::AV_PIX_FMT_NONE
    }
}

pub struct Video {
    input: ff::format::context::Input,
    decoder: ff::decoder::Video,
    stream: usize,
    base: ff::Rational,
    start: f64,
    pub fps: f64,
    turn: i32,
    still: bool,
    hard: bool,
    path: String,
    /// A picture that was decoded but lies after the wanted one
    ahead: Option<ff::frame::Video>,
    /// The picture that came out last, still where it was decoded
    current: Option<ff::frame::Video>,
    last: Option<f64>,
    ended: bool,
    scaler: Option<(ff::format::Pixel, u32, u32, ff::software::scaling::Context)>,
}
unsafe impl Send for Video {}

impl Video {
    pub fn open(path: &str) -> Result<Self> { Self::open_with(path, true) }
    fn open_with(path: &str, hard: bool) -> Result<Self> {
        init();
        let input = open(path).with_context(|| format!("cannot open {path}"))?;
        let s = input.streams().best(ff::media::Type::Video).ok_or_else(|| anyhow!("no picture in {path}"))?;
        let (stream, base, turn) = (s.index(), s.time_base(), rotation(&s));
        let start = file_start(&input);
        let rate = s.avg_frame_rate();
        let fps = if rate.denominator() > 0 && rate.numerator() > 0 { f64::from(rate) } else { 30.0 };
        let still = PICTURES.contains(&Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str());
        let mut ctx = ff::codec::context::Context::from_parameters(s.parameters())?;
        let mut found = false;
        unsafe {
            let c = ctx.as_mut_ptr();
            (*c).pkt_timebase = (*s.as_ptr()).time_base;
            let codec = ffi::avcodec_find_decoder((*c).codec_id);
            if hard && !still && !codec.is_null() {
                'cards: for card in cards() {
                    for i in 0.. {
                        let h = ffi::avcodec_get_hw_config(codec, i);
                        if h.is_null() { break; }
                        if (*h).device_type == card.1 && (*h).methods & ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0 {
                            (*c).hw_device_ctx = ffi::av_buffer_ref(card.0);
                            (*c).opaque = card.2 as i32 as isize as *mut _;
                            (*c).get_format = Some(choose);
                            (*c).extra_hw_frames = 4;
                            found = true;
                            break 'cards;
                        }
                    }
                }
            }
            if !found { (*c).thread_count = std::thread::available_parallelism().map_or(4, |n| n.get().min(12)) as i32; (*c).thread_type = (ffi::FF_THREAD_FRAME | ffi::FF_THREAD_SLICE) as i32; }
        }
        let decoder = ctx.decoder().video()?;
        Ok(Self { input, decoder, stream, base, start, fps, turn, still, hard: found, path: path.into(), ahead: None, current: None, last: None, ended: false, scaler: None })
    }
    pub fn on_card(&self) -> bool { self.hard }
    pub fn ended(&self) -> bool { self.ended }
    /// Time of the picture that was given last
    pub fn position(&self) -> Option<f64> { self.last }

    fn time(&self, f: &ff::frame::Video) -> f64 {
        let ts = unsafe { let p = f.as_ptr(); if (*p).best_effort_timestamp != ffi::AV_NOPTS_VALUE { (*p).best_effort_timestamp } else { (*p).pts } };
        if ts == ffi::AV_NOPTS_VALUE { self.last.map_or(0.0, |l| l + 1.0 / self.fps) } else { seconds(ts, self.base) - self.start }
    }
    /// The next picture, still where it was decoded
    fn patience(&self) -> usize { if self.hard || self.still { 30 } else { GIVE_UP } }
    fn pull(&mut self) -> Result<Option<(f64, ff::frame::Video)>> {
        if self.ended { return Ok(None); }
        if let Some(f) = self.ahead.take() { return Ok(Some((self.time(&f), f))); }
        let mut f = ff::frame::Video::empty();
        let mut broken = 0;
        loop {
            if broken > 30 && !self.hard && !self.still && let Ok(mut d) = DAMAGED.lock() && !d.contains(&self.path) { d.insert(self.path.clone()); }
            match self.decoder.receive_frame(&mut f) {
                Ok(()) => { let t = self.time(&f); return Ok(Some((t, f))); }
                Err(ff::Error::Eof) => { self.ended = true; return Ok(None); }
                Err(ff::Error::Other { errno }) if errno == ff::error::EAGAIN => {}
                Err(e) => { broken += 1; if broken > self.patience() { return Err(e.into()); } }
            }
            let mut p = ff::Packet::empty();
            match p.read(&mut self.input) {
                Ok(()) => if p.stream() == self.stream && let Err(e) = self.decoder.send_packet(&p) && !matches!(e, ff::Error::Other { errno } if errno == ff::error::EAGAIN) { broken += 1; if broken > self.patience() { return Err(e.into()); } },
                Err(_) => { let _ = self.decoder.send_eof(); }
            }
        }
    }
    pub fn seek(&mut self, t: f64) -> Result<()> {
        let ts = ((t + self.start) / f64::from(self.base)) as i64;
        unsafe {
            if ffi::av_seek_frame(self.input.as_mut_ptr(), self.stream as i32, ts, ffi::AVSEEK_FLAG_BACKWARD as i32) < 0 {
                ffi::av_seek_frame(self.input.as_mut_ptr(), self.stream as i32, 0, ffi::AVSEEK_FLAG_BACKWARD as i32);
            }
        }
        self.decoder.flush();
        self.ahead = None;
        self.current = None;
        self.last = None;
        self.ended = false;
        Ok(())
    }
    /// Time of the last key picture at or before `t`, if the file has an index
    pub fn key_before(&self, t: f64) -> Option<f64> {
        unsafe {
            let s = *(*self.input.as_ptr()).streams.add(self.stream);
            let i = ffi::av_index_search_timestamp(s, ((t + self.start) / f64::from(self.base)) as i64, ffi::AVSEEK_FLAG_BACKWARD as i32);
            if i < 0 { return None; }
            let e = ffi::avformat_index_get_entry(s, i);
            (!e.is_null()).then(|| seconds((*e).timestamp, self.base) - self.start)
        }
    }
    /// Pictures that no other one needs are left out while this is on, for very fast playing
    pub fn skim(&mut self, on: bool) { unsafe { (*self.decoder.as_mut_ptr()).skip_frame = if on { ffi::AVDiscard::AVDISCARD_NONREF } else { ffi::AVDiscard::AVDISCARD_DEFAULT }; } }

    /// The picture shown at second `t`: the last one that starts at or before it. `go_on` is asked between pictures; a `false` stops the search.
    pub fn at(&mut self, t: f64, mut go_on: impl FnMut(f64) -> bool) -> Result<Option<Frame>> {
        if self.still { return self.still_picture(); }
        let t = t.max(0.0);
        let half = 0.25 / self.fps;
        let near = self.last.is_some_and(|l| t >= l - half && (t - l < 0.7 || self.key_before(t).is_some_and(|k| k <= l + half)));
        if !near { self.seek(t)?; }
        let mut best: Option<(f64, ff::frame::Video)> = self.last.zip(self.current.take());
        let mut until = None;
        let mut again = false;
        loop {
            match self.pull() {
                Ok(Some((time, f))) => {
                    if time > t + half {
                        if best.is_none() && !near && !again && time - t > 2.0 / self.fps && t > 0.0 {
                            // The jump went too far: some files have a poor index
                            again = true;
                            self.seek((t - 5.0).max(0.0))?;
                            continue;
                        }
                        if best.is_none() { best = Some((time, f)); } else { until = Some(time); self.ahead = Some(f); }
                        break;
                    }
                    best = Some((time, f));
                    if time + 0.75 / self.fps > t { break; }
                    if !go_on(time) { break; }
                }
                Ok(None) => {
                    if best.is_none() && !again { again = true; self.seek((t - 2.0).max(0.0))?; continue; }
                    until = Some(f64::INFINITY);
                    break;
                }
                Err(e) if self.hard => {
                    // The card gave up on this file: the processor does it instead
                    let soft = Self::open_with(&self.path, false).map_err(|_| e)?;
                    *self = soft;
                    self.seek(t)?;
                    best = None;
                }
                Err(e) => return Err(e),
            }
        }
        let Some((time, f)) = best else { return Ok(None) };
        self.keep(&f, time);
        let mut f = self.finish(f, time)?;
        // Before the first picture of the file the first one is shown
        f.time = time.min(t + half);
        if let Some(u) = until { f.until = u; }
        Ok(Some(f))
    }
    fn keep(&mut self, f: &ff::frame::Video, time: f64) {
        let mut c = ff::frame::Video::empty();
        self.current = unsafe { ffi::av_frame_ref(c.as_mut_ptr(), f.as_ptr()) >= 0 }.then_some(c);
        self.last = Some(time);
    }
    /// The picture after the last one
    pub fn next(&mut self) -> Result<Option<Frame>> {
        let (time, f) = match self.pull() {
            Ok(Some(p)) => p,
            Ok(None) => return Ok(None),
            Err(_) if self.hard => {
                let t = self.last.map_or(0.0, |l| l + 1.0 / self.fps);
                *self = Self::open_with(&self.path, false)?;
                return self.at(t, |_| true);
            }
            Err(e) => return Err(e),
        };
        self.keep(&f, time);
        self.finish(f, time).map(Some)
    }
    fn still_picture(&mut self) -> Result<Option<Frame>> {
        // FFmpeg cannot go back in a single JPEG: the file is opened again instead
        if self.last.is_some() || self.ended { *self = Self::open_with(&self.path, false)?; }
        let Some((_, f)) = self.pull()? else { return Ok(None) };
        self.last = Some(0.0);
        self.finish(f, 0.0).map(Some)
    }
    /// Brings a picture into main memory in a form that the compositor can take
    fn finish(&mut self, f: ff::frame::Video, time: f64) -> Result<Frame> {
        use ff::format::Pixel as P;
        let hard = unsafe { !(*f.as_ptr()).hw_frames_ctx.is_null() };
        let mut f = if hard {
            let mut out = ff::frame::Video::empty();
            unsafe {
                let e = ffi::av_hwframe_transfer_data(out.as_mut_ptr(), f.as_ptr(), 0);
                if e < 0 { return Err(ff::Error::from(e).into()); }
                ffi::av_frame_copy_props(out.as_mut_ptr(), f.as_ptr());
            }
            out
        } else { f };
        let (w, h) = (f.width(), f.height());
        let kind = |p: P| Some(match p {
            P::NV12 => (Layout::Semi, false, 1.0),
            P::P010LE | P::P012LE => (Layout::Semi, true, 65535.0 / 65472.0),
            P::YUV420P | P::YUVJ420P | P::YUV422P | P::YUVJ422P | P::YUV444P | P::YUVJ444P => (Layout::Planar, false, 1.0),
            P::YUV420P10LE | P::YUV422P10LE | P::YUV444P10LE => (Layout::Planar, true, 65535.0 / 1023.0),
            P::YUV420P12LE | P::YUV422P12LE | P::YUV444P12LE => (Layout::Planar, true, 65535.0 / 4095.0),
            P::RGBA => (Layout::Rgba, false, 1.0),
            _ => return None,
        });
        let space = f.color_space();
        let full = f.color_range() == ff::color::Range::JPEG || matches!(f.format(), P::YUVJ420P | P::YUVJ422P | P::YUVJ444P);
        let (wide, curve) = (f.color_primaries() == ff::color::Primaries::BT2020, match f.color_transfer_characteristic() { ff::color::TransferCharacteristic::SMPTE2084 => Curve::Pq, ff::color::TransferCharacteristic::ARIB_STD_B67 => Curve::Hlg, _ => Curve::Sdr });
        // Some raw videos are stored upside down, with rows that go backwards in memory. The scaler turns them round.
        let upright = |n: usize| unsafe { let f = &*f.as_ptr(); (0..n).all(|i| f.linesize[i] > 0 && !f.data[i].is_null()) };
        // Graphics cards refuse pictures wider or higher than 8192 to 16384, and nobody sees the difference
        let less = (SIDE / w.max(h) as f64).min(1.0);
        let (tw, th) = if less < 1.0 { (((w as f64 * less) as u32).max(1), ((h as f64 * less) as u32).max(1)) } else { (w, h) };
        let found = match kind(f.format()).filter(|k| less == 1.0 && upright(match k.0 { Layout::Semi => 2, Layout::Planar => 3, Layout::Rgba => 1 })) {
            Some(k) => k,
            None => {
                let from = f.format();
                if self.scaler.as_ref().is_none_or(|s| (s.0, s.1, s.2) != (from, w, h)) {
                    self.scaler = Some((from, w, h, ff::software::scaling::Context::get(from, w, h, P::RGBA, tw, th, ff::software::scaling::Flags::BILINEAR)?));
                }
                let mut out = ff::frame::Video::empty();
                self.scaler.as_mut().unwrap().3.run(&f, &mut out)?;
                f = out;
                (Layout::Rgba, false, 1.0)
            }
        };
        let matrix = match space {
            ff::color::Space::BT2020NCL | ff::color::Space::BT2020CL => (0.2627, 0.0593),
            ff::color::Space::BT470BG | ff::color::Space::SMPTE170M => (0.299, 0.114),
            ff::color::Space::BT709 => (0.2126, 0.0722),
            _ if h >= 720 || w >= 1280 => (0.2126, 0.0722),
            _ => (0.299, 0.114),
        };
        Ok(Frame { inner: f, time, until: time + 1.0 / self.fps, layout: found.0, deep: found.1, scale: found.2, full_range: full || found.0 == Layout::Rgba, matrix, wide, curve, turn: self.turn })
    }
}

impl Frame {
    /// A small upright RGBA picture, for lists and the timeline
    pub fn small(&self, height: u32) -> (u32, u32, Vec<u8>) {
        let (fw, fh) = (self.width() as usize, self.height() as usize);
        let side = self.turn.rem_euclid(180) == 90;
        let (uw, uh) = if side { (fh, fw) } else { (fw, fh) };
        let h = (height as usize).clamp(1, uh.max(1));
        let w = (uw * h / uh.max(1)).max(1);
        let planes: Vec<_> = (0..self.planes()).map(|i| self.plane(i)).collect();
        let get = |p: usize, x: usize, y: usize, step: usize, off: usize| -> f32 {
            let q = &planes[p];
            let i = y.min(q.height as usize - 1) * q.stride + (x.min(q.width as usize - 1) * step + off) * if self.deep { 2 } else { 1 };
            if self.deep { q.data.get(i..i + 2).map_or(0.0, |b| u16::from_le_bytes([b[0], b[1]]) as f32 * self.scale) } else { q.data.get(i).map_or(0.0, |b| *b as f32 / 255.0) }
        };
        let (kr, kb) = self.matrix;
        let kg = 1.0 - kr - kb;
        let one = |x: usize, y: usize| -> [f32; 4] {
            if self.layout == Layout::Rgba { return [0, 1, 2, 3].map(|c| get(0, x, y, 4, c)); }
            let (cx, cy) = (x * planes[1].width as usize / fw, y * planes[1].height as usize / fh);
            let (l, u, v) = if self.layout == Layout::Semi { (get(0, x, y, 1, 0), get(1, cx, cy, 2, 0), get(1, cx, cy, 2, 1)) } else { (get(0, x, y, 1, 0), get(1, cx, cy, 1, 0), get(2, cx, cy, 1, 0)) };
            let (l, u, v) = if self.full_range { (l, u - 0.502, v - 0.502) } else { ((l - 0.0627) * 1.1644, (u - 0.502) * 1.1384, (v - 0.502) * 1.1384) };
            let (r, b) = (l + 2.0 * (1.0 - kr) * v, l + 2.0 * (1.0 - kb) * u);
            let mut c = [r, (l - kr * r - kb * b) / kg, b];
            // Close enough for a thumbnail
            if self.curve == Curve::Pq { c = c.map(|v| (v.max(0.0) * 1.55).powf(1.35).min(1.0)); }
            [c[0], c[1], c[2], 1.0]
        };
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h { for x in 0..w {
            let mut sum = [0f32; 4];
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (u, v) = ((x as f32 + dx) / w as f32, (y as f32 + dy) / h as f32);
                let (u, v) = match self.turn.rem_euclid(360) { 90 => (v, 1.0 - u), 180 => (1.0 - u, 1.0 - v), 270 => (1.0 - v, u), _ => (u, v) };
                let c = one(((u * fw as f32) as usize).min(fw - 1), ((v * fh as f32) as usize).min(fh - 1));
                for i in 0..4 { sum[i] += c[i]; }
            }
            out.extend(sum.map(|v| (v / 4.0 * 255.0).clamp(0.0, 255.0) as u8));
        } }
        (w as u32, h as u32, out)
    }
}
impl Frame {
    /// Only the brightness, small and as it lies in the file, turned upright
    pub fn gray(&self, height: usize) -> (usize, usize, Vec<u8>) {
        if self.layout == Layout::Rgba || self.turn.rem_euclid(360) != 0 {
            let (w, h, d) = self.small(height as u32);
            return (w as usize, h as usize, d.as_chunks::<4>().0.iter().map(|c| ((c[0] as u32 * 54 + c[1] as u32 * 183 + c[2] as u32 * 19) >> 8) as u8).collect());
        }
        let p = self.plane(0);
        let (fw, fh) = (p.width as usize, p.height as usize);
        let h = height.clamp(1, fh);
        let w = (fw * h / fh).max(1);
        let size = if self.deep { 2 } else { 1 };
        let (sx, sy) = ((fw / w).max(1), (fh / h).max(1));
        // The mean of the whole block, at most 8 by 8 numbers of it
        let (ax, ay) = (sx.div_ceil(8), sy.div_ceil(8));
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            let y0 = y * fh / h;
            for x in 0..w {
                let x0 = x * fw / w;
                let (mut sum, mut n) = (0f32, 0f32);
                for yy in (y0..(y0 + sy).min(fh)).step_by(ay) {
                    let row = &p.data[yy * p.stride..];
                    for xx in (x0..(x0 + sx).min(fw)).step_by(ax) { sum += if self.deep { u16::from_le_bytes([row[xx * size], row[xx * size + 1]]) as f32 * self.scale * 255.0 } else { row[xx] as f32 }; n += 1.0; }
                }
                out.push((sum / n.max(1.0)) as u8);
            }
        }
        (w, h, out)
    }
}

#[cfg(test)]
mod harm {
    use super::*;
    #[test] fn a_damaged_stretch_does_not_end_the_file() {
        let f = std::env::temp_dir().join(format!("vidiem-mid-{}.mp4", std::process::id()));
        // Every picture stands alone, so the damage stays where it is
        if !std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=d=8:s=320x240:r=25", "-c:v", "libopenh264", "-g", "5"]).arg(&f).status().is_ok_and(|s| s.success()) { return; }
        let mut b = std::fs::read(&f).unwrap();
        let n = b.len();
        for x in &mut b[n * 2 / 5..n * 3 / 5] { *x = 0xff; }
        std::fs::write(&f, b).unwrap();
        let p = f.to_str().unwrap();
        for hard in [false, true] {
            let mut v = Video::open_with(p, hard).unwrap();
            for i in 0..200 { assert!(v.at(i as f64 / 25.0, |_| true).unwrap().is_some(), "picture {i}, card {hard}"); }
            let last = v.at(7.9, |_| true).unwrap().unwrap().time;
            assert!(last > 7.0, "the end is still there: {last}");
        }
        assert!(is_damaged(p));
        std::fs::remove_file(f).unwrap();
    }
    #[test] fn a_file_that_was_cut_off_is_noticed() {
        let d = std::env::temp_dir().join(format!("vidiem-cut-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let make = |name: &str, more: &[&str]| { let f = d.join(name); std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=d=8:s=320x240:r=25", "-f", "lavfi", "-i", "sine=d=8"]).args(more).arg(&f).status().is_ok_and(|s| s.success()).then_some(f) };
        for (name, more) in [("a.mp4", &["-c:v", "mpeg4", "-c:a", "aac", "-movflags", "+faststart"][..]), ("b.mkv", &["-c:v", "mpeg4", "-c:a", "aac"]), ("c.avi", &["-c:v", "mpeg4", "-c:a", "mp3"]), ("d.wav", &["-map", "1"]), ("e.flac", &["-map", "1"]), ("f.mp3", &["-map", "1"]), ("g.mp4", &["-map", "0", "-c:v", "mpeg4"])] {
            let Some(f) = make(name, more) else { continue };
            let p = f.to_str().unwrap();
            assert_eq!(stops_early(p), None, "{name} is whole");
            let all = std::fs::metadata(&f).unwrap().len();
            std::fs::OpenOptions::new().write(true).open(&f).unwrap().set_len(all / 2).unwrap();
            let got = stops_early(p);
            eprintln!("{name}: stops at {got:?}, says {:?}", probe(&f).map(|s| s.duration).ok());
            if ["a.mp4", "b.mkv"].contains(&name) { assert!(got.is_some_and(|t| (2.0..6.0).contains(&t)), "{name}: {got:?}"); }
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn photos_can_be_read_again_and_again() {
        for kind in ["jpg", "png", "bmp", "tiff", "webp"] {
            let f = std::env::temp_dir().join(format!("vidiem-photo-{}%03d.{kind}", std::process::id()));
            let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=64x48", "-frames:v", "1", "-update", "1", "-f", if kind == "webp" { "webp" } else { "image2" }]).arg(&f).status();
            if !made.is_ok_and(|s| s.success()) || !f.exists() { continue; }
            let mut v = Video::open(f.to_str().unwrap()).unwrap();
            for t in [0.0, 3.0, 0.0] { assert_eq!(v.at(t, |_| true).unwrap().map(|p| (p.width(), p.height())), Some((64, 48)), "{kind}"); }
            let _ = std::fs::remove_file(f);
        }
    }
    #[test]
    fn only_files_of_this_computer_are_opened() {
        for bad in ["http://127.0.0.1:9/a.mp4", "concat:/etc/hostname", "pipe:0", "/dev/zero", "/tmp"] { assert!(open(bad).is_err(), "{bad}"); }
    }
}

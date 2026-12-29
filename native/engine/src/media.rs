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

/// Looks into a file and says what it is.
pub fn probe(path: &Path) -> Result<Source> {
    init();
    let size = std::fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?.len();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let input = ff::format::input(path).map_err(|e| anyhow!("{name}: {e}"))?;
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
            s.fps = if rate.denominator() > 0 { f64::from(rate) } else { 30.0 };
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
        let input = ff::format::input(path).with_context(|| format!("cannot open {path}"))?;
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
    fn pull(&mut self) -> Result<Option<(f64, ff::frame::Video)>> {
        if self.ended { return Ok(None); }
        if let Some(f) = self.ahead.take() { return Ok(Some((self.time(&f), f))); }
        let mut f = ff::frame::Video::empty();
        let mut broken = 0;
        loop {
            match self.decoder.receive_frame(&mut f) {
                Ok(()) => { let t = self.time(&f); return Ok(Some((t, f))); }
                Err(ff::Error::Eof) => { self.ended = true; return Ok(None); }
                Err(ff::Error::Other { errno }) if errno == ff::error::EAGAIN => {}
                Err(e) => { broken += 1; if broken > 30 { return Err(e.into()); } }
            }
            let mut p = ff::Packet::empty();
            match p.read(&mut self.input) {
                Ok(()) => if p.stream() == self.stream && let Err(e) = self.decoder.send_packet(&p) && !matches!(e, ff::Error::Other { errno } if errno == ff::error::EAGAIN) { broken += 1; if broken > 30 { return Err(e.into()); } },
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
                Err(e) if self.hard && best.is_none() => {
                    // The card gave up on this file: the processor does it instead
                    let soft = Self::open_with(&self.path, false).map_err(|_| e)?;
                    *self = soft;
                    self.seek(t)?;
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
        let Some((time, f)) = self.pull()? else { return Ok(None) };
        self.keep(&f, time);
        self.finish(f, time).map(Some)
    }
    fn still_picture(&mut self) -> Result<Option<Frame>> {
        self.seek(0.0).ok();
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
        let found = match kind(f.format()) {
            Some(k) => k,
            None => {
                let from = f.format();
                if self.scaler.as_ref().is_none_or(|s| (s.0, s.1, s.2) != (from, w, h)) {
                    self.scaler = Some((from, w, h, ff::software::scaling::Context::get(from, w, h, P::RGBA, w, h, ff::software::scaling::Flags::BILINEAR)?));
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

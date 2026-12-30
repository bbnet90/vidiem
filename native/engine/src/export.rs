//! Writes the finished video. Decoding, drawing and encoding run at the same time.
use crate::compositor::{texture, Compositor, Item, Mask, Steady, Target};
use crate::media::Frame;
use crate::preview::Extras;
use crate::reader::Reader;
use crate::scene::{Pictures, Scene};
use crate::sound::{Mixer, RATE};
use anyhow::{anyhow, bail, Context as _, Result};
use ffmpeg_next as ff;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use vidiem_core::model::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec { H264, Hevc, Av1 }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality { Small, Normal, High }
#[derive(Clone, Debug)]
pub struct Options { /** Length of the short side */ pub short: u32, pub fps: f64, pub quality: Quality, pub codec: Codec, pub sound_only: bool, pub from: f64, pub to: f64, /** Let the graphics card encode when it can */ pub card: bool }

pub fn size(p: &Project, short: u32) -> (u32, u32) {
    let k = short as f64 / p.width.min(p.height) as f64;
    let even = |v: u32| ((v as f64 * k / 2.0).round() as u32 * 2).max(16);
    (even(p.width), even(p.height))
}
pub fn bitrate(w: u32, h: u32, fps: f64, o: &Options) -> usize {
    let per = match o.quality { Quality::Small => 0.05, Quality::Normal => 0.1, Quality::High => 0.18 } * match o.codec { Codec::H264 => 1.0, Codec::Hevc => 0.65, Codec::Av1 => 0.55 };
    // Neighbouring pictures of a fast video look more alike
    (w as f64 * h as f64 * 30.0 * (fps / 30.0).powf(0.6) * per) as usize
}

/// Pictures for the export: the readers decode ahead, and here it is waited for the right one
struct Waiting { readers: HashMap<Id, Reader>, extras: Arc<dyn Extras>, stop: Arc<AtomicBool>, failed: Option<String> }
impl Waiting {
    fn get(&mut self, c: &Clip, s: &Source, time: f64, pair: bool) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
        let path = s.path.clone();
        let r = self.readers.entry(c.id.clone()).or_insert_with(|| Reader::new(path, Box::new(|| ())));
        // Slower than any real clip would be: every picture of the file is kept, none is jumped over
        let v = if c.kind != ClipKind::Video { 0.0 } else if c.reverse { -1.0 } else { 1.0 };
        let begin = Instant::now();
        loop {
            let (f, next, right) = if pair { r.pair(time, v) } else { let (f, right) = r.at(time, v); (f, None, right) };
            if let Some(e) = r.failed() { self.failed = Some(format!("{}: {e}", s.name)); return (f, next); }
            if right { return (f, next); }
            if self.stop.load(Relaxed) { return (f, next); }
            if begin.elapsed() > Duration::from_secs(60) { self.failed = Some(format!("{}: no picture at {time:.2} s", s.name)); return (f, next); }
            r.wait(Duration::from_millis(50));
        }
    }
}
impl Pictures for Waiting {
    fn frame(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Arc<Frame>> { self.get(c, s, time, false).0 }
    fn pair(&mut self, c: &Clip, s: &Source, time: f64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) { self.get(c, s, time, true) }
    fn mask(&mut self, _: &Clip, s: &Source, time: f64) -> Option<Arc<Mask>> { self.extras.mask(s, time) }
    fn steady(&mut self, c: &Clip, s: &Source, time: f64) -> Option<Steady> { self.extras.steady(c, s, time) }
}

/// Turns pictures into the encoder's format on the card and brings them back without waiting for each one
struct Back { device: wgpu::Device, queue: wgpu::Queue, luma: wgpu::RenderPipeline, chroma: wgpu::RenderPipeline, layout: wgpu::BindGroupLayout, sampler: wgpu::Sampler, y: wgpu::Texture, c: wgpu::Texture, row: u32, w: u32, h: u32, free: Vec<wgpu::Buffer>, busy: VecDeque<(wgpu::Buffer, wgpu::SubmissionIndex, Arc<Target>)> }
impl Back {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[
            wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
            wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
        ] });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("nv12"), source: wgpu::ShaderSource::Wgsl(include_str!("nv12.wgsl").into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = |f: &str, format| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(f), layout: Some(&pl), vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] }, primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(f), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }), multiview_mask: None, cache: None,
        });
        let use_ = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let row = w.next_multiple_of(256);
        Self {
            luma: pipe("luma", wgpu::TextureFormat::R8Unorm), chroma: pipe("chroma", wgpu::TextureFormat::Rg8Unorm), layout,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
            y: device.create_texture(&texture(w, h, wgpu::TextureFormat::R8Unorm, use_)), c: device.create_texture(&texture(w / 2, h / 2, wgpu::TextureFormat::Rg8Unorm, use_)),
            free: (0..4).map(|_| device.create_buffer(&wgpu::BufferDescriptor { label: Some("back"), size: row as u64 * h as u64 * 3 / 2, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false })).collect(),
            busy: VecDeque::new(), row, w, h, device: device.clone(), queue: queue.clone(),
        }
    }
    fn put(&mut self, t: Arc<Target>) {
        let Some(b) = self.free.pop() else { return };
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&t.view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) }] });
        let mut e = self.device.create_command_encoder(&Default::default());
        for (pipe, to) in [(&self.luma, &self.y), (&self.chroma, &self.c)] {
            let v = to.create_view(&Default::default());
            let mut r = e.begin_render_pass(&wgpu::RenderPassDescriptor { color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &v, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], ..Default::default() });
            r.set_pipeline(pipe);
            r.set_bind_group(0, &group, &[]);
            r.draw(0..3, 0..1);
        }
        for (from, offset) in [(&self.y, 0), (&self.c, self.row as u64 * self.h as u64)] {
            e.copy_texture_to_buffer(from.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &b, layout: wgpu::TexelCopyBufferLayout { offset, bytes_per_row: Some(self.row), rows_per_image: None } }, from.size());
        }
        let n = self.queue.submit([e.finish()]);
        b.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        self.busy.push_back((b, n, t));
    }
    fn full(&self) -> bool { self.free.is_empty() }
    fn take(&mut self) -> Result<Option<ff::frame::Video>> {
        let Some((b, n, _t)) = self.busy.pop_front() else { return Ok(None) };
        self.device.poll(wgpu::PollType::Wait { submission_index: Some(n), timeout: Some(Duration::from_secs(20)) }).map_err(|e| anyhow!("graphics card: {e}"))?;
        let mut f = ff::frame::Video::new(ff::format::Pixel::NV12, self.w, self.h);
        {
            let d = b.slice(..).get_mapped_range().map_err(|e| anyhow!("graphics card: {e}"))?;
            for (p, rows, at) in [(0, self.h as usize, 0), (1, self.h as usize / 2, self.row as usize * self.h as usize)] {
                let stride = f.stride(p);
                let to = f.data_mut(p);
                for y in 0..rows { to[y * stride..][..self.w as usize].copy_from_slice(&d[at + y * self.row as usize..][..self.w as usize]); }
            }
        }
        b.unmap();
        self.free.push(b);
        Ok(Some(f))
    }
}

/// Pictures in the memory of an Intel or AMD card, for its own encoder
struct Card { device: *mut ff::ffi::AVBufferRef, frames: *mut ff::ffi::AVBufferRef }
impl Card {
    fn open(node: &Path, w: u32, h: u32) -> Option<Self> {
        let node = std::ffi::CString::new(node.to_string_lossy().as_bytes()).ok()?;
        unsafe {
            let mut c = Card { device: std::ptr::null_mut(), frames: std::ptr::null_mut() };
            if ff::ffi::av_hwdevice_ctx_create(&mut c.device, ff::ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI, node.as_ptr(), std::ptr::null_mut(), 0) < 0 { return None; }
            c.frames = ff::ffi::av_hwframe_ctx_alloc(c.device);
            if c.frames.is_null() { return None; }
            let f = (*c.frames).data as *mut ff::ffi::AVHWFramesContext;
            (*f).format = ff::ffi::AVPixelFormat::AV_PIX_FMT_VAAPI;
            (*f).sw_format = ff::ffi::AVPixelFormat::AV_PIX_FMT_NV12;
            ((*f).width, (*f).height, (*f).initial_pool_size) = (w as i32, h as i32, 24);
            (ff::ffi::av_hwframe_ctx_init(c.frames) >= 0).then_some(c)
        }
    }
    fn send(&self, f: &ff::frame::Video) -> Result<ff::frame::Video> {
        let mut g = ff::frame::Video::empty();
        unsafe {
            let ok = |r: i32| if r < 0 { Err(anyhow!("graphics card: {}", ff::Error::from(r))) } else { Ok(()) };
            ok(ff::ffi::av_hwframe_get_buffer(self.frames, g.as_mut_ptr(), 0))?;
            ok(ff::ffi::av_hwframe_transfer_data(g.as_mut_ptr(), f.as_ptr(), 0))?;
            ok(ff::ffi::av_frame_copy_props(g.as_mut_ptr(), f.as_ptr()))?;
        }
        Ok(g)
    }
}
impl Drop for Card { fn drop(&mut self) { unsafe { ff::ffi::av_buffer_unref(&mut self.frames); ff::ffi::av_buffer_unref(&mut self.device); } } }
/// The encoder of an Intel or AMD card. Drivers differ in what they can do, so simpler settings are tried too.
fn open_card(name: &'static str, o: &Options, w: u32, h: u32, header: bool) -> Option<(ff::encoder::Video, Card)> {
    let codec = ff::encoder::find_by_name(name)?;
    let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri").ok()?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("renderD"))).collect();
    nodes.sort();
    for node in nodes {
        for (steady, low) in [(false, false), (true, false), (false, true)] {
            let Some(card) = Card::open(&node, w, h) else { break };
            let Ok(mut e) = ff::codec::context::Context::new_with_codec(codec).encoder().video() else { return None };
            basics(&mut e, o, w, h, header);
            e.set_format(ff::format::Pixel::VAAPI);
            unsafe { (*e.as_mut_ptr()).hw_frames_ctx = ff::ffi::av_buffer_ref(card.frames); }
            let mut d = ff::Dictionary::new();
            if steady { e.set_bit_rate(0); e.set_max_bit_rate(0); unsafe { (*e.as_mut_ptr()).rc_buffer_size = 0; } d.set("rc_mode", "CQP"); d.set("qp", match o.quality { Quality::Small => "28", Quality::Normal => "23", Quality::High => "19" }); }
            if low { d.set("low_power", "1"); }
            if let Ok(e) = e.open_with(d) { return Some((e, card)); }
        }
    }
    None
}
fn basics(e: &mut ff::encoder::video::Video, o: &Options, w: u32, h: u32, header: bool) {
    let rate = bitrate(w, h, o.fps, o);
    e.set_width(w);
    e.set_height(h);
    e.set_time_base(ff::Rational(1, 90000));
    e.set_frame_rate(Some(ff::Rational((o.fps * 1000.0).round() as i32, 1000)));
    e.set_gop((o.fps * 2.0).round() as u32);
    e.set_bit_rate(rate);
    e.set_max_bit_rate(rate * 2);
    e.set_colorspace(ff::color::Space::BT709);
    e.set_color_range(ff::color::Range::MPEG);
    e.set_color_primaries(ff::color::Primaries::BT709);
    e.set_color_transfer_characteristic(ff::color::TransferCharacteristic::BT709);
    unsafe {
        let c = e.as_mut_ptr();
        (*c).rc_buffer_size = (rate * 2).min(i32::MAX as usize) as i32;
        if o.codec == Codec::Hevc { (*c).codec_tag = u32::from_le_bytes(*b"hvc1"); }
    }
    if header { e.set_flags(ff::codec::Flags::GLOBAL_HEADER); }
}
fn open_encoder(o: &Options, w: u32, h: u32, header: bool) -> Result<(ff::encoder::Video, &'static str, Option<Card>)> {
    let names: &[&'static str] = match (o.codec, o.card) {
        (Codec::H264, true) => &["h264_nvenc", "h264_vaapi", "libx264", "libopenh264"],
        (Codec::H264, false) => &["libx264", "libopenh264"],
        (Codec::Hevc, true) => &["hevc_nvenc", "hevc_vaapi", "libx265"],
        (Codec::Hevc, false) => &["libx265"],
        (Codec::Av1, true) => &["av1_nvenc", "av1_vaapi", "libsvtav1"],
        (Codec::Av1, false) => &["libsvtav1"],
    };
    let mut last = anyhow!("no encoder");
    // For tests: only this one
    let only = std::env::var("VIDIEM_ENCODER").ok();
    for name in names.iter().filter(|n| only.as_ref().is_none_or(|o| o == *n)) {
        if name.ends_with("vaapi") { if let Some((e, card)) = open_card(name, o, w, h, header) { return Ok((e, name, Some(card))); } last = anyhow!("{name}: not possible here"); continue; }
        let Some(codec) = ff::encoder::find_by_name(name) else { continue };
        let mut e = ff::codec::context::Context::new_with_codec(codec).encoder().video()?;
        basics(&mut e, o, w, h, header);
        let nv = codec.video().ok().and_then(|v| v.formats().map(|mut f| f.any(|f| f == ff::format::Pixel::NV12))).unwrap_or(name.contains("nvenc"));
        e.set_format(if nv { ff::format::Pixel::NV12 } else { ff::format::Pixel::YUV420P });
        let mut d = ff::Dictionary::new();
        if name.contains("nvenc") { d.set("preset", "p5"); d.set("tune", "hq"); d.set("rc", "vbr"); d.set("spatial-aq", "1"); d.set("rc-lookahead", "16"); if *name == "h264_nvenc" { d.set("profile", "high"); } d.set("bf", "2"); }
        if *name == "libx264" || *name == "libx265" { d.set("preset", if o.quality == Quality::High { "medium" } else { "fast" }); if *name == "libx265" { d.set("x265-params", "log-level=none"); } }
        if *name == "libsvtav1" { d.set("preset", "8"); }
        match e.open_with(d) { Ok(e) => return Ok((e, name, None)), Err(x) => last = anyhow!("{name}: {x}") }
    }
    Err(last)
}

/// A file that is only complete under its real name: until then it is called .part
struct Part { at: PathBuf, to: PathBuf, done: bool }
static OPEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Before the program ends: waits until a stopped export has taken its unfinished file away
pub fn finish() { let t = Instant::now(); while OPEN.load(Relaxed) > 0 && t.elapsed().as_secs() < 5 { std::thread::sleep(Duration::from_millis(5)); } }
impl Part { fn finish(mut self) -> Result<()> { std::fs::rename(&self.at, &self.to).with_context(|| format!("cannot write {}", self.to.display()))?; self.done = true; Ok(()) } }
impl Drop for Part { fn drop(&mut self) { if !self.done { let _ = std::fs::remove_file(&self.at); } OPEN.fetch_sub(1, Relaxed); } }

pub struct Done { pub encoder: &'static str, pub seconds: f64 }

/// Names of files that end before a clip on the timeline does, or that had a damaged stretch while they were read: there the picture stands still and the sound is silent.
pub fn cut_short(p: &Project, from: f64, to: f64) -> Vec<String> {
    let mut known: HashMap<&str, Option<f64>> = HashMap::new();
    let mut out: Vec<String> = vec![];
    for t in p.tracks.iter().filter(|t| !t.hidden || !t.muted) {
        for c in t.clips.iter().filter(|c| !c.off && matches!(c.kind, ClipKind::Video | ClipKind::Audio) && c.start < to && c.end() > from) {
            let Some(s) = p.source_of(c) else { continue };
            if crate::media::is_damaged(&s.path) { if !out.contains(&s.name) { out.push(s.name.clone()); } continue; }
            let Some(stop) = *known.entry(&s.path).or_insert_with(|| crate::media::stops_early(&s.path)) else { continue };
            let last = c.source_time(c.start.max(from)).max(c.source_time(c.end().min(to) - 1e-3));
            if last > stop + 0.2 && !out.contains(&s.name) { out.push(s.name.clone()); }
        }
    }
    out
}

/// `progress` gets 0-1; from 0.99 on the file is being finished. Setting `stop` ends it early with an error and leaves no file.
#[allow(clippy::too_many_arguments)]
pub fn export(device: &wgpu::Device, queue: &wgpu::Queue, p: Arc<Project>, o: Options, to: &Path, extras: Arc<dyn Extras>, stop: Arc<AtomicBool>, progress: impl Fn(f32) + Send) -> Result<Done> {
    crate::media::init();
    let begin = Instant::now();
    let (from, end) = (o.from.max(0.0), o.to.min(p.duration()));
    if end - from < MIN_CLIP { bail!("the project is empty"); }
    if let Some(s) = p.sources.iter().find(|s| p.clips().any(|c| c.source.as_ref() == Some(&s.id)) && !Path::new(&s.path).exists()) { bail!("missing file: {}", s.path); }
    let part = Part { at: to.with_file_name(format!(".{}.part", to.file_name().unwrap_or_default().to_string_lossy())), to: to.into(), done: false };
    OPEN.fetch_add(1, Relaxed);
    let kind = match to.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() { Some("m4a") => "ipod", Some("wav") => "wav", Some("mp3") => "mp3", Some("mov") => "mov", Some("mkv") => "matroska", _ => "mp4" };
    let mut out = ff::format::output_as(&part.at, kind).with_context(|| format!("cannot write {}", to.display()))?;
    let header = out.format().flags().contains(ff::format::Flags::GLOBAL_HEADER);
    let (w, h) = size(&p, o.short);
    let mut video = None;
    let mut name = "";
    let mut card = None;
    if !o.sound_only {
        let (e, n, c) = open_encoder(&o, w, h, header)?;
        (name, card) = (n, c);
        let mut s = out.add_stream(ff::encoder::find(ff::codec::Id::None))?;
        s.set_parameters(&e);
        s.set_time_base(ff::Rational(1, 90000));
        s.set_avg_frame_rate(ff::Rational((o.fps * 1000.0).round() as i32, 1000));
        if o.codec == Codec::Hevc { unsafe { (*(*s.as_mut_ptr()).codecpar).codec_tag = u32::from_le_bytes(*b"hvc1"); } }
        video = Some((e, s.index()));
    }
    let has_sound = o.sound_only || p.heard().flat_map(|t| &t.clips).any(|c| !c.muted && !c.off && p.source_of(c).is_some_and(|s| s.has_audio));
    let mut audio = None;
    if has_sound {
        let id = match kind { "wav" => "pcm_s16le", "mp3" => "libmp3lame", _ => "aac" };
        let codec = ff::encoder::find_by_name(id).ok_or_else(|| anyhow!("no encoder {id}"))?;
        let mut e = ff::codec::context::Context::new_with_codec(codec).encoder().audio()?;
        let format = match kind { "wav" => ff::format::Sample::I16(ff::format::sample::Type::Packed), _ => ff::format::Sample::F32(ff::format::sample::Type::Planar) };
        e.set_rate(RATE as i32);
        e.set_format(format);
        e.set_channel_layout(ff::ChannelLayout::STEREO);
        e.set_bit_rate(256_000);
        e.set_time_base(ff::Rational(1, RATE as i32));
        if header { e.set_flags(ff::codec::Flags::GLOBAL_HEADER); }
        let e = e.open()?;
        let mut s = out.add_stream(ff::encoder::find(ff::codec::Id::None))?;
        s.set_parameters(&e);
        s.set_time_base(ff::Rational(1, RATE as i32));
        audio = Some((e, s.index(), format));
    }
    let mut d = ff::Dictionary::new();
    if matches!(kind, "mp4" | "mov" | "ipod") { d.set("movflags", "+faststart"); }
    out.write_header_with(d)?;

    let frames = if o.sound_only { 0 } else { ((end - from) * o.fps - 1e-6).ceil().max(1.0) as i64 };
    let samples = ((end - from) * RATE as f64).round() as i64;
    let result = std::thread::scope(|scope| -> Result<()> {
        // Drawing in one thread, sound in another, encoding and writing here
        let (vs, vr) = crossbeam_channel::bounded::<Result<ff::frame::Video>>(4);
        let (sounds, sr) = crossbeam_channel::bounded::<ff::frame::Audio>(64);
        if video.is_some() {
            let (p, stop, extras) = (p.clone(), stop.clone(), extras.clone());
            let o = &o;
            scope.spawn(move || {
                let r = (|| -> Result<()> {
                    let mut comp = Compositor::new(device, queue);
                    let mut scene = Scene::default();
                    let mut from_files = Waiting { readers: HashMap::new(), extras, stop: stop.clone(), failed: None };
                    let mut back = Back::new(device, queue, w, h);
                    let background = colour(&p.background);
                    let mut sent = 0;
                    let mut send = |back: &mut Back| -> Result<bool> { if let Some(mut f) = back.take()? { f.set_pts(Some((sent as f64 * 90000.0 / o.fps).round() as i64)); sent += 1; if vs.send(Ok(f)).is_err() { return Ok(false); } } Ok(true) };
                    for i in 0..frames {
                        if stop.load(Relaxed) { bail!("stopped"); }
                        // The middle of the picture's time decides, so that rounding cannot show a neighbour
                        let t = from + (i as f64 + 0.001) / o.fps;
                        let items: Vec<Item> = scene.items(&p, t, w, h, &mut from_files);
                        if let Some(e) = from_files.failed.take() { bail!("{e}"); }
                        if i % 30 == 0 { from_files.readers.retain(|id, r| r.used.elapsed() < Duration::from_secs(3) && p.clip(id).is_none_or(|c| c.end() + 3.0 > t)); }
                        let t = comp.draw(&items, w, h, background, t);
                        if back.full() && !send(&mut back)? { return Ok(()); }
                        back.put(t);
                    }
                    while !back.busy.is_empty() { if !send(&mut back)? { break; } }
                    Ok(())
                })();
                if let Err(e) = r { let _ = vs.send(Err(e)); }
            });
        } else { drop(vs); }
        if let Some((e, _, format)) = &audio {
            let size = if e.frame_size() == 0 { 1024 } else { e.frame_size() as usize };
            let (format, p, stop) = (*format, p.clone(), stop.clone());
            scope.spawn(move || {
                let mut m = Mixer::default();
                let first = (from * RATE as f64).round() as i64;
                let block = size * 8;
                let mut at = 0i64;
                while at < samples && !stop.load(Relaxed) {
                    let n = (samples - at).min(block as i64) as usize;
                    let s = m.mix(&p, first + at, n);
                    for k in (0..n).step_by(size) {
                        let c = size.min(n - k);
                        let mut f = ff::frame::Audio::new(format, c, ff::ChannelLayout::STEREO);
                        f.set_rate(RATE as u32);
                        f.set_pts(Some(at + k as i64));
                        if format.is_planar() { for i in 0..2 { f.plane_mut::<f32>(i)[..c].copy_from_slice(&s[i][k..k + c]); } }
                        else { let d = f.data_mut(0); for j in 0..c { for i in 0..2 { let v = (s[i][k + j].clamp(-1.0, 1.0) * 32767.0).round() as i16; d[(j * 2 + i) * 2..][..2].copy_from_slice(&v.to_le_bytes()); } } }
                        if sounds.send(f).is_err() { return; }
                    }
                    at += n as i64;
                }
            });
        } else { drop(sounds); }

        let mut scaler = None;
        let (mut vt, mut at) = (0.0f64, 0.0f64);
        let (mut more_v, mut more_a) = (video.is_some(), audio.is_some());
        let mut told = Instant::now();
        while more_v || more_a {
            if stop.load(Relaxed) { bail!("stopped"); }
            // The two streams stay close together in the file
            if more_v && (!more_a || vt <= at) {
                let (e, index) = video.as_mut().unwrap();
                match vr.recv() {
                    Ok(f) => {
                        let f = f?;
                        vt = f.pts().unwrap_or(0) as f64 / 90000.0;
                        let f = if let Some(c) = &card { c.send(&f)? } else if e.format() == ff::format::Pixel::NV12 { f } else {
                            let s = match &mut scaler { Some(s) => s, None => scaler.insert(ff::software::scaling::Context::get(ff::format::Pixel::NV12, w, h, e.format(), w, h, ff::software::scaling::Flags::POINT)?) };
                            let mut g = ff::frame::Video::empty();
                            s.run(&f, &mut g)?;
                            g.set_pts(f.pts());
                            g
                        };
                        e.send_frame(&f)?;
                    }
                    Err(_) => { more_v = false; vt = f64::INFINITY; e.send_eof()?; }
                }
                write(e, &mut out, *index, ff::Rational(1, 90000), Some((90000.0 / o.fps).round() as i64))?;
            } else {
                let (e, index, _) = audio.as_mut().unwrap();
                match sr.recv() {
                    Ok(f) => { at = f.pts().unwrap_or(0) as f64 / RATE as f64; e.send_frame(&f)?; }
                    Err(_) => { more_a = false; at = f64::INFINITY; e.send_eof()?; }
                }
                write(e, &mut out, *index, ff::Rational(1, RATE as i32), None)?;
            }
            if told.elapsed().as_millis() > 60 { told = Instant::now(); progress((if o.sound_only { at } else { vt } / (end - from)).clamp(0.0, 1.0) as f32 * 0.98); }
        }
        if stop.load(Relaxed) { bail!("stopped"); }
        Ok(())
    });
    result?;
    // A long file is written once more so that it starts at once on the web
    progress(0.99);
    out.write_trailer()?;
    drop(out);
    part.finish()?;
    progress(1.0);
    Ok(Done { encoder: name, seconds: begin.elapsed().as_secs_f64() })
}
fn write(e: &mut ff::encoder::Encoder, out: &mut ff::format::context::Output, index: usize, base: ff::Rational, length: Option<i64>) -> Result<()> {
    let mut p = ff::Packet::empty();
    let to = out.stream(index).map_or(base, |s| s.time_base());
    loop {
        match e.receive_packet(&mut p) {
            Ok(()) => { p.set_stream(index); if let Some(l) = length { p.set_duration(l); } p.rescale_ts(base, to); p.write_interleaved(out).context("cannot write the file: is the disk full?")?; }
            Err(ff::Error::Eof) => return Ok(()),
            Err(ff::Error::Other { errno }) if errno == ff::error::EAGAIN => return Ok(()),
            Err(x) => return Err(x.into()),
        }
    }
}
/// One picture of the project as RGBA, with its size. Waits for the files.
pub fn picture(device: &wgpu::Device, queue: &wgpu::Queue, p: &Project, time: f64, short: u32, extras: Arc<dyn Extras>) -> Result<(Vec<u8>, u32, u32)> {
    let (w, h) = size(p, short);
    let mut from = Waiting { readers: HashMap::new(), extras, stop: Default::default(), failed: None };
    let items = Scene::default().items(p, time, w, h, &mut from);
    if let Some(e) = from.failed { bail!("{e}"); }
    let mut c = Compositor::new(device, queue);
    let t = c.draw(&items, w, h, colour(&p.background), time);
    Ok((c.read(&t), w, h))
}

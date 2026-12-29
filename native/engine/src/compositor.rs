//! Puts the clips of one moment on top of each other on the graphics card. Preview and export both use it, so they look the same.
use crate::media::{Curve, Frame, Layout};
use std::collections::HashMap;
use std::sync::Arc;
use vidiem_core::looks::{look, EFFECTS};
use vidiem_core::lut::{Lut, read_cube};
use vidiem_core::model::*;
use vidiem_core::tone::{self, Tone};

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Ways need numbers below 0 and small steps
const WAY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const MAX_SLOTS: u64 = 1024;

/// A picture drawn by the processor: titles and shapes. Colours are multiplied with alpha.
pub struct Raster { pub width: u32, pub height: u32, /** Parts of the picture height */ pub size: (f32, f32), /** Empty room around what is seen, in the same unit */ pub margin: f32, pub data: Vec<u8> }
/// What stays when the background is taken away: 0-255 for every place of the upright source
pub struct Mask { pub width: u32, pub height: u32, pub data: Vec<u8> }
#[derive(Clone)]
pub enum Picture { Frame(Arc<Frame>), Raster(Arc<Raster>), /** Made on the card, upright */ Drawn(Arc<Target>) }
impl Picture {
    fn place(&self) -> usize { match self { Self::Frame(f) => Arc::as_ptr(f) as usize, Self::Raster(r) => Arc::as_ptr(r) as usize, Self::Drawn(t) => Arc::as_ptr(t) as usize } }
    /// Size when it stands upright
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Frame(f) if f.turn % 180 == 90 => (f.height(), f.width()),
            Self::Frame(f) => (f.width(), f.height()),
            Self::Raster(r) => (r.width, r.height),
            Self::Drawn(t) => (t.width, t.height),
        }
    }
}

/// Shift (parts of the picture), turn (degrees) and enlargement that hold a shaking picture still
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steady { pub x: f32, pub y: f32, pub turn: f32, pub zoom: f32 }

#[derive(Clone)]
pub struct Layer {
    /// None for a clip that changes everything below it
    pub picture: Option<Picture>,
    pub clip: Arc<Clip>,
    /// With keys
    pub transform: Transform,
    pub opacity: f32,
    /// 0-1 through the animations at the start and end
    pub into: f32,
    pub out: f32,
    /// Real shape of the source, when the decoded picture has other pixels than squares
    pub aspect: Option<f32>,
    pub cutout: Option<Arc<Mask>>,
    pub steady: Option<Steady>,
    /// A moment between two pictures of the file
    pub between: Option<Between>,
}
#[derive(Clone)]
pub struct Between { pub next: Picture, /** 0-1 on the way to it */ pub at: f32, pub flow: bool }
pub enum Item { One(Layer), Pair { from: Option<Layer>, to: Option<Layer>, name: TransitionName, progress: f32 } }

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Default)]
struct LayerData { m: [f32; 4], c: [f32; 4], u: [f32; 4], v: [f32; 4], a: [f32; 4], y: [f32; 4], key: [f32; 4], f: [f32; 4], c0: [f32; 4], c1: [f32; 4], c2: [f32; 4], lift: [f32; 4], gamma: [f32; 4], gain: [f32; 4] }
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, Default)]
struct Post { mode: u32, count: u32, amount: f32, time: f32, size: [f32; 2], a: [f32; 2], p: [f32; 4], q: [f32; 4], r: [f32; 4] }

struct Uploaded { place: usize, /** Keeps the memory from being given to another picture */ _hold: Picture, textures: Vec<wgpu::Texture>, views: Vec<wgpu::TextureView>, used: u64 }
/// Curves, single colours and the colour table of a clip as one small cube
struct Baked { of: Box<Tone>, view: wgpu::TextureView, used: u64 }
/// A picture of a clip on the card, and smaller ones to search in
struct Step { of: Picture, size: (u32, u32), full: T, small: Vec<T> }
#[derive(Default)]
struct Moving { steps: Vec<Step>, last: Option<(usize, usize, f32, bool, T)>, used: u64 }
struct FlowPipes { search: wgpu::RenderPipeline, calm: wgpu::RenderPipeline, weave: wgpu::RenderPipeline }
struct UploadedMask { place: usize, _hold: Arc<Mask>, texture: wgpu::Texture, view: wgpu::TextureView, used: u64 }

pub struct Target { pub texture: wgpu::Texture, pub view: wgpu::TextureView, pub width: u32, pub height: u32 }
type T = Arc<Target>;

struct Pipes { layer: wgpu::RenderPipeline, copy: wgpu::RenderPipeline, over: wgpu::RenderPipeline, half: wgpu::RenderPipeline, blur: wgpu::RenderPipeline, sharpen: wgpu::RenderPipeline, area: wgpu::RenderPipeline, blend: wgpu::RenderPipeline, effect: wgpu::RenderPipeline, transition: wgpu::RenderPipeline }

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipes: Pipes,
    flow: FlowPipes,
    flow_layout: wgpu::BindGroupLayout,
    moving: HashMap<Id, Moving>,
    layer_layout: wgpu::BindGroupLayout,
    post_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    data: wgpu::Buffer,
    step: u64,
    bytes: Vec<u8>,
    slots: u64,
    pictures: HashMap<Id, Uploaded>,
    masks: HashMap<Id, UploadedMask>,
    tables: HashMap<Id, Baked>,
    no_table: wgpu::TextureView,
    spare: Vec<T>,
    empty: wgpu::TextureView,
    white: wgpu::TextureView,
    count: u64,
    deep: bool,
}

fn cube_view(device: &wgpu::Device, queue: &wgpu::Queue, l: &Lut) -> wgpu::TextureView {
    let n = l.size as u32;
    let size = wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n };
    let t = device.create_texture(&wgpu::TextureDescriptor { size, dimension: wgpu::TextureDimension::D3, ..texture(n, n, wgpu::TextureFormat::Rgba16Float, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST) });
    let data: Vec<u16> = l.data.iter().flat_map(|c| [half(c[0]), half(c[1]), half(c[2]), 0x3c00]).collect();
    queue.write_texture(t.as_image_copy(), bytemuck::cast_slice(&data), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n * 8), rows_per_image: Some(n) }, size);
    t.create_view(&Default::default())
}
/// 0 to 1 as a 16-bit float
fn half(v: f32) -> u16 {
    if !(v > 6.2e-5) { return 0; }
    let b = v.min(1.0).to_bits() + 0x1000;
    (((b >> 23) - 112) << 10 | (b >> 13) & 0x3ff) as u16
}
/// A .cube file, read once
pub fn cube(path: &str) -> Option<Arc<Lut>> {
    static READ: parking_lot::Mutex<Option<HashMap<String, Option<Arc<Lut>>>>> = parking_lot::Mutex::new(None);
    READ.lock().get_or_insert_default().entry(path.into()).or_insert_with(|| std::fs::read(path).ok().and_then(|b| read_cube(&String::from_utf8_lossy(&b)).ok()).map(Arc::new)).clone()
}

struct Grade { colour: Colour, lift: [f32; 3], gamma: [f32; 3], gain: [f32; 3], mono: f32, table: Option<wgpu::TextureView> }
impl Grade {
    fn new(c: &Colour, filter: Option<&Filter>) -> Self {
        let l = filter.and_then(|f| look(&f.id).map(|l| (l, f.strength.clamp(0.0, 1.0))));
        let k = l.map_or(0.0, |l| l.1);
        let e = l.map_or(Colour::default(), |l| l.0.colour);
        let n = |a: f32, b: f32, lo: f32| (a + b * k).clamp(lo, 1.0);
        let v = |t: Option<[f32; 3]>, neutral: f32| t.map_or([neutral; 3], |t| t.map(|x| neutral + (x - neutral) * k));
        Self {
            colour: Colour {
                brightness: n(c.brightness, e.brightness, -1.0), contrast: n(c.contrast, e.contrast, -1.0), saturation: n(c.saturation, e.saturation, -1.0), temperature: n(c.temperature, e.temperature, -1.0),
                tint: n(c.tint, e.tint, -1.0), highlights: n(c.highlights, e.highlights, -1.0), shadows: n(c.shadows, e.shadows, -1.0), sharpen: n(c.sharpen, e.sharpen, 0.0), blur: n(c.blur, e.blur, 0.0),
                vignette: n(c.vignette, e.vignette, 0.0), grain: n(c.grain, e.grain, 0.0),
            },
            lift: v(l.map(|l| l.0.lift), 0.0), gamma: v(l.map(|l| l.0.gamma), 1.0), gain: v(l.map(|l| l.0.gain), 1.0), mono: l.map_or(0.0, |l| l.0.mono * k), table: None,
        }
    }
    fn changes(&self) -> bool {
        let c = Colour { sharpen: 0.0, blur: 0.0, ..self.colour };
        c != Colour::default() || self.lift != [0.0; 3] || self.gamma != [1.0; 3] || self.gain != [1.0; 3] || self.mono > 0.0
    }
    fn write(&self, d: &mut LayerData) {
        let c = &self.colour;
        d.f[2] = self.changes() as u32 as f32;
        d.c0 = [c.brightness, c.contrast, c.saturation, c.temperature];
        d.c1 = [c.tint, c.highlights, c.shadows, c.vignette];
        (d.c2[0], d.c2[1]) = (c.grain, self.mono);
        let four = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        (d.lift, d.gamma, d.gain) = (four(self.lift), four(self.gamma), four(self.gain));
        if self.table.is_some() { d.lift[3] = tone::SIZE as f32; }
    }
}

#[derive(Clone, Copy)]
struct Moved { x: f64, y: f64, scale: f64, rotation: f64, opacity: f32, blur: f32 }
fn moved(l: &Layer) -> Moved {
    let mut s = Moved { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, opacity: l.opacity.clamp(0.0, 1.0), blur: 0.0 };
    for (anim, p, out) in [(l.clip.anim_in, l.into, false), (l.clip.anim_out, l.out, true)] {
        let Some(a) = anim else { continue };
        let p = p.clamp(0.0, 1.0) as f64;
        if if out { p <= 0.0 } else { p >= 1.0 } { continue; }
        let k = if out { p * p * p } else { (1.0 - p).powi(3) };
        let sign = if out { -1.0 } else { 1.0 };
        let mut fade = 1.0 - k;
        match a.name {
            AnimationName::Fade => fade = if out { 1.0 - p } else { p },
            AnimationName::SlideLeft => { s.x += sign * k; fade = 1.0 }
            AnimationName::SlideRight => { s.x -= sign * k; fade = 1.0 }
            AnimationName::SlideUp => { s.y += sign * k; fade = 1.0 }
            AnimationName::SlideDown => { s.y -= sign * k; fade = 1.0 }
            AnimationName::ZoomIn => s.scale *= if out { 1.0 + 0.5 * k } else { 1.0 - 0.5 * k },
            AnimationName::ZoomOut => s.scale *= if out { 1.0 - 0.5 * k } else { 1.0 + 0.5 * k },
            AnimationName::Spin => { s.rotation -= sign * 180.0 * k; s.scale *= (1.0 - 0.7 * k).max(0.01) }
            AnimationName::Pop => {
                let c = 1.70158;
                s.scale *= if out { 1.0 - ((c + 1.0) * p.powi(3) - c * p * p) } else { 1.0 + (c + 1.0) * (p - 1.0).powi(3) + c * (p - 1.0).powi(2) }.max(0.01);
                fade = (if out { 1.0 - p } else { p } * 2.5).min(1.0);
            }
            AnimationName::Blur => s.blur += k as f32,
            AnimationName::Typewriter => fade = 1.0,
        }
        s.opacity *= fade as f32;
    }
    s
}
fn crop(c: &Clip) -> (f32, f32, f32, f32) {
    let Some(k) = c.crop else { return (0.0, 0.0, 1.0, 1.0) };
    let (l, t) = (k.left.clamp(0.0, 0.95), k.top.clamp(0.0, 0.95));
    (l, t, (1.0 - l - k.right.clamp(0.0, 0.95)).max(0.01), (1.0 - t - k.bottom.clamp(0.0, 0.95)).max(0.01))
}
/// Where a clip lies: x and y axis (picture pixels per whole clip) and its middle. `size`: of the upright source.
pub fn place(clip: &Clip, t: &Transform, size: (f64, f64), w: f64, h: f64) -> [f64; 6] {
    let (_, _, cw, ch) = crop(clip);
    let (sw, sh) = ((size.0 * cw as f64).max(1.0), (size.1 * ch as f64).max(1.0));
    let k = if clip.fit == Fit::Cover { (w / sw).max(h / sh) } else { (w / sw).min(h / sh) };
    let (bw, bh) = (sw * k * t.scale, sh * k * t.scale);
    let (s, c) = t.rotation.to_radians().sin_cos();
    [c * bw, s * bw, -s * bh, c * bh, w * (0.5 + t.x), h * (0.5 + t.y)]
}
impl Layer {
    pub fn size(&self) -> (f64, f64) {
        let (w, h) = self.picture.as_ref().map_or((16, 9), Picture::size);
        (self.aspect.map_or(w as f64, |a| a as f64 * h as f64), h as f64)
    }
    /// With animations, for a picture of this size
    pub fn place(&self, w: f64, h: f64) -> [f64; 6] {
        let s = moved(self);
        let t = Transform { x: self.transform.x + s.x, y: self.transform.y + s.y, scale: self.transform.scale * s.scale, rotation: self.transform.rotation + s.rotation, ..self.transform };
        match &self.picture {
            Some(Picture::Raster(r)) => {
                let (bw, bh) = (r.size.0 as f64 * h * t.scale, r.size.1 as f64 * h * t.scale);
                let (s, c) = t.rotation.to_radians().sin_cos();
                [c * bw, s * bw, -s * bh, c * bh, w * (0.5 + t.x), h * (0.5 + t.y)]
            }
            _ => place(&self.clip, &t, self.size(), w, h),
        }
    }
}

impl Compositor {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let tex = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
        let smp = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
        let data = |size: usize| wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(size as u64) }, count: None };
        let layer_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("layer"), entries: &[data(size_of::<LayerData>()), tex(1), tex(2), tex(3), tex(4), smp(5), wgpu::BindGroupLayoutEntry { ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D3, multisampled: false }, ..tex(6) }] });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("post"), entries: &[data(size_of::<Post>()), tex(1), tex(2), smp(3)] });
        let picture = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("picture"), source: wgpu::ShaderSource::Wgsl(include_str!("picture.wgsl").into()) });
        let post = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("post"), source: wgpu::ShaderSource::Wgsl(concat!(include_str!("post.wgsl"), include_str!("effects.wgsl")).into()) });
        let pipe_for = |module: &wgpu::ShaderModule, layout: &wgpu::BindGroupLayout, vs: &str, fs: &str, over: bool, format: wgpu::TextureFormat| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(layout)], immediate_size: 0 });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs), layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology: if vs == "vs" { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList }, ..Default::default() },
                depth_stencil: None, multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: over.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None, cache: None,
            })
        };
        let pipe = |module: &wgpu::ShaderModule, layout: &wgpu::BindGroupLayout, vs: &str, fs: &str, over: bool| pipe_for(module, layout, vs, fs, over, FORMAT);
        let p = |fs: &str| pipe(&post, &post_layout, "quad", fs, false);
        let pipes = Pipes { layer: pipe(&picture, &layer_layout, "vs", "fs", true), copy: p("copy"), over: pipe(&post, &post_layout, "quad", "copy", true), half: p("half"), blur: p("blur"), sharpen: p("sharpen"), area: p("area"), blend: p("blend"), effect: p("effect"), transition: p("transition") };
        let flow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("flow"), entries: &[data(size_of::<Post>()), tex(1), tex(2), tex(3), smp(4)] });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("flow"), source: wgpu::ShaderSource::Wgsl(include_str!("flow.wgsl").into()) });
        let f = |fs: &str, format| pipe_for(&module, &flow_layout, "quad", fs, false, format);
        let flow = FlowPipes { search: f("search", WAY), calm: f("calm", WAY), weave: f("weave", FORMAT) };
        let step = (size_of::<LayerData>().max(size_of::<Post>()) as u64).next_multiple_of(device.limits().min_uniform_buffer_offset_alignment as u64);
        let one = |v: [u8; 4]| {
            let t = device.create_texture(&texture(1, 1, FORMAT, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST));
            queue.write_texture(t.as_image_copy(), &v, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None }, t.size());
            t.create_view(&Default::default())
        };
        let no_table = cube_view(device, queue, &Lut::plain(2));
        Self {
            pipes, flow, flow_layout, moving: HashMap::new(), layer_layout, post_layout, step, bytes: vec![], slots: 0,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
            data: device.create_buffer(&wgpu::BufferDescriptor { label: Some("data"), size: step * MAX_SLOTS, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            pictures: HashMap::new(), masks: HashMap::new(), tables: HashMap::new(), no_table, spare: vec![], empty: one([0; 4]), white: one([255; 4]), count: 0,
            deep: device.features().contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM), device: device.clone(), queue: queue.clone(),
        }
    }

    fn target(&mut self, w: u32, h: u32) -> T { self.target_of(w, h, FORMAT) }
    fn target_of(&mut self, w: u32, h: u32, format: wgpu::TextureFormat) -> T {
        if let Some(i) = self.spare.iter().position(|t| t.width == w && t.height == h && t.texture.format() == format && Arc::strong_count(t) == 1) { return self.spare[i].clone(); }
        let texture = self.device.create_texture(&texture(w, h, format, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC));
        let t = Arc::new(Target { view: texture.create_view(&Default::default()), texture, width: w, height: h });
        self.spare.push(t.clone());
        t
    }
    fn slot<D: bytemuck::Pod>(&mut self, d: &D) -> u32 {
        // More passes than fit: the last place is used again, which can only look wrong and never fail
        let i = self.slots.min(MAX_SLOTS - 1);
        self.slots += 1;
        let at = (i * self.step) as usize;
        if self.bytes.len() < at + self.step as usize { self.bytes.resize(at + self.step as usize, 0); }
        self.bytes[at..at + size_of::<D>()].copy_from_slice(bytemuck::bytes_of(d));
        at as u32
    }
    fn pass(&mut self, e: &mut wgpu::CommandEncoder, pipe: fn(&Pipes) -> &wgpu::RenderPipeline, a: &wgpu::TextureView, b: Option<&wgpu::TextureView>, to: &Target, d: Post, keep: bool) {
        let at = self.slot(&d);
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.post_layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.data, offset: 0, size: wgpu::BufferSize::new(size_of::<Post>() as u64) }) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b.unwrap_or(&self.empty)) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
        ] });
        let mut r = begin(e, &to.view, (!keep).then_some(wgpu::Color::TRANSPARENT));
        r.set_pipeline(pipe(&self.pipes));
        r.set_bind_group(0, &group, &[at]);
        r.draw(0..3, 0..1);
    }
    /// A soft copy; `width`: standard deviation in pixels
    fn blurred(&mut self, e: &mut wgpu::CommandEncoder, from: &T, width: f32) -> T {
        let mut t = from.clone();
        let mut s = width;
        while s > 4.0 && t.width > 8 && t.height > 8 {
            let half = self.target((t.width / 2).max(1), (t.height / 2).max(1));
            self.pass(e, |p| &p.half, &t.view, None, &half, Post { a: [1.0 / t.width as f32, 1.0 / t.height as f32], ..Default::default() }, false);
            t = half;
            s /= 2.0;
        }
        let x = self.target(t.width, t.height);
        self.pass(e, |p| &p.blur, &t.view, None, &x, Post { amount: s, a: [1.0 / t.width as f32, 0.0], ..Default::default() }, false);
        let out = self.target(t.width, t.height);
        self.pass(e, |p| &p.blur, &x.view, None, &out, Post { amount: s, a: [0.0, 1.0 / t.height as f32], ..Default::default() }, false);
        out
    }

    fn upload(&mut self, key: &Id, p: &Picture) {
        let place = p.place();
        if let Some(u) = self.pictures.get_mut(key) && u.place == place { u.used = self.count; return; }
        let mut wanted: Vec<(u32, u32, wgpu::TextureFormat)> = vec![];
        match p {
            Picture::Drawn(_) => return,
            Picture::Raster(r) => wanted.push((r.width, r.height, FORMAT)),
            Picture::Frame(f) => for i in 0..f.planes() {
                let q = f.plane(i);
                use wgpu::TextureFormat as F;
                wanted.push((q.width, q.height, match (f.layout, i, f.deep && self.deep) { (Layout::Rgba, _, _) => FORMAT, (Layout::Semi, 1, true) => F::Rg16Unorm, (Layout::Semi, 1, false) => F::Rg8Unorm, (_, _, true) => F::R16Unorm, _ => F::R8Unorm }));
            },
        }
        let old = self.pictures.remove(key).filter(|u| u.textures.len() == wanted.len() && u.textures.iter().zip(&wanted).all(|(t, w)| (t.width(), t.height(), t.format()) == *w));
        let textures = old.map(|u| u.textures).unwrap_or_else(|| wanted.iter().map(|&(w, h, f)| self.device.create_texture(&texture(w, h, f, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST))).collect());
        let write = |t: &wgpu::Texture, data: &[u8], stride: usize| self.queue.write_texture(t.as_image_copy(), data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride as u32), rows_per_image: None }, t.size());
        match p {
            Picture::Drawn(_) => {}
            Picture::Raster(r) => write(&textures[0], &r.data, r.width as usize * 4),
            Picture::Frame(f) => for (i, t) in textures.iter().enumerate() {
                let q = f.plane(i);
                if f.deep && !self.deep {
                    // This card has no 16-bit pictures: the upper 8 bits are enough to see it
                    let shift = if f.layout == Layout::Semi { 8 } else { (65535.0 / f.scale).log2().round() as u32 - 8 };
                    let row = q.width as usize * if f.layout == Layout::Semi && i == 1 { 2 } else { 1 };
                    let small: Vec<u8> = (0..q.height as usize).flat_map(|y| q.data[y * q.stride..][..row * 2].as_chunks::<2>().0.iter().map(move |b| (u16::from_le_bytes(*b) >> shift) as u8)).collect();
                    write(t, &small, row);
                } else { write(t, q.data, q.stride) }
            },
        }
        let views = textures.iter().map(|t| t.create_view(&Default::default())).collect();
        self.pictures.insert(key.clone(), Uploaded { place, _hold: p.clone(), textures, views, used: self.count });
    }
    fn upload_mask(&mut self, key: &Id, m: &Arc<Mask>) {
        let place = Arc::as_ptr(m) as usize;
        if let Some(u) = self.masks.get_mut(key) && u.place == place { u.used = self.count; return; }
        let old = self.masks.remove(key).filter(|u| (u.texture.width(), u.texture.height()) == (m.width, m.height));
        let t = old.map(|u| u.texture).unwrap_or_else(|| self.device.create_texture(&texture(m.width, m.height, wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST)));
        self.queue.write_texture(t.as_image_copy(), &m.data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(m.width), rows_per_image: None }, t.size());
        self.masks.insert(key.clone(), UploadedMask { place, _hold: m.clone(), view: t.create_view(&Default::default()), texture: t, used: self.count });
    }

    fn table(&mut self, c: &Clip) -> Option<wgpu::TextureView> {
        let of = c.tone.as_ref().filter(|x| x.changes())?;
        if let Some(b) = self.tables.get_mut(&c.id) && b.of == *of { b.used = self.count; return Some(b.view.clone()); }
        let file = of.table.as_ref().and_then(|x| cube(&x.path));
        let l = of.bake(file.as_deref());
        let view = cube_view(&self.device, &self.queue, &l);
        self.tables.insert(c.id.clone(), Baked { of: of.clone(), view: view.clone(), used: self.count });
        Some(view)
    }

    /// Draws one clip with its colours. `below`: the picture itself for clips that change everything below them.
    #[allow(clippy::too_many_arguments)]
    fn draw_layer(&mut self, e: &mut wgpu::CommandEncoder, l: &Layer, m: [f64; 6], grade: &Grade, opacity: f32, below: Option<&T>, to: &Target, clear: bool, time: f64) {
        let mut d = LayerData { m: [m[0] as f32, m[1] as f32, m[2] as f32, m[3] as f32], c: [m[4] as f32, m[5] as f32, to.width as f32, to.height as f32], ..Default::default() };
        grade.write(&mut d);
        let (mut cl, mut ct, mut cw, mut ch) = crop(&l.clip);
        (d.a[0], d.a[1], d.a[3]) = (opacity, time as f32, 1.0);
        let mut turned = 0;
        match (&l.picture, below) {
            (_, Some(t)) => { (cl, ct, cw, ch) = (0.0, 0.0, 1.0, 1.0); d.a[2] = 3.0; d.v[2] = t.width as f32; d.v[3] = t.height as f32; }
            (Some(Picture::Raster(r)), _) => { (cl, ct, cw, ch) = (0.0, 0.0, 1.0, 1.0); d.a[2] = 3.0; d.v[2] = r.width as f32; d.v[3] = r.height as f32; }
            (Some(Picture::Frame(f)), _) => {
                d.a[2] = match f.layout { Layout::Semi => 0.0, Layout::Planar => 1.0, Layout::Rgba => 2.0 };
                d.a[3] = if f.deep && !self.deep { 1.0 } else { f.scale };
                d.y = [f.matrix.0, f.matrix.1, f.full_range as u32 as f32, match f.curve { Curve::Sdr => 0.0, Curve::Pq => 1.0, Curve::Hlg => 2.0 }];
                d.c2[2] = f.wide as u32 as f32;
                turned = f.turn / 90;
                d.v[2] = f.width() as f32;
                d.v[3] = f.height() as f32;
            }
            (Some(Picture::Drawn(t)), _) => { d.a[2] = 3.0; d.v[2] = t.width as f32; d.v[3] = t.height as f32; }
            _ => return,
        }
        d.c2[3] = turned as f32;
        // Clip place -> upright source: crop and flip, then what holds it still
        let (fx, fy) = (if l.transform.flip_x { -1.0 } else { 1.0 }, if l.transform.flip_y { -1.0 } else { 1.0 });
        let (mut u, mut v) = ([cw * fx, 0.0, 0.0, ch * fy], [cl + cw / 2.0, ct + ch / 2.0]);
        if let Some(s) = l.steady {
            let size = l.size();
            let ratio = (size.0 / size.1) as f32;
            let (sin, cos) = s.turn.to_radians().sin_cos();
            let z = 1.0 / s.zoom.max(0.1);
            let a = [cos * z, sin * z * ratio, -sin * z / ratio, cos * z];
            u = [a[0] * u[0] + a[2] * u[1], a[1] * u[0] + a[3] * u[1], a[0] * u[2] + a[2] * u[3], a[1] * u[2] + a[3] * u[3]];
            let o = [v[0] - 0.5, v[1] - 0.5];
            v = [a[0] * o[0] + a[2] * o[1] + 0.5 + s.x, a[1] * o[0] + a[3] * o[1] + 0.5 + s.y];
        }
        d.u = u;
        (d.v[0], d.v[1]) = (v[0], v[1]);
        if let Some(k) = &l.clip.chroma && k.tolerance > 0.0 && below.is_none() { let c = colour(&k.colour); d.key = [c[0], c[1], c[2], 1.0]; d.f[0] = k.tolerance.clamp(0.0, 1.0); d.f[1] = k.softness.clamp(0.0, 1.0); }
        if let Some(m) = &l.cutout { d.f[3] = 1.0; self.upload_mask(&l.clip.id, m); }
        if below.is_none() && let Some(p) = &l.picture { self.upload(&l.clip.id, p); }
        let at = self.slot(&d);
        let views = self.pictures.get(&l.clip.id).map(|u| &u.views);
        let drawn = if let (Some(Picture::Drawn(t)), None) = (&l.picture, below) { Some(t) } else { below };
        let v = |i: usize| match drawn { Some(t) if i == 0 => &t.view, Some(_) => &self.empty, None => views.and_then(|v| v.get(i)).unwrap_or(&self.empty) };
        let mask = if l.cutout.is_some() { self.masks.get(&l.clip.id).map_or(&self.white, |m| &m.view) } else { &self.white };
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.layer_layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.data, offset: 0, size: wgpu::BufferSize::new(size_of::<LayerData>() as u64) }) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(v(0)) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(v(1)) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(v(2)) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(mask) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(grade.table.as_ref().unwrap_or(&self.no_table)) },
        ] });
        let mut r = begin(e, &to.view, clear.then_some(wgpu::Color::TRANSPARENT));
        r.set_pipeline(&self.pipes.layer);
        r.set_bind_group(0, &group, &[at]);
        r.draw(0..4, 0..1);
    }

    fn flow_pass(&mut self, e: &mut wgpu::CommandEncoder, pipe: fn(&FlowPipes) -> &wgpu::RenderPipeline, a: &T, b: &T, way: Option<&T>, to: &T, d: Post) {
        let at = self.slot(&d);
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.flow_layout, entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.data, offset: 0, size: wgpu::BufferSize::new(size_of::<Post>() as u64) }) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&a.view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&b.view) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(way.map_or(&self.empty, |w| &w.view)) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.sampler) },
        ] });
        let mut r = begin(e, &to.view, Some(wgpu::Color::TRANSPARENT));
        r.set_pipeline(pipe(&self.flow));
        r.set_bind_group(0, &group, &[at]);
        r.draw(0..3, 0..1);
    }
    /// The picture between two pictures of the file, upright and with plain colours
    fn between(&mut self, e: &mut wgpu::CommandEncoder, l: &Layer, seen: u32, time: f64) -> Option<T> {
        let b = l.between.as_ref()?;
        let first = l.picture.as_ref()?;
        // Not larger than it is shown, in steps, so that a zoom does not begin anew all the time
        let (w, h) = l.size();
        let zoom = 2f64.powf((l.transform.scale.max(1.0).log2() * 2.0).ceil() / 2.0);
        let k = (seen as f64 * zoom / w.max(h)).min(1.0);
        let size = (((w * k).round() as u32).max(2), ((h * k).round() as u32).max(2));
        let mut m = self.moving.remove(&l.clip.id).unwrap_or_default();
        m.used = self.count;
        let key = (first.place(), b.next.place(), b.at, b.flow);
        if let Some((x, y, at, flow, t)) = &m.last && (*x, *y, *at, *flow) == key && (t.width, t.height) == size { let t = t.clone(); self.moving.insert(l.clip.id.clone(), m); return Some(t); }
        m.steps.retain(|s| s.size == size && (s.of.place() == key.0 || s.of.place() == key.1));
        for (n, p) in [first, &b.next].into_iter().enumerate() {
            if m.steps.iter().any(|s| s.of.place() == p.place()) { continue; }
            // Both may be new in the same draw, so each has its own place on the card
            let clip = Clip { id: format!("{}#{n}", l.clip.id), ..Clip::new(ClipKind::Video, None) };
            let plain = Layer { picture: Some(p.clone()), clip: Arc::new(clip), transform: Transform::default(), opacity: 1.0, into: 1.0, out: 1.0, aspect: None, cutout: None, steady: None, between: None };
            let full = self.target(size.0, size.1);
            let (fw, fh) = (size.0 as f64, size.1 as f64);
            self.draw_layer(e, &plain, [fw, 0.0, 0.0, fh, fw / 2.0, fh / 2.0], &Grade::new(&Colour::default(), None), 1.0, None, &full, true, time);
            m.steps.push(Step { of: p.clone(), size, full, small: vec![] });
        }
        if b.flow { for i in 0..m.steps.len() { if m.steps[i].small.is_empty() {
            let mut t = m.steps[i].full.clone();
            let mut list = vec![];
            loop {
                if t.width.max(t.height) <= 480 { list.push(t.clone()); }
                if t.width.min(t.height) < 20 || list.len() >= 7 { if list.is_empty() { list.push(t); } break; }
                let half = self.target(t.width.div_ceil(2), t.height.div_ceil(2));
                self.pass(e, |p| &p.half, &t.view, None, &half, Post { a: [1.0 / t.width as f32, 1.0 / t.height as f32], ..Default::default() }, false);
                t = half;
            }
            m.steps[i].small = list;
        } } }
        let step = |place: usize| m.steps.iter().find(|s| s.of.place() == place);
        let (one, two) = (step(key.0)?, step(key.1)?);
        let mut way: Option<T> = None;
        if b.flow {
            let n = one.small.len().min(two.small.len());
            for i in (0..n).rev() {
                let (a, c) = (&one.small[i], &two.small[i]);
                let size = [a.width as f32, a.height as f32];
                let found = self.target_of(a.width, a.height, WAY);
                let coarse = way.as_ref().map_or([0.0; 2], |w| [1.0 / w.width as f32, 1.0 / w.height as f32]);
                self.flow_pass(e, |p| &p.search, a, c, way.as_ref(), &found, Post { mode: if way.is_none() { 0 } else if i == 0 { 2 } else { 1 }, amount: b.at, size, a: coarse, ..Default::default() });
                let calm = self.target_of(a.width, a.height, WAY);
                self.flow_pass(e, |p| &p.calm, a, c, Some(&found), &calm, Post { size, ..Default::default() });
                way = Some(calm);
            }
        }
        let out = self.target(size.0, size.1);
        self.flow_pass(e, |p| &p.weave, &one.full, &two.full, way.as_ref(), &out, Post { mode: way.is_some() as u32, amount: b.at, size: [size.0 as f32, size.1 as f32], ..Default::default() });
        m.last = Some((key.0, key.1, key.2, key.3, out.clone()));
        self.moving.insert(l.clip.id.clone(), m);
        Some(out)
    }

    /// One clip with everything it has, onto `to`
    fn clip(&mut self, e: &mut wgpu::CommandEncoder, l: &Layer, to: &T, time: f64) {
        let (w, h) = (to.width, to.height);
        let c = l.clip.clone();
        let s = moved(l);
        if s.opacity <= 0.0 { return; }
        let made = self.between(e, l, w.max(h), time).map(|t| Layer { picture: Some(Picture::Drawn(t)), between: None, aspect: Some((l.size().0 / l.size().1) as f32), ..l.clone() });
        let l = made.as_ref().unwrap_or(l);
        let mut grade = Grade::new(&c.colour, c.filter.as_ref());
        grade.table = self.table(&c);
        let adjust = l.picture.is_none();
        let m = if adjust { [w as f64, 0.0, 0.0, h as f64, w as f64 / 2.0, h as f64 / 2.0] } else { l.place(w as f64, h as f64) };
        if c.blur_back && !adjust {
            let small = self.target((w / 4).max(2), (h / 4).max(2));
            let t = Transform { flip_x: l.transform.flip_x, flip_y: l.transform.flip_y, ..Default::default() };
            let full = Clip { fit: Fit::Cover, ..(*c).clone() };
            let m = place(&full, &t, l.size(), small.width as f64, small.height as f64);
            self.draw_layer(e, l, m, &grade, 1.0, None, &small, true, time);
            let soft = self.blurred(e, &small, h as f32 * 0.012);
            self.pass(e, |p| &p.over, &soft.view, None, to, Post { amount: s.opacity, ..Default::default() }, true);
        }
        let blur = (grade.colour.blur + s.blur).min(1.0);
        let effects: Vec<(u32, f32)> = c.effects.iter().filter(|x| x.amount > 0.0).filter_map(|x| EFFECTS.iter().position(|k| k.id == x.id).map(|i| (i as u32, x.amount.min(1.0)))).collect();
        if !adjust && blur <= 0.0 && grade.colour.sharpen <= 0.0 && c.areas.is_empty() && effects.is_empty() && c.blend == Blend::Normal {
            self.draw_layer(e, l, m, &grade, s.opacity, None, to, false, time);
            return;
        }
        let mut t = self.target(w, h);
        let below = adjust.then(|| { let b = self.target(w, h); self.pass(e, |p| &p.copy, &to.view, None, &b, Post { amount: 1.0, ..Default::default() }, false); b });
        self.draw_layer(e, l, m, &grade, 1.0, below.as_ref(), &t, true, time);
        // Sizes follow the picture, so that a small preview looks like the large export
        let unit = h as f32;
        t = self.soften(e, t, blur, grade.colour.sharpen, unit);
        let size = [w as f32, h as f32];
        for a in &c.areas {
            let g = Grade::new(&a.colour, a.filter.as_ref());
            let mut top = self.target(w, h);
            if a.cut { /* nothing is seen on the other side */ self.pass(e, |p| &p.copy, &t.view, None, &top, Post { amount: 0.0, ..Default::default() }, false); }
            else {
                let whole = Layer { picture: None, cutout: None, steady: None, between: None, transform: Transform::default(), ..l.clone() };
                self.draw_layer(e, &whole, [w as f64, 0.0, 0.0, h as f64, w as f64 / 2.0, h as f64 / 2.0], &g, 1.0, Some(&t), &top, true, time);
                top = self.soften(e, top, g.colour.blur, g.colour.sharpen, unit);
            }
            let det = m[0] * m[3] - m[1] * m[2];
            let inv = if det.abs() < 1e-9 { [0.0; 4] } else { [(m[3] / det) as f32, (-m[2] / det) as f32, (-m[1] / det) as f32, (m[0] / det) as f32] };
            let shape = match a.shape { AreaShape::Ellipse => 0, AreaShape::Rectangle => 1, AreaShape::Linear => 2, AreaShape::Mirror => 3, AreaShape::Heart => 4, AreaShape::Star => 5 };
            let ratio = (m[0].hypot(m[1]) / m[2].hypot(m[3]).max(1e-9)) as f32;
            let out = self.target(w, h);
            let (first, second) = if a.cut { (&top, &t) } else { (&t, &top) };
            self.pass(e, |p| &p.area, &first.view, Some(&second.view), &out, Post { mode: shape, count: a.outside as u32, size, a: [ratio, 0.0], p: inv, q: [m[4] as f32, m[5] as f32, a.x, a.y], r: [a.width, a.height, a.feather, a.rotation.to_radians()], ..Default::default() }, false);
            t = out;
        }
        for (mode, amount) in effects {
            let soft = self.blurred(e, &t, unit * 0.02);
            let out = self.target(w, h);
            self.pass(e, |p| &p.effect, &t.view, Some(&soft.view), &out, Post { mode, amount, time: time as f32, size, ..Default::default() }, false);
            t = out;
        }
        if c.blend == Blend::Normal { self.pass(e, |p| &p.over, &t.view, None, to, Post { amount: s.opacity, ..Default::default() }, true); return; }
        let faded = self.target(w, h);
        self.pass(e, |p| &p.copy, &t.view, None, &faded, Post { amount: s.opacity, ..Default::default() }, false);
        let out = self.target(w, h);
        self.pass(e, |p| &p.blend, &to.view, Some(&faded.view), &out, Post { mode: c.blend as u32, ..Default::default() }, false);
        self.pass(e, |p| &p.copy, &out.view, None, to, Post { amount: 1.0, ..Default::default() }, false);
    }
    fn soften(&mut self, e: &mut wgpu::CommandEncoder, mut t: T, blur: f32, sharpen: f32, unit: f32) -> T {
        if blur > 0.0 {
            let soft = self.blurred(e, &t, (blur * unit * 0.03).max(0.3));
            let out = self.target(t.width, t.height);
            self.pass(e, |p| &p.copy, &soft.view, None, &out, Post { amount: 1.0, ..Default::default() }, false);
            t = out;
        }
        if sharpen > 0.0 {
            let soft = self.blurred(e, &t, unit / 1080.0 * 1.2);
            let out = self.target(t.width, t.height);
            self.pass(e, |p| &p.sharpen, &t.view, Some(&soft.view), &out, Post { amount: sharpen * 2.0, ..Default::default() }, false);
            t = out;
        }
        t
    }

    /// Draws a moment. `time` moves grain and effects.
    pub fn draw(&mut self, items: &[Item], w: u32, h: u32, background: [f32; 4], time: f64) -> T {
        self.count += 1;
        self.slots = 0;
        let to = self.target(w, h);
        let mut e = self.device.create_command_encoder(&Default::default());
        let [r, g, b, _] = background.map(f64::from);
        drop(begin(&mut e, &to.view, Some(wgpu::Color { r, g, b, a: 1.0 })));
        for item in items {
            match item {
                Item::One(l) => self.clip(&mut e, l, &to, time),
                Item::Pair { from, to: next, name, progress } => {
                    let mut side = |l: &Option<Layer>| {
                        let t = self.target(w, h);
                        drop(begin(&mut e, &t.view, Some(wgpu::Color::TRANSPARENT)));
                        if let Some(l) = l { self.clip(&mut e, l, &t, time); }
                        t
                    };
                    let (a, b) = (side(from), side(next));
                    let out = self.target(w, h);
                    self.pass(&mut e, |p| &p.transition, &a.view, Some(&b.view), &out, Post { mode: *name as u32, amount: progress.clamp(0.0, 1.0), time: time as f32, size: [w as f32, h as f32], ..Default::default() }, false);
                    self.pass(&mut e, |p| &p.over, &out.view, None, &to, Post { amount: 1.0, ..Default::default() }, true);
                }
            }
        }
        self.queue.write_buffer(&self.data, 0, &self.bytes[..((self.slots.min(MAX_SLOTS) * self.step) as usize).min(self.bytes.len())]);
        self.queue.submit([e.finish()]);
        let now = self.count;
        self.pictures.retain(|_, u| u.used + 60 > now);
        self.masks.retain(|_, u| u.used + 60 > now);
        self.moving.retain(|_, u| u.used + 60 > now);
        self.tables.retain(|_, u| u.used + 600 > now);
        if self.count.is_multiple_of(120) { let keep = (w, h); self.spare.retain(|t| Arc::strong_count(t) > 1 || t.width == keep.0 && t.height == keep.1); }
        to
    }

    /// Reads a drawn picture back, as RGBA
    pub fn read(&self, t: &Target) -> Vec<u8> {
        let row = (t.width * 4).next_multiple_of(256);
        let b = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (row * t.height) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let mut e = self.device.create_command_encoder(&Default::default());
        e.copy_texture_to_buffer(t.texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &b, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None } }, t.texture.size());
        self.queue.submit([e.finish()]);
        b.slice(..).map_async(wgpu::MapMode::Read, |_| ());
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(d) = b.slice(..).get_mapped_range() else { return vec![0; (t.width * t.height * 4) as usize] };
        (0..t.height).flat_map(|y| d[(y * row) as usize..][..t.width as usize * 4].to_vec()).collect()
    }
}

pub fn texture(w: u32, h: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] }
}
fn begin<'a>(e: &'a mut wgpu::CommandEncoder, to: &wgpu::TextureView, clear: Option<wgpu::Color>) -> wgpu::RenderPass<'a> {
    e.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store } })],
        ..Default::default()
    })
}

/// What the program needs from a graphics card
pub fn needs(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    let l = adapter.limits();
    wgpu::DeviceDescriptor {
        label: Some("ViDiem"),
        required_features: adapter.features() & wgpu::Features::TEXTURE_FORMAT_16BIT_NORM,
        required_limits: wgpu::Limits { max_texture_dimension_2d: l.max_texture_dimension_2d.min(16384), max_buffer_size: l.max_buffer_size.min(1 << 30), ..wgpu::Limits::downlevel_defaults() },
        ..Default::default()
    }
}

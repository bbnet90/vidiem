//! Draws every effect, transition, title, mask and look into picture sheets: `sheet VIDEO VIDEO FOLDER`
use std::sync::Arc;
use std::time::Instant;
use vidiem_core::{looks::*, model::*, ready::TITLES};
use vidiem_engine::{compositor::*, media::probe, scene::*};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let gpu = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let ad = pollster::block_on(gpu.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).unwrap();
    println!("{:?}", ad.get_info().name);
    let (dev, q) = pollster::block_on(ad.request_device(&needs(&ad))).unwrap();
    let mut comp = Compositor::new(&dev, &q);
    let mut p = Project::new("x", 1920, 1080, 30.0);
    p.magnet = false;
    let (s1, s2) = (probe(a[1].as_ref()).unwrap(), probe(a[2].as_ref()).unwrap());
    p.sources = vec![s1.clone(), s2.clone()];
    let mut c1 = Clip::new(ClipKind::Video, Some(&s1)); c1.duration = 2.0; c1.fit = Fit::Cover;
    let mut c2 = Clip::new(ClipKind::Video, Some(&s2)); c2.duration = 2.0; c2.start = 2.0; c2.fit = Fit::Cover;
    let base = { let mut p = p.clone(); p.tracks[0].clips = vec![c1.clone(), c2.clone()]; p };
    let mut scene = Scene::default();
    let mut from = Exact::default();
    let mut sheet = |name: &str, list: Vec<(Project, f64)>, cols: u32| {
        let (w, h) = (384, 216);
        let rows = (list.len() as u32).div_ceil(cols);
        let mut img = image::RgbaImage::new(cols * w, rows * h);
        let t0 = Instant::now();
        for (i, (p, t)) in list.iter().enumerate() {
            let items = scene.items(p, *t, w, h, &mut from);
            let t = comp.draw(&items, w, h, [0.1, 0.1, 0.1, 1.0], *t);
            let tile = image::RgbaImage::from_raw(w, h, comp.read(&t)).unwrap();
            image::imageops::replace(&mut img, &tile, (i as u32 % cols * w) as i64, (i as u32 / cols * h) as i64);
        }
        println!("{name}: {} pictures in {:.0} ms", list.len(), t0.elapsed().as_secs_f64() * 1e3);
        img.save(format!("{}/{name}.png", a[3])).unwrap();
    };
    sheet("effects", EFFECTS.iter().map(|e| { let mut p = base.clone(); p.tracks[0].clips[0].effects = vec![Effect { id: e.id.into(), amount: 0.6 }]; (p, 1.03) }).collect(), 6);
    sheet("transitions", TRANSITIONS.iter().flat_map(|t| { let mut p = base.clone(); p.tracks[0].clips[1].transition = Some(Transition { name: t.0, duration: 1.0 }); [(p.clone(), 1.8), (p, 2.1)] }).collect(), 6);
    sheet("looks", LOOKS.iter().map(|l| { let mut p = base.clone(); p.tracks[0].clips[0].filter = Some(Filter { id: l.id.into(), strength: 1.0 }); (p, 1.0) }).collect(), 6);
    sheet("titles", TITLES.iter().map(|r| { let mut p = base.clone(); let mut c = Clip::new(ClipKind::Text, None); let (s, _, _, y) = (r.make)(); c.text = Some(s); c.transform.y = y; let mut t = Track::new(TrackKind::Text); t.clips = vec![c]; p.tracks.push(t); (p, 1.0) }).collect(), 5);
    let mut v = vec![];
    for shape in [AreaShape::Ellipse, AreaShape::Rectangle, AreaShape::Linear, AreaShape::Mirror, AreaShape::Heart, AreaShape::Star] {
        let mut p = base.clone(); let mut b = Track::new(TrackKind::Overlay); let mut c = c2.clone(); c.start = 0.0; c.transform.rotation = 10.0; c.transform.scale = 0.8;
        c.areas = vec![Area { id: new_id(), shape, x: 0.5, y: 0.5, width: 0.6, height: 0.8, rotation: 0.0, feather: 0.1, outside: false, cut: true, colour: Colour::default(), path: vec![], filter: None }];
        b.clips = vec![c]; p.tracks.push(b); v.push((p, 1.0));
    }
    for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse, ShapeKind::Triangle, ShapeKind::Star, ShapeKind::Heart, ShapeKind::Arrow, ShapeKind::Line, ShapeKind::Bubble] {
        let mut p = base.clone(); let mut b = Track::new(TrackKind::Overlay); let mut c = Clip::new(ClipKind::Shape, None);
        c.shape = Some(Shape { kind, width: 0.7, height: if kind == ShapeKind::Line { 0.03 } else { 0.6 }, fill: "#ff5533".into(), outline: Some(Outline { colour: "#ffffff".into(), width: 0.02 }), radius: 0.1 });
        b.clips = vec![c]; p.tracks.push(b); v.push((p, 1.0));
    }
    for i in 0..10 {
        let mut p = base.clone(); let c = &mut p.tracks[0].clips[0];
        match i { 0 => c.colour.blur = 0.5, 1 => c.colour.sharpen = 1.0, 2 => { c.fit = Fit::Contain; c.transform.scale = 0.6; c.blur_back = true; } 3 => c.crop = Some(Crop { left: 0.3, top: 0.1, right: 0.1, bottom: 0.2 }), 4 => c.transform.flip_x = true, 5 => c.chroma = Some(ChromaKey { colour: "#00ff00".into(), tolerance: 0.4, softness: 0.2 }),
            6 => { let mut b = Track::new(TrackKind::Overlay); let mut a = Clip::new(ClipKind::Adjust, None); a.filter = Some(Filter { id: "ember-night".into(), strength: 1.0 }); a.areas = vec![]; b.clips = vec![a]; p.tracks.push(b); }
            7 => { let mut b = Track::new(TrackKind::Overlay); let mut a = c2.clone(); a.start = 0.0; a.blend = Blend::Screen; b.clips = vec![a]; p.tracks.push(b); }
            8 => { c.areas = vec![Area { id: new_id(), shape: AreaShape::Ellipse, x: 0.3, y: 0.5, width: 0.4, height: 0.7, rotation: 0.0, path: vec![], feather: 0.3, outside: true, cut: false, colour: Colour { saturation: -1.0, blur: 0.4, ..Default::default() }, filter: None }]; }
            _ => { c.transform.rotation = 30.0; c.transform.scale = 0.5; } }
        v.push((p, 1.0));
    }
    sheet("other", v, 6);
    // Speed at full size with several layers
    let mut big = base.clone();
    let mut b = Track::new(TrackKind::Overlay); let mut o = c2.clone(); o.start = 0.0; o.transform.scale = 0.4; o.effects = vec![Effect { id: "glow".into(), amount: 0.5 }]; b.clips = vec![o]; big.tracks.push(b);
    big.tracks[0].clips[0].filter = Some(Filter { id: LOOKS[0].id.into(), strength: 1.0 });
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        let items = scene.items(&big, 1.0, w, h, &mut from);
        let t = Instant::now();
        let mut last: Option<Arc<Target>> = None;
        for i in 0..200 { last = Some(comp.draw(&items, w, h, [0.0; 4], i as f64 / 60.0)); }
        comp.read(&last.unwrap());
        println!("{w}x{h}: {:.2} ms per picture", t.elapsed().as_secs_f64() * 5.0);
    }
}

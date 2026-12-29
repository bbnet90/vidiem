//! Exports a project that uses nearly everything: `film VIDEO VIDEO SOUND OUT.mp4 [short side] [h264|hevc|av1]`
use std::sync::{atomic::AtomicBool, Arc};
use vidiem_core::{model::*, ready::TITLES};
use vidiem_engine::{compositor::needs, export::*, media::probe, preview::NoExtras};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let gpu = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let ad = pollster::block_on(gpu.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })).unwrap();
    let (dev, q) = pollster::block_on(ad.request_device(&needs(&ad))).unwrap();
    let mut p = Project::new("Film", 1920, 1080, 30.0);
    let s: Vec<Source> = a[1..4].iter().map(|f| probe(f.as_ref()).unwrap()).collect();
    p.sources = s.clone();
    let mut ids = vec![];
    for i in [0usize, 1, 0] { let mut c = Clip::new(ClipKind::Video, Some(&s[i])); c.input = if ids.len() == 2 { 3.0 } else { 0.0 }; c.duration = c.duration.min(4.0); ids.push(c.id.clone()); assert!(p.add_clip(c, None, 99.0)); }
    p.set_transition(&ids[1], Some(Transition { name: TransitionName::Circle, duration: 1.0 }));
    p.retime(&ids[0], |c| c.curve = vec![SpeedPoint { at: 1.0, speed: 1.0 }, SpeedPoint { at: 2.0, speed: 2.5 }, SpeedPoint { at: 3.0, speed: 0.7 }]);
    p.retime(&ids[2], |c| c.reverse = true);
    let mut o = Clip::new(ClipKind::Video, Some(&s[1])); o.duration = 3.0; o.transform = Transform { x: 0.3, y: -0.3, scale: 0.3, ..Default::default() }; o.muted = true; o.anim_in = Some(Animation { name: AnimationName::Pop, duration: 0.5 });
    let t = { p.add_track(TrackKind::Overlay); p.tracks[1].id.clone() };
    assert!(p.add_clip(o, Some(&t), 1.0));
    let (style, i, x, y) = (TITLES[2].make)();
    let mut c = Clip::new(ClipKind::Text, None); c.text = Some(style); c.anim_in = i; c.anim_out = x; c.transform.y = y; assert!(p.add_clip(c, None, 0.5));
    let mut m = Clip::new(ClipKind::Audio, Some(&s[2])); m.duration = m.duration.min(p.duration()); m.fade_in = 1.0; m.fade_out = 2.0; m.duck = Some(0.3); assert!(p.add_clip(m, None, 0.0));
    let o = Options { short: a.get(5).map_or(1080, |v| v.parse().unwrap()), fps: 30.0, quality: Quality::Normal, codec: match a.get(6).map(String::as_str) { Some("hevc") => Codec::Hevc, Some("av1") => Codec::Av1, _ => Codec::H264 }, sound_only: a[4].ends_with("m4a") || a[4].ends_with("wav"), from: 0.0, to: 1e9, card: std::env::var_os("VIDIEM_NO_HW").is_none() };
    let length = p.duration();
    match export(&dev, &q, Arc::new(p), o, a[4].as_ref(), Arc::new(NoExtras), Arc::new(AtomicBool::new(false)), |_| ()) { Ok(d) => println!("{length:.2} s of film in {:.2} s with {}", d.seconds, d.encoder), Err(e) => { println!("failed: {e:#}"); std::process::exit(1) } }
    vidiem_engine::reader::finish();
}

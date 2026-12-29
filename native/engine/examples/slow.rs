// Quality and time of in-between pictures: slow TRUTH(120 fps) FILE(30 fps) OUT.png CARD TIMES (TIMES: how many pictures of the truth one of the file stands for)
use std::time::Instant;
use vidiem_core::model::*;
use vidiem_engine::{compositor::*, media::probe, scene::*};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let i = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let all = pollster::block_on(i.enumerate_adapters(wgpu::Backends::VULKAN));
    let ad = all.into_iter().find(|x| x.get_info().name.contains(a.get(4).map_or("NVIDIA", |s| s))).expect("card");
    println!("{}", ad.get_info().name);
    let (dev, q) = pollster::block_on(ad.request_device(&needs(&ad))).unwrap();
    let mut comp = Compositor::new(&dev, &q);
    let k: usize = a.get(5).map_or(4, |s| s.parse().unwrap());
    let fast = probe(a[1].as_ref()).unwrap().fps;
    let make = |path: &str, fps: f64, speed: f64, smooth| {
        let s = probe(path.as_ref()).unwrap();
        let mut p = Project::new("x", s.width, s.height, fps);
        let mut c = Clip::new(ClipKind::Video, Some(&s));
        (c.speed, c.smooth, c.duration) = (speed, smooth, s.duration / speed);
        p.sources = vec![s]; p.tracks[0].clips = vec![c]; p
    };
    let list = [("truth", make(&a[1], fast, 1.0, None)), ("off", make(&a[2], fast / k as f64, 1.0 / k as f64, None)), ("mix", make(&a[2], fast / k as f64, 1.0 / k as f64, Some(Smooth::Mix))), ("flow", make(&a[2], fast / k as f64, 1.0 / k as f64, Some(Smooth::Flow)))];
    let (w, h) = (list[0].1.width, list[0].1.height);
    let mut truth: Vec<Vec<u8>> = vec![];
    let show = 42;
    let mut img = image::RgbaImage::new(w, h * 4);
    for (row, (name, p)) in list.iter().enumerate() {
        let (mut scene, mut from) = (Scene::default(), Exact::default());
        let (mut sum, mut worst, mut n) = (0.0, 99f64, 0.0);
        let mut times = vec![];
        for f in 0..112usize {
            let t = f as f64 / p.fps + 1e-6;
            let items = scene.items(p, t, w, h, &mut from);
            let b = Instant::now();
            let r = comp.draw(&items, w, h, [0.0, 0.0, 0.0, 1.0], 0.0);
            dev.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            times.push(b.elapsed().as_secs_f64() * 1e3);
            let d = comp.read(&r);
            if f == show { image::imageops::replace(&mut img, &image::RgbaImage::from_raw(w, h, d.clone()).unwrap(), 0, (row as u32 * h) as i64); }
            if row == 0 { truth.push(d); continue; }
            if f % k == 0 { continue; }
            let e = d.iter().zip(&truth[f]).map(|(x, y)| { let v = *x as f64 - *y as f64; v * v }).sum::<f64>() / (d.len() as f64 * 0.75);
            let s = 10.0 * (65025.0 / e.max(1e-9)).log10();
            sum += s; n += 1.0; worst = worst.min(s);
        }
        times.sort_by(f64::total_cmp);
        println!("{name:6} fit {:.1} dB, worst {:.1} dB; picture time median {:.1} ms, 95 % {:.1} ms", if n > 0.0 { sum / n } else { 0.0 }, worst, times[56], times[106]);
    }
    img.save(&a[3]).unwrap();
}

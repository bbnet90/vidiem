//! How fast a file can be read: `cargo run --release --example speed FILE`
use std::time::Instant;
fn main() {
    let path = std::env::args().nth(1).expect("file");
    let s = vidiem_engine::media::probe(path.as_ref()).unwrap();
    println!("{s:?}");
    let t = Instant::now();
    let mut v = vidiem_engine::media::Video::open(&path).unwrap();
    let f = v.at(0.0, |_| true).unwrap().unwrap();
    println!("first picture {:.1} ms, card {}, {:?} deep {} {}x{}", t.elapsed().as_secs_f64() * 1e3, v.on_card(), f.layout, f.deep, f.width(), f.height());
    let t = Instant::now();
    let mut n = 0;
    while n < 300 && let Some(_f) = v.next().unwrap() { n += 1; }
    println!("{n} pictures, {:.0} per second", n as f64 / t.elapsed().as_secs_f64());
    let mut worst = 0f64; let t0 = Instant::now();
    for i in 0..20 { let at = (i * 7 % 20) as f64 / 20.0 * s.duration; let t = Instant::now(); let f = v.at(at, |_| true).unwrap().unwrap(); worst = worst.max(t.elapsed().as_secs_f64()); assert!((f.time - at).abs() < 1.5 / s.fps, "{at} gave {}", f.time); }
    println!("jump: {:.1} ms on average, worst {:.1} ms", t0.elapsed().as_secs_f64() * 50.0, worst * 1e3);
}

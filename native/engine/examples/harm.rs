//! Changes projects and media files at random and uses them, to find what makes the program stop:
//! `harm SECONDS SEED FOLDER FILE..` (projects end with .json). Prints the case before it is tried.
use vidiem_core::model::*;
use vidiem_engine::{compositor::*, media::{Video, probe}, scene::*, sound::Mixer};
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    fn below(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize }
}
fn numbers<'a>(v: &'a mut serde_json::Value, out: &mut Vec<&'a mut serde_json::Value>) {
    match v { serde_json::Value::Number(_) => out.push(v), serde_json::Value::Array(l) => l.iter_mut().for_each(|x| numbers(x, out)), serde_json::Value::Object(m) => m.values_mut().for_each(|x| numbers(x, out)), _ => {} }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (end, mut d) = (std::time::Instant::now() + std::time::Duration::from_secs(a[1].parse().unwrap()), Dice(a[2].parse::<u64>().unwrap() * 7919 + 1));
    let files: Vec<(String, Vec<u8>)> = a[4..].iter().map(|f| (f.clone(), std::fs::read(f).unwrap())).collect();
    let gpu = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let ad = pollster::block_on(gpu.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
    let (dev, q) = pollster::block_on(ad.request_device(&needs(&ad))).unwrap();
    let mut comp = Compositor::new(&dev, &q);
    let (mut count, mut used) = (0, 0);
    while std::time::Instant::now() < end {
        let (name, data) = &files[d.below(files.len())];
        let case = format!("{}/case-{}.{}", a[3], a[2], name.rsplit('.').next().unwrap());
        let begin = std::time::Instant::now();
        count += 1;
        if name.ends_with(".json") {
            let mut v: serde_json::Value = serde_json::from_slice(data).unwrap();
            let mut l = vec![]; numbers(&mut v, &mut l);
            let many = l.len();
            for _ in 0..1 + d.below(4) { let odd = [0.0, -1.0, 1e-30, 1e12, -1e12, 1e300, 0.5, 1e-3, 4294967295.0, 65536.0, 7.0, 1e6]; *l[d.below(many)] = odd[d.below(odd.len())].into(); }
            let text = v.to_string();
            std::fs::write(&case, &text).unwrap();
            let Ok(mut p) = Project::read(&text) else { continue };
            used += 1;
            let (mut scene, mut from, mut mixer) = (Scene::default(), Exact::default(), Mixer::default());
            for t in [0.0, 0.7, p.duration() / 2.0, p.duration() - 0.05] {
                let items = scene.items(&p, t.max(0.0), 320, 180, &mut from);
                let shown = comp.draw(&items, 320, 180, [0.0; 4], t);
                comp.read(&shown);
                mixer.mix(&p, (t.max(0.0) * 48000.0) as i64, 1024);
            }
            let old = p.clone(); p.repair(); assert_eq!(p.duration(), old.duration(), "repaired twice");
            assert!(Project::read(&p.write()).is_ok());
        } else {
            let mut b = data.clone();
            for _ in 0..1 + d.below(12) { let at = if d.below(2) == 0 { d.below(b.len().min(4096)) } else { d.below(b.len()) }; b[at] = d.next() as u8; }
            if d.below(6) == 0 { b.truncate(d.below(data.len())); }
            std::fs::write(&case, &b).unwrap();
            let Ok(s) = probe(case.as_ref()) else { continue };
            used += 1;
            if let Ok(mut f) = Video::open(&case) { for t in [0.0, s.duration / 2.0, 0.3, s.duration] { if let Ok(Some(f)) = f.at(t, |_| begin.elapsed().as_secs() < 5) { std::hint::black_box((0..f.planes()).map(|i| f.plane(i).data.iter().map(|x| *x as u64).sum::<u64>()).sum::<u64>()); } } }
            if s.has_audio { let mut p = Project::new("x", 320, 180, 30.0); let mut c = Clip::new(ClipKind::Audio, Some(&s)); c.duration = c.duration.min(20.0); p.sources = vec![s]; p.tracks[0].clips = vec![c]; Mixer::default().mix(&p, 24000, 4096); }
        }
        if begin.elapsed().as_secs() >= 6 { let slow = case.replace("case-", &format!("slow-{count}-")); let _ = std::fs::copy(&case, &slow); println!("SLOW {:.1} s {slow}", begin.elapsed().as_secs_f64()); }
    }
    println!("{count} cases, {used} were usable");
}

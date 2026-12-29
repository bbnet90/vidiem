// Draws every caption look at four moments: words OUT.png
use vidiem_core::{model::*, words::*};
use vidiem_engine::{compositor::*, scene::*};
fn main() {
    let out = std::env::args().nth(1).unwrap();
    let i = wgpu::Instance::default();
    let a = pollster::block_on(i.request_adapter(&Default::default())).unwrap();
    let (d, q) = pollster::block_on(a.request_device(&needs(&a))).unwrap();
    let mut comp = Compositor::new(&d, &q);
    let (w, h) = (480u32, 270u32);
    let n = CAPTIONS.len() as u32;
    let mut all = vec![0u8; (w * 4 * h * n * 4) as usize];
    for (row, l) in CAPTIONS.iter().enumerate() {
        let mut p = Project::new("x".into(), w, h, 30.0);
        let mut c = Clip::new(ClipKind::Text, None);
        c.duration = 3.0;
        c.text = Some(TextStyle { content: "Bugün sana çok güzel bir şey göstereceğim".into(), ..Default::default() });
        let (s, y) = (l.make)();
        dress(&mut c, &s, Some(y));
        let at: Vec<f64> = vec![c.words[1].at + 0.03, c.words[1].at + 0.09, c.words[2].at + 0.25, c.words[5].at + 0.15];
        let mut t = Track::new(TrackKind::Text); t.clips.push(c); p.tracks = vec![t];
        let mut scene = Scene::default();
        for (col, t) in at.iter().enumerate() {
            let items = scene.items(&p, *t, w, h, &mut Exact::default());
            let r = comp.draw(&items, w, h, [0.25, 0.32, 0.4, 1.0], *t);
            let px = comp.read(&r);
            for y in 0..h as usize { let to = ((row * h as usize + y) * w as usize * 4 + col * w as usize) * 4; all[to..to + w as usize * 4].copy_from_slice(&px[y * w as usize * 4..][..w as usize * 4]); }
        }
        // How long one new picture of the text takes in full size
        let c = &p.tracks[0].clips[0];
        let mut style = c.text.clone().unwrap();
        style.content = part(&style, &c.words, 1.0).text;
        let b = std::time::Instant::now();
        for k in 0..20 { std::hint::black_box(vidiem_engine::text::title(&style, 1920.0, 1080.0, 1.0, vidiem_engine::text::Moment { letters: usize::MAX, said: 1, step: k as f32 / 20.0 })); }
        println!("{:14} {:.2} ms", l.id, b.elapsed().as_secs_f64() * 50.0);
    }
    std::fs::write(format!("{out}.raw"), &all).unwrap();
    std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", w * 4, h * n), "-i", &format!("{out}.raw"), &out]).status().unwrap();
    std::fs::remove_file(format!("{out}.raw")).unwrap();
}

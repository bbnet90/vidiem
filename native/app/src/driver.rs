//! Only in test builds. Lines from standard input: `shot FILE`, `import FILE`, `state`, `fresh W H`
use crate::app::App;
use egui::*;
use std::sync::{Mutex, OnceLock};
fn lines() -> &'static Mutex<Vec<String>> { static L: OnceLock<Mutex<Vec<String>>> = OnceLock::new(); L.get_or_init(Default::default) }
pub fn start(ctx: &Context) {
    let ctx = ctx.clone();
    ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
    std::thread::spawn(move || for l in std::io::stdin().lines() { let Ok(l) = l else { break }; lines().lock().unwrap().push(l); ctx.request_repaint(); });
}
impl App {
    pub fn drive(&mut self, ctx: &Context) {
        for l in std::mem::take(&mut *lines().lock().unwrap()) {
            let (word, rest) = l.split_once(' ').unwrap_or((&l, ""));
            match word {
                "shot" => { let p = rest.to_string(); ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |i: std::sync::Arc<ColorImage>| { let b: Vec<u8> = i.pixels().iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect(); let [w, h] = i.size(); let r = image::save_buffer(&p, &b, w as u32, h as u32, image::ColorType::Rgb8); println!("SHOT {p} {r:?}"); }))); }
                // key 3: Ctrl+3
                "key" => if let Some(key) = Key::from_name(rest) { ctx.input_mut(|i| i.events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::CTRL | Modifiers::COMMAND })); },
                "help" => self.help = !self.help,
                "import" => self.import(vec![rest.into()], None),
                // add FILE: to the end of the timeline
                "add" => { let d = self.p.duration(); self.import(vec![rest.into()], Some((d, None))); }
                "play" => self.play(rest.parse().unwrap_or(1.0)),
                "close" => ctx.send_viewport_cmd(ViewportCommand::Close),
                "stop" => self.player.stop(),
                "seek" => self.seek(rest.parse().unwrap_or(0.0)),
                "home" => self.go_home(),
                "fresh" => { let v: Vec<u32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect(); self.fresh(v[0], v[1]); }
                "ratio" => { let v: Vec<u32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect(); self.edit(None, |p| { (p.width, p.height) = (v[0], v[1]); }); }
                "follow" => { let ids = self.p.clips().map(|c| c.id.clone()).collect(); self.follow(ids); }
                "open" => self.open_file(std::path::Path::new(rest)),
                "stats" => { let mut v = std::mem::take(&mut self.stage.whole); v.sort_by(f32::total_cmp); let g = |k: f32| v.get(((v.len() as f32 * k) as usize).min(v.len().max(1) - 1)).copied().unwrap_or(0.0); println!("STATE {}", serde_json::json!({ "pictures": v.len(), "half": g(0.5), "p95": g(0.95), "worst": g(1.0), "late": std::mem::take(&mut self.stage.late), "fps": self.stage.shown_fps, "draw": self.stage.ms })); }
                // set TRACK CLIP {"steady": 0.8}
                "set" => { let mut w = rest.splitn(3, ' '); let mut n = || w.next().unwrap(); let (a, b, v): (usize, usize, serde_json::Value) = (n().parse().unwrap(), n().parse().unwrap(), serde_json::from_str(n()).unwrap()); self.edit(None, |p| { let c = &mut p.tracks[a].clips[b]; let mut j = serde_json::to_value(&*c).unwrap(); for (k, x) in v.as_object().unwrap() { j[k] = x.clone(); } *c = serde_json::from_value(j).unwrap(); }); }
                "export" => self.export_to(Some(rest.into())),
                "state" => { let t = self.time(); println!("STATE {}", serde_json::json!({ "time": t, "tab": format!("{:?}", self.tab), "sel": self.sel, "playing": self.player.playing(), "fps": self.stage.shown_fps, "ms": self.stage.ms, "toasts": self.toasts.iter().map(|t| &t.text).collect::<Vec<_>>(), "project": &*self.p })); }
                _ => println!("? {l}"),
            }
        }
    }
}

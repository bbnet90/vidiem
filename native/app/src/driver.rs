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
                "import" => self.import(vec![rest.into()], None),
                "fresh" => { let v: Vec<u32> = rest.split(' ').filter_map(|x| x.parse().ok()).collect(); self.fresh(v[0], v[1]); }
                "export" => self.export_to(Some(rest.into())),
                "state" => { let t = self.time(); println!("STATE {}", serde_json::json!({ "time": t, "sel": self.sel, "playing": self.player.playing(), "fps": self.stage.shown_fps, "ms": self.stage.ms, "toasts": self.toasts.iter().map(|t| &t.text).collect::<Vec<_>>(), "project": &*self.p })); }
                _ => println!("? {l}"),
            }
        }
    }
}

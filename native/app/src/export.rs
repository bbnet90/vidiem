//! The export window.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;
use vidiem_engine::export::{Options, *};

pub enum Step { /** Shaking and people are looked for first */ Look, Start(PathBuf), Part(f32), Done(PathBuf, Done, Vec<String>), Failed(String) }
#[derive(Default, Clone, Copy, PartialEq)]
enum Stage { #[default] Choose, Look, Work }
#[derive(Default)]
pub struct State { pub open: bool, kind: u8, part: Option<(f64, f64)>, busy: Option<(Arc<AtomicBool>, f32, Instant)>, stage: Stage, last: Option<(PathBuf, f64, &'static str)>, /** Files that ended before their clips did */ short: Vec<String> }

/// "1:02.5" or "62.5"
fn seconds(s: &str) -> Option<f64> { s.trim().replace(',', ".").split(':').try_fold(0.0, |a, x| Some(a * 60.0 + x.trim().parse::<f64>().ok()?)) }
impl State {
    /// A file is being written
    pub fn working(&self) -> bool { self.busy.is_some() && self.stage != Stage::Choose }
    pub fn cancel(&self) { if let Some(b) = &self.busy { b.0.store(true, Relaxed); } }
    pub fn fresh(&mut self) { self.part = None; self.last = None; }
}
impl App {
    pub fn extras(&self) -> Arc<dyn vidiem_engine::preview::Extras> { self.store.clone() }
    fn options(&self) -> Options {
        let s = &self.settings;
        let (from, to) = self.export.part.unwrap_or((0.0, self.p.duration()));
        Options { short: s.export_short, fps: if s.export_fps > 0.0 { s.export_fps } else { self.p.fps }, quality: [Quality::Small, Quality::Normal, Quality::High][s.export_quality.min(2) as usize], codec: [Codec::H264, Codec::Hevc, Codec::Av1][s.export_codec.min(2) as usize], sound_only: self.export.kind > 0, from, to, card: std::env::var_os("VIDIEM_NO_HW").is_none() }
    }
    pub fn export_to(&mut self, to: Option<PathBuf>) {
        self.player.stop();
        let _ = self.settings.save();
        let (p, o, extras, stop) = (self.p.clone(), self.options(), self.extras(), Arc::new(AtomicBool::new(false)));
        let (d, q) = (self.state.device.clone(), self.state.queue.clone());
        let ext = ["mp4", "m4a", "mp3", "wav"][self.export.kind.min(3) as usize];
        self.export.last = None;
        self.export.short.clear();
        let store = self.store.clone();
        self.export.busy = Some((stop.clone(), 0.0, Instant::now()));
        self.export.stage = Stage::Choose;
        self.post.run(move |post| {
            let to = to.or_else(|| rfd::FileDialog::new().set_title(t("Export")).set_file_name(format!("{}.{ext}", p.name.replace('/', "-"))).add_filter(ext, &[ext]).save_file());
            let Some(to) = to else { post.say(Say::Export(Step::Failed(String::new()))); return };
            let to = if to.extension().is_none() { to.with_extension(ext) } else { to };
            post.say(Say::Export(Step::Look));
            // A file has to be looked through before its shaking can be taken away
            while !o.sound_only && !store.need(&p, 0.0, || {}) && !stop.load(Relaxed) { std::thread::sleep(std::time::Duration::from_millis(200)); }
            if stop.load(Relaxed) { post.say(Say::Export(Step::Failed(String::new()))); return; }
            post.say(Say::Export(Step::Start(to.clone())));
            let k = post.clone();
            let (whole, a, b) = (p.clone(), o.from, if o.to > o.from { o.to } else { p.duration() });
            let r = export(&d, &q, p, o, &to, extras, stop.clone(), move |v| k.say(Say::Export(Step::Part(v))));
            post.say(Say::Export(match r { Ok(d) => { Step::Done(to, d, vidiem_engine::export::cut_short(&whole, a, b)) } Err(_) if stop.load(Relaxed) => Step::Failed(String::new()), Err(e) => Step::Failed(format!("{e:#}")) }));
        });
    }
    pub fn export_step(&mut self, s: Step) {
        match s {
            Step::Look => self.export.stage = Stage::Look,
            Step::Start(_) => if let Some(b) = &mut self.export.busy { b.2 = Instant::now(); self.export.stage = Stage::Work; },
            Step::Part(v) => if let Some(b) = &mut self.export.busy { b.1 = v; },
            Step::Done(to, d, short) => { self.export.busy = None; self.toast(tf("Exported in {0} seconds", format!("{:.1}", d.seconds)), false); if std::env::var_os("VIDIEM_STATS").is_some() { eprintln!("exported {} in {:.2} s with {}", to.display(), d.seconds, d.encoder); } self.export.last = Some((to, d.seconds, d.encoder)); if !short.is_empty() { self.toast(tf("Not complete or damaged, so the picture may stand still or the sound may be missing: {0}", short.join(", ")), true); } self.export.short = short; }
            Step::Failed(e) => { self.export.busy = None; if !e.is_empty() { self.toast(e, true); } }
        }
    }
    pub fn export_window(&mut self, ctx: &Context) {
        if !self.export.open { return; }
        let r = Modal::new(Id::new("export")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.horizontal(|ui| { ui.heading(t("Export")); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if close(ui) { self.export.open = false; }); });
            if let Some((stop, v, since)) = &self.export.busy {
                ui.add(ProgressBar::new(*v).fill(AMBER).desired_height(10.0).corner_radius(5.0));
                let gone = since.elapsed().as_secs_f64();
                ui.label(match self.export.stage {
                    Stage::Choose => t("Choose where to save it").to_string(),
                    Stage::Look => t("Looking through the videos first").into(),
                    Stage::Work if *v >= 0.99 => t("Finishing the file").into(),
                    Stage::Work if *v > 0.03 => format!("{:.0} %, {}", v * 100.0, tf("about {0} left", short((gone / *v as f64 - gone).max(0.0)))),
                    Stage::Work => format!("{:.0} %", v * 100.0),
                });
                if ui.button(t("Stop")).clicked() { stop.store(true, Relaxed); }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            if let Some((f, s, e)) = self.export.last.clone() {
                Frame::NONE.fill(BACK).corner_radius(8.0).inner_margin(12.0).show(ui, |ui| {
                    ui.horizontal(|ui| { ui.label(RichText::new(i::CHECK).font(icon_font(16.0)).color(AMBER)); ui.label(f.file_name().unwrap_or_default().to_string_lossy()); });
                    if !self.export.short.is_empty() { ui.label(RichText::new(tf("Not complete or damaged, so the picture may stand still or the sound may be missing: {0}", self.export.short.join(", "))).color(RED)); }
                    dim(ui, &format!("{:.1} s{}", s, if e.is_empty() { String::new() } else { format!(", {e}") }));
                    ui.horizontal(|ui| { if ui.button(t("Play it")).clicked() { let _ = std::process::Command::new("xdg-open").arg(&f).spawn(); } if ui.button(t("Show the folder")).clicked() && let Some(d) = f.parent() { let _ = std::process::Command::new("xdg-open").arg(d).spawn(); } });
                });
            }
            let mut k = self.export.kind;
            choice(ui, "kind", t("What"), &mut k, &[(0, t("Video (MP4)")), (1, t("Sound (M4A)")), (2, t("Sound (MP3)")), (3, t("Sound (WAV)"))]);
            self.export.kind = k;
            let d = self.p.duration();
            if k == 0 {
                let s = &mut self.settings;
                choice(ui, "short", t("Size"), &mut s.export_short, &[(480, "480p"), (720, "720p"), (1080, "1080p"), (1440, "2K (1440p)"), (2160, "4K (2160p)")]);
                choice(ui, "rate", t("Pictures per second"), &mut s.export_fps, &[(0.0, t("As the project")), (24.0, "24"), (25.0, "25"), (30.0, "30"), (50.0, "50"), (60.0, "60")]);
                choice(ui, "quality", t("Quality"), &mut s.export_quality, &[(0, t("Small file")), (1, t("Normal")), (2, t("High"))]);
                choice(ui, "codec", t("Format"), &mut s.export_codec, &[(0, "H.264"), (1, "HEVC (H.265)"), (2, "AV1")]);
            }
            let mut part = self.export.part.is_some();
            if switch(ui, t("Only a part"), &mut part).changed() { let at = self.time(); self.export.part = part.then(|| self.chosen().map_or((at.min(d - 0.1).max(0.0), d), |c| (c.start, c.end()))); }
            if let Some((a, b)) = &mut self.export.part { ui.horizontal(|ui| { ui.add(DragValue::new(a).range(0.0..=(*b - 0.05).max(0.0)).speed(0.05).custom_formatter(|v, _| clock(v)).custom_parser(seconds)); ui.label("–"); ui.add(DragValue::new(b).range(*a + 0.05..=d.max(*a + 0.05)).speed(0.05).custom_formatter(|v, _| clock(v)).custom_parser(seconds)); }); }
            let o = self.options();
            if k == 0 { let (w, h) = size(&self.p, o.short); dim(ui, &format!("{w} × {h}, {:.0} fps, {}", o.fps, tf("about {0} MB", format!("{:.0}", ((bitrate(w, h, o.fps, &o) + 256_000) as f64 * (o.to - o.from).max(0.0) / 8e6).max(1.0))))); }
            ui.add_space(6.0);
            ui.add_enabled_ui(d > 0.0, |ui| if main_button(ui, i::UPLOAD, t("Export"), true).clicked() { self.export_to(None); });
        });
        if r.should_close() && self.export.busy.is_none() { self.export.open = false; }
    }
}

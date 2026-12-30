//! The state of the window and everything that can be done with it.
use crate::{files::{self, Settings}, icons as i, jobs::*, theme::*, timeline::View, tr::*};
use egui::*;
#[allow(unused_imports)]
use egui::{Align, Key};
#[allow(unused_imports)]
use vidiem_core::model::{Area, Id, Shadow, Shape, TextStyle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vidiem_core::{edit::*, history::History, looks::*, model::*};
use vidiem_engine::{compositor::Target, media, player::Player, preview::*};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Media, Audio, Text, Captions, Ai, Transitions, Looks, Effects, Shapes }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Picture, Colour, Areas, Effects, Motion, Sound, Speed, Text, Shape }

pub enum Say {
    Imported { sources: Vec<Source>, failed: Vec<String>, place: Option<(f64, Option<Id>)> },
    Subtitles(Vec<vidiem_core::captions::Cue>),
    Relink(Id, PathBuf),
    Table(PathBuf),
    Pinned(crate::pin::Way),
    Opened(PathBuf),
    Folder(PathBuf),
    Export(crate::export::Step),
    Captions(Arc<std::sync::atomic::AtomicBool>, crate::captions::Step),
    Ai(crate::ai::Step),
    Frozen { clip: Id, at: f64, picture: Result<Source, String> },
    Volume(Id, f64),
    Clips(Id, Vec<(f64, f64)>),
    Beats(Id, Result<Vec<f64>, ()>),
    Over(Option<Pos2>),
    Fell(Vec<PathBuf>, Pos2),
    Follow(Vec<(Id, bool, Vec<(f64, f64, bool)>)>),
    Done(String),
    Bad(String),
    Unsaved(String),
}
#[derive(PartialEq)]
enum Leave { No, Ask, Go }
pub struct Toast { pub text: String, pub bad: bool, pub until: Instant }

pub struct App {
    pub history: History,
    pub p: Arc<Project>,
    pub open: bool,
    pub sel: Vec<Id>,
    pub player: Player,
    pub preview: Preview,
    pub state: egui_wgpu::RenderState,
    pub shown: Option<(TextureId, Arc<Target>)>,
    pub thumbs: Thumbs,
    pub waves: Waves,
    pub post: Post,
    from: crossbeam_channel::Receiver<Say>,
    pub settings: Settings,
    pub view: View,
    pub tab: Tab,
    pub side: Side,
    pub toasts: Vec<Toast>,
    pub clipboard: Vec<Clip>,
    pub home: Vec<files::Known>,
    pub covers: std::collections::HashMap<Id, TextureHandle>,
    pub stage: crate::stage::State,
    pub export: crate::export::State,
    pub captions: crate::captions::State,
    pub ai: crate::ai::State,
    pub record: Option<crate::record::Recorder>,
    pub help: bool,
    pub full: bool,
    pub area: usize,
    pub search: String,
    pub edit_text: bool,
    saved: f64,
    /// Saved by another thread, and without a new cover
    soon: bool,
    /// The project file that was opened from elsewhere: Ctrl+S writes it too
    outside: Option<PathBuf>,
    leave: Leave,
    quiet: bool,
    pub gone: Vec<files::Gone>,
    touched: Instant,
    pub blade: bool,
    pub store: Arc<crate::extras::Store>,
    pub fonts: Vec<String>,
    pub mine: Vec<files::Mine>,
    pub tone: crate::tone::State,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Vec<PathBuf>) -> Self {
        start(&cc.egui_ctx);
        #[cfg(feature = "driver")] crate::driver::start(&cc.egui_ctx);
        std::thread::spawn(|| { vidiem_engine::text::warm(); crate::people::tidy(); });
        let settings = Settings::load();
        set_turkish(settings.turkish);
        let state = cc.wgpu_render_state.clone().expect("a graphics card or its software driver");
        let ctx = cc.egui_ctx.clone();
        let (to, from) = crossbeam_channel::unbounded();
        let p = Arc::new(Project::new(t("New project"), 1920, 1080, 30.0));
        let wake = { let c = ctx.clone(); Arc::new(move || c.request_repaint()) };
        let store = Arc::new(crate::extras::Store::default());
        crate::fall::listen(cc, Post { to: to.clone(), ctx: ctx.clone() });
        let mut a = Self {
            history: History::new((*p).clone()), player: Player::new(p.clone()), preview: Preview::new(&state.device, &state.queue, wake, store.clone()), saved: p.changed, p, open: false, sel: vec![],
            state, shown: None, thumbs: Thumbs::new(&ctx), waves: Waves::default(), post: Post { to, ctx }, from, settings, view: View::default(), tab: Tab::Media, side: Side::Picture, toasts: vec![], clipboard: vec![],
            home: files::list(), gone: files::gone(), soon: false, outside: None, leave: Leave::No, quiet: false, covers: Default::default(), stage: Default::default(), export: Default::default(), captions: Default::default(), ai: Default::default(), record: None, help: false, full: false, area: 0, search: String::new(), edit_text: false, touched: Instant::now(), blade: false, store: store.clone(), fonts: vec![], mine: files::mine(), tone: Default::default(),
        };
        let (projects, media): (Vec<_>, Vec<_>) = open.into_iter().partition(|f| f.extension().is_some_and(|e| e == "json"));
        if let Some(f) = projects.first() { a.open_file(f); } else if !media.is_empty() { a.fresh(1920, 1080); a.import(media, Some((0.0, None))); }
        a.loud();
        a
    }
    pub fn loud(&self) { self.player.set_volume(if self.settings.mute { 0.0 } else { self.settings.volume }); }

    // Projects
    pub fn show_project(&mut self, p: Project) {
        self.stop_ai();
        self.save_now();
        self.player.stop();
        self.outside = None;
        for s in &self.p.sources { self.thumbs.forget(&s.id); self.waves.forget(&s.id); }
        self.history = History::new(p);
        self.p = self.history.now().clone();
        self.saved = self.p.changed;
        self.player.set_project(self.p.clone());
        self.player.play(0.0, 0.0);
        self.player.stop();
        self.player.forget();
        self.preview.forget();
        self.sel.clear();
        // Nothing of the last project may stay: its picture would become the cover of this one
        if let Some((id, _)) = self.shown.take() { self.state.renderer.write().free_texture(&id); }
        self.export.fresh();
        self.stop_captions();
        self.view = View::default();
        self.open = true;
        let missing = self.p.sources.iter().filter(|s| !Path::new(&s.path).exists()).count();
        if missing > 0 { self.toast(tf("{0} files are missing. Choose them again in the media panel.", missing), true); }
    }
    pub fn fresh(&mut self, w: u32, h: u32) { let mut p = Project::new(t("New project"), w, h, 30.0); p.changed = 0.0; self.show_project(p); }
    pub fn open_file(&mut self, f: &Path) { match files::read(f) { Ok(p) => { self.show_project(p); if !files::inside(f) { self.outside = Some(f.into()); } } Err(e) => self.toast(format!("{}: {e}", t("Cannot open the project")), true) } }
    /// False when it could not be written; after a while it is tried again
    pub fn save_now(&mut self) -> bool {
        if !self.open || self.p.changed == self.saved && !self.soon { return true; }
        match files::save_in_turn(&self.p, files::turn()) { Ok(()) => { self.saved = self.p.changed; self.soon = false; self.cover(); true } Err(e) => { self.touched = Instant::now() + Duration::from_secs(10); self.toast(format!("{}: {e:#}", t("Cannot save")), true); false } }
    }
    /// While working: the window does not wait for the disk
    fn save_soon(&mut self) {
        (self.saved, self.soon) = (self.p.changed, true);
        let (p, turn) = (self.p.clone(), files::turn());
        self.post.run(move |post| if let Err(e) = files::save_in_turn(&p, turn) { post.say(Say::Unsaved(format!("{e:#}"))); });
    }
    /// Ctrl+S
    fn save_asked(&mut self) {
        self.saved = -1.0;
        if !self.save_now() { return; }
        let Some(f) = self.outside.clone() else { self.toast(t("Saved"), false); return };
        match files::write(&f, self.p.write().as_bytes()) { Ok(()) => self.toast(tf("Saved in {0}", f.file_name().unwrap_or_default().to_string_lossy()), false), Err(e) => self.toast(format!("{}: {e:#}", t("Cannot save")), true) }
    }
    fn save_file(&mut self) {
        let p = self.p.clone();
        self.post.run(move |post| {
            let Some(f) = rfd::FileDialog::new().set_title(t("Save as a file")).set_file_name(format!("{}.json", p.name.replace('/', "-"))).add_filter("ViDiem", &["json"]).save_file() else { return };
            let f = if f.extension().is_none() { f.with_extension("json") } else { f };
            post.say(match files::write(&f, p.write().as_bytes()) { Ok(()) => Say::Done(tf("Saved in {0}", f.file_name().unwrap_or_default().to_string_lossy())), Err(e) => Say::Bad(format!("{}: {e:#}", t("Cannot save"))) });
        });
    }
    fn cover(&self) {
        let Some((_, target)) = &self.shown else { return };
        if self.p.clips().next().is_none() { return; }
        let (w, h) = (target.width, target.height);
        let d = self.preview.compositor.read(target);
        let id = self.p.id.clone();
        let make = move || {
            let Some(i) = image::RgbaImage::from_raw(w, h, d) else { return };
            let k = image::imageops::thumbnail(&i, (w * 180 / h.max(1)).max(1), 180);
            let mut out = std::io::Cursor::new(vec![]);
            if k.write_to(&mut out, image::ImageFormat::Png).is_ok() { files::save_cover(&id, out.get_ref()); }
        };
        // At once: the list of projects shows it next, or the program ends
        make();
    }
    pub fn go_home(&mut self) { self.save_now(); self.player.stop(); self.open = false; self.look_home(); self.covers.clear(); }
    pub fn look_home(&mut self) { (self.home, self.gone) = (files::list(), files::gone()); }

    // Changes
    pub fn edit<R>(&mut self, run: Option<&str>, f: impl FnOnce(&mut Project) -> R) -> R {
        let mut lost = 0;
        let r = self.history.change_then(run, f, |p, old| lost = p.follow(old));
        self.took();
        if lost > 0 && run.is_none() { self.toast(tf("{0} layers of the deleted clip went with it. Ctrl+Z brings them back.", lost), false); }
        r
    }
    pub fn put(&mut self, run: Option<&str>, p: Project) { self.history.put(run, p); self.took(); }
    fn took(&mut self) {
        self.p = self.history.now().clone();
        self.touched = Instant::now();
        self.player.set_project(self.p.clone());
        let p = &self.p;
        self.sel.retain(|id| p.clip(id).is_some());
    }
    pub fn stop_run(&mut self) { self.history.stop_run(); }
    pub fn undo(&mut self) { if self.history.undo() { self.took(); } }
    pub fn redo(&mut self) { if self.history.redo() { self.took(); } }
    /// The same message is not shown twice at a time, it only stays longer
    pub fn toast(&mut self, text: impl Into<String>, bad: bool) {
        let t = Toast { text: text.into(), bad, until: Instant::now() + Duration::from_secs(if bad { 8 } else { 4 }) };
        match self.toasts.iter_mut().find(|o| o.text == t.text) { Some(o) => *o = t, None => self.toasts.push(t) }
        self.post.ctx.request_repaint();
    }

    pub fn time(&mut self) -> f64 { self.player.time() }
    pub fn seek(&mut self, to: f64) {
        let to = to.clamp(0.0, self.p.duration());
        // Standing still, the clock only remembers the place
        self.player.play(to, 0.0);
        self.player.stop();
        self.post.ctx.request_repaint();
    }
    pub fn play(&mut self, rate: f64) {
        let d = self.p.duration();
        if d <= 0.0 { return; }
        let mut at = self.time();
        if rate > 0.0 && at >= d - 0.02 { at = 0.0; }
        self.player.play(at, rate);
    }
    pub fn toggle(&mut self) { if self.player.playing() { let at = self.time(); self.player.stop(); self.seek(at); } else { self.play(1.0); } }
    pub fn step(&mut self, frames: f64) { let t = self.time(); let f = self.p.fps; self.player.stop(); self.seek(((t * f).round() + frames) / f); }

    pub fn chosen(&self) -> Option<&Clip> { self.sel.first().and_then(|id| self.p.clip(id)) }
    pub fn ids(&self) -> Vec<Id> { self.p.with_groups(&self.sel) }
    pub fn split(&mut self) {
        let at = self.time();
        let ids: Vec<Id> = self.sel.iter().filter(|id| self.p.clip(id).is_some_and(|c| c.start + MIN_CLIP < at && c.end() - MIN_CLIP > at)).cloned().collect();
        let new = self.edit(None, |p| p.split(if ids.is_empty() { None } else { Some(&ids) }, at));
        if !ids.is_empty() && !new.is_empty() { self.sel = new; }
    }
    pub fn cut_side(&mut self, edge: Edge) {
        let at = self.time();
        let ids: Vec<Id> = if self.sel.is_empty() { self.p.tracks.iter().filter(|t| t.kind == TrackKind::Main).flat_map(|t| &t.clips).map(|c| c.id.clone()).collect() } else { self.sel.clone() };
        let ids: Vec<Id> = ids.into_iter().filter(|id| self.p.clip(id).is_some_and(|c| c.start < at && c.end() > at)).collect();
        let first = ids.first().and_then(|id| self.p.clip(id)).map(|c| c.start);
        self.edit(None, |p| { for id in &ids { p.trim(id, edge, at); } });
        // The main track closes the gap: the line stays on the same picture
        if edge == Edge::Start && let (Some(s), Some(c)) = (first, ids.first().and_then(|id| self.p.clip(id))) && (c.start - s).abs() < 1e-3 { self.seek(s); }
    }
    pub fn delete(&mut self) { let ids = self.ids(); if !ids.is_empty() { self.edit(None, |p| p.delete(&ids)); self.sel.clear(); } }
    pub fn copy(&mut self) { let ids = self.ids(); let v: Vec<Clip> = self.p.clips().filter(|c| ids.contains(&c.id)).cloned().collect(); if !v.is_empty() { self.clipboard = v; } }
    pub fn paste(&mut self) { let at = self.time(); let list: Vec<Clip> = self.clipboard.iter().filter(|c| c.source.as_ref().is_none_or(|s| self.p.source(s).is_some())).cloned().collect(); if list.is_empty() { return; } let new = self.edit(None, |p| p.paste(&list, at)); if !new.is_empty() { self.sel = new; } }
    /// Colours, effects, animation, size and place of the copied clip on the chosen ones
    pub fn paste_look(&mut self) { if let Some(a) = self.clipboard.first().cloned() { self.wear(&a, true); } }
    /// `place`: also size, place and movement
    pub fn wear(&mut self, a: &Clip, place: bool) {
        let ids = self.sel.clone();
        self.edit(None, |p| p.update(&ids, |c| {
            if c.seen() && a.seen() { (c.tone, c.colour, c.filter, c.effects, c.blend, c.areas) = (a.tone.clone(), a.colour, a.filter.clone(), a.effects.clone(), a.blend, a.areas.clone()); }
            if place && c.seen() && a.seen() { (c.opacity, c.anim_in, c.anim_out, c.transform) = (a.opacity, a.anim_in, a.anim_out, a.transform); }
            if let (Some(x), Some(y)) = (&mut c.text, &a.text) { *x = TextStyle { content: std::mem::take(&mut x.content), ..y.clone() }; }
            vidiem_core::words::settle(c);
        }));
    }
    pub fn duplicate(&mut self) { let ids = self.ids(); if ids.is_empty() { return; } let new = self.edit(None, |p| p.duplicate(&ids)); if !new.is_empty() { self.sel = new; } }
    pub fn group(&mut self, on: bool) { let ids = self.ids(); let g = on.then(new_id); if ids.len() > 1 || !on { self.edit(None, |p| p.update(&ids, |c| c.group = g.clone())); } }

    // Adding
    pub fn pick_media(&mut self, sound: bool) {
        self.post.run(move |post| {
            let mut d = rfd::FileDialog::new().set_title(t("Import"));
            let video = ["mp4", "mov", "mkv", "webm", "avi", "m4v", "mts", "m2ts", "ts", "3gp", "wmv", "flv", "mpg", "mpeg", "ogv", "gif"];
            let picture = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "avif", "heic"];
            let audio = ["mp3", "wav", "m4a", "aac", "flac", "ogg", "opus", "wma", "aiff"];
            let both = |v: &[&str]| v.iter().flat_map(|s| [s.to_string(), s.to_uppercase()]).collect::<Vec<_>>();
            let all: Vec<&str> = if sound { audio.iter().chain(&video).copied().collect() } else { video.iter().chain(&picture).chain(&audio).copied().collect() };
            d = d.add_filter(t("Media"), &both(&all)).add_filter(t("All files"), &["*"]);
            if let Some(f) = d.pick_files() { read_files(post, f, None); }
        });
    }
    pub fn import(&mut self, files: Vec<PathBuf>, place: Option<(f64, Option<Id>)>) { self.post.run(move |post| read_files(post, files, place)); }
    /// Puts a file on the timeline. The first video decides the size of the picture.
    pub fn place(&mut self, id: &str, at: f64, track: Option<&str>) {
        let Some(s) = self.p.source(id).cloned() else { return };
        let first = s.kind != SourceKind::Audio && !self.p.clips().any(|c| c.kind != ClipKind::Audio);
        let c = Clip::new(match s.kind { SourceKind::Video => ClipKind::Video, SourceKind::Image => ClipKind::Image, SourceKind::Audio => ClipKind::Audio }, Some(&s));
        let id = c.id.clone();
        let fresh = self.p.width == 1920 && self.p.height == 1080 && self.p.fps == 30.0;
        self.edit(None, |p| {
            if first && fresh && s.width > 0 {
                // Only the shape: how large the finished video becomes is chosen when it is exported
                let k = 1080.0 / s.width.min(s.height) as f64;
                let even = |v: u32| ((v as f64 * k / 2.0).round() as u32 * 2).max(16);
                if (0.4..=2.5).contains(&(s.width as f64 / s.height.max(1) as f64)) { (p.width, p.height) = (even(s.width), even(s.height)); }
                if s.fps > 45.0 { p.fps = s.fps.round().min(60.0); } else if s.fps > 1.0 { p.fps = (s.fps * 1000.0).round() / 1000.0; }
            }
            // A sound let go over the videos goes to the sounds
            p.add_clip(c.clone(), track, at) || p.add_clip(c, None, at)
        });
        self.sel = vec![id];
    }
    /// As a layer over the main track
    pub fn place_above(&mut self, id: &str, at: f64) {
        let Some(s) = self.p.source(id).cloned() else { return };
        if s.kind == SourceKind::Audio || !self.p.clips().any(|c| c.seen()) { self.place(id, at, None); return; }
        let c = Clip::new(if s.kind == SourceKind::Video { ClipKind::Video } else { ClipKind::Image }, Some(&s));
        let id = c.id.clone();
        self.edit(None, |p| { let n = p.add_track(TrackKind::Overlay); let t = p.tracks[n].id.clone(); p.add_clip(c, Some(&t), at) });
        self.sel = vec![id];
    }
    pub fn add_text(&mut self, make: fn() -> (TextStyle, Option<Animation>, Option<Animation>, f64)) {
        let (style, a, b, y) = make();
        let mut c = Clip::new(ClipKind::Text, None);
        (c.name, c.text, c.anim_in, c.anim_out, c.transform.y) = (String::new(), Some(style), a, b, y);
        self.add(c);
        self.side = Side::Text;
        self.edit_text = true;
    }
    pub fn add(&mut self, c: Clip) { let at = self.time(); let id = c.id.clone(); if self.edit(None, |p| p.add_clip(c, None, at)) { self.sel = vec![id]; } }
    pub fn add_shape(&mut self, kind: ShapeKind) {
        let mut c = Clip::new(ClipKind::Shape, None);
        let (w, h) = match kind { ShapeKind::Line => (0.5, 0.012), ShapeKind::Arrow => (0.45, 0.2), ShapeKind::Rectangle => (0.5, 0.3), ShapeKind::Bubble => (0.5, 0.32), _ => (0.35, 0.35) };
        c.shape = Some(Shape { kind, width: w, height: h, fill: "#f2a33a".into(), outline: None, radius: 0.0 });
        self.add(c);
        self.side = Side::Shape;
    }
    /// Filter, effect or transition on the chosen clips; without one, a layer over everything
    pub fn use_look(&mut self, id: &str) {
        let ids: Vec<Id> = self.seen_ids();
        let f = (!id.is_empty()).then(|| Filter { id: id.into(), strength: 1.0 });
        if ids.is_empty() { if f.is_some() { let mut c = Clip::new(ClipKind::Adjust, None); c.filter = f; self.add(c); } return; }
        self.edit(None, |p| p.update(&ids, |c| c.filter = f.clone()));
    }
    pub fn use_effect(&mut self, e: &EffectKind) {
        let ids = self.seen_ids();
        let new = Effect { id: e.id.into(), amount: e.default };
        if ids.is_empty() { let mut c = Clip::new(ClipKind::Adjust, None); c.effects = vec![new]; self.add(c); return; }
        self.edit(None, |p| p.update(&ids, |c| if let Some(k) = c.effects.iter().position(|x| x.id == new.id) { c.effects.remove(k); } else if c.effects.len() < 6 { c.effects.push(new.clone()); }));
        self.side = Side::Effects;
    }
    fn seen_ids(&self) -> Vec<Id> { self.sel.iter().filter(|id| self.p.clip(id).is_some_and(|c| c.seen())).cloned().collect() }
    /// The cut beside the chosen clip, or the one that is nearest to the line
    pub fn use_transition(&mut self, name: TransitionName) {
        let at = self.time();
        let near = |id: &str| -> Option<Id> { let (tr, c) = self.p.find(id)?; let l = &self.p.tracks[tr].clips; if c > 0 && (l[c - 1].end() - l[c].start).abs() < 0.02 { return Some(l[c].id.clone()); } l.get(c + 1).filter(|n| (n.start - l[c].end()).abs() < 0.02).map(|n| n.id.clone()) };
        let id = self.sel.first().and_then(|id| near(id)).or_else(|| self.p.tracks.iter().filter(|t| t.kind == TrackKind::Main).flat_map(|t| t.clips.windows(2)).filter(|w| (w[0].end() - w[1].start).abs() < 0.02).min_by(|a, b| (a[1].start - at).abs().total_cmp(&(b[1].start - at).abs())).map(|w| w[1].id.clone()));
        let Some(id) = id else { self.toast(t("Put two clips side by side first."), true); return };
        if !self.edit(None, |p| p.set_transition(&id, Some(Transition { name, duration: 0.8 }))) { self.toast(t("These clips are too short for a transition."), true); return; }
        // Show it at once
        if let Some(c) = self.p.clip(&id) { let s = c.start; self.seek((s - 0.9).max(0.0)); self.play(1.0); }
    }
    pub fn freeze(&mut self) {
        let at = self.time();
        let id = self.sel.iter().find(|id| self.p.clip(id).is_some_and(|c| c.kind == ClipKind::Video && c.start <= at && c.end() > at)).cloned().or_else(|| self.p.tracks.iter().find(|t| t.kind == TrackKind::Main).and_then(|t| t.clips.iter().find(|c| c.kind == ClipKind::Video && c.start <= at && c.end() > at)).map(|c| c.id.clone()));
        let Some((c, s)) = id.and_then(|id| self.p.clip(&id).cloned()).and_then(|c| self.p.source_of(&c).cloned().map(|s| (c, s))) else { self.toast(t("Put the line on a video first."), true); return };
        let time = vidiem_engine::scene::frame_time(&c, &s, at);
        self.post.run(move |post| {
            let picture = (|| -> anyhow::Result<Source> {
                let mut v = media::Video::open(&s.path)?;
                let f = v.at(time, |_| true)?.ok_or_else(|| anyhow::anyhow!("no picture"))?;
                let (w, h, d) = f.small(s.height);
                let to = files::media().join(format!("{}-{:.2}.png", Path::new(&s.name).file_stem().unwrap_or_default().to_string_lossy(), time));
                image::save_buffer(&to, &d, w, h, image::ColorType::Rgba8)?;
                media::probe(&to)
            })();
            post.say(Say::Frozen { clip: c.id, at, picture: picture.map_err(|e| e.to_string()) });
        });
    }
    pub fn even(&mut self) {
        for id in self.sel.clone() {
            if let Some((c, s)) = self.p.clip(&id).and_then(|c| self.p.source_of(c).filter(|s| s.has_audio).map(|s| (c.clone(), s.clone()))) { self.post.run(move |post| { let v = vidiem_engine::sound::Mixer::default().even_volume(&c, &s); post.say(Say::Volume(c.id, v)); }); }
        }
    }
    pub fn marker(&mut self) {
        let at = round(self.time());
        self.edit(None, |p| { let n = p.markers.len(); p.markers.retain(|m| (m.at - at).abs() > 0.05); if p.markers.len() == n { p.markers.push(Marker { at, name: String::new() }); p.markers.sort_by(|a, b| a.at.total_cmp(&b.at)); } p.changed = now_ms(); });
    }

    fn hear(&mut self) {
        while let Ok(s) = self.from.try_recv() {
            match s {
                Say::Imported { sources, failed, place } => {
                    let mut ids = vec![];
                    if !sources.is_empty() { self.edit(None, |p| for s in sources { if let Some(o) = p.sources.iter().find(|o| o.path == s.path) { ids.push(o.id.clone()); } else { ids.push(s.id.clone()); p.sources.push(s); } p.changed = now_ms(); }); }
                    if let Some((mut at, track)) = place { for id in ids { self.place(&id, at, track.as_deref()); if let Some(c) = self.chosen() { at = c.end(); } } }
                    for f in failed { self.toast(f, true); }
                }
                Say::Subtitles(c) => self.add_cues(c),
                Say::Pinned(w) => self.pinned(w),
                Say::Table(path) => self.use_table(path),
                Say::Relink(id, path) => self.relink(&id, &path),
                Say::Opened(f) => self.open_file(&f),
                Say::Folder(f) => { self.settings.export_folder = f.to_string_lossy().into(); let _ = self.settings.save(); }
                Say::Export(s) => self.export_step(s),
                Say::Captions(run, s) => self.captions_step(run, s),
                Say::Ai(s) => self.ai_step(s),
                Say::Frozen { clip, at, picture } => match picture { Ok(s) => { if let Some(id) = self.edit(None, |p| p.freeze(&clip, at, s, 2.0)) { self.sel = vec![id]; } } Err(e) => self.toast(e, true) },
                Say::Volume(id, v) => { self.edit(None, |p| p.update(&[id], |c| { c.keys.remove(&KeyProperty::Volume); c.volume = round(v); })); }
                Say::Clips(id, list) => self.cut_silence(&id, &list),
                Say::Beats(id, b) => match b { Ok(list) => { let n = list.len(); self.edit(None, |p| { let Some(c) = p.clip(&id) else { return }; let (a, b) = (c.start, c.end()); p.markers.retain(|m| m.at < a || m.at > b); p.markers.extend(list.iter().map(|at| Marker { at: round(*at), name: String::new() })); p.markers.sort_by(|a, b| a.at.total_cmp(&b.at)); p.changed = now_ms(); }); self.toast(tf("{0} beats marked. Clips snap to them.", n), false); } Err(()) => self.toast(t("No clear beat was found."), true) },
                Say::Over(p) => { self.view.line = None; self.view.fall = p.map(|p| (None, p)); }
                Say::Fell(f, p) => self.view.fall = (!f.is_empty()).then_some((Some(f), p)),
                Say::Follow(l) => self.follow_done(l),
                Say::Done(s) => self.toast(s, false),
                Say::Bad(s) => self.toast(s, true),
                Say::Unsaved(e) => { self.saved = -1.0; self.touched = Instant::now() + Duration::from_secs(10); self.toast(format!("{}: {e}", t("Cannot save")), true); }
            }
        }
    }
    /// `list`: stretches of the timeline without speech
    fn cut_silence(&mut self, id: &str, list: &[(f64, f64)]) {
        if list.is_empty() { self.toast(t("No long pauses were found."), false); return; }
        let Some(c) = self.p.clip(id).cloned() else { return };
        let Some((track, _)) = self.p.find(id) else { return };
        let main = self.p.tracks[track].kind == TrackKind::Main;
        let mut seconds = 0.0;
        self.edit(None, |p| for (a, b) in list.iter().rev() {
            let (a, b) = (round(a.max(c.start)), round(b.min(c.end())));
            if b - a < 0.05 { continue; }
            seconds += b - a;
            if main { p.cut_out(a, b); continue; }
            // On other tracks only this clip is cut
            let inside = |p: &Project| p.tracks.get(track)?.clips.iter().find(|x| x.source == c.source && x.start < b - EPS && x.end() > a + EPS).map(|x| x.id.clone());
            if let Some(x) = inside(p) { p.split(Some(&[x]), a); }
            if let Some(x) = inside(p) { p.split(Some(&[x]), b); }
            // Too close to an edge nothing was split: then the piece is not only silence
            if let Some(x) = inside(p).filter(|x| p.clip(x).is_some_and(|x| x.start > a - 0.03 && x.end() < b + 0.03)) { p.delete(&[x]); }
        });
        self.toast(tf("{0} seconds of silence were cut out. Ctrl+Z brings them back.", format!("{seconds:.1}")), false);
    }
    /// Fills the picture with every given clip and keeps the people in it in sight
    pub fn follow(&mut self, ids: Vec<Id>) {
        let (pw, ph) = (self.p.width as f64, self.p.height as f64);
        let mut list = vec![];
        for c in ids.iter().filter_map(|id| self.p.clip(id)).filter(|c| matches!(c.kind, ClipKind::Video | ClipKind::Image)) {
            let Some(s) = self.p.source_of(c) else { continue };
            let k = c.crop.unwrap_or_default();
            let (w, h) = (s.width as f64 * (1.0 - k.left - k.right) as f64, s.height as f64 * (1.0 - k.top - k.bottom) as f64);
            if w < 1.0 || h < 1.0 { continue; }
            let wide = w / h > pw / ph;
            // How often the picture is larger than the project on its long way
            let over = if wide { w / h / (pw / ph) } else { pw / ph / (w / h) };
            if over < 1.01 { continue; }
            list.push((c.clone(), s.clone(), wide, over));
        }
        if list.is_empty() { self.toast(t("These clips already fill the picture."), false); return; }
        self.toast(t("Looking for people…"), false);
        self.post.run(move |post| {
            let mut done = vec![];
            for (c, s, wide, over) in list {
                match crate::people::follow(&c, &s, wide, (1.0 / over) as f32, |_| true) {
                    // From the middle of the source to the place in the picture
                    Ok(p) => done.push((c.id.clone(), wide, p.into_iter().map(|(at, m, jump)| (at, (0.5 - m as f64) * over, jump)).collect())),
                    Err(e) => post.say(Say::Bad(format!("{}: {e:#}", s.name))),
                }
            }
            post.say(Say::Follow(done));
        });
    }
    fn follow_done(&mut self, list: Vec<(Id, bool, Vec<(f64, f64, bool)>)>) {
        let n = list.len();
        self.edit(None, |p| for (id, wide, path) in list {
            let Some(c) = p.clip_mut(&id) else { continue };
            c.fit = Fit::Cover;
            c.transform = Transform { rotation: c.transform.rotation, ..Transform::default() };
            for k in [KeyProperty::X, KeyProperty::Y, KeyProperty::Scale] { c.keys.remove(&k); }
            let k = if wide { KeyProperty::X } else { KeyProperty::Y };
            if path.len() == 1 { if wide { c.transform.x = round(path[0].1); } else { c.transform.y = round(path[0].1); } }
            else if !path.is_empty() {
                let mut keys: Vec<vidiem_core::model::Key> = vec![];
                for (at, v, jump) in path {
                    // At a new scene the old place is held until just before it
                    if jump && let Some(l) = keys.last().copied() { keys.push(vidiem_core::model::Key { at: round(at - 0.002).max(l.at + 0.001), value: l.value, ease: Ease::Linear }); }
                    keys.push(vidiem_core::model::Key { at: round(at), value: round(v), ease: Ease::Linear });
                }
                c.keys.insert(k, keys);
            }
            p.changed = now_ms();
        });
        if n > 0 { self.toast(t("The picture now follows the people."), false); }
    }
    pub fn relink(&mut self, id: &str, path: &Path) {
        match media::probe(path) {
            Ok(n) => {
                let Some(old) = self.p.source(id).cloned() else { return };
                if n.kind != old.kind || (n.duration + 0.5 < old.duration) { self.toast(t("This file is of another kind or shorter than the old one."), true); return; }
                // Other missing files are often in the same folder
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                self.edit(None, |p| { for s in &mut p.sources { if s.id == id { *s = Source { id: s.id.clone(), ..n.clone() }; } else if !Path::new(&s.path).exists() { let q = dir.join(&s.name); if std::fs::metadata(&q).is_ok_and(|m| s.size == 0 || m.len() == s.size) { s.path = q.to_string_lossy().into(); } } } p.changed = now_ms(); });
                for s in self.p.sources.clone() { self.thumbs.forget(&s.id); self.waves.forget(&s.id); self.store.forget(&s.id); }
                self.player.forget();
                self.preview.forget();
            }
            Err(e) => self.toast(e.to_string(), true),
        }
    }

    fn keys(&mut self, ctx: &Context) {
        if self.export.open || Popup::is_any_open(ctx) { return; }
        let has = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        // These work while typing too: Ctrl and a number never writes anything
        if !self.help { for (n, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() { if has(Modifiers::COMMAND, k) { self.full = false; self.show_tab(crate::bin::TABS[n].0); } } }
        if ctx.egui_wants_keyboard_input() { return; }
        let (n, c, s, cs) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::COMMAND | Modifiers::SHIFT);
        if has(cs, Key::Z) || has(c, Key::Y) { self.redo(); }
        if has(c, Key::Z) { self.undo(); }
        if has(c, Key::S) { self.save_asked(); }
        if has(c, Key::I) { self.pick_media(false); }
        if has(c, Key::E) { self.export.open = true; }
        if has(cs, Key::V) { self.paste_look(); }
        // The window library turns these three into events of their own
        let (mut copy, mut cut, mut paste) = (false, false, false);
        ctx.input(|i| for e in &i.events { match e { Event::Copy => copy = true, Event::Cut => cut = true, Event::Paste(_) => paste = true, _ => {} } });
        if copy || has(c, Key::C) { self.copy(); }
        if cut || has(c, Key::X) { self.copy(); self.delete(); }
        if paste || has(c, Key::V) { self.paste(); }
        if has(c, Key::D) { self.duplicate(); }
        if has(c, Key::B) || has(n, Key::S) { self.split(); }
        if has(cs, Key::G) { self.group(false); }
        if has(c, Key::G) { self.group(true); }
        if has(c, Key::A) { self.sel = self.p.tracks.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).map(|c| c.id.clone()).collect(); }
        if has(n, Key::Space) || has(n, Key::K) { self.toggle(); }
        if has(n, Key::L) { let r = self.player.rate(); self.play(if r >= 1.0 { (r * 2.0).min(8.0) } else { 1.0 }); }
        if has(n, Key::J) { let r = self.player.rate(); self.play(if r < 0.0 { (r * 2.0).max(-8.0) } else { -1.0 }); }
        if has(n, Key::Delete) || has(n, Key::Backspace) { if self.stage.areas && self.side == Side::Areas { self.remove_area(); } else { self.delete(); } }
        if has(n, Key::Q) { self.cut_side(Edge::Start); }
        if has(n, Key::W) { self.cut_side(Edge::End); }
        if has(n, Key::B) { self.blade = !self.blade; }
        if has(n, Key::V) || has(n, Key::A) { self.blade = false; }
        if has(n, Key::M) { self.marker(); }
        if has(n, Key::T) { self.add_text(vidiem_core::ready::TITLES[0].make); }
        if has(n, Key::N) { let on = !self.view.snap; self.view.snap = on; }
        if has(cs, Key::L) { self.settings.again = !self.settings.again; let _ = self.settings.save(); }
        if has(n, Key::F) { self.full = !self.full; }
        if has(n, Key::Escape) { if self.stage.pin.is_some() { self.stage.pin = None; } else if self.full { self.full = false; } else if self.blade { self.blade = false; } else if self.help { self.help = false; } else { self.sel.clear(); } }
        if has(n, Key::Questionmark) || has(s, Key::Questionmark) || has(n, Key::F1) { self.help = !self.help; }
        if has(n, Key::ArrowLeft) { self.step(-1.0); }
        if has(n, Key::ArrowRight) { self.step(1.0); }
        if has(s, Key::ArrowLeft) { let f = self.p.fps; self.step(-f); }
        if has(s, Key::ArrowRight) { let f = self.p.fps; self.step(f); }
        if has(n, Key::Home) { self.seek(0.0); }
        if has(n, Key::End) { let d = self.p.duration(); self.seek(d); }
        if has(n, Key::ArrowUp) { let at = self.time(); let to = self.p.snap_points(&[], None).into_iter().filter(|x| *x < at - 0.01).fold(0.0, f64::max); self.seek(to); }
        if has(n, Key::ArrowDown) { let at = self.time(); let to = self.p.snap_points(&[], None).into_iter().filter(|x| *x > at + 0.01).fold(f64::INFINITY, f64::min); if to.is_finite() { self.seek(to); } }
        if has(c, Key::Plus) || has(c, Key::Equals) { self.view.zoom_by = 1.4; }
        if has(c, Key::Minus) { self.view.zoom_by = 1.0 / 1.4; }
        if has(s, Key::Z) { self.view.fit = true; }
    }

    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("ViDiem").font(FontId::new(16.0, bold())).strong());
            if tool(ui, i::HOUSE, t("All projects"), false).clicked() { self.go_home(); return; }
            if tool_if(ui, i::UNDO_2, t("Undo (Ctrl+Z)"), false, self.history.can_undo()).clicked() { self.undo(); }
            if tool_if(ui, i::REDO_2, t("Redo (Ctrl+Shift+Z)"), false, self.history.can_redo()).clicked() { self.redo(); }
            let full = ui.max_rect();
            let mut name = self.p.name.clone();
            let w = 260.0f32.min(full.width() * 0.3);
            let r = Rect::from_center_size(full.center(), vec2(w, 26.0));
            let a = ui.put(r, TextEdit::singleline(&mut name).horizontal_align(Align::Center).frame(Frame::NONE).char_limit(80)).on_hover_text(t("Project name"));
            if a.changed() { self.edit(Some("name"), |p| { p.name = name; p.changed = now_ms(); }); }
            if a.lost_focus() { self.stop_run(); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                if main_button(ui, i::UPLOAD, t("Export"), false).clicked() { self.export.open = true; }
                if ui.add(Button::new(if turkish() { "English" } else { "Türkçe" }).fill(Color32::TRANSPARENT).stroke(Stroke::NONE)).on_hover_text(t("Change the language")).clicked() { self.settings.turkish = !self.settings.turkish; set_turkish(self.settings.turkish); let _ = self.settings.save(); }
                if tool(ui, i::KEYBOARD, t("Shortcuts"), self.help).clicked() { self.help = !self.help; }
                self.project_menu(ui);
            });
        });
    }
    fn project_menu(&mut self, ui: &mut Ui) {
        let a = tool(ui, i::SETTINGS, t("Project"), false);
        Popup::menu(&a).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(260.0).show(|ui| {
            head(ui, t("Picture"));
            let (w, h) = (self.p.width, self.p.height);
            ui.horizontal_wrapped(|ui| for (name, x, y) in [("16:9", 16, 9), ("9:16", 9, 16), ("1:1", 1, 1), ("4:5", 4, 5), ("4:3", 4, 3), ("3:4", 3, 4), ("21:9", 21, 9), ("2:1", 2, 1)] {
                let on = (w as f64 / h as f64 - x as f64 / y as f64).abs() < 0.02;
                if ui.selectable_label(on, name).clicked() { let s = w.min(h) as f64; let k = s / x.min(y) as f64; self.edit(None, |p| { p.width = (x as f64 * k / 2.0).round() as u32 * 2; p.height = (y as f64 * k / 2.0).round() as u32 * 2; p.changed = now_ms(); }); }
            });
            ui.label(RichText::new(format!("{w} × {h}")).color(DIM));
            let mut f = self.p.fps;
            if choice(ui, "fps", t("Pictures per second"), &mut f, &[(23.976, "23.976"), (24.0, "24"), (25.0, "25"), (29.97, "29.97"), (30.0, "30"), (50.0, "50"), (59.94, "59.94"), (60.0, "60")]) { self.edit(None, |p| { p.fps = f; p.changed = now_ms(); }); }
            let mut b = self.p.background.clone();
            if colour_row(ui, t("Background"), &mut b).changed { self.edit(Some("background"), |p| { p.background = b; p.changed = now_ms(); }); }
            head(ui, t("Preview"));
            let mut s = self.settings.sharp;
            if choice(ui, "sharp", t("Sharpness"), &mut s, &[(0, t("Full")), (1, t("Half")), (2, t("Quarter"))]) { self.settings.sharp = s; let _ = self.settings.save(); }
            head(ui, t("Project file"));
            if ui.button(icon_text(i::FOLDER_OPEN, t("Save as a file"))).on_hover_text(t("For a backup or another computer. The videos stay where they are.")).clicked() { self.save_file(); ui.close(); }
            head(ui, t("OpenRouter key"));
            self.key_box(ui);
        });
    }
}

/// What is wrong with a file, in words that help
fn trouble(f: &Path, e: &anyhow::Error) -> String {
    let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let e = e.to_string();
    if std::fs::metadata(f).is_ok_and(|m| m.len() == 0) { tf("{0} is empty.", name) }
    else if std::fs::metadata(f).is_err() { tf("{0} was not found.", name) }
    else if e.contains("neither picture nor sound") || e.contains("no picture size") { tf("{0} has neither picture nor sound.", name) }
    else if e.contains("Permission denied") { tf("{0} may not be opened: you have no permission.", name) }
    else if e.contains("Invalid data") || e.contains("End of file") || e.contains("unknown length") { tf("{0} cannot be read. It is damaged, not complete, or not a video, picture or sound.", name) }
    else { e }
}
/// A file that was cut off can be used, but not without a word
fn incomplete(s: &Source) -> Option<String> { if s.kind == SourceKind::Image { return None; } media::stops_early(&s.path).map(|t| tf("{0} is not complete: it says {1}, but stops at {2}.", &s.name).replace("{1}", &short(s.duration)).replace("{2}", &short(t))) }
pub fn read_files(post: &Post, files: Vec<PathBuf>, place: Option<(f64, Option<Id>)>) {
    let (mut sources, mut failed) = (vec![], vec![]);
    for f in files {
        if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("srt") || e.eq_ignore_ascii_case("vtt")) {
            match std::fs::read(&f) { Ok(b) => post.say(Say::Subtitles(vidiem_core::captions::parse_subtitles(&String::from_utf8_lossy(&b)))), Err(e) => failed.push(e.to_string()) }
        } else { match media::probe(&f) { Ok(s) => { failed.extend(incomplete(&s)); sources.push(s); } Err(e) => failed.push(trouble(&f, &e)) } }
    }
    post.say(Say::Imported { sources, failed, place });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let begin = Instant::now();
        self.hear();
        #[cfg(feature = "driver")] self.drive(&ctx);
        self.thumbs.poll(&ctx);
        for e in self.preview.take_failed() { self.toast(e, true); }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() { if !self.open { self.fresh(1920, 1080); } self.import(dropped, None); }
        if self.open {
            { let c = ctx.clone(); let at = self.time(); self.store.need(&self.p, at, move || c.request_repaint()); }
            self.keys(&ctx);
            self.player.tend();
            if self.player.playing() && self.player.rate() == 1.0 {
                let silent = self.player.silent();
                if silent && !self.quiet && self.p.sources.iter().any(|s| s.has_audio) { self.toast(t("No sound device was found. The video plays without sound."), true); }
                self.quiet = silent;
            }
            if self.player.playing() { let (at, d) = (self.time(), self.p.duration()); if (self.player.rate() > 0.0 && at >= d) || (self.player.rate() < 0.0 && at <= 0.0) { if self.settings.again && self.player.rate() > 0.0 { let v = self.player.rate(); self.player.play(0.0, v); } else { self.player.stop(); self.seek(at); } } ctx.request_repaint(); }
            if self.full {
                CentralPanel::default().frame(Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| self.stage(ui));
            } else {
                Panel::top("top").exact_size(46.0).frame(Frame::NONE.fill(PANEL).inner_margin(Margin::symmetric(8, 0))).show(ui, |ui| self.top(ui));
                Panel::bottom("timeline").resizable(true).default_size(330.0).size_range(170.0..=700.0).frame(Frame::NONE.fill(PANEL)).show(ui, |ui| self.timeline(ui));
                Panel::left("bin").resizable(true).default_size(360.0).size_range(300.0..=620.0).frame(Frame::NONE.fill(PANEL)).show(ui, |ui| self.bin(ui));
                Panel::right("inspector").resizable(true).default_size(330.0).size_range(280.0..=480.0).frame(Frame::NONE.fill(PANEL)).show(ui, |ui| self.inspector(ui));
                CentralPanel::default().frame(Frame::NONE.fill(BACK)).show(ui, |ui| self.stage(ui));
            }
            self.export_window(&ctx);
            self.help_window(&ctx);
            if self.p.changed != self.saved { if self.touched.elapsed() > Duration::from_millis(1200) && !self.player.playing() { self.save_soon(); } else { ctx.request_repaint_after(Duration::from_millis(1300)); } }
        } else { CentralPanel::default().frame(Frame::NONE.fill(BACK)).show(ui, |ui| self.home(ui)); }
        // Files that were let go somewhere else than over the timeline
        if let Some((Some(f), _)) = &mut self.view.fall { let f = std::mem::take(f); self.view.fall = None; if !self.open { self.fresh(1920, 1080); } self.import(f, None); }
        self.leaving(&ctx);
        self.show_toasts(&ctx);
        self.stage.whole.push(begin.elapsed().as_secs_f32() * 1000.0);
        if self.stage.whole.len() > 2000 { self.stage.whole.drain(..1000); }
    }
    fn on_exit(&mut self) { self.leave = Leave::Go; self.save_now(); self.player.stop(); self.preview.forget(); vidiem_engine::export::finish(); vidiem_engine::reader::finish(); std::process::exit(0); }
}
impl App {
    /// Closing must not throw away an export or a recording
    fn leaving(&mut self, ctx: &Context) {
        let (writes, records) = (self.export.working(), self.record.is_some());
        if ctx.input(|i| i.viewport().close_requested()) && self.leave != Leave::Go && (writes || records) { ctx.send_viewport_cmd(ViewportCommand::CancelClose); self.leave = Leave::Ask; }
        if self.leave != Leave::Ask { return; }
        if !writes && !records { self.leave = Leave::No; return; }
        let r = Modal::new(egui::Id::new("leave")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t(if writes { "The export is still running" } else { "The recording is still running" }));
            ui.label(t(if writes { "If you close now, the video is not finished." } else { "If you close now, the recording is lost." }));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(t(if writes { "Keep exporting" } else { "Keep recording" })).clicked() { self.leave = Leave::No; }
                if ui.button(RichText::new(t("Close anyway")).color(RED)).clicked() { self.export.cancel(); self.leave = Leave::Go; ctx.send_viewport_cmd(ViewportCommand::Close); }
            });
        });
        if r.should_close() && self.leave == Leave::Ask { self.leave = Leave::No; }
    }
    fn show_toasts(&mut self, ctx: &Context) {
        self.toasts.retain(|t| t.until > Instant::now());
        if self.toasts.is_empty() { return; }
        ctx.request_repaint_after(Duration::from_millis(300));
        egui::Area::new(egui::Id::new("toasts")).anchor(Align2::CENTER_TOP, vec2(0.0, 56.0)).order(Order::Tooltip).show(ctx, |ui| {
            let mut gone = None;
            for (n, k) in self.toasts.iter().enumerate() {
                Frame::NONE.fill(RAISED).stroke(Stroke::new(1.0, if k.bad { RED } else { LINE })).corner_radius(8.0).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| { ui.set_max_width(520.0); if ui.add(Label::new(&k.text).wrap().sense(Sense::click())).clicked() { gone = Some(n); } });
            }
            if let Some(n) = gone { self.toasts.remove(n); }
        });
    }
    fn help_window(&mut self, ctx: &Context) {
        if !self.help { return; }
        let r = Modal::new(egui::Id::new("help")).show(ctx, |ui| {
            ui.set_width(660.0);
            ui.horizontal(|ui| { ui.heading(t("Shortcuts")); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if close(ui) { self.help = false; }); });
            Grid::new("keys").num_columns(4).spacing(vec2(18.0, 8.0)).show(ui, |ui| for r in [
                ["Space / K", "Play or pause", "S / Ctrl+B", "Split"], ["J / L", "Backwards / forwards, again for faster", "Q / W", "Cut off the left / right side"], ["← →", "One picture", "Del", "Delete"], ["Shift+← →", "One second", "B / V", "Blade / pointer"],
                ["↑ ↓", "Previous or next cut", "Ctrl+C / X / V", "Copy, cut, paste"], ["Home / End", "Start / end", "Ctrl+Shift+V", "Paste the look only"], ["M", "Marker", "Ctrl+D", "Duplicate"], ["T", "Add text", "Ctrl+G", "Group (Shift: ungroup)"],
                ["N", "Snapping", "Ctrl+Z", "Undo"], ["Ctrl+wheel", "Zoom the timeline", "Ctrl+I / E", "Import / export"], ["Shift+Z", "Show everything", "F", "Full screen"], ["Ctrl+1 … 9", "Sections of the left menu", "", ""],
            ] { for (n, k) in r.iter().enumerate() { if n % 2 == 0 { ui.label(RichText::new(*k).monospace().color(AMBER)); } else { ui.label(t(k)); } } ui.end_row(); });
        });
        if r.should_close() { self.help = false; }
    }
}

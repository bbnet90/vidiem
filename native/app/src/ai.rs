//! The panel for artificial intelligence: the user's own OpenRouter key and what a language model does with the captions.
//! Only the text of the captions is sent, and only when a button is pressed.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}};
use vidiem_core::{ai::*, model::{Id, Marker, Track, TrackKind, now_ms, round, new_id}, words::retext};

/// The name for the user and the English one for the model
const LANGUAGES: [(&str, &str); 14] = [("English", "English"), ("Türkçe", "Turkish"), ("Deutsch", "German"), ("Français", "French"), ("Español", "Spanish"), ("Italiano", "Italian"), ("Português", "Portuguese"), ("Nederlands", "Dutch"), ("Русский", "Russian"), ("العربية", "Arabic"), ("Azərbaycanca", "Azerbaijani"), ("日本語", "Japanese"), ("한국어", "Korean"), ("中文", "Simplified Chinese")];
pub const HELPERS: [(&str, &str); 5] = [("anthropic/claude-haiku-5.5", "Claude Haiku 5.5"), ("anthropic/claude-sonnet-5.6", "Claude Sonnet 5.6"), ("google/gemini-helium", "Gemini Helium"), ("openai/gpt-6-luna", "GPT-6 Luna"), ("nvidia/nemotron-3.5-super-vl:free", "Nemotron 3.5")];

/// The captions that were sent: their clips and texts at that time
type Sent = Vec<(Id, String)>;
pub enum Step { Key(Result<Option<f64>, String>), Part(Run, usize, usize), Done { run: Run, task: Task, sent: Sent, both: bool, answer: Answer, cost: Option<f64> }, Failed(Run, String) }
/// Belongs to one question. Whatever comes from another one than the last is too late and is not used.
type Run = Arc<AtomicBool>;
#[derive(Default)]
pub struct State { busy: Option<(Arc<AtomicBool>, String)>, draft: String, to: Option<usize>, both: bool, publish: Option<(Id, Publish)>, moments: Option<(Id, Vec<Moment>)> }

fn base() -> String {
    #[cfg(feature = "driver")] if let Ok(u) = std::env::var("VIDIEM_TEST_AI") { return u; }
    "https://openrouter.ai/api/v1".into()
}
fn agent() -> ureq::Agent { ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(std::time::Duration::from_secs(240))).build().into() }
fn explain(p: Problem) -> String {
    match p {
        Problem::Key => t("The OpenRouter key is missing or wrong").into(),
        Problem::Credit => t("There is not enough credit on the OpenRouter account").into(),
        Problem::Limit => t("Too many requests. Try again in a minute.").into(),
        Problem::Model => t("This model is not available now. Choose another one.").into(),
        Problem::Odd => t("The answer could not be used, so nothing was changed. Try again or choose another model.").into(),
        Problem::Server(s) => tf("OpenRouter did not answer: {0}", s),
    }
}
fn ask(key: &str, task: &Task, model: &str, before: &[Line], lines: &[Line], spent: &mut Option<f64>) -> Result<Answer, Problem> {
    let mut r = agent().post(format!("{}/chat/completions", base())).header("Authorization", &format!("Bearer {key}")).send_json(question(task, model, before, lines)).map_err(|e| Problem::Server(e.to_string()))?;
    let status = r.status().as_u16();
    let body = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
    if let Some(c) = cost(&body) { *spent.get_or_insert(0.0) += c; }
    read(task, lines, status, &body)
}
/// Whether the key is right, and what may still be spent with it if it has a limit
fn check(key: &str) -> Result<Option<f64>, String> {
    let mut r = agent().get(format!("{}/key", base())).header("Authorization", &format!("Bearer {key}")).call().map_err(|e| tf("OpenRouter did not answer: {0}", e))?;
    let status = r.status().as_u16();
    let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
    // A login page of a hotel network also answers with 200
    match status { 200 if v["data"].is_object() => Ok(v["data"]["limit_remaining"].as_f64()), 401 | 403 => Err(explain(Problem::Key)), s => Err(explain(Problem::Server(s.to_string()))) }
}

impl App {
    fn check_key(&self) { let k = self.settings.key.clone(); self.post.run(move |post| post.say(Say::Ai(Step::Key(check(&k))))); }
    /// The place for the key. The same one is used by the captions and by this panel.
    pub fn key_box(&mut self, ui: &mut Ui) {
        if self.settings.key.is_empty() {
            let a = ui.add(TextEdit::singleline(&mut self.ai.draft).password(true).hint_text(t("OpenRouter key")).desired_width(f32::INFINITY));
            let good = self.ai.draft.trim().len() > 10;
            let enter = a.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.add_enabled(good, Button::new(t("Save the key"))).clicked() || (good && enter) {
                self.settings.key = std::mem::take(&mut self.ai.draft).trim().into();
                if let Err(e) = self.settings.save() { self.toast(e.to_string(), true); }
                self.check_key();
            }
            dim(ui, t("You get a key at openrouter.ai/keys. It is kept on this computer in a file that only you can read. You pay OpenRouter for what you use."));
        } else {
            let end: String = { let c: Vec<char> = self.settings.key.chars().collect(); c[c.len().saturating_sub(4)..].iter().collect() };
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("•••• {end}")).monospace().color(DIM));
                if ui.small_button(t("Check")).clicked() { self.check_key(); }
                if ui.small_button(t("Forget the key")).clicked() { self.stop_ai(); self.settings.key.clear(); if let Err(e) = self.settings.save() { self.toast(e.to_string(), true); } }
            });
        }
    }
    fn caption_lines(&self) -> (Sent, Vec<Line>) {
        let mut v: Vec<_> = self.p.clips().filter(|c| c.caption).filter_map(|c| { let x = c.text.as_ref()?.content.trim(); (!x.is_empty()).then(|| (c.id.clone(), Line { from: c.start, to: c.end(), text: x.to_string() })) }).collect();
        v.sort_by(|a, b| a.1.from.total_cmp(&b.1.from));
        v.into_iter().map(|(id, l)| ((id, l.text.clone()), l)).unzip()
    }
    pub fn stop_ai(&mut self) { if let Some((stop, _)) = self.ai.busy.take() { stop.store(true, Relaxed); } }
    fn start_ai(&mut self, task: Task) {
        let (sent, lines) = self.caption_lines();
        if lines.is_empty() { return; }
        let stop = Arc::new(AtomicBool::new(false));
        self.ai.busy = Some((stop.clone(), t("Waiting for the answer…").into()));
        let (s, both) = (self.settings.clone(), self.ai.both);
        self.post.run(move |post| {
            let mut spent = None;
            let r = (|| -> Result<Answer, Problem> {
                if matches!(task, Task::Publish | Task::Moments) { return ask(&s.key, &task, &s.helper, &[], &lines, &mut spent); }
                let mut all = vec![];
                let parts = lines.len().div_ceil(AT_ONCE);
                for (n, l) in lines.chunks(AT_ONCE).enumerate() {
                    if stop.load(Relaxed) { return Err(Problem::Odd); }
                    if parts > 1 && !stop.load(Relaxed) { post.say(Say::Ai(Step::Part(stop.clone(), n + 1, parts))); }
                    let first = n * AT_ONCE;
                    let before = &lines[first.saturating_sub(4)..first];
                    // Models leave a caption out now and then. The second try is nearly always right.
                    let a = match ask(&s.key, &task, &s.helper, before, l, &mut spent) { Err(Problem::Odd) if !stop.load(Relaxed) => ask(&s.key, &task, &s.helper, before, l, &mut spent)?, r => r? };
                    if let Answer::Lines(a) = a { all.extend(a); }
                }
                Ok(Answer::Lines(all))
            })();
            if stop.load(Relaxed) { return; }
            post.say(Say::Ai(match r { Ok(answer) => Step::Done { run: stop, task, sent, both, answer, cost: spent }, Err(e) => Step::Failed(stop, explain(e)) }));
        });
    }
    pub fn ai_step(&mut self, s: Step) {
        let last = |r: &Run| self.ai.busy.as_ref().is_some_and(|b| Arc::ptr_eq(&b.0, r));
        if let Step::Part(r, ..) | Step::Failed(r, _) | Step::Done { run: r, .. } = &s && !last(r) { return; }
        match s {
            Step::Key(Ok(left)) => self.toast(match left { Some(l) => tf("The key works. It can still spend ${0}.", format!("{l:.2}")), None => t("The key works.").into() }, false),
            Step::Key(Err(e)) => self.toast(e, true),
            Step::Part(_, a, b) => if let Some(x) = &mut self.ai.busy { x.1 = tf("Part {0}", format!("{a} / {b}")); },
            Step::Failed(_, e) => { self.ai.busy = None; self.toast(e, true); }
            Step::Done { run: _, task, sent, both, answer, cost } => {
                self.ai.busy = None;
                let project = self.p.id.clone();
                let cost = cost.map_or(String::new(), |c| format!(" (${c:.4})"));
                match answer {
                    Answer::Lines(new) => {
                        let other = matches!(task, Task::Translate(_));
                        let n = self.put_lines(&sent, &new, both && other, other);
                        self.toast(tf("{0} captions were changed. Ctrl+Z brings the old ones back.", n) + &cost, false);
                    }
                    Answer::Publish(p) => { self.ai.publish = Some((project, p)); self.toast(t("The texts are ready.").to_string() + &cost, false); }
                    Answer::Moments(m) => {
                        let n = m.len();
                        self.edit(None, |p| {
                            for x in &m { p.markers.retain(|o| (o.at - x.from).abs() > 0.05); p.markers.push(Marker { at: round(x.from), name: x.name.clone() }); }
                            p.markers.sort_by(|a, b| a.at.total_cmp(&b.at));
                            p.changed = now_ms();
                        });
                        self.ai.moments = Some((project, m));
                        self.toast(tf("{0} moments were marked on the timeline.", n) + &cost, false);
                    }
                }
            }
        }
    }
    /// Gives captions their new text. One that was changed by hand in the meantime stays as it is.
    fn put_lines(&mut self, sent: &Sent, new: &[String], both: bool, other: bool) -> usize {
        let mut n = 0;
        self.edit(None, |p| {
            let mut extra = Track::new(TrackKind::Text);
            for ((id, old), text) in sent.iter().zip(new) {
                let Some(c) = p.clip(id).filter(|c| c.text.as_ref().is_some_and(|x| x.content.trim() == old)) else { continue };
                if !both && old == text { continue; }
                n += 1;
                if both {
                    // The new one below in the old place, the original above it and smaller
                    let mut d = c.clone();
                    // Not a caption any more: else the next question and the SRT file would have everything twice
                    (d.id, d.caption) = (new_id(), false);
                    d.words.clear();
                    retext(&mut d, text);
                    extra.clips.push(d);
                    p.update(std::slice::from_ref(id), |c| { c.transform.y = round(c.transform.y - 0.1); if let Some(x) = &mut c.text { x.size *= 0.75; } });
                } else {
                    // In another language the known times belong to other words: spread them anew over the caption
                    p.update(std::slice::from_ref(id), |c| { let had = !c.words.is_empty(); if other { c.words.clear(); } retext(c, text); if had && c.words.is_empty() { c.words = vidiem_core::words::fit_words(text, &[], c.duration); } });
                }
            }
            if !extra.clips.is_empty() {
                extra.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
                let at = p.tracks.iter().rposition(|t| t.kind != TrackKind::Audio).map_or(0, |i| i + 1);
                p.tracks.insert(at, extra);
            }
            p.changed = now_ms();
        });
        n
    }
    /// Stays above the list, so that the list keeps its place while the answer is on its way
    pub fn ai_waiting(&mut self, ui: &mut Ui) {
        let Some((_, say)) = &self.ai.busy else { return };
        let stop = ui.horizontal(|ui| { ui.spinner(); ui.label(say); ui.small_button(t("Stop")).clicked() }).inner;
        if stop { self.stop_ai(); }
        ui.separator();
    }
    pub fn ai_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(t("AI")).size(17.0));
        head(ui, t("OpenRouter key"));
        self.key_box(ui);
        if self.settings.key.is_empty() { return; }
        let mut m = HELPERS.iter().position(|m| m.0 == self.settings.helper).unwrap_or(0);
        let names: Vec<(usize, &str)> = HELPERS.iter().enumerate().map(|(n, m)| (n, m.1)).collect();
        if choice(ui, "helper", t("Model"), &mut m, &names) { self.settings.helper = HELPERS[m].0.into(); let _ = self.settings.save(); }
        dim(ui, t(match m { 1 => "Understands best, costs more.", 4 => "Free, but the provider may keep what it is sent.", _ => "Good and cheap." }));
        dim(ui, t("Only the text of the captions is sent, never the video or its sound."));
        ui.separator();
        if !self.p.clips().any(|c| c.caption) {
            ui.label(t("These helpers read the captions, and this project has none yet."));
            if main_button(ui, i::CAPTIONS, t("Make captions"), true).clicked() { self.tab = Tab::Captions; }
            return;
        }
        let mut go = None;
        if self.ai.busy.is_some() { ui.disable(); }
        head(ui, t("Translate the captions"));
        let mut to = self.ai.to.unwrap_or(if turkish() { 0 } else { 1 });
        let list: Vec<(usize, &str)> = LANGUAGES.iter().enumerate().map(|(n, l)| (n, l.0)).collect();
        if choice(ui, "into", t("Into"), &mut to, &list) { self.ai.to = Some(to); }
        switch(ui, t("Keep the original above"), &mut self.ai.both);
        if ui.button(icon_text(i::LANGUAGES, t("Translate"))).clicked() { go = Some(Task::Translate(LANGUAGES[to].1.into())); }
        head(ui, t("Correct the captions"));
        dim(ui, t("Spelling, punctuation and misheard words."));
        if ui.button(icon_text(i::CAPTIONS, t("Correct"))).clicked() { go = Some(Task::Correct); }
        head(ui, t("Best moments"));
        dim(ui, t("Marks parts on the timeline that work as short videos."));
        if ui.button(icon_text(i::FLAG, t("Find them"))).clicked() { go = Some(Task::Moments); }
        let here = self.p.id.clone();
        if let Some((_, l)) = self.ai.moments.as_ref().filter(|m| m.0 == here) {
            let mut at = None;
            for m in l { if ui.add(Button::new(format!("{} – {}  {}", short(m.from), short(m.to), m.name)).wrap().fill(Color32::TRANSPARENT)).clicked() { at = Some(m.from); } }
            if let Some(at) = at { self.seek(at + 0.01); }
        }
        head(ui, t("Texts for publishing"));
        dim(ui, t("Titles, a description and tags."));
        if ui.button(icon_text(i::TYPE, t("Write them"))).clicked() { go = Some(Task::Publish); }
        if let Some((_, p)) = self.ai.publish.as_ref().filter(|p| p.0 == here) {
            let tags = p.tags.iter().map(|x| format!("#{}", x.replace(' ', ""))).collect::<Vec<_>>().join(" ");
            let mut copy = None;
            for x in p.titles.iter().chain([&p.description, &tags]).filter(|x| !x.is_empty()) {
                ui.horizontal_top(|ui| { if tool(ui, i::COPY, t("Copy"), false).clicked() { copy = Some(x.clone()); } ui.add(Label::new(x).wrap()); });
            }
            if let Some(c) = copy { ui.ctx().copy_text(c); self.toast(t("Copied"), false); }
        }
        if let Some(x) = go { self.start_ai(x); }
    }
}

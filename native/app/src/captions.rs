//! Automatic captions, on this computer or with the user's own OpenRouter key, and caption files.
use crate::{app::*, fetch, icons as i, theme::*, tr::*};
use egui::*;
#[allow(unused_imports)]
use egui::{Align, Key};
#[allow(unused_imports)]
use vidiem_core::model::{Area, Id, Shadow, Shape, TextStyle};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use vidiem_core::{captions::*, model::*, words::*, ready::TITLES};

const PLACE: &str = "https://openrouter.ai/api/v1/audio/transcriptions";
const MODELS: [&str; 3] = ["openai/whisper-large-v3-turbo", "openai/whisper-large-v3", "openai/whisper-1"];
const SPEECH: [(&str, &str); 15] = [("", "Detect by itself"), ("tr", "Türkçe"), ("en", "English"), ("de", "Deutsch"), ("fr", "Français"), ("es", "Español"), ("it", "Italiano"), ("ar", "العربية"), ("ru", "Русский"), ("az", "Azərbaycanca"), ("nl", "Nederlands"), ("pt", "Português"), ("ja", "日本語"), ("ko", "한국어"), ("zh", "中文")];

pub enum Step { Part(usize, usize), Heard(f64), Loaded(f64), Ready, Done(Id, Vec<Cue>, Option<f64>), Failed(String) }
#[derive(Default)]
pub struct State { busy: Option<(Arc<AtomicBool>, String)>, kit: Option<bool>, own: Option<vidiem_engine::hear::Own>, key: String, find: String, put: String }

fn ask(key: &str, body: &serde_json::Value) -> Result<ReadAnswerOk, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(std::time::Duration::from_secs(180))).build().into();
    let mut r = agent.post(PLACE).header("Authorization", &format!("Bearer {key}")).send_json(body).map_err(|e| tf("OpenRouter did not answer: {0}", e))?;
    let status = r.status().as_u16();
    let v: serde_json::Value = r.body_mut().read_json().unwrap_or(serde_json::Value::Null);
    read_answer(status, &v).map_err(|e| match e.reason() {
        ReadAnswerErrorReason::Key => t("The OpenRouter key is missing or wrong").to_string(),
        ReadAnswerErrorReason::Credit => t("There is not enough credit on the OpenRouter account").into(),
        ReadAnswerErrorReason::Limit => t("Too many requests. Try again in a minute.").into(),
        ReadAnswerErrorReason::Format => t("This model cannot do captions").into(),
        ReadAnswerErrorReason::Server => tf("OpenRouter did not answer: {0}", e.message()),
    })
}

impl App {
    pub fn stop_captions(&mut self) { if let Some((stop, _)) = self.captions.busy.take() { stop.store(true, Relaxed); } }
    fn start_captions(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        self.captions.busy = Some((stop.clone(), t("Listening to the project…").into()));
        let (p, s) = (self.p.clone(), self.settings.clone());
        let own = self.captions.own.clone().filter(|_| s.listen == "own");
        self.post.run(move |post| {
            let r = (|| -> Result<(Vec<Cue>, Option<f64>), String> {
                let mut q = (*p).clone();
                // Music would only disturb
                for c in q.tracks.iter_mut().flat_map(|t| &mut t.clips) { if c.duck.is_some() { c.muted = true; } }
                let kit = if s.online { None } else { vidiem_engine::hear::kit() };
                let sound = vidiem_engine::sound::Mixer::default().speech(&q, 0.0, q.duration());
                if let Some(kit) = kit {
                    post.say(Say::Captions(Step::Heard(0.0)));
                    let heard = |x| post.say(Say::Captions(Step::Heard(x)));
                    let (words, _) = match &own {
                        Some(o) => vidiem_engine::hear::words_own(&kit, o, &s.speech, &sound, &stop, heard),
                        None => vidiem_engine::hear::words(&kit, &fetch::place(fetch::model(&s.listen)), &s.speech, &sound, &stop, heard),
                    }.map_err(|e| tf("The speech could not be recognised: {0}", e))?;
                    if words.is_empty() { return Err(t("No speech was found").into()); }
                    let r = TranscriptResult { text: String::new(), segments: None, words: Some(words) };
                    return Ok((make_cues(&r, 0.0, &CueOptions { max_chars: 42, max_seconds: 5.0, duration: q.duration() }), None));
                }
                let parts = chunk_plan(&sound, 16000.0, 300.0);
                if parts.is_empty() { return Err(t("No speech was found").into()); }
                let (mut cues, mut cost) = (vec![], None);
                for (n, c) in parts.iter().enumerate() {
                    if stop.load(Relaxed) { return Err(String::new()); }
                    post.say(Say::Captions(Step::Part(n + 1, parts.len())));
                    let wav = wav_file({ let to = ((c.to * 16000.0) as usize).min(sound.len()); &sound[((c.from * 16000.0) as usize).min(to)..to] }, 16000.0);
                    let a = ask(&s.key, &request_body(&to_base64(&wav), &s.model, (!s.speech.is_empty()).then_some(s.speech.as_str())))?;
                    if let Some(k) = a.cost { *cost.get_or_insert(0.0) += k; }
                    cues.extend(make_cues(&a.result, c.from, &CueOptions { max_chars: 42, max_seconds: 5.0, duration: c.to - c.from }));
                }
                Ok((cues, cost))
            })();
            if stop.load(Relaxed) { return; }
            post.say(Say::Captions(match r { Ok((c, k)) => Step::Done(p.id.clone(), c, k), Err(e) => Step::Failed(e) }));
        });
    }
    fn load_model(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        self.captions.busy = Some((stop.clone(), tf("Downloading: {0}", "0%")));
        let m = fetch::model(&self.settings.listen);
        self.post.run(move |post| {
            let mut told = 0;
            let r = fetch::get(m, &stop, |x| { let n = (x * 100.0) as u32; if n != told { told = n; post.say(Say::Captions(Step::Loaded(x))); } });
            if !stop.load(Relaxed) { post.say(Say::Captions(match r { Ok(()) => Step::Ready, Err(e) => Step::Failed(e) })); }
        });
    }
    pub fn captions_step(&mut self, s: Step) {
        match s {
            Step::Part(a, b) => if let Some(x) = &mut self.captions.busy { x.1 = tf("Part {0}", format!("{a} / {b}")); },
            Step::Heard(x) => if let Some(b) = &mut self.captions.busy { b.1 = tf("Recognising the speech: {0}", format!("{:.0}%", x * 100.0)); },
            Step::Loaded(x) => if let Some(b) = &mut self.captions.busy { b.1 = tf("Downloading: {0}", format!("{:.0}%", x * 100.0)); },
            Step::Ready => { self.captions.busy = None; self.toast(t("The speech model is ready."), false); }
            Step::Failed(e) => { self.captions.busy = None; if !e.is_empty() { self.toast(e, true); } }
            Step::Done(id, cues, cost) => { self.captions.busy = None; if id == self.p.id { let n = cues.len(); self.add_cues(cues); let mut m = tf("{0} captions were made.", n); if let Some(c) = cost { m += &format!(" (${c:.4})"); } self.toast(m, false); } }
        }
    }
    pub fn add_cues(&mut self, cues: Vec<Cue>) {
        // Before anything old is taken away: one that is too short to be seen does not count
        if !cues.iter().any(|q| q.end - round(q.start) >= 0.05) { self.toast(t("No captions were found in this file"), true); return; }
        // New captions look like the ones that are there
        let old = self.p.clips().find(|c| c.caption).cloned();
        let style = old.as_ref().and_then(|c| c.text.clone()).unwrap_or(TextStyle { size: 0.055, bold: true, outline: Some(Outline { colour: "#000000".into(), width: 0.06 }), max_width: 0.84, ..Default::default() });
        let place = old.as_ref().map_or(Transform { y: 0.36, ..Default::default() }, |c| c.transform);
        self.edit(None, |p| {
            let gone: Vec<Id> = p.clips().filter(|c| c.caption).map(|c| c.id.clone()).collect();
            if !gone.is_empty() { p.delete(&gone); }
            let mut tr = Track::new(TrackKind::Text);
            let mut end = 0.0;
            for q in &cues {
                let a = round(q.start.max(end));
                if q.end - a < 0.05 { continue; }
                let mut c = Clip::new(ClipKind::Text, None);
                (c.start, c.duration, c.caption, c.transform, c.words) = (a, round(q.end - a), true, place, cue_words(q));
                c.text = Some(TextStyle { content: q.text.clone(), ..style.clone() });
                settle(&mut c);
                end = c.end();
                tr.clips.push(c);
            }
            let at = p.tracks.iter().rposition(|t| t.kind != TrackKind::Audio).map_or(0, |i| i + 1);
            p.tracks.insert(at, tr);
            p.changed = now_ms();
        });
    }
    /// Cards in which the words move while the mouse is over them
    fn caption_looks(&mut self, ui: &mut Ui) {
        ui.scope(|ui| { ui.set_width(ui.available_width() - 8.0); crate::bin::grid(ui, CAPTIONS, 84.0, |ui, r, a, k| {
            crate::bin::plate(ui, r, &a, false);
            let q = Rect::from_min_max(r.min + vec2(1.0, 1.0), pos2(r.right() - 1.0, r.bottom() - 22.0));
            ui.painter().rect_filled(q, 6.0, Color32::from_rgb(0x3a, 0x44, 0x50));
            // In steps, so that every picture is drawn only once
            const STEPS: usize = 48;
            let n = if a.hovered() { ui.ctx().request_repaint(); (ui.input(|i| i.time) * 20.0) as usize % STEPS } else { 14 };
            let id = egui::Id::new(("moving", k.id, n, turkish()));
            let pic: TextureHandle = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_else(|| {
                let (s, _) = (k.make)();
                let few = s.at_once == 1;
                let mut s = TextStyle { content: t("Every word moves").into(), size: if few { 0.3 } else { 0.17 }, max_width: 0.8, ..s };
                let w = fit_words(&s.content, &[], 2.2);
                let p = part(&s, &w, n as f64 / 20.0);
                s.content = p.text;
                let g = vidiem_engine::text::title(&s, 380.0, 216.0, 1.0, vidiem_engine::text::Moment { letters: usize::MAX, said: p.said, step: p.step as f32 });
                let h = ui.ctx().load_texture("moving", ColorImage::from_rgba_premultiplied([g.width as usize, g.height as usize], &g.data), TextureOptions::LINEAR);
                ui.ctx().data_mut(|d| d.insert_temp(id, h.clone()));
                h
            });
            let z = q.width() / 380.0;
            ui.painter().with_clip_rect(q.intersect(ui.clip_rect())).image(pic.id(), Rect::from_center_size(q.center(), pic.size_vec2() * z), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            crate::bin::caption(ui, r, pick(k.name, k.turkish));
            a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, pick(k.name, k.turkish)));
            if a.clicked() { let (s, y) = (k.make)(); self.edit(None, |p| { for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.caption) { dress(c, &s, Some(y)); } p.changed = now_ms(); }); }
        }, |k| k.id.into()); });
    }
    pub fn caption_panel(&mut self, ui: &mut Ui) {
        ui.heading(t("Captions"));
        head(ui, t("Automatic"));
        if let Some((stop, say)) = &self.captions.busy {
            ui.horizontal(|ui| { ui.spinner(); ui.label(say); });
            if *say == tf("Recognising the speech: {0}", "0%") { dim(ui, t("The first time takes a little longer.")); }
            if ui.button(t("Stop")).clicked() { stop.store(true, Relaxed); self.captions.busy = None; }
        } else {
            if self.captions.kit.is_none() {
                self.captions.own = vidiem_engine::hear::own();
                // What is there already comes first, as long as nothing else was downloaded
                let l = &mut self.settings.listen;
                if self.captions.own.is_none() { if l == "own" { *l = "turbo".into(); } }
                else if l != "own" && !fetch::here(fetch::model(l)) { *l = "own".into(); }
            }
            let mut s = self.settings.clone();
            let kit = self.captions.kit.get_or_insert_with(|| vidiem_engine::hear::kit().is_some());
            if *kit { choice(ui, "where", t("Where"), &mut s.online, &[(false, t("On this computer")), (true, "OpenRouter")]); } else { s.online = true; }
            let mut l = SPEECH.iter().position(|x| x.0 == s.speech).unwrap_or(0);
            let list: Vec<(usize, &str)> = SPEECH.iter().enumerate().map(|(n, x)| (n, t(x.1))).collect();
            if choice(ui, "speech", t("Spoken language"), &mut l, &list) { s.speech = SPEECH[l].0.into(); }
            if !s.online {
                let mine = self.captions.own.as_ref().map(|_| t("Your own Whisper"));
                let mut list = vec![("turbo", t("Best (0.6 GB)")), ("small", t("Small (0.2 GB), more mistakes"))];
                if let Some(m) = mine { list.insert(0, ("own", m)); }
                let mut m = list.iter().position(|m| m.0 == s.listen).unwrap_or(0);
                let names: Vec<(usize, &str)> = list.iter().enumerate().map(|(n, x)| (n, x.1)).collect();
                if choice(ui, "listen", t("Model"), &mut m, &names) { s.listen = list[m].0.into(); }
            } else if !s.key.is_empty() {
                let mut m = MODELS.iter().position(|m| *m == s.model).unwrap_or(0);
                if choice(ui, "model", t("Model"), &mut m, &[(0, "Whisper v3 Turbo"), (1, "Whisper v3"), (2, "Whisper 1")]) { s.model = MODELS[m].into(); }
            }
            if s.model != self.settings.model || s.speech != self.settings.speech || s.listen != self.settings.listen || (*kit && s.online != self.settings.online) { self.settings = s.clone(); let _ = self.settings.save(); }
            if !s.online {
                let m = fetch::model(&s.listen);
                let own = s.listen == "own";
                if own || fetch::here(m) {
                    if main_button(ui, i::CAPTIONS, t("Make captions"), true).clicked() && self.p.duration() > 0.0 { self.start_captions(); }
                    dim(ui, t("Works without the internet. The sound never leaves this computer."));
                    if let Some(o) = self.captions.own.as_ref().filter(|_| own) { dim(ui, &format!("faster-whisper {}", o.name)); }
                    if !own && ui.small_button(t("Delete the speech model")).clicked() { if let Err(e) = fetch::remove(m) { self.toast(e.to_string(), true); } }
                } else {
                    if main_button(ui, i::CAPTIONS, t("Download the speech model"), true).clicked() { self.load_model(); }
                    dim(ui, t("Needed only once, from huggingface.co. After that it works without the internet, and the sound never leaves this computer."));
                }
            } else if s.key.is_empty() {
                dim(ui, t("The sound is sent to OpenRouter with your own key. Videos and pictures are not sent."));
                ui.add(TextEdit::singleline(&mut self.captions.key).password(true).hint_text(t("OpenRouter key")).desired_width(f32::INFINITY));
                dim(ui, t("It is kept on this computer in a file that only you can read. You pay OpenRouter for what you use."));
                if ui.add_enabled(self.captions.key.trim().len() > 10, Button::new(t("Save the key"))).clicked() { self.settings.key = std::mem::take(&mut self.captions.key).trim().into(); if let Err(e) = self.settings.save() { self.toast(e.to_string(), true); } }
            } else {
                if main_button(ui, i::CAPTIONS, t("Make captions"), true).clicked() && self.p.duration() > 0.0 { self.start_captions(); }
                dim(ui, t("The sound is sent to OpenRouter with your own key. Videos and pictures are not sent."));
                if ui.small_button(t("Forget the key")).clicked() { self.settings.key.clear(); let _ = self.settings.save(); }
            }
        }
        ui.separator();
        head(ui, t("Caption files"));
        ui.horizontal(|ui| {
            if ui.button(t("Open SRT or VTT")).clicked() { self.post.run(|post| if let Some(f) = rfd::FileDialog::new().add_filter("SRT, VTT", &["srt", "vtt", "SRT", "VTT"]).pick_file() { match std::fs::read(&f) { Ok(b) => post.say(Say::Subtitles(parse_subtitles(&String::from_utf8_lossy(&b)))), Err(e) => post.say(Say::Bad(e.to_string())) } }); }
            let has = self.p.clips().any(|c| c.caption);
            if ui.add_enabled(has, Button::new(t("Save SRT"))).clicked() {
                let cues: Vec<Cue> = self.p.clips().filter(|c| c.caption).map(|c| Cue { start: c.start, end: c.end(), text: c.text.as_ref().map_or(String::new(), |t| t.content.clone()), words: None }).collect();
                let name = self.p.name.clone();
                self.post.run(move |post| if let Some(f) = rfd::FileDialog::new().set_file_name(format!("{name}.srt")).add_filter("SRT", &["srt"]).add_filter("VTT", &["vtt"]).save_file() { let v = if f.extension().is_some_and(|e| e == "vtt") { to_vtt(&cues) } else { to_srt(&cues) }; post.say(match std::fs::write(&f, v) { Ok(()) => Say::Done(t("Saved").into()), Err(e) => Say::Bad(e.to_string()) }); });
            }
        });
        let list: Vec<(Id, f64, String)> = self.p.clips().filter(|c| c.caption).map(|c| (c.id.clone(), c.start, c.text.as_ref().map_or(String::new(), |t| t.content.clone()))).collect();
        if list.is_empty() { return; }
        ui.separator();
        head(ui, t("Moving captions"));
        self.caption_looks(ui);
        head(ui, t("Look of all captions"));
        ui.horizontal_wrapped(|ui| for k in TITLES.iter().take(14) {
            if ui.small_button(pick(k.name, k.turkish)).clicked() {
                let (s, ..) = (k.make)();
                self.edit(None, |p| { for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.caption) { if let Some(x) = &mut c.text { *x = TextStyle { content: std::mem::take(&mut x.content), size: s.size.min(0.065), max_width: 0.84, ..s.clone() }; } } p.changed = now_ms(); });
            }
        });
        let word = self.p.clips().filter(|c| c.caption).any(|c| c.text.as_ref().is_some_and(|t| t.highlight.is_some()));
        let mut on = word;
        if switch(ui, t("Colour the spoken word"), &mut on).changed() { self.edit(None, |p| { for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.caption) { if let Some(x) = &mut c.text { x.highlight = on.then(|| "#f2a33a".into()); } settle(c); } p.changed = now_ms(); }); }
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 90.0) / 2.0;
            ui.add(TextEdit::singleline(&mut self.captions.find).hint_text(t("Find")).desired_width(w));
            ui.add(TextEdit::singleline(&mut self.captions.put).hint_text(t("Replace with")).desired_width(w));
            if ui.add_enabled(!self.captions.find.is_empty(), Button::new(t("Replace"))).clicked() { let (a, b) = (self.captions.find.clone(), self.captions.put.clone()); self.edit(None, |p| { for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.caption) { if let Some(x) = &c.text && x.content.contains(&a) { let n = x.content.replace(&a, &b); retext(c, &n); } } p.changed = now_ms(); }); }
        });
        let now = self.time();
        for (id, at, mut text) in list {
            let on = self.p.clip(&id).is_some_and(|c| c.start <= now && c.end() > now);
            ui.horizontal(|ui| {
                if ui.add(Label::new(RichText::new(short(at)).monospace().size(11.0).color(if on { AMBER } else { DIM })).sense(Sense::click())).clicked() { self.seek(at + 0.01); self.sel = vec![id.clone()]; }
                let a = ui.add(TextEdit::multiline(&mut text).desired_rows(1).desired_width(ui.available_width()));
                if a.changed() { self.edit(Some(&format!("caption {id}")), |p| p.update(std::slice::from_ref(&id), |c| retext(c, &text))); }
                if a.lost_focus() { self.stop_run(); }
            });
        }
    }
}

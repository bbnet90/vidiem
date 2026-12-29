//! The panel on the left: files, sound, texts, captions, transitions, filters, effects and shapes.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
#[allow(unused_imports)]
use egui::{Align, Key};
#[allow(unused_imports)]
use vidiem_core::model::{Area, Id, Shadow, Shape, TextStyle};
use vidiem_core::{looks::*, model::*, ready::TITLES};

pub const TABS: [(Tab, &str, &str); 9] = [(Tab::Media, i::FILM, "Media"), (Tab::Audio, i::MUSIC, "Audio"), (Tab::Text, i::TYPE, "Text"), (Tab::Captions, i::CAPTIONS, "Captions"), (Tab::Ai, i::WAND_SPARKLES, "AI"), (Tab::Transitions, i::BLEND, "Transitions"), (Tab::Looks, i::PALETTE, "Filters"), (Tab::Effects, i::SPARKLES, "Effects"), (Tab::Shapes, i::SHAPES, "Shapes")];
const CELL: f32 = 104.0;

/// Cards that fill the width evenly
pub fn grid<T>(ui: &mut Ui, list: &[T], tall: f32, mut card: impl FnMut(&mut Ui, Rect, Response, &T), id: impl Fn(&T) -> String) {
    let w = ui.available_width();
    let n = ((w + 8.0) / (CELL + 8.0)).floor().max(1.0) as usize;
    let cell = (w - 8.0 * (n as f32 - 1.0)) / n as f32;
    for line in list.chunks(n) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for x in line {
                let (r, _) = ui.allocate_exact_size(vec2(cell, tall), Sense::hover());
                let a = ui.interact(r, ui.id().with(id(x)), Sense::click_and_drag());
                if ui.is_rect_visible(r) { card(ui, r, a, x); }
            }
        });
    }
}
pub fn plate(ui: &Ui, r: Rect, a: &Response, on: bool) { ui.painter().rect(r, 7.0, RAISED, Stroke::new(if on || a.has_focus() { 1.5 } else { 1.0 }, if on || a.has_focus() { AMBER } else if a.hovered() { DIM } else { LINE }), StrokeKind::Inside); }
pub fn caption(ui: &Ui, r: Rect, name: &str) { ui.painter().with_clip_rect(r.shrink2(vec2(6.0, 0.0)).intersect(ui.clip_rect())).text(pos2(r.left() + 7.0, r.bottom() - 11.0), Align2::LEFT_CENTER, name, FontId::proportional(11.5), TEXT); }

impl App {
    pub fn show_tab(&mut self, tab: Tab) { self.tab = tab; self.search.clear(); }
    pub fn bin(&mut self, ui: &mut Ui) {
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, Sense::hover());
        let rail = Rect::from_min_size(all.min, vec2(78.0, all.height()));
        ui.scope_builder(UiBuilder::new().max_rect(rail), |ui| ScrollArea::vertical().id_salt("rail").scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(6.0);
            for (n, (tab, icon, name)) in TABS.into_iter().enumerate() {
                let (r, a) = ui.allocate_exact_size(vec2(78.0, 49.0), Sense::click());
                let on = self.tab == tab;
                let q = r.shrink2(vec2(5.0, 0.0));
                ui.painter().rect(q, 7.0, if on { RAISED } else if a.hovered() { HOVER } else { Color32::TRANSPARENT }, if a.has_focus() { Stroke::new(1.5, AMBER) } else { Stroke::NONE }, StrokeKind::Inside);
                let c = if on { AMBER } else { TEXT };
                ui.painter().text(q.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, icon, icon_font(18.0), c);
                ui.painter().text(q.center() + vec2(0.0, 13.0), Align2::CENTER_CENTER, t(name), FontId::proportional(11.0), c);
                a.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, t(name)));
                if a.on_hover_text(format!("{} (Ctrl+{})", t(name), n + 1)).clicked() { self.show_tab(tab); }
            }
        }));
        ui.painter().vline(rail.right(), all.y_range(), Stroke::new(1.0, LINE));
        let body = Rect::from_min_max(pos2(rail.right() + 12.0, all.top() + 10.0), all.max - vec2(6.0, 0.0));
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            match self.tab {
                Tab::Media | Tab::Audio => self.media(ui, self.tab == Tab::Audio),
                Tab::Text => self.texts(ui),
                Tab::Captions => { ScrollArea::vertical().auto_shrink(false).show(ui, |ui| { ui.set_width(ui.available_width() - 8.0); self.caption_panel(ui); }); }
                Tab::Ai => { self.ai_waiting(ui); ScrollArea::vertical().id_salt("ai").auto_shrink(false).show(ui, |ui| { ui.set_width(ui.available_width() - 8.0); self.ai_panel(ui); }); }
                Tab::Transitions => self.transitions(ui),
                Tab::Looks => self.looks(ui),
                Tab::Effects => self.effects(ui),
                Tab::Shapes => self.shapes(ui),
            }
        });
    }
    fn media(&mut self, ui: &mut Ui, sound: bool) {
        ui.scope(|ui| { ui.set_width(ui.available_width() - 8.0); if main_button(ui, i::PLUS, t(if sound { "Import music and sounds" } else { "Import videos and photos" }), true).clicked() { self.pick_media(sound); } });
        ui.add_space(4.0);
        let mut list: Vec<Source> = self.p.sources.iter().filter(|s| (s.kind == SourceKind::Audio) == sound).cloned().collect();
        if list.len() > 1 {
            ui.horizontal(|ui| {
                let w = ui.available_width() - 130.0;
                ui.add_sized(vec2(w, 26.0), TextEdit::singleline(&mut self.search).hint_text(t("Search")));
                let mut o = self.settings.order;
                let list = [(0, t("As added")), (1, t("Name")), (2, t("Length"))];
                ComboBox::from_id_salt("order").width(112.0).selected_text(list[o.min(2) as usize].1).show_ui(ui, |ui| for (k, n) in list { ui.selectable_value(&mut o, k, n); });
                if o != self.settings.order { self.settings.order = o; let _ = self.settings.save(); }
            });
            let find = self.search.to_lowercase();
            list.retain(|s| s.name.to_lowercase().contains(&find));
            match self.settings.order { 1 => list.sort_by_cached_key(|s| s.name.to_lowercase()), 2 => list.sort_by(|a, b| b.duration.total_cmp(&a.duration)), _ => {} }
            if list.is_empty() { dim(ui, t("Nothing was found.")); return; }
        }
        if list.is_empty() { ui.add_space(20.0); ui.vertical_centered(|ui| { ui.label(RichText::new(if sound { i::MUSIC } else { i::FILM }).font(icon_font(34.0)).color(LINE)); dim(ui, t("Click an imported file to put it at the line, or drag it to the timeline.")); }); return; }
        let used: std::collections::HashSet<Id> = self.p.clips().filter_map(|c| c.source.clone()).collect();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            let mut ask: Option<(Id, u8)> = None;
            grid(ui, &list, if sound { 62.0 } else { 88.0 }, |ui, r, a, s| {
                plate(ui, r, &a, false);
                let gone = self.missing(s);
                let q = Rect::from_min_max(r.min + vec2(1.0, 1.0), pos2(r.right() - 1.0, r.bottom() - 22.0));
                if s.kind == SourceKind::Audio {
                    if let Some(w) = self.waves.get(s, ui.ctx()) { let n = (q.width() / 3.0) as usize; for k in 0..n { let (x, y) = (k * w.len() / n, ((k + 1) * w.len() / n).max(k * w.len() / n + 1)); let v = w.get(x..y.min(w.len())).and_then(|v| v.iter().max()).copied().unwrap_or(0) as f32 / 255.0; ui.painter().vline(q.left() + 3.0 + k as f32 * 3.0, q.center().y - v * 15.0 - 0.5..=q.center().y + v * 15.0 + 0.5, Stroke::new(1.6, Color32::from_rgb(0x86, 0xd6, 0xb8))); } }
                } else if let Some(k) = self.thumbs.get(s, (s.duration * 0.1).min(8.0), 1.0) {
                    let (w, h) = (k.size()[0] as f32, k.size()[1] as f32);
                    // Fills the card, the rest is cut off
                    let z = (q.width() / w).max(q.height() / h);
                    let (u, v) = (q.width() / w / z / 2.0, q.height() / h / z / 2.0);
                    ui.painter().image(k.id(), q, Rect::from_min_max(pos2(0.5 - u, 0.5 - v), pos2(0.5 + u, 0.5 + v)), Color32::WHITE);
                }
                if s.duration > 0.0 { let g = ui.painter().layout_no_wrap(short(s.duration), FontId::proportional(10.5), TEXT); let b = Rect::from_min_size(q.right_bottom() - g.size() - vec2(9.0, 6.0), g.size() + vec2(6.0, 3.0)); ui.painter().rect_filled(b, 3.0, Color32::from_black_alpha(190)); ui.painter().galley(b.min + vec2(3.0, 1.5), g, TEXT); }
                if used.contains(&s.id) { ui.painter().circle_filled(q.left_top() + vec2(9.0, 9.0), 7.5, AMBER); ui.painter().text(q.left_top() + vec2(9.0, 9.0), Align2::CENTER_CENTER, i::CHECK, icon_font(10.0), INK); }
                if gone { ui.painter().rect_filled(q, 6.0, Color32::from_black_alpha(170)); ui.painter().text(q.center(), Align2::CENTER_CENTER, t("Missing"), FontId::proportional(12.0), RED); }
                caption(ui, r, &s.name);
                a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &s.name));
                if a.drag_started() { self.view.drop = Some(s.id.clone()); }
                if a.dragged() && let Some(p) = ui.input(|i| i.pointer.latest_pos()) { let o = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, egui::Id::new("carried"))); let b = Rect::from_min_size(p + vec2(10.0, 8.0), vec2(120.0, 26.0)); o.rect(b, 6.0, RAISED, Stroke::new(1.0, AMBER), StrokeKind::Inside); o.with_clip_rect(b.shrink(6.0)).text(b.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, &s.name, FontId::proportional(11.5), TEXT); ui.ctx().set_cursor_icon(CursorIcon::Grabbing); }
                let clicked = a.clicked();
                a.context_menu(|ui| {
                    if ui.button(t("Choose the file again")).clicked() { ask = Some((s.id.clone(), 1)); ui.close(); }
                    if ui.button(t("Remove from the project")).clicked() { ask = Some((s.id.clone(), 2)); ui.close(); }
                });
                if clicked { ask = Some((s.id.clone(), if gone { 1 } else { 0 })); }
                a.on_hover_text(format!("{}\n{}", s.path, if s.width > 0 { format!("{} × {}{}", s.width, s.height, if s.fps > 0.0 { format!(", {:.2} fps", s.fps) } else { String::new() }) } else { short(s.duration) }));
            }, |s| s.id.clone());
            match ask {
                Some((id, 0)) => { let at = self.time(); let at = if self.p.source(&id).is_some_and(|s| s.kind != SourceKind::Audio) && at <= 0.0 { self.p.tracks.iter().filter(|t| t.kind == TrackKind::Main).filter_map(|t| t.clips.last()).map(Clip::end).fold(0.0, f64::max) } else { at }; self.place(&id, at, None); }
                Some((id, 1)) => self.post.run(move |post| if let Some(f) = rfd::FileDialog::new().set_title(t("Choose the file again")).pick_file() { post.say(Say::Relink(id, f)); }),
                Some((id, _)) => { let ids: Vec<Id> = self.p.clips().filter(|c| c.source.as_ref() == Some(&id)).map(|c| c.id.clone()).collect(); self.edit(None, |p| { if !ids.is_empty() { p.delete(&ids); } p.sources.retain(|s| s.id != id); p.changed = now_ms(); }); }
                None => {}
            }
        });
    }
    fn texts(&mut self, ui: &mut Ui) {
        ui.scope(|ui| { ui.set_width(ui.available_width() - 8.0); if main_button(ui, i::PLUS, t("Add text"), true).clicked() { self.add_text(TITLES[0].make); } });
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            self.own(ui, true);
            head(ui, t("Ready texts"));
            grid(ui, TITLES, 84.0, |ui, r, a, k| {
                plate(ui, r, &a, false);
                let q = Rect::from_min_max(r.min + vec2(1.0, 1.0), pos2(r.right() - 1.0, r.bottom() - 22.0));
                ui.painter().rect_filled(q, 6.0, Color32::from_rgb(0x3a, 0x44, 0x50));
                let id = egui::Id::new(("title", k.id));
                let pic: Option<TextureHandle> = ui.ctx().data(|d| d.get_temp(id));
                let pic = pic.unwrap_or_else(|| {
                    let (style, ..) = (k.make)();
                    let size = 0.26 / style.content.lines().count().max(1) as f32;
                    let s = TextStyle { size, max_width: 3.0, ..style };
                    let g = vidiem_engine::text::title(&s, 560.0, 315.0, 1.0, vidiem_engine::text::Moment { letters: usize::MAX, said: 1, step: 1.0 });
                    let t = ui.ctx().load_texture("title", ColorImage::from_rgba_premultiplied([g.width as usize, g.height as usize], &g.data), TextureOptions::LINEAR);
                    ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
                    t
                });
                let s = pic.size_vec2();
                let z = (q.width() * 0.9 / s.x).min(q.height() * 0.85 / s.y).min(0.8);
                ui.painter().image(pic.id(), Rect::from_center_size(q.center(), s * z), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                caption(ui, r, pick(k.name, k.turkish));
                a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, pick(k.name, k.turkish)));
                if a.clicked() { self.add_text(k.make); }
            }, |k| k.id.into());
        });
    }
    fn transitions(&mut self, ui: &mut Ui) {
        ui.heading(t("Transitions"));
        dim(ui, t("Choose a clip that touches the one before it, then a transition."));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            let at = self.chosen().and_then(|c| c.transition).map(|t| t.name);
            grid(ui, TRANSITIONS, 84.0, |ui, r, a, (name, en, tr)| {
                plate(ui, r, &a, at == Some(*name));
                let q = Rect::from_min_max(r.min + vec2(4.0, 4.0), pos2(r.right() - 4.0, r.bottom() - 23.0));
                let t = if a.hovered() { ui.ctx().request_repaint(); ((ui.input(|i| i.time) * 0.8) % 1.0) as f32 } else { 0.45 };
                sample(ui.painter(), q, *name, t);
                caption(ui, r, pick(en, tr));
                a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, pick(en, tr)));
                if a.clicked() { self.use_transition(*name); }
            }, |x| x.1.into());
        });
    }
    /// Looks (or text styles) of the user's own
    fn own(&mut self, ui: &mut Ui, text: bool) {
        head(ui, t("My own"));
        let fits = |c: &Clip| (c.kind == ClipKind::Text) == text && c.seen();
        let from = self.chosen().filter(|c| fits(c)).cloned();
        let mut gone = None;
        let mut use_it = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            if ui.add_enabled(from.is_some(), Button::new(icon_text(i::PLUS, t("Keep this one")))).on_hover_text(t("Keeps the look of the chosen clip for later and for other projects")).on_disabled_hover_text(t("Choose a clip first")).clicked() && let Some(c) = from {
                let n = (1..).find(|n| !self.mine.iter().any(|m| m.name == tf("Look {0}", n))).unwrap_or(1);
                self.mine.push(crate::files::Mine { name: tf("Look {0}", n), clip: Clip { source: None, keys: Default::default(), words: vec![], ..c } });
                self.save_mine();
            }
            for (n, m) in self.mine.iter_mut().enumerate().filter(|(_, m)| (m.clip.kind == ClipKind::Text) == text) {
                let a = ui.button(&m.name).on_hover_text(t("Right-click to rename or delete"));
                if a.clicked() { use_it = Some(m.clip.clone()); }
                a.context_menu(|ui| {
                    ui.add(TextEdit::singleline(&mut m.name).char_limit(40).desired_width(150.0));
                    if ui.button(t("Done")).clicked() { gone = Some(None); ui.close(); }
                    if ui.button(t("Delete")).clicked() { gone = Some(Some(n)); ui.close(); }
                });
            }
        });
        if let Some(c) = use_it {
            if self.chosen().is_some_and(fits) { self.wear(&c, false); }
            else if text { self.add(Clip { id: new_id(), group: None, ..c }); }
            else { let mut a = Clip::new(ClipKind::Adjust, None); (a.tone, a.colour, a.filter, a.effects) = (c.tone, c.colour, c.filter, c.effects); self.add(a); }
        }
        if let Some(n) = gone { if let Some(n) = n { self.mine.remove(n); } self.save_mine(); }
    }
    fn save_mine(&mut self) { if let Err(e) = crate::files::keep_mine(&self.mine) { self.toast(format!("{}: {e:#}", t("Cannot save")), true); } }
    /// Filters and effects are shown on a picture of the project itself
    fn sample_pictures(&mut self, ui: &Ui, key: &str, make: impl FnOnce(&mut Clip)) -> Option<TextureHandle> {
        let s = self.p.sources.iter().find(|s| s.kind != SourceKind::Audio).cloned();
        let base = s.as_ref().map_or("none".into(), |s| s.id.clone());
        let id = egui::Id::new(("sample", key, &base));
        if let Some(t) = ui.ctx().data(|d| d.get_temp::<TextureHandle>(id)) { return Some(t); }
        // A few each time, so that the window never stops
        let busy = egui::Id::new("sample-count");
        let frame = ui.ctx().cumulative_frame_nr();
        let (f, n) = ui.ctx().data(|d| d.get_temp::<(u64, u32)>(busy)).unwrap_or((0, 0));
        if f == frame && n >= 3 { ui.ctx().request_repaint(); return None; }
        ui.ctx().data_mut(|d| d.insert_temp(busy, (frame, if f == frame { n + 1 } else { 1 })));
        let hold = egui::Id::new(("sample-raster", &base));
        let raster = match ui.ctx().data(|d| d.get_temp::<std::sync::Arc<vidiem_engine::compositor::Raster>>(hold)) {
            Some(r) => r,
            None => {
                let (w, h, d) = match &s {
                    Some(s) => { let t = self.thumbs.picture(s)?; t }
                    None => { let (w, h) = (192u32, 108u32); let mut d = Vec::with_capacity((w * h * 4) as usize); for y in 0..h { for x in 0..w { let (u, v) = (x as f32 / w as f32, y as f32 / h as f32); let hill = 0.62 + 0.08 * (u * 7.0).sin(); let sun = ((u - 0.7) * 1.78).hypot(v - 0.35) < 0.1; let c = if sun { [255.0, 232.0, 170.0] } else if v > hill { [40.0 + 50.0 * u, 92.0 - 30.0 * v, 74.0] } else { [240.0 - 120.0 * v, 150.0 + 20.0 * v, 110.0 + 120.0 * (1.0 - v)] }; d.extend([c[0] as u8, c[1] as u8, c[2] as u8, 255]); } } (w, h, d) }
                };
                let r = std::sync::Arc::new(vidiem_engine::compositor::Raster { width: w, height: h, size: (w as f32 / h as f32, 1.0), margin: 0.0, data: d });
                ui.ctx().data_mut(|d| d.insert_temp(hold, r.clone()));
                r
            }
        };
        let mut c = Clip::new(ClipKind::Image, None);
        make(&mut c);
        let layer = vidiem_engine::compositor::Layer { picture: Some(vidiem_engine::compositor::Picture::Raster(raster.clone())), clip: std::sync::Arc::new(c), transform: Transform::default(), opacity: 1.0, into: 1.0, out: 1.0, aspect: None, cutout: None, steady: None, between: None };
        let (w, h) = (raster.width & !1, raster.height & !1);
        let t = self.preview.compositor.draw(&[vidiem_engine::compositor::Item::One(layer)], w.max(16), h.max(16), [0.0, 0.0, 0.0, 1.0], 1.3);
        let d = self.preview.compositor.read(&t);
        let k = ui.ctx().load_texture("sample", ColorImage::from_rgba_unmultiplied([t.width as usize, t.height as usize], &d), TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(id, k.clone()));
        Some(k)
    }
    fn sample_card(&mut self, ui: &mut Ui, r: Rect, a: &Response, on: bool, key: &str, name: &str, make: impl FnOnce(&mut Clip)) {
        plate(ui, r, a, on);
        let q = Rect::from_min_max(r.min + vec2(1.0, 1.0), pos2(r.right() - 1.0, r.bottom() - 22.0));
        if let Some(k) = self.sample_pictures(ui, key, make) {
            let (w, h) = (k.size()[0] as f32, k.size()[1] as f32);
            let z = (q.width() / w).max(q.height() / h);
            let (u, v) = (q.width() / w / z / 2.0, q.height() / h / z / 2.0);
            ui.painter().image(k.id(), q, Rect::from_min_max(pos2(0.5 - u, 0.5 - v), pos2(0.5 + u, 0.5 + v)), Color32::WHITE);
        }
        caption(ui, r, name);
        a.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, name));
    }
    fn looks(&mut self, ui: &mut Ui) {
        ui.heading(t("Filters"));
        dim(ui, t("A click puts the filter on the chosen clips. Without a choice it becomes a layer over everything."));
        let now = self.chosen().and_then(|c| c.filter.clone());
        if let Some(f) = &now {
            ui.scope(|ui| { ui.set_width(ui.available_width() - 8.0);
                let mut v = f.strength as f64;
                let r = slide(ui, t("Strength"), &mut v, 0.0..=1.0, 1.0, 100.0, " %");
                let ids = self.sel.clone();
                if r.changed { self.edit(Some("strength"), |p| p.update(&ids, |c| if let Some(f) = &mut c.filter { f.strength = v as f32; })); }
                if r.released { self.stop_run(); }
                if ui.button(t("Remove the filter")).clicked() { self.use_look(""); }
            });
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            self.own(ui, false);
            let mut groups: Vec<&str> = vec![];
            for l in LOOKS { if !groups.contains(&l.group) { groups.push(l.group); } }
            for g in groups {
                head(ui, t(g));
                let list: Vec<&Look> = LOOKS.iter().filter(|l| l.group == g).collect();
                grid(ui, &list, 88.0, |ui, r, a, l| { self.sample_card(ui, r, &a, now.as_ref().is_some_and(|f| f.id == l.id), l.id, pick(l.name, l.turkish), |c| c.filter = Some(Filter { id: l.id.into(), strength: 1.0 })); if a.clicked() { self.use_look(l.id); } }, |l| l.id.into());
            }
        });
    }
    fn effects(&mut self, ui: &mut Ui) {
        ui.heading(t("Effects"));
        dim(ui, t("A click puts the effect on the chosen clips or takes it off. Without a choice it becomes a layer over everything."));
        let now: Vec<String> = self.chosen().map(|c| c.effects.iter().map(|e| e.id.clone()).collect()).unwrap_or_default();
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);
            let mut groups: Vec<&str> = vec![];
            for l in EFFECTS { if !groups.contains(&l.group) { groups.push(l.group); } }
            for g in groups {
                head(ui, t(g));
                let list: Vec<&EffectKind> = EFFECTS.iter().filter(|l| l.group == g).collect();
                grid(ui, &list, 88.0, |ui, r, a, e| { self.sample_card(ui, r, &a, now.iter().any(|n| n == e.id), e.id, pick(e.name, e.turkish), |c| c.effects = vec![Effect { id: e.id.into(), amount: e.default.max(0.6) }]); if a.clicked() { self.use_effect(e); } }, |e| e.id.into());
            }
        });
    }
    fn shapes(&mut self, ui: &mut Ui) {
        ui.heading(t("Shapes"));
        let list = [(ShapeKind::Rectangle, i::SQUARE, "Rectangle"), (ShapeKind::Ellipse, i::CIRCLE, "Ellipse"), (ShapeKind::Triangle, i::TRIANGLE, "Triangle"), (ShapeKind::Star, i::STAR, "Star"), (ShapeKind::Heart, i::HEART, "Heart"), (ShapeKind::Arrow, i::ARROW_RIGHT, "Arrow"), (ShapeKind::Line, i::MINUS, "Line"), (ShapeKind::Bubble, i::MESSAGE_CIRCLE, "Speech bubble")];
        ui.scope(|ui| { ui.set_width(ui.available_width() - 8.0);
            grid(ui, &list, 78.0, |ui, r, a, (k, icon, name)| { plate(ui, r, &a, false); ui.painter().text(r.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, icon, icon_font(28.0), AMBER); caption(ui, r, t(name)); a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t(name))); if a.clicked() { self.add_shape(*k); } }, |x| x.2.into());
            ui.add_space(8.0);
            if ui.add_sized(vec2(ui.available_width(), 30.0), Button::new(icon_text(i::LAYERS, t("Add an adjustment layer")))).on_hover_text(t("Changes the colours of everything below it")).clicked() { self.add(Clip::new(ClipKind::Adjust, None)); }
        });
    }
}
/// A small drawing of what a transition does
fn sample(p: &Painter, r: Rect, name: TransitionName, t: f32) {
    use TransitionName::*;
    let (a, b) = (Color32::from_rgb(0x3e, 0x6d, 0x86), AMBER);
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    p.rect_filled(r, 0.0, a);
    let (w, h) = (r.width(), r.height());
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(r.left() + w * x0, r.top() + h * y0), pos2(r.left() + w * x1, r.top() + h * y1));
    let full = |c: Color32, k: f32| { p.rect_filled(r, 0.0, c.gamma_multiply(k)); };
    match name {
        Dissolve | Blur | Ripple => full(b, t),
        FadeBlack | FadeWhite | Burn => { if t > 0.5 { full(b, 1.0); } full(match name { FadeBlack => Color32::BLACK, FadeWhite => Color32::WHITE, _ => Color32::from_rgb(0xff, 0x7a, 0x2a) }, 1.0 - (t * 2.0 - 1.0).abs()); }
        SlideLeft => { p.rect_filled(part(1.0 - t, 0.0, 2.0 - t, 1.0), 0.0, b); }
        SlideRight => { p.rect_filled(part(t - 1.0, 0.0, t, 1.0), 0.0, b); }
        SlideUp => { p.rect_filled(part(0.0, 1.0 - t, 1.0, 2.0 - t), 0.0, b); }
        SlideDown => { p.rect_filled(part(0.0, t - 1.0, 1.0, t), 0.0, b); }
        WipeLeft => { p.rect_filled(part(1.0 - t, 0.0, 1.0, 1.0), 0.0, b); }
        WipeRight => { p.rect_filled(part(0.0, 0.0, t, 1.0), 0.0, b); }
        WipeUp => { p.rect_filled(part(0.0, 1.0 - t, 1.0, 1.0), 0.0, b); }
        WipeDown => { p.rect_filled(part(0.0, 0.0, 1.0, t), 0.0, b); }
        Zoom => { p.rect_filled(Rect::from_center_size(r.center(), r.size() * t), 0.0, b); }
        Circle => { p.circle_filled(r.center(), t * w * 0.62, b); }
        Spin => { let (s, c) = (t * std::f32::consts::TAU).sin_cos(); let v = |x: f32, y: f32| r.center() + vec2(x * c - y * s, x * s + y * c) * t; p.add(epaint::Shape::convex_polygon(vec![v(-w / 2.0, -h / 2.0), v(w / 2.0, -h / 2.0), v(w / 2.0, h / 2.0), v(-w / 2.0, h / 2.0)], b, Stroke::NONE)); }
        Pixels => { for y in 0..5 { for x in 0..8 { if ((x * 37 + y * 91) % 40) as f32 / 40.0 < t { p.rect_filled(part(x as f32 / 8.0, y as f32 / 5.0, (x + 1) as f32 / 8.0, (y + 1) as f32 / 5.0), 0.0, b); } } } }
        Blinds => { for x in 0..6 { p.rect_filled(part(x as f32 / 6.0, 0.0, (x as f32 + t) / 6.0, 1.0), 0.0, b); } }
        Clock => { let mut v = vec![r.center()]; let n = (t * 40.0) as i32; for k in 0..n { let q = |k: i32| { let (s, c) = (k as f32 / 40.0 * std::f32::consts::TAU).sin_cos(); r.center() + vec2(s, -c) * w }; v.truncate(1); v.extend([q(k), q(k + 1)]); p.add(epaint::Shape::convex_polygon(v.clone(), b, Stroke::NONE)); } }
        Split => { p.rect_filled(part(0.5 - t / 2.0, 0.0, 0.5 + t / 2.0, 1.0), 0.0, b); }
        Glitch => { if t > 0.5 { full(b, 1.0); } for k in 0..5 { let y = k as f32 / 5.0; p.rect_filled(part(((k * 7) % 5) as f32 / 9.0, y, ((k * 7) % 5) as f32 / 9.0 + 0.4, y + 0.1), 0.0, if k % 2 == 0 { b } else { Color32::from_rgb(0x6f, 0xc3, 0xd6) }); } }
    }
}

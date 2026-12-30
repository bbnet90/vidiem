//! The picture in the middle: playing, choosing, moving, sizing and turning things on it.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
#[allow(unused_imports)]
use egui::{Align, Key};
#[allow(unused_imports)]
use vidiem_core::model::{Area, Id, Shadow, Shape, TextStyle};
use std::time::Instant;
use vidiem_core::model::*;
use vidiem_engine::compositor::{Item, Layer};

pub enum Hold { Move { from: Pos2, x: f64, y: f64 }, Scale { far: f32, scale: f64 }, Turn { from: f32, rotation: f64 }, AreaMove { from: Vec2, x: f32, y: f32 }, AreaSize, AreaTurn }
#[derive(Default)]
pub struct State { pub areas: bool, hold: Option<Hold>, guides: (bool, bool), size: (u32, u32), pub ms: f32, pub whole: Vec<f32>, pub late: u32, frames: u32, since: Option<Instant>, pub shown_fps: f32, pub picker: bool, /** A box is being drawn around the thing that this clip will follow */ pub pin: Option<(Id, Option<Pos2>)> }

fn corners(m: &[f64; 6], r: Rect, k: f32) -> [Pos2; 4] {
    let at = |u: f64, v: f64| pos2(r.left() + (m[4] + m[0] * u + m[2] * v) as f32 * k, r.top() + (m[5] + m[1] * u + m[3] * v) as f32 * k);
    [at(-0.5, -0.5), at(0.5, -0.5), at(0.5, 0.5), at(-0.5, 0.5)]
}
fn inside(q: &[Pos2; 4], p: Pos2) -> bool { let s: Vec<f32> = (0..4).map(|n| { let (a, b) = (q[n], q[(n + 1) % 4]); (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) }).collect(); s.iter().all(|v| *v >= 0.0) || s.iter().all(|v| *v <= 0.0) }
fn turned(v: Vec2, degrees: f32) -> Vec2 { let (s, c) = degrees.to_radians().sin_cos(); vec2(v.x * c - v.y * s, v.x * s + v.y * c) }

impl App {
    fn layers(&self) -> Vec<Layer> { self.preview.items.iter().flat_map(|i| match i { Item::One(l) => vec![l.clone()], Item::Pair { from, to, .. } => [from.clone(), to.clone()].into_iter().flatten().collect() }).filter(|l| l.picture.is_some()).collect() }
    pub fn stage(&mut self, ui: &mut Ui) {
        let all = ui.available_rect_before_wrap();
        let bar = 44.0;
        let room = Rect::from_min_max(all.min, pos2(all.right(), all.bottom() - bar)).shrink(if self.full { 0.0 } else { 14.0 });
        let k = (room.width() / self.p.width as f32).min(room.height() / self.p.height as f32).max(0.01);
        let r = Rect::from_center_size(room.center(), vec2(self.p.width as f32 * k, self.p.height as f32 * k));
        let begin = Instant::now();
        let (time, rate) = (self.time(), self.player.rate());
        // Not more pixels than the window shows
        let dense = ui.ctx().pixels_per_point() / [1.0, 2.0, 4.0][self.settings.sharp.min(2) as usize];
        let fit = (k * dense).min(1.0);
        let size = |v: u32| (((v as f32 * fit) / 2.0).round() as u32 * 2).max(16);
        let (w, h) = (size(self.p.width), size(self.p.height));
        let mut p = self.p.clone();
        // A chosen clip that is only just flying in would not be there to see: at rest it is shown as it will look
        if rate == 0.0 {
            let hidden = |c: &Clip| self.sel.contains(&c.id) && ((c.anim_in.is_some() && time >= c.start && time < c.start + 0.1) || (c.anim_out.is_some() && time < c.end() && time > c.end() - 0.1));
            if p.tracks.iter().any(|t| t.clips.iter().any(hidden)) {
                for c in std::sync::Arc::make_mut(&mut p).tracks.iter_mut().flat_map(|t| &mut t.clips) { if hidden(c) { c.anim_in = None; c.anim_out = None; } }
            }
        }
        let (target, exact) = self.preview.draw(&p, time, rate, w, h);
        if !exact && rate != 0.0 { self.stage.late += 1; }
        {
            let mut re = self.state.renderer.write();
            match &mut self.shown {
                Some((id, old)) if !std::sync::Arc::ptr_eq(old, &target) => { re.update_egui_texture_from_wgpu_texture(&self.state.device, &target.view, wgpu::FilterMode::Linear, *id); *old = target; }
                Some(_) => {}
                None => { let id = re.register_native_texture(&self.state.device, &target.view, wgpu::FilterMode::Linear); self.shown = Some((id, target)); }
            }
        }
        self.stage.size = (w, h);
        self.stage.ms = self.stage.ms * 0.95 + begin.elapsed().as_secs_f32() * 50.0;
        ui.painter().rect_filled(r, 0.0, Color32::BLACK);
        if let Some((id, _)) = &self.shown { ui.painter().image(*id, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
        self.count(ui);
        self.lines(ui.painter(), r);
        let a = ui.interact(room, ui.id().with("stage"), Sense::click_and_drag());
        if self.full { if a.clicked() { self.toggle(); } } else { self.touch(ui, &a, r, r.width() / w as f32); }
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(pos2(all.left(), all.bottom() - bar), all.max)), |ui| self.controls(ui, time));
    }
    /// How many pictures really reach the window per second, for `VIDIEM_STATS=1`
    fn count(&mut self, ui: &Ui) {
        if !self.player.playing() { self.stage.since = None; return; }
        let s = self.stage.since.get_or_insert_with(Instant::now);
        self.stage.frames += 1;
        if s.elapsed().as_secs_f32() >= 1.0 {
            self.stage.shown_fps = self.stage.frames as f32 / s.elapsed().as_secs_f32();
            self.stage.frames = 0;
            self.stage.since = Some(Instant::now());
            if std::env::var_os("VIDIEM_STATS").is_some() { eprintln!("window {:.0}/s, drawing {:.2} ms, whole window {:.2} ms", self.stage.shown_fps, self.stage.ms, ui.input(|i| i.unstable_dt) * 1e3); }
        }
    }
    fn controls(&mut self, ui: &mut Ui, time: f64) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, PANEL);
        let full = ui.max_rect();
        ui.scope_builder(UiBuilder::new().max_rect(full).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.add_space(10.0);
            let mono = |s: String, c| RichText::new(s).font(FontId::monospace(12.5)).color(c);
            ui.label(mono(clock(time), AMBER));
            ui.label(mono(format!("/ {}", clock(self.p.duration())), DIM));
            let v = self.player.rate();
            if v != 0.0 && v != 1.0 { ui.label(mono(format!("{v}x"), AMBER)); }
        });
        let mid = Rect::from_center_size(full.center(), vec2(170.0, full.height()));
        ui.scope_builder(UiBuilder::new().max_rect(mid).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if tool(ui, i::SKIP_BACK, t("Start (Home)"), false).clicked() { self.seek(0.0); }
            if tool(ui, i::STEP_BACK, t("One picture back (←)"), false).clicked() { self.step(-1.0); }
            if tool(ui, if self.player.playing() { i::PAUSE } else { i::PLAY }, t("Play or pause (Space)"), self.player.playing()).clicked() { self.toggle(); }
            if tool(ui, i::STEP_FORWARD, t("One picture forward (→)"), false).clicked() { self.step(1.0); }
            if tool(ui, i::SKIP_FORWARD, t("End (End)"), false).clicked() { let d = self.p.duration(); self.seek(d); }
        });
        ui.scope_builder(UiBuilder::new().max_rect(full).layout(Layout::right_to_left(Align::Center)), |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            if tool(ui, if self.full { i::MINIMIZE } else { i::MAXIMIZE }, t("Full screen (F)"), self.full).clicked() { self.full = !self.full; }
            if tool(ui, i::REPEAT, t("Play again and again (Ctrl+Shift+L)"), self.settings.again).clicked() { self.settings.again = !self.settings.again; let _ = self.settings.save(); }
            let a = tool(ui, i::GRID, t("Lines over the picture"), self.settings.lines > 0);
            Popup::menu(&a).show(|ui| for (n, name) in [(0, "None"), (1, "Thirds"), (2, "Safe edge"), (3, "Covered by phone apps")] {
                if ui.selectable_label(self.settings.lines == n, t(name)).clicked() { self.settings.lines = n; let _ = self.settings.save(); }
            });
            if tool(ui, i::CAMERA, t("Save this picture"), false).clicked() { self.snapshot(); }
            let a = tool(ui, if self.settings.mute || self.settings.volume == 0.0 { i::VOLUME_X } else { i::VOLUME_2 }, t("Loudness while editing"), false);
            Popup::menu(&a).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(220.0).show(|ui| {
                let mut v = self.settings.volume as f64;
                let r = slide(ui, t("Loudness"), &mut v, 0.0..=1.0, 1.0, 100.0, " %");
                if r.changed { (self.settings.volume, self.settings.mute) = (v as f32, false); self.loud(); }
                if switch(ui, t("Mute"), &mut self.settings.mute).changed() { self.loud(); let _ = self.settings.save(); }
                if r.released { let _ = self.settings.save(); }
                dim(ui, t("The finished video does not change."));
            });
            if full.width() < 640.0 { return; }
            // Loudness of both sides
            let (r, _) = ui.allocate_exact_size(vec2(60.0, 12.0), Sense::hover());
            for (n, v) in self.player.level().into_iter().enumerate() {
                let y = r.top() + n as f32 * 7.0;
                let q = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 4.0));
                ui.painter().rect_filled(q, 2.0, LINE);
                let x = v.max(1e-4).log10().mul_add(20.0 / 48.0, 1.0).clamp(0.0, 1.0);
                ui.painter().rect_filled(Rect::from_min_size(q.min, vec2(q.width() * x, 4.0)), 2.0, if v > 0.97 { RED } else { Color32::from_rgb(0x86, 0xd6, 0xb8) });
            }
        });
    }
    /// Help lines; they are never in the finished video
    fn lines(&self, p: &Painter, r: Rect) {
        let at = |x: f32, y: f32| pos2(r.left() + r.width() * x, r.top() + r.height() * y);
        let s = Stroke::new(1.0, Color32::from_white_alpha(110));
        match self.settings.lines {
            1 => for n in 1..3 { let v = n as f32 / 3.0; p.vline(at(v, 0.0).x, r.y_range(), s); p.hline(r.x_range(), at(0.0, v).y, s); },
            2 => for v in [0.05, 0.1] { p.rect_stroke(Rect::from_min_max(at(v, v), at(1.0 - v, 1.0 - v)), 0.0, s, StrokeKind::Middle); },
            // Roughly where short-video apps put the name, the text and the buttons
            3 => {
                let c = Color32::from_rgba_unmultiplied(0xd0, 0x40, 0x40, 60);
                for (a, b) in if self.p.height > self.p.width { [((0.0, 0.0), (1.0, 0.09)), ((0.0, 0.8), (1.0, 1.0)), ((0.86, 0.4), (1.0, 0.8))] } else { [((0.0, 0.0), (1.0, 0.08)), ((0.0, 0.88), (1.0, 1.0)), ((0.0, 0.0), (0.0, 0.0))] } { p.rect_filled(Rect::from_min_max(at(a.0, a.1), at(b.0, b.1)), 0.0, c); }
            }
            _ => {}
        }
    }
    fn snapshot(&mut self) {
        let (p, time, d, q) = (self.p.clone(), self.time(), self.state.device.clone(), self.state.queue.clone());
        let extras = self.extras();
        self.post.run(move |post| {
            let Some(to) = rfd::FileDialog::new().set_title(t("Save this picture")).set_file_name(format!("{}.png", p.name)).add_filter("PNG", &["png"]).add_filter("JPEG", &["jpg"]).save_file() else { return };
            let to = if to.extension().is_none() { to.with_extension("png") } else { to };
            let r = vidiem_engine::export::picture(&d, &q, &p, time, p.width.min(p.height), extras).and_then(|(b, w, h)| { let i = image::RgbaImage::from_raw(w, h, b).ok_or_else(|| anyhow::anyhow!("no picture"))?; image::DynamicImage::ImageRgba8(i).to_rgb8().save(&to)?; Ok(()) });
            post.say(match r { Ok(()) => Say::Done(t("Saved").into()), Err(e) => Say::Bad(e.to_string()) });
        });
    }

    fn touch(&mut self, ui: &mut Ui, a: &Response, r: Rect, k: f32) {
        let (w, h) = (self.stage.size.0 as f64, self.stage.size.1 as f64);
        let layers = self.layers();
        let paint = ui.painter_at(ui.max_rect());
        let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else { self.frame(&paint, &layers, r, k); return };
        // The colour of the green screen is taken from the picture
        if self.stage.picker {
            if a.hovered() { ui.ctx().set_cursor_icon(CursorIcon::Crosshair); }
            if a.clicked() && let Some((_, target)) = &self.shown {
                let (x, y) = (((pointer.x - r.left()) / k) as usize, ((pointer.y - r.top()) / k) as usize);
                let d = self.preview.compositor.read(target);
                if let Some(c) = d.get((y.min(target.height as usize - 1) * target.width as usize + x.min(target.width as usize - 1)) * 4..).and_then(|v| v.first_chunk::<3>()) { let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]); let ids = self.sel.clone(); self.edit(None, |p| p.update(&ids, |c| c.chroma = Some(ChromaKey { colour: hex.clone(), tolerance: 0.3, softness: 0.1 }))); }
                self.stage.picker = false;
            }
            return;
        }
        if let Some((id, from)) = self.stage.pin.clone() {
            if a.hovered() { ui.ctx().set_cursor_icon(CursorIcon::Crosshair); }
            let g = paint.layout_no_wrap(t("Draw a box around the thing to follow (Esc: stop)").into(), FontId::proportional(14.0), AMBER);
            let q = Rect::from_center_size(r.center_top() + vec2(0.0, 22.0), g.size() + vec2(20.0, 10.0));
            paint.rect_filled(q, 6.0, PANEL);
            paint.galley(q.min + vec2(10.0, 5.0), g, AMBER);
            if ui.input(|i| i.pointer.primary_pressed()) && a.is_pointer_button_down_on() { self.stage.pin = Some((id, Some(pointer))); return; }
            let Some(from) = from else { return };
            let q = Rect::from_two_pos(from, pointer).intersect(r);
            paint.rect_stroke(q, 0.0, Stroke::new(2.0, AMBER), StrokeKind::Middle);
            if !ui.input(|i| i.pointer.primary_down()) {
                self.stage.pin = None;
                if q.width() > 8.0 && q.height() > 8.0 { let to = |p: Pos2| pos2((p.x - r.left()) / r.width(), (p.y - r.top()) / r.height()); self.pin_clip(id, Rect::from_min_max(to(q.min), to(q.max))); }
            }
            return;
        }
        let chosen = self.sel.first().cloned();
        let of = |id: &str| layers.iter().rev().find(|l| l.clip.id == id);
        let locked = |p: &Project, id: &str| p.find(id).is_some_and(|(t, _)| p.tracks[t].locked);
        self.stage.areas = self.side == Side::Areas && chosen.as_ref().and_then(|id| self.p.clip(id)).is_some_and(|c| c.areas.get(self.area).is_some());
        if ui.input(|i| i.pointer.primary_pressed()) && a.is_pointer_button_down_on() {
            self.stop_run();
            ui.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
            let mut hold = None;
            if let Some(l) = chosen.as_deref().and_then(of) && !locked(&self.p, &l.clip.id) {
                let m = l.place(w, h);
                let q = corners(&m, r, k);
                let mid = pos2(r.left() + m[4] as f32 * k, r.top() + m[5] as f32 * k);
                if self.stage.areas { hold = self.hold_area(l, &m, r, k, pointer); }
                else {
                    let knob = knob(&q, mid, r);
                    if knob.distance(pointer) < 12.0 { hold = Some(Hold::Turn { from: (pointer - mid).angle(), rotation: l.transform.rotation }); }
                    else if q.iter().any(|c| c.distance(pointer) < 12.0) { hold = Some(Hold::Scale { far: mid.distance(pointer).max(4.0), scale: l.transform.scale }); }
                    else if inside(&q, pointer) { hold = Some(Hold::Move { from: pointer, x: l.transform.x, y: l.transform.y }); }
                }
            }
            if hold.is_none() && !self.stage.areas {
                // The topmost thing under the pointer
                let hit = layers.iter().rev().find(|l| !locked(&self.p, &l.clip.id) && inside(&corners(&l.place(w, h), r, k), pointer));
                match hit { Some(l) => { self.sel = vec![l.clip.id.clone()]; self.fit_side(); hold = Some(Hold::Move { from: pointer, x: l.transform.x, y: l.transform.y }); } None => self.sel.clear() }
            }
            self.stage.hold = hold;
        }
        if a.double_clicked() && self.chosen().is_some_and(|c| c.kind == ClipKind::Text) { self.side = Side::Text; self.edit_text = true; }
        if let (Some(hold), Some(id)) = (self.stage.hold.take(), chosen.or_else(|| self.sel.first().cloned())) {
            let moved = ui.input(|i| i.pointer.is_decidedly_dragging());
            let shift = ui.input(|i| i.modifiers.shift);
            let time = self.time();
            self.stage.guides = (false, false);
            let mid = of(&id).map(|l| { let m = l.place(w, h); (m, pos2(r.left() + m[4] as f32 * k, r.top() + m[5] as f32 * k)) });
            if moved { match (&hold, mid) {
                (Hold::Move { from, x, y }, _) => {
                    let d = pointer - *from;
                    let (mut nx, mut ny) = (x + (d.x / r.width()) as f64, y + (d.y / r.height()) as f64);
                    if shift { if d.x.abs() > d.y.abs() { ny = *y } else { nx = *x } }
                    // Holds on to the middle of the picture
                    if nx.abs() * (r.width() as f64) < 7.0 { nx = 0.0; self.stage.guides.0 = true; }
                    if ny.abs() * (r.height() as f64) < 7.0 { ny = 0.0; self.stage.guides.1 = true; }
                    self.edit(Some("stage"), |p| { p.set_value(&id, KeyProperty::X, time, nx); p.set_value(&id, KeyProperty::Y, time, ny); });
                }
                (Hold::Scale { far, scale }, Some((_, mid))) => { let v = (scale * (mid.distance(pointer) / far) as f64).clamp(0.02, 20.0); let v = if (v - 1.0).abs() < 0.02 { 1.0 } else { v }; self.edit(Some("stage"), |p| p.set_value(&id, KeyProperty::Scale, time, v)); }
                (Hold::Turn { from, rotation }, Some((_, mid))) => { let mut v = rotation + ((pointer - mid).angle() - from).to_degrees() as f64; let near = (v / 45.0).round() * 45.0; if (v - near).abs() < 3.0 || shift { v = if shift { (v / 15.0).round() * 15.0 } else { near }; } self.edit(Some("stage"), |p| p.set_value(&id, KeyProperty::Rotation, time, v)); }
                (h, Some((m, _))) => self.move_area(&id, h, &m, r, k, pointer),
                _ => {}
            } }
            if ui.input(|i| i.pointer.primary_down()) { self.stage.hold = Some(hold); } else { self.stop_run(); self.stage.guides = (false, false); }
        }
        self.frame(&paint, &layers, r, k);
    }
    fn frame(&self, paint: &Painter, layers: &[Layer], r: Rect, k: f32) {
        if self.player.playing() { return; }
        let (w, h) = (self.stage.size.0 as f64, self.stage.size.1 as f64);
        let guide = Stroke::new(1.0, Color32::from_rgb(0x6f, 0xc3, 0xd6));
        if self.stage.guides.0 { paint.vline(r.center().x, r.y_range(), guide); }
        if self.stage.guides.1 { paint.hline(r.x_range(), r.center().y, guide); }
        for id in &self.sel {
            let Some(l) = layers.iter().rev().find(|l| l.clip.id == *id) else { continue };
            let m = l.place(w, h);
            if self.stage.areas { self.draw_area(paint, l, &m, r, k); continue; }
            let q = corners(&m, r, k);
            paint.add(epaint::Shape::closed_line(q.to_vec(), Stroke::new(1.5, AMBER)));
            if self.sel.len() > 1 { continue; }
            let mid = pos2(r.left() + m[4] as f32 * k, r.top() + m[5] as f32 * k);
            for c in q { paint.circle(c, 6.0, Color32::WHITE, Stroke::new(1.5, AMBER)); }
            let n = knob(&q, mid, r);
            paint.circle(n, 9.0, Color32::WHITE, Stroke::new(1.5, AMBER));
            paint.text(n, Align2::CENTER_CENTER, i::ROTATE_CCW, icon_font(11.0), INK);
        }
    }
    /// The visible part of the source, 0-1, on the screen
    fn area_points(a: &Area, m: &[f64; 6], r: Rect, k: f32) -> (Pos2, Vec2, Vec2) {
        let (ax, ay) = (vec2(m[0] as f32, m[1] as f32) * k, vec2(m[2] as f32, m[3] as f32) * k);
        let mid = pos2(r.left() + m[4] as f32 * k, r.top() + m[5] as f32 * k) + ax * (a.x - 0.5) + ay * (a.y - 0.5);
        let (ux, uy) = (ax.normalized(), ay.normalized());
        let (dx, dy) = (turned(vec2(ax.length() * a.width / 2.0, 0.0), a.rotation), turned(vec2(0.0, ay.length() * a.height / 2.0), a.rotation));
        (mid, ux * dx.x + uy * dx.y, ux * dy.x + uy * dy.y)
    }
    fn hold_area(&self, l: &Layer, m: &[f64; 6], r: Rect, k: f32, p: Pos2) -> Option<Hold> {
        let a = l.clip.areas.get(self.area)?;
        let (mid, dx, dy) = Self::area_points(a, m, r, k);
        if (mid - dy - dy.normalized() * 24.0).distance(p) < 11.0 { return Some(Hold::AreaTurn); }
        if (mid + dx + dy).distance(p) < 12.0 { return Some(Hold::AreaSize); }
        let q = [mid - dx - dy, mid + dx - dy, mid + dx + dy, mid - dx + dy];
        inside(&q, p).then(|| Hold::AreaMove { from: p.to_vec2(), x: a.x, y: a.y })
    }
    fn move_area(&mut self, id: &str, hold: &Hold, m: &[f64; 6], r: Rect, k: f32, p: Pos2) {
        let n = self.area;
        let time = self.time();
        let Some((a, second)) = self.p.clip(id).and_then(|c| { let s = c.source_time(time); c.areas.get(n).map(|a| (a.now(s), s)) }) else { return };
        let (ax, ay) = (vec2(m[0] as f32, m[1] as f32) * k, vec2(m[2] as f32, m[3] as f32) * k);
        // Screen to parts of the clip
        let to = |v: Vec2| vec2(v.dot(ax) / ax.length_sq().max(1.0), v.dot(ay) / ay.length_sq().max(1.0));
        let (mid, _, _) = Self::area_points(&a, m, r, k);
        let mut b = a;
        match hold {
            Hold::AreaMove { from, x, y } => { let d = to(p.to_vec2() - *from); b.x = (x + d.x).clamp(-0.5, 1.5); b.y = (y + d.y).clamp(-0.5, 1.5); }
            Hold::AreaSize => { let d = to(p - mid); let d = turned(vec2(d.x * ax.length(), d.y * ay.length()), -b.rotation); b.width = (d.x.abs() * 2.0 / ax.length()).clamp(0.02, 3.0); b.height = (d.y.abs() * 2.0 / ay.length()).clamp(0.02, 3.0); }
            Hold::AreaTurn => { let d = to(p - mid); let v = vec2(d.x * ax.length(), d.y * ay.length()).angle().to_degrees() + 90.0; let near = (v / 45.0).round() * 45.0; b.rotation = if (v - near).abs() < 3.0 { near } else { v }; }
            _ => return,
        }
        self.edit(Some("area"), |p| p.update(&[id.to_string()], |c| if let Some(x) = c.areas.get_mut(n) { x.put(second, b.clone()); }));
    }
    fn draw_area(&self, paint: &Painter, l: &Layer, m: &[f64; 6], r: Rect, k: f32) {
        for (n, a) in l.clip.areas.iter().enumerate() {
            let on = n == self.area;
            let (mid, dx, dy) = Self::area_points(a, m, r, k);
            let line = Stroke::new(1.5, if on { AMBER } else { DIM });
            let q = vec![mid - dx - dy, mid + dx - dy, mid + dx + dy, mid - dx + dy];
            match a.shape {
                AreaShape::Ellipse => { paint.add(epaint::Shape::closed_line((0..64).map(|i| { let (s, c) = (i as f32 / 64.0 * std::f32::consts::TAU).sin_cos(); mid + dx * c + dy * s }).collect(), line)); }
                AreaShape::Linear => { paint.line_segment([mid - dx * 3.0, mid + dx * 3.0], line); }
                AreaShape::Mirror => { for s in [-1.0, 1.0] { paint.line_segment([mid - dx * 3.0 + dy * s, mid + dx * 3.0 + dy * s], line); } }
                _ => { paint.add(epaint::Shape::closed_line(q, line)); }
            }
            if on { for p in [mid + dx + dy, mid - dy - dy.normalized() * 24.0, mid] { paint.circle(p, 6.0, Color32::WHITE, Stroke::new(1.5, AMBER)); } }
        }
    }
    pub fn remove_area(&mut self) { let n = self.area; let ids = self.sel.clone(); self.edit(None, |p| p.update(&ids, |c| if n < c.areas.len() { c.areas.remove(n); })); self.area = n.saturating_sub(1); }
}
/// The handle for turning: under the picture, or inside it where there is no room below
fn knob(q: &[Pos2; 4], mid: Pos2, r: Rect) -> Pos2 { let low = q[2] + (q[3] - q[2]) * 0.5; let d = low - mid; let d = if d.length() > 1.0 { d.normalized() * 26.0 } else { vec2(0.0, 26.0) }; if r.expand(4.0).contains(low + d) || r.expand2(vec2(0.0, 4.0)).distance_to_pos(low + d) < 1.0 { low + d } else if r.contains(low) || r.distance_to_pos(low) < 2.0 { low - d } else { low + d } }

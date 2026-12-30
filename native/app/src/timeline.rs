//! Tracks, clips, the ruler and everything that is done with the mouse on them. Only what is seen is drawn.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
#[allow(unused_imports)]
use egui::{Align, Key};
#[allow(unused_imports)]
use vidiem_core::model::{Area, Id, Shadow, Shape, TextStyle};
use std::sync::Arc;
use vidiem_core::{edit::*, model::{self, *}};

pub const HEAD: f32 = 142.0;
const RULER: f32 = 26.0;
const GAP: f32 = 4.0;
const EDGE: f32 = 7.0;

pub enum Drag {
    Scrub,
    Move { ids: Vec<Id>, main: Id, from: Pos2, moved: bool, delta: f64, target: Target },
    Trim { id: Id, edge: Edge, base: Arc<Project>, last: f64 },
    Fade { id: Id, start: bool },
    Slip { id: Id, last: f64 },
    Volume { id: Id },
    Bridge { id: Id },
    Box { from: Pos2, before: Vec<Id> },
}
pub struct View { pub fall: Option<(Option<Vec<std::path::PathBuf>>, Pos2)>, pub zoom: f32, pub x: f32, pub y: f32, pub snap: bool, pub zoom_by: f32, pub fit: bool, pub drag: Option<Drag>, pub line: Option<f64>, follow: bool, /** What is carried from the panel: source */ pub drop: Option<Id>, menu: Option<f64> }
impl Default for View { fn default() -> Self { Self { fall: None, zoom: 60.0, x: 0.0, y: 0.0, snap: true, zoom_by: 1.0, fit: true, drag: None, line: None, follow: false, drop: None, menu: None } } }

/// Height of the stretch above all tracks where a new layer is made
const NEW: f32 = 22.0;
fn height(k: TrackKind) -> f32 { match k { TrackKind::Main => 66.0, TrackKind::Overlay => 48.0, TrackKind::Text => 30.0, TrackKind::Audio => 46.0 } }
struct Row { track: usize, y: f32, h: f32 }
/// From top to bottom: what lies on top first, then the main track, then sound
fn rows(p: &Project) -> Vec<Row> {
    let mut y = RULER + GAP + NEW;
    let order = (0..p.tracks.len()).rev().filter(|&n| p.tracks[n].kind != TrackKind::Audio).chain((0..p.tracks.len()).filter(|&n| p.tracks[n].kind == TrackKind::Audio));
    order.map(|track| { let h = height(p.tracks[track].kind); let r = Row { track, y, h }; y += h + GAP; r }).collect()
}
fn clip_colour(k: ClipKind) -> Color32 { match k { ClipKind::Video | ClipKind::Image => VIDEO, ClipKind::Audio => SOUND, ClipKind::Text => WORDS, _ => LAYER } }

impl App {
    pub fn timeline(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| self.tools(ui));
        let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        ui.painter().hline(area.x_range(), area.top(), Stroke::new(1.0, LINE));
        let body = Rect::from_min_max(pos2(area.left() + HEAD, area.top()), area.max);
        let rows = rows(&self.p);
        let tall = rows.last().map_or(0.0, |r| r.y + r.h) + 40.0;
        self.wheel(ui, body, tall);
        let time = self.time();
        if self.player.playing() && self.view.drag.is_none() {
            let x = time as f32 * self.view.zoom - self.view.x;
            if x > body.width() * 0.92 || x < 0.0 { self.view.x = (time as f32 * self.view.zoom - body.width() * 0.08).max(0.0); }
        }
        self.mouse(ui, body, &rows);
        self.draw(ui, area, body, &rows, time);
        self.heads(ui, area, &rows);
    }
    fn tools(&mut self, ui: &mut Ui) {
        let some = !self.sel.is_empty();
        ui.add_space(8.0);
        if tool(ui, i::SCISSORS, t("Split (S)"), false).clicked() { self.split(); }
        if tool(ui, i::ARROW_LEFT_TO_LINE, t("Cut off the left side (Q)"), false).clicked() { self.cut_side(Edge::Start); }
        if tool(ui, i::ARROW_RIGHT_TO_LINE, t("Cut off the right side (W)"), false).clicked() { self.cut_side(Edge::End); }
        if tool_if(ui, i::TRASH_2, t("Delete (Del)"), false, some).clicked() { self.delete(); }
        if tool_if(ui, i::COPY, t("Duplicate (Ctrl+D)"), false, some).clicked() { self.duplicate(); }
        if tool(ui, i::SNOWFLAKE, t("Freeze the picture"), false).clicked() { self.freeze(); }
        if tool(ui, i::FLAG, t("Marker (M)"), false).clicked() { self.marker(); }
        ui.separator();
        let on = self.record.is_some();
        if tool(ui, i::MIC, t(if on { "Stop recording" } else { "Record your voice" }), on).clicked() { self.toggle_record(); }
        if on { ui.label(RichText::new(t("Recording…")).color(RED)); ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)); }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            if tool(ui, i::SCAN, t("Show everything (Shift+Z)"), false).clicked() { self.view.fit = true; }
            if tool(ui, i::ZOOM_IN, t("Zoom in (Ctrl+wheel)"), false).clicked() { self.view.zoom_by = 1.4; }
            let (r, a) = ui.allocate_exact_size(vec2(110.0, 20.0), Sense::click_and_drag());
            let k = ((self.view.zoom / 2.0).ln() / 300f32.ln()).clamp(0.0, 1.0);
            if (a.dragged() || a.clicked()) && let Some(p) = a.interact_pointer_pos() { let k = ((p.x - r.left()) / r.width()).clamp(0.0, 1.0); self.view.zoom_by = 2.0 * 300f32.powf(k) / self.view.zoom; }
            let y = r.center().y;
            ui.painter().line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(4.0, LINE));
            ui.painter().line_segment([pos2(r.left(), y), pos2(r.left() + r.width() * k, y)], Stroke::new(4.0, AMBER));
            ui.painter().circle_filled(pos2(r.left() + r.width() * k, y), 6.5, Color32::from_rgb(0xdd, 0xdd, 0xe2));
            if tool(ui, i::ZOOM_OUT, t("Zoom out"), false).clicked() { self.view.zoom_by = 1.0 / 1.4; }
            ui.separator();
            if tool(ui, i::MAGNET, t("Snapping (N)"), self.view.snap).clicked() { self.view.snap = !self.view.snap; }
            if tool(ui, i::ALIGN_HORIZONTAL_DISTRIBUTE_CENTER, t("Close gaps on the main track"), self.p.magnet).clicked() { let on = !self.p.magnet; self.edit(None, |p| p.set_magnet(on)); }
            if tool(ui, i::LINK, t("Texts, layers and sounds move along with the main track"), self.p.link).clicked() { self.edit(None, |p| { p.link = !p.link; p.changed = now_ms(); }); }
            if tool(ui, i::SLICE, t("Blade (B)"), self.blade).clicked() { self.blade = !self.blade; }
        });
    }
    fn wheel(&mut self, ui: &mut Ui, body: Rect, tall: f32) {
        let d = self.p.duration() as f32;
        if self.view.fit { self.view.fit = false; self.view.x = 0.0; if d > 0.0 { self.view.zoom = ((body.width() - 60.0) / d).clamp(0.02, 200.0); } }
        let mut anchor = body.width() * 0.5;
        let mut by = std::mem::replace(&mut self.view.zoom_by, 1.0);
        let line = self.time() as f32 * self.view.zoom - self.view.x;
        if (0.0..body.width()).contains(&line) { anchor = line; }
        if let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| body.contains(*p)) {
            let (scroll, zoom, shift) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers.shift));
            if zoom != 1.0 { by *= zoom; anchor = p.x - body.left(); }
            // The wheel goes through time unless there are tracks out of sight
            let more = tall > body.height();
            if shift || !more { self.view.x -= scroll.x + scroll.y; } else { self.view.y -= scroll.y; self.view.x -= scroll.x; }
        }
        if by != 1.0 {
            let at = (self.view.x + anchor) / self.view.zoom;
            self.view.zoom = (self.view.zoom * by).clamp(0.02, 1200.0);
            self.view.x = at * self.view.zoom - anchor;
        }
        self.view.x = self.view.x.clamp(0.0, (d * self.view.zoom - body.width() * 0.4).max(0.0));
        self.view.y = self.view.y.clamp(0.0, (tall - body.height()).max(0.0));
    }
    fn x(&self, body: Rect, t: f64) -> f32 { (body.left() as f64 + t * self.view.zoom as f64 - self.view.x as f64) as f32 }
    fn t(&self, body: Rect, x: f32) -> f64 { ((x - body.left() + self.view.x) / self.view.zoom) as f64 }
    fn rect(&self, body: Rect, r: &Row, c: &Clip) -> Rect { let y = body.top() + r.y - self.view.y; Rect::from_min_max(pos2(self.x(body, c.start), y), pos2(self.x(body, c.end()), y + r.h)) }
    fn hit(&self, body: Rect, rows: &[Row], p: Pos2) -> Option<(Id, Rect)> {
        let r = rows.iter().find(|r| { let y = body.top() + r.y - self.view.y; (y..y + r.h).contains(&p.y) })?;
        self.p.tracks[r.track].clips.iter().map(|c| (c, self.rect(body, r, c))).find(|(_, q)| q.x_range().contains(p.x)).map(|(c, q)| (c.id.clone(), q))
    }
    fn snapped(&mut self, t: f64, points: &[f64]) -> f64 {
        self.view.line = None;
        if !self.view.snap { return t; }
        match snap(t, points, 9.0 / self.view.zoom as f64) { Some(s) => { self.view.line = Some(s); s } None => t }
    }

    fn mouse(&mut self, ui: &mut Ui, body: Rect, rows: &[Row]) {
        let a = ui.interact(body, ui.id().with("tracks"), Sense::click_and_drag());
        // Files from another window
        if let Some((_, p)) = self.view.fall.as_ref().filter(|f| body.contains(f.1)) {
            let p = *p;
            let points = self.p.snap_points(&[], None);
            let at = self.t(body, p.x).max(0.0);
            let at = self.snapped(at, &points);
            self.view.line = Some(at);
            if let Some((Some(files), _)) = &mut self.view.fall {
                let files = std::mem::take(files);
                let track = rows.iter().find(|r| { let y = body.top() + r.y - self.view.y; (y..y + r.h).contains(&p.y) }).map(|r| self.p.tracks[r.track].id.clone());
                (self.view.fall, self.view.line) = (None, None);
                self.import(files, Some((at, track)));
            }
            return;
        }
        let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let (shift, ctrl, alt, middle) = ui.input(|i| (i.modifiers.shift, i.modifiers.command, i.modifiers.alt, i.pointer.middle_down()));
        if middle && a.contains_pointer() { let d = ui.input(|i| i.pointer.delta()); self.view.x -= d.x; self.view.y -= d.y; ui.ctx().set_cursor_icon(CursorIcon::Grabbing); return; }
        // Dropping a file from the panel
        if let Some(id) = self.view.drop.clone() {
            if ui.input(|i| i.pointer.any_released()) { self.view.drop = None; if body.contains(p) { let track = rows.iter().find(|r| { let y = body.top() + r.y - self.view.y; (y..y + r.h).contains(&p.y) }).map(|r| self.p.tracks[r.track].id.clone()); let at = self.t(body, p.x).max(0.0); let points = self.p.snap_points(&[], None); let at = self.snapped(at, &points); self.view.line = None; if (body.top() + RULER..body.top() + RULER + NEW + GAP).contains(&p.y) { self.place_above(&id, at); } else { self.place(&id, at, track.as_deref()); } } return; }
            if body.contains(p) { self.view.line = Some(self.t(body, p.x).max(0.0)); } else { self.view.line = None; }
            return;
        }
        let ruler = p.y < body.top() + RULER;
        let over = if ruler { None } else { self.hit(body, rows, p) };
        if a.hovered() && self.view.drag.is_none() {
            let icon = match &over { _ if self.blade => CursorIcon::Crosshair, Some((id, r)) if self.near_edge(id, *r, p).is_some() => CursorIcon::ResizeHorizontal, Some(_) => CursorIcon::PointingHand, None => CursorIcon::Default };
            ui.ctx().set_cursor_icon(icon);
        }
        if a.secondary_clicked() {
            if let Some((id, _)) = &over { if !self.sel.contains(id) { self.sel = vec![id.clone()]; } }
            self.view.menu = Some(self.t(body, p.x).max(0.0));
        }
        a.context_menu(|ui| self.menu(ui));
        if a.is_pointer_button_down_on() && self.view.drag.is_none() && ui.input(|i| i.pointer.primary_pressed()) {
            self.stop_run();
            ui.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
            let at = self.t(body, p.x);
            self.view.drag = match over {
                _ if ruler => { if self.player.playing() { self.player.stop(); } Some(Drag::Scrub) }
                Some((id, _)) if self.blade => { let cut = self.snap_playhead(at); self.edit(None, |p| p.split(Some(&[id]), cut)); None }
                Some((id, r)) => {
                    let locked = self.p.find(&id).is_some_and(|(t, _)| self.p.tracks[t].locked);
                    if ctrl || shift { if let Some(n) = self.sel.iter().position(|s| *s == id) { self.sel.remove(n); } else { self.sel.push(id.clone()); } } else if !self.sel.contains(&id) { self.sel = vec![id.clone()]; self.fit_side(); }
                    if locked { None } else if let Some(x) = self.near_bridge(body, rows, p) { Some(Drag::Bridge { id: x }) }
                    else if let Some(edge) = self.near_edge(&id, r, p) { Some(Drag::Trim { id, edge, base: self.p.clone(), last: f64::NAN }) }
                    else if let Some(start) = self.near_fade(&id, r, p) { Some(Drag::Fade { id, start }) }
                    else if self.near_volume(&id, r, p) { Some(Drag::Volume { id }) }
                    else if alt { Some(Drag::Slip { id, last: at }) }
                    else { Some(Drag::Move { ids: self.ids(), main: id, from: p, moved: false, delta: 0.0, target: Target::Same }) }
                }
                None => Some(Drag::Box { from: p + vec2(self.view.x, self.view.y), before: if ctrl || shift { self.sel.clone() } else { vec![] } }),
            };
        }
        let Some(mut drag) = self.view.drag.take() else { return };
        // At the edge the timeline moves along
        if !matches!(drag, Drag::Fade { .. } | Drag::Volume { .. }) && ui.input(|i| i.pointer.is_decidedly_dragging()) {
            let k = if p.x > body.right() - 30.0 { p.x - body.right() + 30.0 } else if p.x < body.left() + 20.0 { p.x - body.left() - 20.0 } else { 0.0 };
            if k != 0.0 { self.view.x = (self.view.x + k.clamp(-40.0, 40.0) * 0.4).max(0.0); ui.ctx().request_repaint(); }
        }
        let at = self.t(body, p.x);
        match &mut drag {
            Drag::Scrub => { let points = self.p.snap_points(&[], None); let to = if shift { self.snapped(at, &points) } else { (at * self.p.fps).round() / self.p.fps }; self.seek(to); }
            Drag::Move { ids, main, from, moved, delta, target } => {
                if !*moved && p.distance(*from) > 4.0 { *moved = true; }
                if *moved { self.moving(body, rows, p, ids, main, *from, delta, target); ui.ctx().set_cursor_icon(CursorIcon::Grabbing); }
            }
            Drag::Trim { id, edge, base, last } => {
                let line = self.time();
                let points = base.snap_points(std::slice::from_ref(id), Some(line));
                let to = self.snapped(at, &points);
                if to != *last {
                *last = to;
                let mut q = (**base).clone();
                q.trim(id, *edge, to);
                q.follow(base);
                // Also when it is back at its old place
                if q.clip(id).map(|c| (c.start, c.duration, c.input)) != self.p.clip(id).map(|c| (c.start, c.duration, c.input)) { self.put(Some("trim"), q); }
                }
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            Drag::Fade { id, start } => { let start = *start; let pad = 12.0 / self.view.zoom as f64; self.edit(Some("fade"), |p| p.update(&[id.clone()], |c| { if start { c.fade_in = round((at - c.start - pad).clamp(0.0, (c.duration - c.fade_out).max(0.0))); } else { c.fade_out = round((c.end() - at - pad).clamp(0.0, (c.duration - c.fade_in).max(0.0))); } })); }
            Drag::Volume { id } => if let Some((_, r)) = self.p.find(id).and_then(|(tr, n)| rows.iter().find(|r| r.track == tr).map(|r| (n, self.rect(body, r, &self.p.tracks[tr].clips[n])))) {
                let v = volume_at(r, p.y);
                let line = self.time();
                self.edit(Some("volume"), |q| q.set_value(id, KeyProperty::Volume, line, v));
                Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.id().with("volume"), PopupAnchor::Pointer).show(|ui| ui.label(format!("%{:.0}", v * 100.0)));
            },
            Drag::Slip { id, last } => { let by = *last - at; if by.abs() > 1e-4 { let v = self.p.clip(id).map_or(1.0, |c| c.speed); self.edit(Some("slip"), |p| p.slip(id, by * v)); *last = at; } }
            Drag::Bridge { id } => if let Some(c) = self.p.clip(id).cloned() && let Some(tr) = c.transition { let d = ((at - c.start).abs() * 2.0).max(0.1); let id = id.clone(); self.edit(Some("bridge"), |p| p.set_transition(&id, Some(Transition { duration: round(d), ..tr }))); },
            Drag::Box { from, before } => {
                let b = Rect::from_two_pos(*from - vec2(self.view.x, self.view.y), p);
                let mut s = before.clone();
                let known: std::collections::HashSet<&Id> = before.iter().collect();
                if b.size().length() > 5.0 {
                    for r in rows { if self.p.tracks[r.track].locked { continue; } for c in &self.p.tracks[r.track].clips { if self.rect(body, r, c).intersects(b) && !known.contains(&c.id) { s.push(c.id.clone()); } } }
                    ui.painter_at(body).rect(b, 2.0, AMBER.gamma_multiply(0.12), Stroke::new(1.0, AMBER), StrokeKind::Inside);
                }
                self.sel = s;
            }
        }
        if ui.input(|i| i.pointer.primary_down()) { self.view.drag = Some(drag); ui.ctx().request_repaint(); return; }
        self.view.line = None;
        match drag {
            Drag::Move { ids, delta, target, moved: true, .. } => { if !self.edit(None, |p| p.move_clips(&ids, delta, &target)) { self.undo_nothing(); } }
            Drag::Move { main, moved: false, .. } if !ctrl && !shift && self.sel.len() > 1 => self.sel = vec![main],
            Drag::Box { from, .. } if (from - vec2(self.view.x, self.view.y)).distance(p) < 4.0 => { self.seek(at.max(0.0)); }
            _ => {}
        }
        self.stop_run();
    }
    fn undo_nothing(&mut self) { self.post.ctx.request_repaint(); }
    fn snap_playhead(&mut self, at: f64) -> f64 { let line = self.time(); if (at - line).abs() * (self.view.zoom as f64) < 8.0 { line } else { at } }
    #[allow(clippy::too_many_arguments)]
    fn moving(&mut self, body: Rect, rows: &[Row], p: Pos2, ids: &[Id], main: &str, from: Pos2, delta: &mut f64, target: &mut Target) {
        let Some(c) = self.p.clip(main).cloned() else { return };
        let mut d = ((p.x - from.x) / self.view.zoom) as f64;
        let line = self.time();
        let points = self.p.snap_points(ids, Some(line));
        if self.view.snap {
            let reach = 9.0 / self.view.zoom as f64;
            let (a, b) = (snap(c.start + d, &points, reach), snap(c.end() + d, &points, reach));
            let near = |v: Option<f64>, x: f64| v.map(|s| (s - x, s));
            let best = [near(a, c.start + d), near(b, c.end() + d)].into_iter().flatten().min_by(|x, y| x.0.abs().total_cmp(&y.0.abs()));
            self.view.line = best.map(|b| b.1);
            if let Some((k, _)) = best { d += k; }
        }
        let first = ids.iter().filter_map(|id| self.p.clip(id)).map(|c| c.start).fold(f64::INFINITY, f64::min);
        *delta = d.max(-first);
        let home = self.p.find(main).map(|f| f.0);
        let above = p.y < body.top() + RULER + NEW + GAP;
        let over = rows.iter().find(|r| { let y = body.top() + r.y - self.view.y; !above && (y - GAP / 2.0..y + r.h + GAP / 2.0).contains(&p.y) });
        *target = match over {
            Some(r) if Some(r.track) == home => Target::Same,
            Some(r) if fits(c.kind, self.p.tracks[r.track].kind) && !self.p.tracks[r.track].locked => Target::Track(self.p.tracks[r.track].id.clone()),
            Some(_) => Target::Same,
            None if p.y < body.top() + RULER + NEW + GAP && c.kind != ClipKind::Audio => Target::NewAbove,
            None => if c.kind == ClipKind::Audio { Target::NewSound } else { Target::Same },
        };
    }
    fn near_edge(&self, id: &str, r: Rect, p: Pos2) -> Option<Edge> {
        let e = EDGE.min(r.width() / 4.0);
        let _ = id;
        if p.x < r.left() + e { Some(Edge::Start) } else if p.x > r.right() - e { Some(Edge::End) } else { None }
    }
    fn sounds(&self, id: &str) -> bool { self.p.clip(id).is_some_and(|c| c.moves() && self.p.source_of(c).is_some_and(|s| s.has_audio)) }
    fn near_fade(&self, id: &str, r: Rect, p: Pos2) -> Option<bool> {
        if !self.sel.iter().any(|s| s == id) || !self.sounds(id) || r.width() < 60.0 { return None; }
        let c = self.p.clip(id)?;
        let near = |x: f32| (p.x - x).abs() < 7.0 && (p.y - r.top() - 7.0).abs() < 8.0;
        if near(r.left() + 12.0 + c.fade_in as f32 * self.view.zoom) { Some(true) } else if near(r.right() - 12.0 - c.fade_out as f32 * self.view.zoom) { Some(false) } else { None }
    }
    fn near_volume(&self, id: &str, r: Rect, p: Pos2) -> bool { self.p.clip(id).is_some_and(|c| c.kind == ClipKind::Audio && self.sel.contains(&c.id) && c.keys.get(&KeyProperty::Volume).is_none() && (p.y - volume_y(r, c.volume)).abs() < 4.0) }
    /// The handle at the side of a transition
    fn near_bridge(&self, body: Rect, rows: &[Row], p: Pos2) -> Option<Id> {
        rows.iter().flat_map(|r| self.p.tracks[r.track].clips.iter().map(move |c| (r, c))).find_map(|(r, c)| {
            let tr = c.transition?;
            let q = self.rect(body, r, c);
            let w = tr.duration as f32 * self.view.zoom / 2.0;
            ((p.y - q.center().y).abs() < 12.0 && ((p.x - q.left() - w).abs() < 6.0 || (p.x - q.left() + w).abs() < 6.0)).then(|| c.id.clone())
        })
    }
    /// Opens a page of the inspector that the chosen clip has
    pub fn fit_side(&mut self) { if let Some(c) = self.chosen() { let k = c.kind; let ok = crate::inspector::pages(c, &self.p).iter().any(|p| p.0 == self.side); if !ok { self.side = match k { ClipKind::Audio => Side::Sound, ClipKind::Text => Side::Text, ClipKind::Shape => Side::Shape, ClipKind::Adjust => Side::Effects, _ => Side::Picture }; } } }

    fn menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(210.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        let mut go = |ui: &mut Ui, icon: &str, name: &str, on: bool| -> bool { let r = ui.add_enabled(on, Button::new(icon_text(icon, t(name))).fill(Color32::TRANSPARENT).stroke(Stroke::NONE).min_size(vec2(200.0, 26.0))); if r.clicked() { ui.close(); true } else { false } };
        let c = self.chosen().cloned();
        let one = c.is_some();
        let video = c.as_ref().is_some_and(|c| c.kind == ClipKind::Video);
        let sound = c.as_ref().is_some_and(|c| self.sounds(&c.id));
        if go(ui, i::SCISSORS, "Split", true) { self.split(); }
        if go(ui, i::COPY, "Copy", one) { self.copy(); }
        if go(ui, i::CLIPBOARD_PASTE, "Paste here", !self.clipboard.is_empty()) { if let Some(at) = self.view.menu { self.seek(at); } self.paste(); }
        if go(ui, i::PALETTE, "Paste the look only", one && !self.clipboard.is_empty()) { self.paste_look(); }
        if go(ui, i::COPY, "Duplicate", one) { self.duplicate(); }
        if go(ui, i::TRASH_2, "Delete", one) { self.delete(); }
        ui.separator();
        if go(ui, i::UNLINK, "Separate the sound", video && sound) && let Some(c) = &c { let id = c.id.clone(); self.edit(None, |p| p.detach_audio(&id)); }
        if go(ui, i::SNOWFLAKE, "Freeze the picture", video) { self.freeze(); }
        if go(ui, i::REWIND, "Play backwards", c.as_ref().is_some_and(Clip::moves)) && let Some(c) = &c { let id = c.id.clone(); self.edit(None, |p| p.retime(&id, |c| c.reverse = !c.reverse)); }
        if go(ui, i::AUDIO_LINES, "Cut out silence", sound) { self.find_silence(); }
        if go(ui, i::MUSIC, "Mark the beats", sound) { self.find_beats(); }
        if go(ui, i::CAPTIONS, "Make captions", sound) { self.tab = Tab::Captions; }
        ui.separator();
        if go(ui, i::LINK, "Group", self.sel.len() > 1) { self.group(true); }
        if go(ui, i::UNLINK, "Ungroup", c.as_ref().is_some_and(|c| c.group.is_some())) { self.group(false); }
        let off = c.as_ref().is_some_and(|c| c.off);
        if go(ui, i::POWER, if off { "Switch on" } else { "Switch off" }, one) { let ids = self.ids(); self.edit(None, |p| p.update(&ids, |c| c.off = !off)); }
        if go(ui, i::LAYERS, "Add an adjustment layer", true) { self.add(Clip::new(ClipKind::Adjust, None)); }
    }

    fn heads(&mut self, ui: &mut Ui, area: Rect, rows: &[Row]) {
        let side = Rect::from_min_max(area.min, pos2(area.left() + HEAD, area.bottom()));
        let p = ui.painter_at(side).clone();
        p.rect_filled(side, 0.0, PANEL);
        p.vline(side.right(), side.y_range(), Stroke::new(1.0, LINE));
        let clip = Rect::from_min_max(pos2(side.left(), side.top() + RULER), side.max);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(clip));
        ui.set_clip_rect(clip.intersect(ui.clip_rect()));
        for r in rows {
            let k = self.p.tracks[r.track].clone();
            let y = area.top() + r.y - self.view.y;
            let q = Rect::from_min_size(pos2(side.left(), y), vec2(HEAD, r.h));
            if !q.intersects(clip) { continue; }
            ui.painter().rect_filled(q.shrink2(vec2(3.0, 0.0)), 5.0, BACK);
            let icon = match k.kind { TrackKind::Main => i::FILM, TrackKind::Overlay => i::LAYERS, TrackKind::Text => i::TYPE, TrackKind::Audio => i::MUSIC };
            ui.painter().text(pos2(q.left() + 17.0, q.center().y), Align2::CENTER_CENTER, icon, icon_font(14.0), DIM);
            let mut x = q.right() - 6.0;
            let mut put = |ui: &mut Ui, icon: &str, name: &str, on: bool| -> bool {
                let b = Rect::from_min_size(pos2(x - 24.0, q.center().y - 12.0), vec2(24.0, 24.0));
                x -= 26.0;
                let a = ui.interact(b, ui.id().with((&k.id, name)), Sense::click()).on_hover_text(t(name));
                ui.painter().rect_filled(b, 5.0, if a.hovered() { HOVER } else { Color32::TRANSPARENT });
                ui.painter().text(b.center(), Align2::CENTER_CENTER, icon, icon_font(14.0), if on { AMBER } else { DIM });
                a.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, t(name)));
                a.clicked()
            };
            let n = r.track;
            let touch = |p: &mut Project| p.changed = now_ms();
            if put(&mut ui, if k.locked { i::LOCK } else { i::LOCK_OPEN }, "Lock the track", k.locked) { self.edit(None, |p| { p.tracks[n].locked = !k.locked; touch(p); }); }
            if k.kind != TrackKind::Audio && put(&mut ui, if k.hidden { i::EYE_OFF } else { i::EYE }, "Hide the track", k.hidden) { self.edit(None, |p| { p.tracks[n].hidden = !k.hidden; touch(p); }); }
            if k.kind != TrackKind::Text && put(&mut ui, if k.muted { i::VOLUME_X } else { i::VOLUME_2 }, "Mute the track", k.muted) { self.edit(None, |p| { p.tracks[n].muted = !k.muted; touch(p); }); }
            if k.kind != TrackKind::Text && put(&mut ui, i::HEADPHONES, "Hear only this track", k.solo) { self.edit(None, |p| { p.tracks[n].solo = !k.solo; touch(p); }); }
        }
    }

    fn draw(&mut self, ui: &mut Ui, area: Rect, body: Rect, rows: &[Row], time: f64) {
        let paint = ui.painter_at(body);
        let p = self.p.clone();
        let lanes = Rect::from_min_max(pos2(body.left(), body.top() + RULER), body.max);
        let on = ui.painter_at(lanes);
        for r in rows { let y = body.top() + r.y - self.view.y; on.rect_filled(Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), r.h)), 0.0, BACK.gamma_multiply(0.6)); }
        let (ghosts, shift, target): (std::collections::HashSet<Id>, _, _) = match &self.view.drag { Some(Drag::Move { ids, moved: true, delta, target, .. }) => (ids.iter().cloned().collect(), *delta, Some(target.clone())), _ => (Default::default(), 0.0, None) };
        for r in rows {
            let tr = &p.tracks[r.track];
            let y = body.top() + r.y - self.view.y;
            if y > body.bottom() || y + r.h < body.top() { continue; }
            let (from, to) = (self.t(body, body.left() - 4.0), self.t(body, body.right() + 4.0));
            let first = tr.clips.partition_point(|c| c.end() < from);
            for c in tr.clips[first..].iter().take_while(|c| c.start < to) {
                let q = self.rect(body, r, c);
                self.clip(ui, &on, lanes, q, c, &p, time);
                if tr.hidden || tr.locked || c.off || ghosts.contains(&c.id) { on.rect_filled(q, 5.0, BACK.gamma_multiply(0.55)); }
                if tr.locked { on.text(q.right_top() + vec2(-10.0, 10.0), Align2::CENTER_CENTER, i::LOCK, icon_font(11.0), DIM); }
            }
            for c in tr.clips[first..].iter().take_while(|c| c.start < to + 5.0) { if let Some(tr) = c.transition { self.bridge(&on, self.rect(body, r, c), &tr); } }
        }
        if p.clips().next().is_none() {
            on.text(lanes.center(), Align2::CENTER_CENTER, t("Import a video and click it, or drag it here."), FontId::proportional(14.0), DIM);
        }
        // Where a new layer can be made
        let carried = self.view.drop.is_some() || !ghosts.is_empty() && p.clips().any(|c| c.kind != ClipKind::Audio && ghosts.contains(&c.id));
        if carried && p.clips().next().is_some() {
            let q = Rect::from_min_size(pos2(body.left() + 4.0, body.top() + RULER + 2.0), vec2(body.width() - 8.0, NEW));
            on.rect(q, 5.0, AMBER.gamma_multiply(0.08), Stroke::new(1.0, AMBER.gamma_multiply(0.5)), StrokeKind::Inside);
            on.text(q.center(), Align2::CENTER_CENTER, t("Drop it here to lay it over the video"), FontId::proportional(11.0), AMBER);
        }
        // What is carried
        if !ghosts.is_empty() {
            let magnet = p.magnet;
            let edges: Vec<f64> = p.tracks.iter().filter(|t| t.kind == TrackKind::Main).flat_map(|t| &t.clips).filter(|k| !ghosts.contains(&k.id)).flat_map(|k| [k.start, k.end()]).chain([0.0]).collect();
            for id in &ghosts {
                let Some((tr, n)) = p.find(id) else { continue };
                let c = &p.tracks[tr].clips[n];
                let row = match &target { Some(Target::Track(k)) => rows.iter().find(|r| p.tracks[r.track].id == *k), _ => rows.iter().find(|r| r.track == tr) };
                let Some(row) = row else { continue };
                let mut q = self.rect(body, row, c).translate(vec2(shift as f32 * self.view.zoom, 0.0));
                if target == Some(Target::NewAbove) { q = Rect::from_min_size(pos2(q.left(), body.top() + RULER + 2.0), vec2(q.width(), NEW)); }
                if target == Some(Target::NewSound) { q = q.translate(vec2(0.0, rows.last().map_or(0.0, |r| body.top() + r.y + r.h + GAP - self.view.y) - q.top())); }
                on.rect(q, 5.0, clip_colour(c.kind).gamma_multiply(0.75), Stroke::new(1.5, AMBER), StrokeKind::Inside);
                on.with_clip_rect(q.intersect(lanes)).text(q.left_top() + vec2(8.0, 5.0), Align2::LEFT_TOP, label(c), FontId::proportional(11.5), TEXT);
                // Where it goes on a main track without gaps
                if magnet && p.tracks[row.track].kind == TrackKind::Main && target != Some(Target::NewAbove) {
                    let at = c.start + shift;
                    let cut = edges.iter().copied().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).unwrap_or(0.0);
                    let x = self.x(body, cut);
                    on.vline(x, q.y_range(), Stroke::new(3.0, AMBER));
                }
            }
        }
        // Ruler
        let bar = Rect::from_min_size(body.min, vec2(body.width(), RULER));
        paint.rect_filled(bar, 0.0, PANEL);
        paint.hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, LINE));
        let fps = p.fps;
        let steps = [1.0 / fps, 2.0 / fps, 5.0 / fps, 10.0 / fps, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0];
        let step = steps.into_iter().find(|s| *s as f32 * self.view.zoom >= 76.0).unwrap_or(7200.0);
        let mut n = (self.t(body, body.left()) / step).floor().max(0.0) as i64;
        loop {
            let at = n as f64 * step;
            let x = self.x(body, at);
            if x > body.right() { break; }
            paint.vline(x, bar.bottom() - 9.0..=bar.bottom(), Stroke::new(1.0, DIM));
            for k in 1..4 { paint.vline(x + step as f32 * self.view.zoom * k as f32 / 4.0, bar.bottom() - 4.0..=bar.bottom(), Stroke::new(1.0, LINE)); }
            let text = if step < 0.5 { format!("{}+{}", short(at.floor()), ((at - at.floor()) * fps).round() as i64) } else if step < 1.0 { clock(at) } else { short(at) };
            paint.text(pos2(x + 4.0, bar.top() + 4.0), Align2::LEFT_TOP, text, FontId::proportional(10.5), DIM);
            n += 1;
        }
        for m in &p.markers { let x = self.x(body, m.at); if body.x_range().contains(x) { paint.add(epaint::Shape::convex_polygon(vec![pos2(x - 4.0, bar.bottom() - 10.0), pos2(x + 4.0, bar.bottom() - 10.0), pos2(x + 4.0, bar.bottom() - 4.0), pos2(x, bar.bottom()), pos2(x - 4.0, bar.bottom() - 4.0)], Color32::from_rgb(0x6f, 0xc3, 0xd6), Stroke::NONE)); on.vline(x, lanes.y_range(), Stroke::new(1.0, Color32::from_rgb(0x6f, 0xc3, 0xd6).gamma_multiply(0.25))); } }
        if let Some(l) = self.view.line { let x = self.x(body, l); on.add(epaint::Shape::dashed_line(&[pos2(x, lanes.top()), pos2(x, lanes.bottom())], Stroke::new(1.0, AMBER), 4.0, 3.0)); }
        let x = self.x(body, time);
        if (body.left() - 6.0..body.right() + 6.0).contains(&x) {
            let paint = ui.painter_at(Rect::from_min_max(pos2(body.left() - 6.0, body.top()), area.max));
            paint.vline(x, body.top() + 8.0..=body.bottom(), Stroke::new(1.5, Color32::WHITE));
            paint.add(epaint::Shape::convex_polygon(vec![pos2(x - 6.0, body.top() + 2.0), pos2(x + 6.0, body.top() + 2.0), pos2(x + 6.0, body.top() + 10.0), pos2(x, body.top() + 17.0), pos2(x - 6.0, body.top() + 10.0)], Color32::WHITE, Stroke::NONE));
        }
    }
    fn bridge(&self, on: &Painter, r: Rect, tr: &Transition) {
        // From far away there is no room for it
        if r.width() < 24.0 { return; }
        let w = (tr.duration as f32 * self.view.zoom).max(14.0);
        let q = Rect::from_center_size(pos2(r.left(), r.center().y), vec2(w, 22.0));
        on.rect(q, 5.0, Color32::from_rgb(0xec, 0xec, 0xf0).gamma_multiply(0.85), Stroke::new(1.0, INK), StrokeKind::Inside);
        on.text(q.center(), Align2::CENTER_CENTER, i::BLEND, icon_font(12.0), INK);
    }
    #[allow(clippy::too_many_arguments)]
    fn clip(&mut self, ui: &Ui, on: &Painter, lanes: Rect, r: Rect, c: &Clip, p: &Project, time: f64) {
        let r = Rect::from_min_max(r.min, pos2((r.right() - 1.0).max(r.left() + 2.0), r.bottom()));
        let seen = r.intersect(lanes);
        let chosen = self.sel.contains(&c.id);
        let base = clip_colour(c.kind);
        on.rect_filled(r, 5.0, base);
        let q = on.with_clip_rect(seen);
        let zoom = self.view.zoom;
        let s = p.source_of(c);
        let gone = s.is_some_and(|s| self.missing(s));
        if let Some(s) = s.filter(|s| s.kind != SourceKind::Audio && c.kind != ClipKind::Audio && r.width() > 8.0) {
            let tall = if s.has_audio && r.height() > 50.0 { r.height() - 18.0 } else { r.height() };
            let w = (tall * s.width as f32 / s.height.max(1) as f32).clamp(12.0, 400.0);
            // Steps of the source: a power of two, so that zooming finds known pictures again
            let mean = ((c.output() - c.input) / c.duration.max(0.01)).max(0.1);
            let step = 2f64.powf((w as f64 / zoom as f64 * mean).log2().floor()).clamp(0.25, 64.0);
            let mut x = r.left() + ((seen.left() - r.left()) / w).floor() * w;
            while x < seen.right() {
                let at = c.source_time((c.start + ((x - r.left()) / zoom) as f64 + 0.001).min(c.end() - 0.001));
                if let Some(k) = self.thumbs.get(s, at.max(0.0), step) {
                    let to = Rect::from_min_size(pos2(x, r.top()), vec2(w, tall));
                    q.image(k.id(), to, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                x += w;
            }
        }
        if let Some(s) = s.filter(|s| s.has_audio && r.width() > 6.0) {
            let band = if c.kind == ClipKind::Audio { Rect::from_min_max(pos2(r.left(), r.top() + 15.0), r.max) } else if r.height() > 50.0 { Rect::from_min_max(pos2(r.left(), r.bottom() - 18.0), r.max) } else { Rect::NOTHING };
            if band.is_positive() && let Some(w) = self.waves.get(s, ui.ctx()) { wave(&q, band, seen, c, &w, zoom, if c.muted { DIM } else { Color32::from_rgb(0x86, 0xd6, 0xb8) }); }
            if c.kind == ClipKind::Audio && chosen && !c.keys.contains_key(&KeyProperty::Volume) { q.hline(r.x_range(), volume_y(r, c.volume), Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7))); }
            if chosen && r.width() > 60.0 {
                let (a, b) = (r.left() + c.fade_in as f32 * zoom, r.right() - c.fade_out as f32 * zoom);
                for (x, edge) in [(a, r.left()), (b, r.right())] { if (x - edge).abs() > 1.0 { q.line_segment([pos2(edge, r.bottom()), pos2(x, r.top())], Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.7))); } }
                for x in [a + 12.0, b - 12.0] { q.circle(pos2(x, r.top() + 7.0), 4.5, Color32::WHITE, Stroke::new(1.0, INK)); }
            }
        }
        // Name with a shadow, readable on every picture
        let name = label(c);
        let mut text = String::new();
        if c.reverse { text += "◀ "; }
        if !c.curve.is_empty() { text += "~ "; } else if c.speed != 1.0 { text += &format!("{}x ", (c.speed * 100.0).round() / 100.0); }
        text += &name;
        if r.width() > 24.0 {
            let at = pos2(r.left().max(seen.left()) + 9.0, if c.kind == ClipKind::Text { r.center().y - 7.0 } else { r.top() + 2.0 });
            let q = q.with_clip_rect(seen.shrink2(vec2(4.0, 0.0)));
            q.text(at + vec2(0.0, 1.0), Align2::LEFT_TOP, &text, FontId::proportional(11.0), Color32::from_black_alpha(200));
            q.text(at, Align2::LEFT_TOP, &text, FontId::proportional(11.0), if gone { RED } else { Color32::WHITE });
        }
        if gone { q.rect_filled(r, 5.0, RED.gamma_multiply(0.25)); }
        // Keys as small diamonds
        if chosen { let mut at: Vec<f64> = c.keys.values().flatten().map(|k| k.at).collect(); at.sort_by(f64::total_cmp); at.dedup_by(|a, b| (*a - *b).abs() < 0.02); for k in at { let x = r.left() + k as f32 * zoom; let y = r.bottom() - 7.0; let here = (c.start + k - time).abs() < 0.02; q.add(epaint::Shape::convex_polygon(vec![pos2(x, y - 5.0), pos2(x + 5.0, y), pos2(x, y + 5.0), pos2(x - 5.0, y)], if here { AMBER } else { Color32::WHITE }, Stroke::new(1.0, INK))); } }
        if chosen {
            on.rect_stroke(r, 5.0, Stroke::new(2.0, AMBER), StrokeKind::Inside);
            if r.width() > 24.0 { for (x, side) in [(r.left(), 0.0), (r.right() - EDGE, 0.0)] { let h = Rect::from_min_size(pos2(x + side, r.top()), vec2(EDGE, r.height())); on.rect_filled(h, 3.0, AMBER); on.vline(h.center().x, h.center().y - 6.0..=h.center().y + 6.0, Stroke::new(1.5, INK)); } }
        } else { on.rect_stroke(r, 5.0, Stroke::new(1.0, Color32::from_black_alpha(120)), StrokeKind::Inside); }
        if c.group.is_some() && r.width() > 40.0 { on.text(r.right_top() + vec2(-15.0, 9.0), Align2::CENTER_CENTER, i::LINK, icon_font(11.0), Color32::WHITE); }
    }
    /// Asked for every clip and picture, so the answer is kept for some seconds
    pub fn missing(&mut self, s: &Source) -> bool {
        let id = egui::Id::new(("missing", &s.path));
        let now = self.post.ctx.input(|i| i.time);
        let known = self.post.ctx.data(|d| d.get_temp::<(bool, f64)>(id));
        if known.is_none_or(|k| now - k.1 >= 5.0) {
            // A disk that sleeps must not stop the window
            self.post.ctx.data_mut(|d| d.insert_temp(id, (known.is_some_and(|k| k.0), f64::INFINITY)));
            let path = s.path.clone();
            self.post.run(move |post| { let v = !std::path::Path::new(&path).exists(); let now = post.ctx.input(|i| i.time); post.ctx.data_mut(|d| d.insert_temp(id, (v, now))); if known.map(|k| k.0) != Some(v) && (v || known.is_some()) { post.ctx.request_repaint(); } });
        }
        known.is_some_and(|k| k.0)
    }
    pub fn find_silence(&mut self) {
        let Some((c, p)) = self.sounding() else { return };
        self.post.run(move |post| {
            let s = vidiem_engine::sound::Mixer::default().speech(&p, c.start, c.end());
            post.say(Say::Clips(c.id.clone(), vidiem_engine::listen::silences(&s, 16000.0, 0.5, 0.12).iter().map(|f| (c.start + f.from, c.start + f.to)).collect()));
        });
    }
    pub fn find_beats(&mut self) {
        let Some((c, p)) = self.sounding() else { return };
        self.post.run(move |post| {
            let s = vidiem_engine::sound::Mixer::default().speech(&p, c.start, c.end());
            post.say(Say::Beats(c.id.clone(), vidiem_engine::listen::beats(&s, 16000.0).map(|b| b.beats.iter().map(|t| c.start + t).collect()).ok_or(())));
        });
    }
    /// The chosen clip alone, at full loudness
    fn sounding(&self) -> Option<(Clip, Project)> {
        let id = self.sel.iter().find(|id| self.sounds(id))?;
        let (tr, n) = self.p.find(id)?;
        let c = Clip { volume: 1.0, fade_in: 0.0, fade_out: 0.0, muted: false, duck: None, off: false, keys: Default::default(), transition: None, ..self.p.tracks[tr].clips[n].clone() };
        let mut p = (*self.p).clone();
        p.tracks = vec![model::Track { clips: vec![c.clone()], ..model::Track::new(self.p.tracks[tr].kind) }];
        Some((c, p))
    }
}
fn label(c: &Clip) -> String { match (&c.text, c.kind) { (Some(x), _) => x.content.replace('\n', " "), (_, ClipKind::Shape) => t("Shape").into(), (_, ClipKind::Adjust) => c.effects.first().and_then(|e| vidiem_core::looks::EFFECTS.iter().find(|k| k.id == e.id)).map(|k| pick(k.name, k.turkish)).unwrap_or(t("Adjustment layer")).into(), _ => c.name.clone() } }
fn volume_y(r: Rect, v: f64) -> f32 { r.bottom() - 3.0 - (v / 2.0) as f32 * (r.height() - 18.0) }
fn volume_at(r: Rect, y: f32) -> f64 { let v = ((r.bottom() - 3.0 - y) / (r.height() - 18.0) * 2.0).clamp(0.0, 2.0) as f64; if (v - 1.0).abs() < 0.06 { 1.0 } else { v } }
fn wave(q: &Painter, band: Rect, seen: Rect, c: &Clip, w: &[u8], zoom: f32, colour: Color32) {
    let per = vidiem_engine::sound::PEAKS as f64;
    let mut m = Mesh::default();
    let (from, to) = (seen.left().max(band.left()).floor(), seen.right().min(band.right()));
    let plain = c.curve.is_empty();
    let at = |x: f32| { let l = ((x - band.left()) / zoom) as f64; if plain { if c.reverse { c.input + (c.duration - l) * c.speed } else { c.input + l * c.speed } } else { c.source_time(c.start + l.clamp(0.0, c.duration)) } };
    const STEP: f32 = 2.0;
    // Whole steps from the start of the clip, so that the wave stands still while scrolling
    let mut x = band.left() + ((from - band.left()) / STEP).floor() * STEP;
    let mid = band.bottom();
    let uv = epaint::WHITE_UV;
    while x < to {
        let (a, b) = (at(x), at(x + STEP));
        let (a, b) = (a.min(b), a.max(b));
        let (i, j) = ((a.max(0.0) * per) as usize, (b.max(0.0) * per).ceil() as usize);
        if i < w.len() {
            let v = w[i..j.clamp(i + 1, w.len())].iter().copied().max().unwrap_or(0) as f32 / 255.0;
            // Quiet speech stays visible
            let h = (v.powf(0.7) * (c.volume as f32).min(1.4) * (band.height() - 2.0)).clamp(1.0, band.height());
            let n = m.vertices.len() as u32;
            for p in [pos2(x, mid - h), pos2(x + STEP - 0.4, mid - h), pos2(x + STEP - 0.4, mid), pos2(x, mid)] { m.vertices.push(epaint::Vertex { pos: p, uv, color: colour }); }
            m.indices.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
        }
        x += STEP;
    }
    q.add(m);
}

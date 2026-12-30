//! The panel on the right: everything about the chosen clip.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
#[allow(unused_imports)]
use egui::{Align, Key};
#[allow(unused_imports)]
use vidiem_core::model::{Area, Id, Shadow, Shape, TextStyle};
use vidiem_core::{edit::{near_key, KEY_NEAR}, looks::*, model::*};

pub fn pages(c: &Clip, p: &Project) -> Vec<(Side, &'static str)> {
    let sound = p.source_of(c).is_some_and(|s| s.has_audio);
    let mut v = vec![];
    match c.kind {
        ClipKind::Text => v.extend([(Side::Text, "Text"), (Side::Picture, "Place"), (Side::Motion, "Motion")]),
        ClipKind::Shape => v.extend([(Side::Shape, "Shape"), (Side::Picture, "Place"), (Side::Motion, "Motion")]),
        ClipKind::Adjust => v.extend([(Side::Effects, "Effects"), (Side::Colour, "Colour")]),
        ClipKind::Audio => v.extend([(Side::Sound, "Sound"), (Side::Speed, "Speed")]),
        _ => { v.extend([(Side::Picture, "Picture"), (Side::Colour, "Colour"), (Side::Areas, "Areas"), (Side::Effects, "Effects"), (Side::Motion, "Motion")]); if c.kind == ClipKind::Video { v.push((Side::Speed, "Speed")); if sound { v.push((Side::Sound, "Sound")); } } }
    }
    v
}
const ANIMATIONS: [(AnimationName, &str); 11] = [(AnimationName::Fade, "Fade"), (AnimationName::SlideLeft, "Slide left"), (AnimationName::SlideRight, "Slide right"), (AnimationName::SlideUp, "Slide up"), (AnimationName::SlideDown, "Slide down"), (AnimationName::ZoomIn, "Zoom in"), (AnimationName::ZoomOut, "Zoom out"), (AnimationName::Spin, "Spin"), (AnimationName::Pop, "Pop"), (AnimationName::Typewriter, "Typewriter"), (AnimationName::Blur, "Blur")];

impl App {
    /// Changes every chosen clip. Dragging is one step.
    pub fn all(&mut self, r: Turned, name: &str, f: impl Fn(&mut Clip)) { if r.changed { let ids = self.sel.clone(); self.edit(Some(name), |p| p.update(&ids, &f)); } if r.released { self.stop_run(); } }
    pub fn once(&mut self, f: impl Fn(&mut Clip)) { let ids = self.sel.clone(); self.edit(None, |p| p.update(&ids, &f)); }

    pub fn inspector(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let Some(c) = self.chosen().cloned() else { self.nothing(ui); return };
        let list = pages(&c, &self.p);
        if !list.iter().any(|x| x.0 == self.side) { self.side = list[0].0; }
        ui.add_space(8.0);
        Frame::NONE.inner_margin(Margin::symmetric(12, 0)).show(ui, |ui| {
            let name = match c.kind { ClipKind::Text => t("Text").to_string(), ClipKind::Shape => t("Shape").into(), ClipKind::Adjust => t("Adjustment layer").into(), _ => c.name.clone() };
            ui.horizontal(|ui| { ui.add(Label::new(RichText::new(if self.sel.len() > 1 { tf("{0} clips", self.sel.len()) } else { name }).strong()).truncate()); });
            // Up to four beside each other
            for line in list.chunks(4) { let line: Vec<(Side, &str)> = line.iter().map(|(s, n)| (*s, t(n))).collect(); tabs(ui, &mut self.side, &line); }
        });
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, LINE));
        ScrollArea::vertical().id_salt(("side", self.side as u8)).auto_shrink(false).show(ui, |ui| Frame::NONE.inner_margin(Margin { left: 12, right: 16, top: 4, bottom: 20 }).show(ui, |ui| match self.side {
            Side::Picture => self.picture(ui, &c),
            Side::Colour => self.colours(ui, &c),
            Side::Areas => self.areas(ui, &c),
            Side::Effects => self.effect_list(ui, &c),
            Side::Motion => self.motion(ui, &c),
            Side::Sound => self.sound(ui, &c),
            Side::Speed => self.speed(ui, &c),
            Side::Text => self.text(ui, &c),
            Side::Shape => self.shape(ui, &c),
        }));
    }
    fn nothing(&mut self, ui: &mut Ui) {
        Frame::NONE.inner_margin(16.0).show(ui, |ui| {
            ui.label(RichText::new(&self.p.name).strong());
            dim(ui, &format!("{} × {}, {} fps, {}", self.p.width, self.p.height, self.p.fps, clock(self.p.duration())));
            let now = (self.p.width, self.p.height);
            let shape = |w: u32, h: u32| { let s = now.0.min(now.1) as f64; let k = s / w.min(h) as f64; let even = |v: u32| ((v as f64 * k / 2.0).round() as u32 * 2).max(16); (even(w), even(h)) };
            let mut to = now;
            let mut list: Vec<((u32, u32), &str)> = [(16, 9, "16:9"), (9, 16, "9:16"), (1, 1, "1:1"), (4, 5, "4:5"), (4, 3, "4:3"), (3, 4, "3:4"), (21, 9, "21:9")].map(|(w, h, n)| (shape(w, h), n)).to_vec();
            if !list.iter().any(|l| l.0 == now) { list.insert(0, (now, t("Own size"))); }
            if choice(ui, "shape", t("Format"), &mut to, &list) { self.edit(None, |p| { (p.width, p.height) = to; p.changed = now_ms(); }); }
            let mut fps = self.p.fps;
            let mut list = vec![(24.0, "24"), (25.0, "25"), (30.0, "30"), (50.0, "50"), (60.0, "60")];
            let own = format!("{fps}");
            if !list.iter().any(|l| l.0 == fps) { list.insert(0, (fps, own.as_str())); }
            if choice(ui, "fps", t("Pictures per second"), &mut fps, &list) { self.edit(None, |p| { p.fps = fps; p.changed = now_ms(); }); }
            let mut back = self.p.background.clone();
            let r = colour_row(ui, t("Background"), &mut back);
            if r.changed { self.edit(Some("background"), |p| { p.background = back; p.changed = now_ms(); }); }
            if r.released { self.stop_run(); }
            if self.p.clips().any(|c| matches!(c.kind, ClipKind::Video | ClipKind::Image)) {
                if ui.button(icon_text(i::SCAN_FACE, t("Follow people"))).clicked() { let ids = self.p.tracks.iter().filter(|t| t.kind == TrackKind::Main).flat_map(|t| &t.clips).map(|c| c.id.clone()).collect(); self.follow(ids); }
                dim(ui, t("Fills the picture and moves every clip of the main track so that people stay in sight. Useful after changing the format."));
            }
            ui.add_space(8.0);
            dim(ui, t("Choose a clip on the timeline or on the picture to change it."));
        });
    }
    /// A slider for a value that can have keys
    fn keyed(&mut self, ui: &mut Ui, c: &Clip, k: KeyProperty, name: &str, range: std::ops::RangeInclusive<f64>, plain: f64, scale: f64, unit: &str, log: bool) {
        let time = self.time();
        let mut v = c.value(k, time);
        let local = time - c.start;
        let list = c.keys.get(&k).cloned().unwrap_or_default();
        let here = near_key(&list, local);
        let inside = local >= -KEY_NEAR && local <= c.duration + KEY_NEAR;
        let mut press = 0;
        let r = slide_with(ui, name, &mut v, range, plain, scale, unit, log, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let mut small = |ui: &mut Ui, icon: &str, tip: &str, on: bool, can: bool| { let (q, a) = ui.allocate_exact_size(vec2(18.0, 20.0), if can { Sense::click() } else { Sense::hover() }); ui.painter().text(q.center(), Align2::CENTER_CENTER, icon, icon_font(13.0), if !can { LINE } else if on { AMBER } else if a.hovered() { TEXT } else { DIM }); a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, format!("{tip}: {name}"))); a.on_hover_text(tip).clicked() };
            if !list.is_empty() && small(ui, i::CHEVRON_RIGHT, t("Next key"), false, list.iter().any(|q| q.at > local + KEY_NEAR)) { press = 2; }
            if small(ui, i::DIAMOND, t(if here.is_some() { "Delete key" } else { "Add a key here" }), here.is_some(), inside) { press = 1; }
            if !list.is_empty() && small(ui, i::CHEVRON_LEFT, t("Previous key"), false, list.iter().any(|q| q.at < local - KEY_NEAR)) { press = 3; }
        });
        if r.changed { let ids = self.sel.clone(); self.edit(Some(name), |p| for id in &ids { p.set_value(id, k, time, v); }); }
        if r.released { self.stop_run(); }
        let id = c.id.clone();
        match press {
            1 => { let at = local.clamp(0.0, c.duration); if here.is_some() { self.edit(None, |p| p.remove_key(&id, k, at)); } else { self.edit(None, |p| p.set_key(&id, k, at, v, None)); } }
            2 => if let Some(q) = list.iter().find(|q| q.at > local + KEY_NEAR) { self.seek(c.start + q.at); },
            3 => if let Some(q) = list.iter().rev().find(|q| q.at < local - KEY_NEAR) { self.seek(c.start + q.at); },
            _ => {}
        }
        if let Some(n) = here.filter(|n| *n > 0) {
            let mut e = list[n].ease;
            if choice(ui, &format!("ease{name}"), t("Way to this key"), &mut e, &[(Ease::Linear, t("Even")), (Ease::Smooth, t("Smooth")), (Ease::In, t("Slow start")), (Ease::Out, t("Slow end"))]) { let q = list[n]; self.edit(None, |p| p.set_key(&id, k, q.at, q.value, Some(e))); }
        }
    }
    fn picture(&mut self, ui: &mut Ui, c: &Clip) {
        head(ui, t("Place"));
        self.keyed(ui, c, KeyProperty::Scale, t("Size"), 0.05..=5.0, 1.0, 100.0, " %", true);
        self.keyed(ui, c, KeyProperty::X, t("Left and right"), -1.0..=1.0, 0.0, 100.0, "", false);
        self.keyed(ui, c, KeyProperty::Y, t("Up and down"), -1.0..=1.0, 0.0, 100.0, "", false);
        self.keyed(ui, c, KeyProperty::Rotation, t("Turn"), -180.0..=180.0, 0.0, 1.0, "°", false);
        ui.horizontal(|ui| {
            if tool(ui, i::FLIP_VERTICAL_2, t("Mirror left and right"), c.transform.flip_x).clicked() { let v = !c.transform.flip_x; self.once(|c| c.transform.flip_x = v); }
            if tool(ui, i::FLIP_HORIZONTAL_2, t("Mirror up and down"), c.transform.flip_y).clicked() { let v = !c.transform.flip_y; self.once(|c| c.transform.flip_y = v); }
            if ui.button(t("Reset place")).clicked() { self.once(|c| { c.transform = Transform::default(); for k in [KeyProperty::X, KeyProperty::Y, KeyProperty::Scale, KeyProperty::Rotation] { c.keys.remove(&k); } }); }
        });
        let media = matches!(c.kind, ClipKind::Video | ClipKind::Image);
        let time = self.time();
        if self.below(&c.id, time).is_some() && ui.button(icon_text(i::CROSSHAIR, t("Follow something in the video"))).on_hover_text(t("The clip then moves with a thing in the video below it")).clicked() { self.player.stop(); self.stage.pin = Some((c.id.clone(), None)); }
        if media {
            let mut f = c.fit;
            if choice(ui, "fit", t("Fill"), &mut f, &[(Fit::Contain, t("Whole picture")), (Fit::Cover, t("Fill the screen"))]) { self.once(|c| c.fit = f); }
            if ui.button(icon_text(i::SCAN_FACE, t("Follow people"))).on_hover_text(t("Fills the picture and moves it so that people stay in sight")).clicked() { let ids = self.sel.clone(); self.follow(ids); }
            let mut b = c.blur_back;
            if switch(ui, t("Blurred background"), &mut b).changed() { self.once(|c| c.blur_back = b); }
        }
        head(ui, t("Mix"));
        self.keyed(ui, c, KeyProperty::Opacity, t("Opacity"), 0.0..=1.0, 1.0, 100.0, " %", false);
        let mut b = c.blend;
        if choice(ui, "blend", t("Blend"), &mut b, &[(Blend::Normal, t("Normal")), (Blend::Screen, t("Screen")), (Blend::Multiply, t("Multiply")), (Blend::Overlay, t("Overlay")), (Blend::Add, t("Add light")), (Blend::Darken, t("Darken")), (Blend::Lighten, t("Lighten"))]) { self.once(|c| c.blend = b); }
        if !media { return; }
        head(ui, t("Crop"));
        let k = c.crop.unwrap_or_default();
        for (n, (name, v)) in [("Left", k.left), ("Top", k.top), ("Right", k.right), ("Bottom", k.bottom)].into_iter().enumerate() {
            let mut v = v as f64;
            let r = slide(ui, t(name), &mut v, 0.0..=0.9, 0.0, 100.0, " %");
            self.all(r, name, |c| { let mut k = c.crop.unwrap_or_default(); let v = v as f32; match n { 0 => k.left = v.min(0.95 - k.right), 1 => k.top = v.min(0.95 - k.bottom), 2 => k.right = v.min(0.95 - k.left), _ => k.bottom = v.min(0.95 - k.top) } c.crop = (k != Crop::default()).then_some(k); });
        }
        head(ui, t("Background"));
        let mut b = c.cutout;
        if switch(ui, t("Cut out people"), &mut b).changed() { self.once(|c| c.cutout = b); }
        if c.cutout && let Some(s) = self.p.source_of(c) {
            if vidiem_engine::people::kit().is_none() { dim(ui, t("The files for finding people are not installed.")); }
            else if let Some(e) = self.store.people.failed(&s.id) { dim(ui, &e); }
            else { let (n, all) = self.store.people.progress(c); if n < all { ui.add(ProgressBar::new(n as f32 / all as f32).fill(AMBER).desired_height(6.0)); dim(ui, t("Cutting out. Finished parts can already be seen.")); } }
        }
        head(ui, t("Green screen"));
        ui.horizontal(|ui| {
            if ui.selectable_label(self.stage.picker, t("Take the colour from the picture")).clicked() { self.stage.picker = !self.stage.picker; }
            if c.chroma.is_some() && ui.button(t("Off")).clicked() { self.once(|c| c.chroma = None); }
        });
        if let Some(k) = &c.chroma {
            let mut h = k.colour.clone();
            let r = colour_row(ui, t("Colour"), &mut h);
            self.all(r, "chroma", |c| if let Some(k) = &mut c.chroma { k.colour = h.clone(); });
            for (n, (name, v)) in [("Reach", k.tolerance), ("Soft edge", k.softness)].into_iter().enumerate() { let mut v = v as f64; let r = slide(ui, t(name), &mut v, 0.0..=1.0, if n == 0 { 0.3 } else { 0.1 }, 100.0, " %"); self.all(r, name, |c| if let Some(k) = &mut c.chroma { if n == 0 { k.tolerance = v as f32 } else { k.softness = v as f32 } }); }
        }
        if c.kind == ClipKind::Video && let Some(s) = self.p.source_of(c).cloned() {
            head(ui, t("Shaking"));
            let mut v = c.steady as f64;
            let r = slide(ui, t("Hold the picture still"), &mut v, 0.0..=1.0, 0.0, 100.0, " %");
            self.all(r, "steady", |c| c.steady = v as f32);
            if v > 0.0 { let ctx = ui.ctx().clone(); self.store.ask(&s, move || ctx.request_repaint()); }
            if let Some(k) = self.store.progress(&s.id) { ui.add(ProgressBar::new(k).fill(AMBER).desired_height(6.0)); dim(ui, t("Looking at how the camera moves…")); }
            if self.store.failed(&s.id) { dim(ui, t("This video could not be looked through.")); }
        }
    }
    fn colour_sliders(&mut self, ui: &mut Ui, now: Colour, name: &str, set: impl Fn(&mut Clip, &dyn Fn(&mut Colour))) {
        type Get = fn(&mut Colour) -> &mut f32;
        let list: [(&str, f64, Get); 11] = [("Brightness", -1.0, |c| &mut c.brightness), ("Contrast", -1.0, |c| &mut c.contrast), ("Saturation", -1.0, |c| &mut c.saturation), ("Warmth", -1.0, |c| &mut c.temperature), ("Tint", -1.0, |c| &mut c.tint), ("Highlights", -1.0, |c| &mut c.highlights), ("Shadows", -1.0, |c| &mut c.shadows), ("Sharpen", 0.0, |c| &mut c.sharpen), ("Blur", 0.0, |c| &mut c.blur), ("Dark corners", 0.0, |c| &mut c.vignette), ("Grain", 0.0, |c| &mut c.grain)];
        for (n, low, get) in list {
            let mut k = now;
            let mut v = *get(&mut k) as f64;
            let r = slide(ui, t(n), &mut v, low..=1.0, 0.0, 100.0, "");
            self.all(r, &format!("{name}{n}"), |c| set(c, &|k| *get(k) = v as f32));
        }
    }
    fn filter_row(&mut self, ui: &mut Ui, now: Option<Filter>, id: &str, set: impl Fn(&mut Clip, Option<Filter>)) {
        ui.horizontal(|ui| {
            ui.label(t("Filter"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = now.as_ref().and_then(|f| look(&f.id)).map_or(t("None"), |l| pick(l.name, l.turkish));
                ComboBox::from_id_salt(id).selected_text(name).width(150.0).show_ui(ui, |ui| {
                    if ui.selectable_label(now.is_none(), t("None")).clicked() { self.once(|c| set(c, None)); }
                    for l in LOOKS { if ui.selectable_label(now.as_ref().is_some_and(|f| f.id == l.id), pick(l.name, l.turkish)).clicked() { self.once(|c| set(c, Some(Filter { id: l.id.into(), strength: 1.0 }))); } }
                });
            });
        });
        if let Some(f) = now { let mut v = f.strength as f64; let r = slide(ui, t("Strength"), &mut v, 0.0..=1.0, 1.0, 100.0, " %"); self.all(r, id, |c| set(c, Some(Filter { id: f.id.clone(), strength: v as f32 }))); }
    }
    fn colours(&mut self, ui: &mut Ui, c: &Clip) {
        ui.add_space(4.0);
        self.filter_row(ui, c.filter.clone(), "filter", |c, f| c.filter = f);
        head(ui, t("Colour"));
        self.colour_sliders(ui, c.colour, "colour", |c, f| f(&mut c.colour));
        if ui.button(t("Reset colours")).clicked() { self.once(|c| { c.colour = Colour::default(); c.filter = None; }); }
        self.tone(ui, c);
    }
    fn areas(&mut self, ui: &mut Ui, c: &Clip) {
        dim(ui, t("Change the colours of only one part of the picture, or show only that part. Drag the shape on the picture to place it."));
        let shapes = [(AreaShape::Ellipse, "Ellipse"), (AreaShape::Rectangle, "Rectangle"), (AreaShape::Linear, "Line"), (AreaShape::Mirror, "Strip"), (AreaShape::Heart, "Heart"), (AreaShape::Star, "Star")];
        ui.horizontal_wrapped(|ui| for (s, n) in shapes { if ui.add_enabled(c.areas.len() < MAX_AREAS, Button::new(format!("+ {}", t(n)))).clicked() {
            let a = Area { id: new_id(), shape: s, x: 0.5, y: 0.5, width: 0.45, height: 0.5, rotation: 0.0, feather: 0.2, outside: false, cut: false, colour: Colour { brightness: 0.15, ..Default::default() }, filter: None, path: vec![] };
            let id = c.id.clone();
            self.edit(None, |p| p.update(&[id], |c| c.areas.push(a.clone())));
            self.area = c.areas.len();
        } });
        if c.areas.is_empty() { return; }
        self.area = self.area.min(c.areas.len() - 1);
        ui.horizontal_wrapped(|ui| for n in 0..c.areas.len() { if ui.selectable_label(self.area == n, tf("Area {0}", n + 1)).clicked() { self.area = n; } });
        let n = self.area;
        let a = c.areas[n].clone();
        let mut f = a.feather as f64;
        let r = slide(ui, t("Soft edge"), &mut f, 0.0..=1.0, 0.2, 100.0, " %");
        self.all(r, "feather", |c| if let Some(a) = c.areas.get_mut(n) { a.feather = f as f32; });
        let mut v = a.rotation as f64;
        let r = slide(ui, t("Turn"), &mut v, -180.0..=180.0, 0.0, 1.0, "°");
        self.all(r, "area turn", |c| if let Some(a) = c.areas.get_mut(n) { a.rotation = v as f32; });
        let (mut o, mut k) = (a.outside, a.cut);
        if switch(ui, t("Outside of the shape"), &mut o).changed() { self.once(|c| if let Some(a) = c.areas.get_mut(n) { a.outside = o; }); }
        if switch(ui, t("Show only this area (mask)"), &mut k).changed() { self.once(|c| if let Some(a) = c.areas.get_mut(n) { a.cut = k; }); }
        if !k {
            self.filter_row(ui, a.filter.clone(), "area filter", move |c, f| if let Some(a) = c.areas.get_mut(n) { a.filter = f; });
            self.colour_sliders(ui, a.colour, "area", move |c, f| if let Some(a) = c.areas.get_mut(n) { f(&mut a.colour); });
        }
        ui.horizontal(|ui| {
            if c.kind == ClipKind::Video && ui.button(icon_text(i::CROSSHAIR, t("Follow what is inside"))).on_hover_text(t("The area then moves with the face or thing it covers")).clicked() { self.pin_area(); }
            if !a.path.is_empty() && ui.button(t("Stop following")).clicked() { let s = c.source_time(self.time()); self.once(|c| if let Some(a) = c.areas.get_mut(n) { *a = a.now(s); a.path.clear(); }); }
        });
        if ui.button(icon_text(i::TRASH_2, t("Delete this area"))).clicked() { self.remove_area(); }
    }
    fn effect_list(&mut self, ui: &mut Ui, c: &Clip) {
        if c.effects.is_empty() { dim(ui, t("No effect yet. Choose one in the Effects panel on the left.")); }
        for (n, e) in c.effects.iter().enumerate() {
            let Some(k) = EFFECTS.iter().find(|k| k.id == e.id) else { continue };
            Frame::NONE.fill(RAISED).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
                ui.horizontal(|ui| { ui.label(RichText::new(pick(k.name, k.turkish)).strong()); ui.with_layout(Layout::right_to_left(Align::Center), |ui| if tool(ui, i::TRASH_2, t("Remove the effect"), false).clicked() { let id = e.id.clone(); self.once(|c| c.effects.retain(|x| x.id != id)); }); });
                let mut v = e.amount as f64;
                let r = slide(ui, t("Strength"), &mut v, 0.0..=1.0, k.default as f64, 100.0, " %");
                self.all(r, &format!("effect {n}"), |c| if let Some(x) = c.effects.get_mut(n) { x.amount = v as f32; });
            });
        }
        if ui.button(icon_text(i::SPARKLES, t("Add an effect"))).clicked() { self.tab = Tab::Effects; }
    }
    fn motion(&mut self, ui: &mut Ui, c: &Clip) {
        for (end, name, now) in [(false, "At the start", c.anim_in), (true, "At the end", c.anim_out)] {
            head(ui, t(name));
            let set = move |c: &mut Clip, a: Option<Animation>| if end { c.anim_out = a } else { c.anim_in = a };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                if ui.selectable_label(now.is_none(), t("None")).clicked() { self.once(|c| set(c, None)); }
                for (a, n) in ANIMATIONS.iter().filter(|a| a.0 != AnimationName::Typewriter || c.kind == ClipKind::Text) {
                    if ui.selectable_label(now.is_some_and(|x| x.name == *a), t(n)).clicked() {
                        let d = now.map_or(0.5, |x| x.duration);
                        self.once(|c| set(c, Some(Animation { name: *a, duration: d })));
                        let (at, to) = if end { ((c.end() - d - 0.3).max(c.start), 1.0) } else { (c.start, 1.0) };
                        self.seek(at);
                        self.play(to);
                    }
                }
            });
            if let Some(a) = now { let mut v = a.duration; let r = slide(ui, t("Duration"), &mut v, 0.1..=c.duration.clamp(0.2, 5.0), 0.5, 1.0, " s"); self.all(r, name, |c| set(c, Some(Animation { duration: v, ..a }))); }
        }
        if let Some(tr) = c.transition {
            head(ui, t("Transition"));
            ui.label(TRANSITIONS.iter().find(|x| x.0 == tr.name).map_or("", |x| pick(x.1, x.2)));
            let mut v = tr.duration;
            let id = c.id.clone();
            let r = slide(ui, t("Duration"), &mut v, 0.1..=3.0, 0.8, 1.0, " s");
            if r.changed { self.edit(Some("transition"), |p| p.set_transition(&id, Some(Transition { duration: round(v), ..tr }))); }
            if r.released { self.stop_run(); }
            ui.horizontal(|ui| {
                if ui.button(t("Remove")).clicked() { self.edit(None, |p| p.set_transition(&id, None)); }
                if ui.button(t("On every cut")).clicked() { let ids: Vec<Id> = self.p.find(&id).map(|(t, _)| self.p.tracks[t].clips.iter().skip(1).map(|c| c.id.clone()).collect()).unwrap_or_default(); self.edit(None, |p| for id in &ids { p.set_transition(id, Some(tr)); }); }
            });
        }
        if c.kind != ClipKind::Text { return; }
        dim(ui, t("The typewriter writes letter by letter."));
    }
    fn sound(&mut self, ui: &mut Ui, c: &Clip) {
        head(ui, t("Volume"));
        self.keyed(ui, c, KeyProperty::Volume, t("Volume"), 0.0..=2.0, 1.0, 100.0, " %", false);
        ui.horizontal(|ui| {
            if tool(ui, if c.muted { i::VOLUME_X } else { i::VOLUME_2 }, t("Mute"), c.muted).clicked() { let v = !c.muted; self.once(|c| c.muted = v); }
            if ui.button(t("Even out the loudness")).on_hover_text(t("Makes the clip as loud as speech on the web usually is")).clicked() { self.even(); }
        });
        let most = c.duration.min(20.0);
        let mut v = c.fade_in;
        let r = slide(ui, t("Fade in"), &mut v, 0.0..=most, 0.0, 1.0, " s");
        self.all(r, "fade in", |c| c.fade_in = v);
        let mut v = c.fade_out;
        let r = slide(ui, t("Fade out"), &mut v, 0.0..=most, 0.0, 1.0, " s");
        self.all(r, "fade out", |c| c.fade_out = v);
        head(ui, t("Tone"));
        for (n, name) in ["Low sounds", "Middle sounds", "High sounds"].into_iter().enumerate() {
            let mut v = c.equal[n] as f64 * 12.0;
            let r = slide(ui, t(name), &mut v, -12.0..=12.0, 0.0, 1.0, " dB");
            self.all(r, name, |c| c.equal[n] = (v / 12.0) as f32);
        }
        head(ui, t("Voice"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            if ui.selectable_label(c.voice.is_none(), t("None")).clicked() { self.once(|c| c.voice = None); }
            for (id, _, name) in vidiem_engine::voice::VOICES { if ui.selectable_label(c.voice.as_ref().is_some_and(|v| v.id == id), t(name)).clicked() { self.once(|c| c.voice = Some(Effect { id: id.into(), amount: c.voice.as_ref().map_or(1.0, |v| v.amount) })); } }
        });
        if let Some(k) = &c.voice { let mut v = k.amount as f64; let r = slide(ui, t("Strength"), &mut v, 0.0..=1.0, 1.0, 100.0, " %"); self.all(r, "voice", |c| if let Some(k) = &mut c.voice { k.amount = v as f32; }); }
        head(ui, t("Clean"));
        let mut on = c.clean.is_some();
        if switch(ui, t("Take away noise"), &mut on).changed() { self.once(|c| c.clean = on.then_some(0.7)); }
        if let Some(k) = c.clean { let mut v = k as f64; let r = slide(ui, t("Strength"), &mut v, 0.0..=1.0, 0.7, 100.0, " %"); self.all(r, "clean", |c| c.clean = Some(v as f32)); }
        let mut on = c.duck.is_some();
        if switch(ui, t("Quieter while others speak"), &mut on).changed() { self.once(|c| c.duck = on.then_some(0.25)); }
        if let Some(k) = c.duck { let mut v = k as f64; let r = slide(ui, t("Loudness then"), &mut v, 0.0..=1.0, 0.25, 100.0, " %"); self.all(r, "duck", |c| c.duck = Some(v as f32)); }
        head(ui, t("Tools"));
        if ui.button(icon_text(i::AUDIO_LINES, t("Cut out silence"))).clicked() { self.find_silence(); }
        if ui.button(icon_text(i::MUSIC, t("Mark the beats"))).clicked() { self.find_beats(); }
        if c.kind == ClipKind::Video && ui.button(icon_text(i::UNLINK, t("Separate the sound"))).clicked() { let id = c.id.clone(); self.edit(None, |p| p.detach_audio(&id)); }
    }
    fn retime_all(&mut self, r: Turned, name: &str, f: impl Fn(&mut Clip)) { if r.changed { let ids = self.sel.clone(); self.edit(Some(name), |p| for id in &ids { p.retime(id, &f); }); } if r.released { self.stop_run(); } }
    fn speed(&mut self, ui: &mut Ui, c: &Clip) {
        let now = Turned { changed: true, released: true };
        head(ui, t("Speed"));
        let mut v = c.speed;
        let r = slide_with(ui, t("Speed"), &mut v, 0.1..=10.0, 1.0, 1.0, "x", true, |_| ());
        self.retime_all(r, "speed", |c| c.speed = (v * 100.0).round() / 100.0);
        ui.horizontal_wrapped(|ui| for k in [0.25, 0.5, 1.0, 1.5, 2.0, 4.0] { if ui.selectable_label((c.speed - k).abs() < 1e-3, format!("{k}x")).clicked() { self.retime_all(now, "", |c| c.speed = k); } });
        dim(ui, &format!("{}: {}", t("Duration"), clock(c.duration)));
        let (mut b, mut p) = (c.reverse, c.pitch);
        if switch(ui, t("Play backwards"), &mut b).changed() { self.retime_all(now, "", |c| c.reverse = b); }
        if c.kind == ClipKind::Video {
            let mut k = c.smooth;
            if choice(ui, "smooth", t("Smooth slow motion"), &mut k, &[(None, t("Off")), (Some(Smooth::Mix), t("Mix pictures")), (Some(Smooth::Flow), t("Follow the movement"))]) { self.once(|c| if c.kind == ClipKind::Video { c.smooth = k; }); }
            if k.is_some() && c.curve.is_empty() && c.speed >= 1.0 { dim(ui, t("It is seen when the clip runs slower than normal.")); }
        }
        if switch(ui, t("The pitch follows the speed"), &mut p).changed() { self.once(|c| c.pitch = p); }
        head(ui, t("Speed curve"));
        let ready: [(&str, &[(f64, f64)]); 7] = [("None", &[]), ("Montage", &[(0.0, 1.0), (0.25, 3.0), (0.5, 0.5), (0.75, 3.0), (1.0, 1.0)]), ("Hero", &[(0.0, 2.0), (0.35, 2.0), (0.45, 0.35), (0.65, 0.35), (0.75, 2.0), (1.0, 2.0)]), ("Bullet", &[(0.0, 4.0), (0.4, 4.0), (0.5, 0.3), (0.6, 4.0), (1.0, 4.0)]), ("Jump cut", &[(0.0, 1.0), (0.4, 1.0), (0.5, 5.0), (0.6, 1.0), (1.0, 1.0)]), ("Rush in", &[(0.0, 5.0), (0.5, 1.0), (1.0, 1.0)]), ("Rush out", &[(0.0, 1.0), (0.5, 1.0), (1.0, 5.0)])];
        ui.horizontal_wrapped(|ui| for (n, q) in ready { if ui.selectable_label(n == "None" && c.curve.is_empty(), t(n)).clicked() { self.retime_all(now, "", |c| { let (a, b) = (c.input, c.output()); c.curve = q.iter().map(|(k, s)| SpeedPoint { at: round(a + (b - a) * k), speed: *s }).collect(); }); } });
        self.curve(ui, c);
    }
    /// The curve over the used part of the source: drag points, double-click to add or remove one
    fn curve(&mut self, ui: &mut Ui, c: &Clip) {
        let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::click_and_drag());
        let p = ui.painter_at(r.expand(6.0));
        p.rect(r, 6.0, BACK, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let (from, to) = (c.input, c.output().max(c.input + 0.01));
        let x = |s: f64| r.left() + ((s - from) / (to - from)) as f32 * r.width();
        let y = |v: f64| r.center().y - (v.log10() as f32) * r.height() * 0.46;
        for v in [0.5, 1.0, 2.0, 5.0] { p.hline(r.x_range(), y(v), Stroke::new(1.0, if v == 1.0 { DIM.gamma_multiply(0.6) } else { LINE })); p.text(pos2(r.left() + 4.0, y(v) - 1.0), Align2::LEFT_BOTTOM, format!("{v}x"), FontId::proportional(9.5), DIM); }
        let mut q = c.curve.clone();
        if q.is_empty() { p.line_segment([pos2(r.left(), y(1.0)), pos2(r.right(), y(1.0))], Stroke::new(2.0, AMBER)); }
        else {
            let at = |s: f64| -> f64 { let n = q.partition_point(|k| k.at <= s); if n == 0 { q[0].speed } else if n == q.len() { q[n - 1].speed } else { let (a, b) = (q[n - 1], q[n]); a.speed + (b.speed - a.speed) * (s - a.at) / (b.at - a.at) } };
            p.line((0..=80).map(|n| { let s = from + (to - from) * n as f64 / 80.0; pos2(x(s), y(at(s))) }).collect(), Stroke::new(2.0, AMBER));
        }
        let hold = ui.id().with("curve point");
        let mouse = a.interact_pointer_pos();
        let near = |m: Pos2, q: &[SpeedPoint]| q.iter().position(|k| pos2(x(k.at), y(k.speed)).distance(m) < 11.0);
        let place = |m: Pos2| SpeedPoint { at: round(from + ((m.x - r.left()) / r.width()).clamp(0.0, 1.0) as f64 * (to - from)), speed: { let v = 10f64.powf(((r.center().y - m.y) / (r.height() * 0.46)) as f64).clamp(0.1, 10.0); if (v - 1.0).abs() < 0.05 { 1.0 } else { (v * 100.0).round() / 100.0 } } };
        let mut changed = Turned::default();
        if let Some(m) = mouse {
            if a.double_clicked() { if let Some(n) = near(m, &q) { q.remove(n); } else { q.push(place(m)); if q.len() == 1 { q.extend([SpeedPoint { at: from, speed: 1.0 }, SpeedPoint { at: to, speed: 1.0 }]); } } changed = Turned { changed: true, released: true }; }
            else if a.drag_started() { let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(m); ui.data_mut(|d| d.insert_temp(hold, (near(from, &q), c.id.clone()))); }
            else if a.dragged() && let Some((Some(n), id)) = ui.data(|d| d.get_temp::<(Option<usize>, Id)>(hold)) && id == c.id && n < q.len() {
                let mut k = place(m);
                // Points stay in their order
                let lo = if n > 0 { q[n - 1].at + 0.03 } else { from };
                let hi = if n + 1 < q.len() { q[n + 1].at - 0.03 } else { to };
                k.at = k.at.clamp(lo.min(hi), hi.max(lo));
                q[n] = k;
                changed.changed = true;
                a.clone().on_hover_text(format!("{:.2}x", k.speed));
            }
        }
        if a.drag_stopped() { changed.released = true; }
        q.sort_by(|a, b| a.at.total_cmp(&b.at));
        for k in &q { p.circle(pos2(x(k.at), y(k.speed)), 5.5, Color32::WHITE, Stroke::new(1.5, AMBER)); }
        let time = self.time();
        if time >= c.start && time <= c.end() { p.vline(x(c.source_time(time)), r.y_range(), Stroke::new(1.0, Color32::WHITE)); }
        self.retime_all(changed, "curve", |c| c.curve = q.clone());
        dim(ui, t("Double-click adds or removes a point."));
    }
    fn text(&mut self, ui: &mut Ui, c: &Clip) {
        let Some(s) = c.text.clone() else { return };
        ui.add_space(4.0);
        let mut words = s.content.clone();
        let a = ui.add(TextEdit::multiline(&mut words).desired_rows(3).desired_width(f32::INFINITY).font(FontId::proportional(15.0)).id(egui::Id::new("words")));
        if std::mem::take(&mut self.edit_text) { a.request_focus(); let mut st = text_edit::TextEditState::load(ui.ctx(), a.id).unwrap_or_default(); st.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0), text::CCursor::new(words.chars().count())))); st.store(ui.ctx(), a.id); }
        if a.changed() { let id = c.id.clone(); self.edit(Some("words"), |p| p.update(&[id], |c| vidiem_core::words::retext(c, &words))); }
        if a.lost_focus() { self.stop_run(); }
        if self.fonts.is_empty() { self.fonts = vidiem_engine::text::families(); }
        ui.horizontal(|ui| {
            ui.label(t("Font"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let fonts = self.fonts.clone();
                ComboBox::from_id_salt("font").selected_text(&s.font).width(180.0).height(320.0).show_ui(ui, |ui| for f in &fonts { if ui.selectable_label(*f == s.font, f).clicked() { self.style(|x| x.font = f.clone()); } });
            });
        });
        ui.horizontal(|ui| {
            if tool(ui, i::BOLD, t("Bold"), s.bold).clicked() { self.style(|x| x.bold = !s.bold); }
            if tool(ui, i::ITALIC, t("Italic"), s.italic).clicked() { self.style(|x| x.italic = !s.italic); }
            ui.separator();
            for (k, icon, n) in [(vidiem_core::model::Align::Left, i::TEXT_ALIGN_START, "Align left"), (vidiem_core::model::Align::Center, i::TEXT_ALIGN_CENTER, "Align center"), (vidiem_core::model::Align::Right, i::TEXT_ALIGN_END, "Align right")] { if tool(ui, icon, t(n), s.align == k).clicked() { self.style(|x| x.align = k); } }
        });
        let mut h = s.colour.clone();
        let r = colour_row(ui, t("Colour"), &mut h);
        self.styled(r, "text colour", |x| x.colour = h.clone());
        type Get = fn(&mut TextStyle) -> &mut f32;
        let list: [(&str, f64, f64, f64, Get); 4] = [("Size", 0.01, 0.5, 0.08, |x| &mut x.size), ("Line width", 0.1, 1.0, 0.9, |x| &mut x.max_width), ("Letter spacing", -0.1, 0.6, 0.0, |x| &mut x.letter_spacing), ("Line height", 0.7, 2.5, 1.2, |x| &mut x.line_height)];
        for (n, lo, hi, plain, get) in list { let mut k = s.clone(); let mut v = *get(&mut k) as f64; let r = slide(ui, t(n), &mut v, lo..=hi, plain, 100.0, ""); self.styled(r, n, |x| *get(x) = v as f32); }
        head(ui, t("Outline"));
        let mut on = s.outline.is_some();
        if switch(ui, t("Outline"), &mut on).changed() { self.style(|x| x.outline = on.then(|| Outline { colour: "#101114".into(), width: 0.06 })); }
        if let Some(o) = &s.outline { let mut h = o.colour.clone(); let r = colour_row(ui, t("Colour"), &mut h); self.styled(r, "outline colour", |x| if let Some(o) = &mut x.outline { o.colour = h.clone(); }); let mut v = o.width as f64; let r = slide(ui, t("Thickness"), &mut v, 0.0..=0.3, 0.06, 100.0, ""); self.styled(r, "outline", |x| if let Some(o) = &mut x.outline { o.width = v as f32; }); }
        let mut on = s.shadow.is_some();
        if switch(ui, t("Shadow"), &mut on).changed() { self.style(|x| x.shadow = on.then(|| Shadow { colour: "#000000b0".into(), blur: 0.12, x: 0.0, y: 0.05 })); }
        if let Some(o) = &s.shadow {
            let mut h = o.colour.clone(); let r = colour_row(ui, t("Colour"), &mut h); self.styled(r, "shadow colour", |x| if let Some(o) = &mut x.shadow { o.colour = h.clone(); });
            for (k, (n, v, lo, hi)) in [("Softness", o.blur, 0.0, 0.6), ("Left and right", o.x, -0.4, 0.4), ("Up and down", o.y, -0.4, 0.4)].into_iter().enumerate() { let mut v = v as f64; let r = slide(ui, t(n), &mut v, lo..=hi, [0.12, 0.0, 0.05][k], 100.0, ""); self.styled(r, &format!("shadow {n}"), |x| if let Some(o) = &mut x.shadow { *[&mut o.blur, &mut o.x, &mut o.y][k] = v as f32; }); }
        }
        let mut on = s.back.is_some();
        if switch(ui, t("Box behind the text"), &mut on).changed() { self.style(|x| x.back = on.then(|| TextBox { colour: "#101114d9".into(), padding: 0.35, radius: 0.25 })); }
        if let Some(o) = &s.back {
            let mut h = o.colour.clone(); let r = colour_row(ui, t("Colour"), &mut h); self.styled(r, "box colour", |x| if let Some(o) = &mut x.back { o.colour = h.clone(); });
            for (k, (n, v)) in [("Room around", o.padding), ("Round corners", o.radius)].into_iter().enumerate() { let mut v = v as f64; let r = slide(ui, t(n), &mut v, 0.0..=1.2, [0.35, 0.25][k], 100.0, ""); self.styled(r, &format!("box {n}"), |x| if let Some(o) = &mut x.back { *[&mut o.padding, &mut o.radius][k] = v as f32; }); }
        }
        head(ui, t("Moving words"));
        let mut m = s.motion;
        if choice(ui, "word motion", t("Motion"), &mut m, &[(None, t("None")), (Some(WordMotion::Grow), t("Grow")), (Some(WordMotion::Jump), t("Jump")), (Some(WordMotion::Appear), t("Appear")), (Some(WordMotion::Pop), t("Pop")), (Some(WordMotion::Rise), t("Rise")), (Some(WordMotion::Fill), t("Fill with colour"))]) {
            // Without a colour nothing would be seen of the filling
            self.style(|x| { x.motion = m; if m == Some(WordMotion::Fill) && x.highlight.is_none() { x.highlight = Some("#f2a33a".into()); } });
        }
        let mut n = s.at_once;
        if choice(ui, "at once", t("Words at once"), &mut n, &[(0, t("All")), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5"), (6, "6")]) { self.style(|x| x.at_once = n); }
        for (n, now, first) in [("Colour the spoken word", &s.highlight, "#f2a33a"), ("Box behind the spoken word", &s.plate, "#7a4dff")] {
            let lit = first == "#f2a33a";
            let mut on = now.is_some();
            if switch(ui, t(n), &mut on).changed() { self.style(|x| *if lit { &mut x.highlight } else { &mut x.plate } = on.then(|| first.into())); }
            if let Some(k) = now { let mut h = k.clone(); let r = colour_row(ui, t("Colour"), &mut h); self.styled(r, n, |x| *if lit { &mut x.highlight } else { &mut x.plate } = Some(h.clone())); }
        }
        if c.caption && ui.button(t("Use this look for all captions")).clicked() { let tf = c.transform; self.edit(None, |p| { for c in p.tracks.iter_mut().flat_map(|t| &mut t.clips).filter(|c| c.caption) { c.transform = tf; if let Some(x) = &mut c.text { *x = TextStyle { content: std::mem::take(&mut x.content), ..s.clone() }; } vidiem_core::words::settle(c); } p.changed = now_ms(); }); }
    }
    fn style(&mut self, f: impl Fn(&mut TextStyle)) { self.once(|c| { if let Some(x) = &mut c.text { f(x); } vidiem_core::words::settle(c); }); }
    fn styled(&mut self, r: Turned, name: &str, f: impl Fn(&mut TextStyle)) { self.all(r, name, |c| if let Some(x) = &mut c.text { f(x); }); }
    fn shape(&mut self, ui: &mut Ui, c: &Clip) {
        let Some(s) = c.shape.clone() else { return };
        head(ui, t("Shape"));
        let mut h = s.fill.clone();
        let r = colour_row(ui, t("Fill colour"), &mut h);
        self.all(r, "fill", |c| if let Some(x) = &mut c.shape { x.fill = h.clone(); });
        for (k, (n, v, lo, hi, plain)) in [("Width", s.width, 0.01, 2.0, 0.4), ("Height", s.height, 0.004, 1.5, 0.3), ("Round corners", s.radius, 0.0, 1.0, 0.0)].into_iter().enumerate() {
            if k == 2 && !matches!(s.kind, ShapeKind::Rectangle | ShapeKind::Bubble) { continue; }
            let mut v = v as f64;
            let r = slide(ui, t(n), &mut v, lo..=hi, plain, 100.0, "");
            self.all(r, n, |c| if let Some(x) = &mut c.shape { *[&mut x.width, &mut x.height, &mut x.radius][k] = v as f32; });
        }
        let mut on = s.outline.is_some();
        if switch(ui, t("Outline"), &mut on).changed() { self.once(|c| if let Some(x) = &mut c.shape { x.outline = on.then(|| Outline { colour: "#ffffff".into(), width: 0.01 }); }); }
        if let Some(o) = &s.outline { let mut h = o.colour.clone(); let r = colour_row(ui, t("Colour"), &mut h); self.all(r, "line", |c| if let Some(o) = c.shape.as_mut().and_then(|x| x.outline.as_mut()) { o.colour = h.clone(); }); let mut v = o.width as f64; let r = slide(ui, t("Thickness"), &mut v, 0.001..=0.1, 0.01, 100.0, ""); self.all(r, "thick", |c| if let Some(o) = c.shape.as_mut().and_then(|x| x.outline.as_mut()) { o.width = v as f32; }); }
    }
}

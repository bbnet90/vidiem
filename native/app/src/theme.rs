//! Colours, letters and the small controls that every panel uses.
use crate::icons as i;
use crate::tr::t;
use egui::*;
use std::sync::Arc;

pub const BACK: Color32 = Color32::from_rgb(0x10, 0x11, 0x14);
pub const PANEL: Color32 = Color32::from_rgb(0x19, 0x1a, 0x1f);
pub const RAISED: Color32 = Color32::from_rgb(0x22, 0x24, 0x2b);
pub const LINE: Color32 = Color32::from_rgb(0x2e, 0x30, 0x38);
pub const HOVER: Color32 = Color32::from_rgb(0x2d, 0x30, 0x39);
pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xec, 0xf0);
pub const DIM: Color32 = Color32::from_rgb(0x9b, 0x9d, 0xa8);
pub const AMBER: Color32 = Color32::from_rgb(0xf2, 0xa3, 0x3a);
pub const INK: Color32 = Color32::from_rgb(0x1b, 0x12, 0x04);
pub const RED: Color32 = Color32::from_rgb(0xef, 0x6a, 0x5f);
pub const VIDEO: Color32 = Color32::from_rgb(0x2b, 0x4c, 0x5e);
pub const SOUND: Color32 = Color32::from_rgb(0x24, 0x55, 0x48);
pub const WORDS: Color32 = Color32::from_rgb(0x6b, 0x3f, 0x38);
pub const LAYER: Color32 = Color32::from_rgb(0x4b, 0x3f, 0x6b);

pub fn icons() -> FontFamily { FontFamily::Name("icons".into()) }
pub fn icon_font(size: f32) -> FontId { FontId::new(size, icons()) }
pub fn bold() -> FontFamily { FontFamily::Name("bold".into()) }

pub fn start(ctx: &Context) {
    let mut f = FontDefinitions::default();
    let inter = FontData::from_static(include_bytes!("../../fonts/Inter.ttf"));
    f.font_data.insert("inter".into(), Arc::new(inter));
    f.font_data.insert("icons".into(), Arc::new(FontData::from_static(include_bytes!("../assets/lucide.ttf"))));
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    let rest = f.families[&FontFamily::Proportional].clone();
    f.families.insert(bold(), rest);
    f.families.insert(icons(), vec!["icons".into(), "inter".into()]);
    ctx.set_fonts(f);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = PANEL;
        v.window_fill = RAISED;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = BACK;
        v.faint_bg_color = RAISED;
        v.override_text_color = None;
        v.selection.bg_fill = AMBER.gamma_multiply(0.45);
        v.selection.stroke = Stroke::new(1.0, AMBER);
        v.hyperlink_color = AMBER;
        v.slider_trailing_fill = true;
        for (w, fill, line, text) in [(&mut v.widgets.noninteractive, PANEL, LINE, TEXT), (&mut v.widgets.inactive, BACK, LINE, TEXT), (&mut v.widgets.hovered, HOVER, Color32::from_rgb(0x44, 0x47, 0x52), TEXT), (&mut v.widgets.active, HOVER, AMBER, TEXT), (&mut v.widgets.open, HOVER, LINE, TEXT)] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, text);
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        s.spacing.item_spacing = vec2(8.0, 7.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.menu_margin = Margin::same(6);
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.4;
        s.text_styles = [(TextStyle::Small, 11.0), (TextStyle::Body, 13.0), (TextStyle::Button, 13.0), (TextStyle::Heading, 17.0), (TextStyle::Monospace, 12.0)].into_iter().map(|(k, n)| (k.clone(), FontId::new(n, if k == TextStyle::Monospace { FontFamily::Monospace } else { FontFamily::Proportional }))).collect();
    });
}

/// A square button with only an icon. The tooltip is also its name for screen readers.
pub fn tool(ui: &mut Ui, icon: &str, name: &str, on: bool) -> Response { tool_if(ui, icon, name, on, true) }
pub fn tool_if(ui: &mut Ui, icon: &str, name: &str, on: bool, enabled: bool) -> Response {
    let (r, a) = ui.allocate_exact_size(vec2(32.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if on { AMBER.gamma_multiply(0.18) } else if a.hovered() && enabled { HOVER } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(r, 6.0, fill);
    if a.has_focus() { ui.painter().rect_stroke(r, 6.0, Stroke::new(1.5, AMBER), StrokeKind::Inside); }
    let c = if !enabled { DIM.gamma_multiply(0.45) } else if on { AMBER } else { TEXT };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, icon_font(17.0), c);
    a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    a.on_hover_text(name)
}
/// The one important button of a place
pub fn main_button(ui: &mut Ui, icon: &str, name: &str, wide: bool) -> Response {
    let size = vec2(if wide { ui.available_width() } else { 0.0 }, 32.0);
    let mut job = text::LayoutJob::default();
    if !icon.is_empty() { job.append(icon, 0.0, TextFormat { font_id: icon_font(16.0), color: INK, valign: Align::Center, ..Default::default() }); }
    job.append(name, if icon.is_empty() { 0.0 } else { 8.0 }, TextFormat { font_id: FontId::proportional(13.5), color: INK, valign: Align::Center, ..Default::default() });
    let a = ui.scope(|ui| { ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::WHITE); ui.add(Button::new(job).fill(AMBER).stroke(Stroke::NONE).corner_radius(7.0).min_size(size)) }).inner;
    a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    a
}
pub fn icon_text(icon: &str, name: &str) -> text::LayoutJob {
    let mut job = text::LayoutJob::default();
    job.append(icon, 0.0, TextFormat { font_id: icon_font(15.0), color: TEXT, valign: Align::Center, ..Default::default() });
    job.append(name, 7.0, TextFormat { font_id: FontId::proportional(13.0), color: TEXT, valign: Align::Center, ..Default::default() });
    job
}
pub fn head(ui: &mut Ui, name: &str) { ui.add_space(6.0); ui.label(RichText::new(if crate::tr::turkish() { name.replace('i', "İ").to_uppercase() } else { name.to_uppercase() }).size(11.0).color(DIM)); }
pub fn dim(ui: &mut Ui, text: &str) { ui.add(Label::new(RichText::new(text).size(12.0).color(DIM)).wrap()); }
pub fn switch(ui: &mut Ui, name: &str, on: &mut bool) -> Response {
    let (r, mut a) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    if a.clicked() { *on = !*on; a.mark_changed(); }
    let p = ui.painter();
    p.text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), TEXT);
    let k = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), vec2(32.0, 18.0));
    let at = ui.ctx().animate_bool(a.id, *on);
    p.rect(k, 9.0, if *on { AMBER } else { BACK }, Stroke::new(1.0, if a.has_focus() { TEXT } else { LINE }), StrokeKind::Inside);
    p.circle_filled(pos2(egui::lerp(k.left() + 9.0..=k.right() - 9.0, at), k.center().y), 6.0, if *on { INK } else { DIM });
    let v = *on;
    a.widget_info(|| WidgetInfo::selected(WidgetType::CheckBox, true, v, name));
    a
}
/// What happened to a value
#[derive(Default, Clone, Copy)]
pub struct Turned { pub changed: bool, pub released: bool }
/// Name, number and slider. `scale` turns the saved value into the shown one. Double-click on the name or slider resets.
pub fn slide(ui: &mut Ui, name: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, plain: f64, scale: f64, unit: &str) -> Turned { slide_with(ui, name, v, range, plain, scale, unit, false, |_| ()) }
#[allow(clippy::too_many_arguments)]
pub fn slide_with(ui: &mut Ui, name: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, plain: f64, scale: f64, unit: &str, log: bool, extra: impl FnOnce(&mut Ui)) -> Turned {
    let mut out = Turned::default();
    ui.horizontal(|ui| {
        let l = ui.add(Label::new(name).sense(Sense::click())).on_hover_text(t("Double-click to reset"));
        if l.double_clicked() { *v = plain; out = Turned { changed: true, released: true }; }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            extra(ui);
            let mut shown = *v * scale;
            let step = ((range.end() - range.start()) * scale / 250.0).abs();
            let decimals = if (range.end() - range.start()) * scale >= 20.0 { 0 } else { 2 };
            let d = ui.add(DragValue::new(&mut shown).range(*range.start() * scale..=*range.end() * scale).speed(step).max_decimals(decimals.max(1)).min_decimals(0).suffix(unit));
            if d.changed() { *v = shown / scale; out.changed = true; }
            out.released |= d.drag_stopped() || d.lost_focus();
        });
    });
    let (r, a) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click_and_drag());
    let track = Rect::from_center_size(r.center(), vec2(r.width() - 12.0, 4.0));
    let (lo, hi) = (*range.start(), *range.end());
    let to = |v: f64| if log { ((v / lo).ln() / (hi / lo).ln()) as f32 } else { ((v - lo) / (hi - lo)) as f32 };
    let from = |k: f32| if log { lo * (hi / lo).powf(k as f64) } else { lo + (hi - lo) * k as f64 };
    if a.double_clicked() { *v = plain; out = Turned { changed: true, released: true }; }
    else if (a.dragged() || a.clicked()) && let Some(p) = a.interact_pointer_pos() {
        let k = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        // Holds on to the unchanged value
        let at = to(plain);
        *v = if (k - at).abs() * track.width() < 5.0 { plain } else { from(k) };
        out.changed = true;
    }
    if a.has_focus() {
        let step = ui.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
        if step != 0.0 { *v = from((to(*v) + step * 0.01).clamp(0.0, 1.0)); out = Turned { changed: true, released: true }; }
    }
    out.released |= a.drag_stopped() || a.clicked();
    let p = ui.painter();
    p.rect_filled(track, 2.0, LINE);
    let x = |k: f32| track.left() + track.width() * k.clamp(0.0, 1.0);
    let (z, n) = (x(if lo < 0.0 { to(0.0) } else { 0.0 }), x(to(*v)));
    p.rect_filled(Rect::from_x_y_ranges(z.min(n)..=z.max(n), track.y_range()), 2.0, AMBER);
    p.circle(pos2(n, track.center().y), if a.hovered() || a.dragged() { 7.0 } else { 6.0 }, Color32::from_rgb(0xdd, 0xdd, 0xe2), if a.has_focus() { Stroke::new(2.0, AMBER) } else { Stroke::NONE });
    let now = *v * scale;
    a.widget_info(|| WidgetInfo::slider(true, now, name));
    out
}
pub fn colour_row(ui: &mut Ui, name: &str, hex: &mut String) -> Turned {
    let mut out = Turned::default();
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let c = vidiem_core::model::colour(hex);
            let mut k = Color32::from_rgba_unmultiplied((c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8, (c[3] * 255.0).round() as u8);
            let a = ui.color_edit_button_srgba(&mut k);
            if a.changed() { let [r, g, b, a] = k.to_srgba_unmultiplied(); *hex = if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") }; out.changed = true; }
            out.released = a.lost_focus();
        });
    });
    out
}
pub fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, name: &str, v: &mut T, list: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let now = list.iter().find(|x| x.0 == *v).map_or("", |x| x.1);
            ComboBox::from_id_salt(id).selected_text(now).width(130.0).show_ui(ui, |ui| for (k, n) in list { changed |= ui.selectable_value(v, *k, *n).clicked(); });
        });
    });
    changed
}
/// Tabs that share the width
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, v: &mut T, list: &[(T, &str)]) {
    let w = (ui.available_width() - 4.0 * (list.len() as f32 - 1.0)) / list.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().button_padding.x = 2.0;
        for (k, n) in list {
            let on = *v == *k;
            let b = Button::new(RichText::new(*n).size(if w < 74.0 { 11.0 } else { 12.0 }).color(if on { INK } else { TEXT })).fill(if on { AMBER } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).min_size(vec2(w, 28.0)).truncate();
            if ui.add_sized(vec2(w, 28.0), b).clicked() { *v = *k; }
        }
    });
}
pub fn clock(s: f64) -> String { let s = s.max(0.0); let c = (s * 100.0 + 0.001) as u64; let (h, m, x, y) = (c / 360000, c / 6000 % 60, c / 100 % 60, c % 100); if h > 0 { format!("{h}:{m:02}:{x:02}.{y:02}") } else { format!("{m:02}:{x:02}.{y:02}") } }
pub fn short(s: f64) -> String { let c = s.max(0.0).round() as u64; if c >= 3600 { format!("{}:{:02}:{:02}", c / 3600, c / 60 % 60, c % 60) } else { format!("{:02}:{:02}", c / 60, c % 60) } }
pub fn close(ui: &mut Ui) -> bool { tool(ui, i::X, t("Close"), false).clicked() }

//! Curves, single colours and .cube files in the colour panel.
use crate::{app::*, icons as i, theme::*, tr::*};
use egui::*;
use vidiem_core::{lut, model::Clip, tone::*};

const COLOURS: [Color32; 4] = [TEXT, Color32::from_rgb(0xe8, 0x6a, 0x6a), Color32::from_rgb(0x74, 0xc9, 0x7c), Color32::from_rgb(0x6c, 0x9c, 0xf0)];
#[derive(Default)]
pub struct State { curve: usize, band: usize, held: Option<usize> }

fn change(c: &mut Clip, f: impl FnOnce(&mut Tone)) { let mut k = c.tone.take().unwrap_or_default(); f(&mut k); c.tone = (*k != Tone::default()).then_some(k); }

impl App {
    pub fn tone(&mut self, ui: &mut Ui, c: &Clip) {
        let now = c.tone.as_deref().cloned().unwrap_or_default();
        head(ui, t("Colour table (LUT)"));
        ui.horizontal(|ui| {
            if ui.button(icon_text(i::FILE_UP, t("Open a .cube file"))).clicked() {
                self.post.run(|post| {
                    let Some(f) = rfd::FileDialog::new().set_title(t("Open a .cube file")).add_filter("LUT", &["cube", "CUBE"]).pick_file() else { return };
                    post.say(match std::fs::read(&f).map_err(|e| e.to_string()).and_then(|b| lut::read_cube(&String::from_utf8_lossy(&b))) { Ok(_) => Say::Table(f), Err(e) => Say::Bad(format!("{}: {e}", t("This table cannot be read"))) });
                });
            }
            if now.table.is_some() && ui.button(t("Off")).clicked() { self.once(|c| change(c, |k| k.table = None)); }
        });
        if let Some(k) = &now.table {
            let p = std::path::Path::new(&k.path);
            dim(ui, &p.file_name().unwrap_or_default().to_string_lossy());
            if vidiem_engine::compositor::cube(&k.path).is_none() { dim(ui, t("The file is missing, so it changes nothing.")); }
            let mut v = k.strength as f64;
            let r = slide(ui, t("Strength"), &mut v, 0.0..=1.0, 1.0, 100.0, " %");
            self.all(r, "table", |c| change(c, |k| if let Some(x) = &mut k.table { x.strength = v as f32; }));
        }
        head(ui, t("Single colours"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (n, (name, hue)) in BANDS.iter().enumerate() {
                let (r, a) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                let on = self.tone.band == n;
                ui.painter().circle(r.center(), if on { 11.0 } else { 9.0 }, ecolor::Hsva::new(hue / 360.0, 0.75, 0.9, 1.0), Stroke::new(if on { 2.0 } else { 0.0 }, Color32::WHITE));
                if now.bands[n] != [0.0; 3] { ui.painter().circle_filled(r.center(), 2.5, INK); }
                a.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, t(name)));
                if a.on_hover_text(t(name)).clicked() { self.tone.band = n; }
            }
        });
        let b = self.tone.band;
        for (n, name) in ["Hue", "Saturation", "Lightness"].into_iter().enumerate() {
            let mut v = now.bands[b][n] as f64;
            let r = slide(ui, t(name), &mut v, -1.0..=1.0, 0.0, 100.0, "");
            self.all(r, &format!("band{b}{n}"), |c| change(c, |k| k.bands[b][n] = v as f32));
        }
        head(ui, t("Curves"));
        let mut n = self.tone.curve;
        tabs(ui, &mut n, &[(0, t("All")), (1, t("Red")), (2, t("Green")), (3, t("Blue"))]);
        if n != self.tone.curve { self.tone.curve = n; self.tone.held = None; }
        self.tone_curve(ui, &now, n);
        dim(ui, t("Click to add a point, drag it, double-click to remove it."));
        if now != Tone::default() && ui.button(t("Reset curves and single colours")).clicked() { self.once(|c| c.tone = None); }
    }
    fn tone_curve(&mut self, ui: &mut Ui, now: &Tone, n: usize) {
        let w = ui.available_width();
        let (r, a) = ui.allocate_exact_size(vec2(w, w.min(220.0)), Sense::click_and_drag());
        let q = r.shrink(8.0);
        let p = ui.painter_at(r);
        p.rect_filled(r, 6.0, BACK);
        for k in 0..=4 { let v = k as f32 / 4.0; p.vline(q.left() + q.width() * v, q.y_range(), Stroke::new(1.0, LINE)); p.hline(q.x_range(), q.top() + q.height() * v, Stroke::new(1.0, LINE)); }
        let at = |v: [f32; 2]| pos2(q.left() + q.width() * v[0], q.bottom() - q.height() * v[1]);
        let back = |s: Pos2| [((s.x - q.left()) / q.width()).clamp(0.0, 1.0), ((q.bottom() - s.y) / q.height()).clamp(0.0, 1.0)];
        for m in (0..4).filter(|m| *m != n && !now.curves[*m].is_empty()).chain([n]) {
            let v = lut::curve(&now.curves[m]);
            p.line((0..256).map(|x| at([x as f32 / 255.0, v[x]])).collect(), Stroke::new(if m == n { 2.0 } else { 1.0 }, if m == n { COLOURS[m] } else { COLOURS[m].gamma_multiply(0.4) }));
        }
        let mut list = if now.curves[n].is_empty() { vec![[0.0, 0.0], [1.0, 1.0]] } else { now.curves[n].clone() };
        list.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mouse = ui.input(|i| i.pointer.latest_pos());
        let near = |list: &[[f32; 2]], s: Pos2| (0..list.len()).map(|k| (k, at(list[k]).distance(s))).filter(|x| x.1 < 14.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        let mut new = None;
        if a.double_clicked() {
            if let Some(k) = mouse.and_then(|s| near(&list, s)) && list.len() > 2 && k > 0 && k + 1 < list.len() { list.remove(k); new = Some(list.clone()); }
            self.tone.held = None;
        } else if a.is_pointer_button_down_on() && let Some(s) = mouse {
            if ui.input(|i| i.pointer.primary_pressed()) {
                self.tone.held = near(&list, s).or_else(|| (list.len() < 16).then(|| { let v = back(s); let k = list.partition_point(|x| x[0] < v[0]); list.insert(k, v); new = Some(list.clone()); k }));
            } else if let Some(k) = self.tone.held.filter(|k| *k < list.len()) && a.dragged() {
                let mut v = back(s);
                // Points never pass each other
                if k > 0 { v[0] = v[0].max(list[k - 1][0] + 0.01); }
                if k + 1 < list.len() { v[0] = v[0].min(list[k + 1][0] - 0.01); }
                if list[k] != v { list[k] = v; new = Some(list.clone()); }
            }
        } else { self.tone.held = None; }
        for v in &list { p.circle(at(*v), 5.0, COLOURS[n], Stroke::new(1.5, INK)); }
        if let Some(l) = new {
            let l = if l == [[0.0, 0.0], [1.0, 1.0]] { vec![] } else { l };
            let ids = self.sel.clone();
            self.edit(Some("curve"), |p| p.update(&ids, |c| change(c, |k| k.curves[n] = l.clone())));
        }
        if a.drag_stopped() || a.clicked() { self.stop_run(); }
    }
    pub fn use_table(&mut self, f: std::path::PathBuf) {
        let path = f.to_string_lossy().into_owned();
        self.once(|c| change(c, |k| k.table = Some(Table { path: path.clone(), strength: 1.0 })));
    }
}

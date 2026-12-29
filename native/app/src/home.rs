//! The first screen: new projects and the saved ones.
use crate::{app::*, files, icons as i, theme::*, tr::*};
use egui::*;
impl App {
    pub fn home(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let side = ((ui.available_width() - 980.0) / 2.0).max(28.0);
            Frame::NONE.inner_margin(Margin { left: side as i8, right: side.min(120.0) as i8, top: 34, bottom: 20 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("ViDiem").font(FontId::new(30.0, bold())).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| if ui.button(if turkish() { "English" } else { "Türkçe" }).clicked() { self.settings.turkish = !self.settings.turkish; set_turkish(self.settings.turkish); let _ = self.settings.save(); });
                });
                ui.label(RichText::new(t("Cut videos on your own computer. No account, no upload.")).color(DIM));
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                    for (name, sub, w, h) in [("16:9", "YouTube", 1920, 1080), ("9:16", "Shorts, Reels, TikTok", 1080, 1920), ("1:1", "Instagram", 1080, 1080), ("4:5", "Instagram", 1080, 1350)] {
                        let (r, a) = ui.allocate_exact_size(vec2(170.0, 128.0), Sense::click());
                        ui.painter().rect(r, 10.0, PANEL, Stroke::new(if a.hovered() || a.has_focus() { 1.5 } else { 1.0 }, if a.hovered() || a.has_focus() { AMBER } else { LINE }), StrokeKind::Inside);
                        let k = 46.0 / w.max(h) as f32;
                        let q = Rect::from_center_size(r.center() - vec2(0.0, 20.0), vec2(w as f32 * k, h as f32 * k));
                        ui.painter().rect(q, 4.0, AMBER.gamma_multiply(0.15), Stroke::new(1.5, AMBER), StrokeKind::Inside);
                        ui.painter().text(q.center(), Align2::CENTER_CENTER, i::PLUS, icon_font(15.0), AMBER);
                        ui.painter().text(r.center_bottom() - vec2(0.0, 34.0), Align2::CENTER_CENTER, name, FontId::proportional(14.0), TEXT);
                        ui.painter().text(r.center_bottom() - vec2(0.0, 16.0), Align2::CENTER_CENTER, sub, FontId::proportional(11.0), DIM);
                        a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{} {name}", t("New project"))));
                        if a.clicked() { self.fresh(w, h); }
                    }
                });
                ui.add_space(8.0);
                if ui.button(icon_text(i::FOLDER_OPEN, t("Open a project file"))).clicked() { self.post.run(|post| if let Some(f) = rfd::FileDialog::new().add_filter("ViDiem", &["json"]).pick_file() { post.say(Say::Opened(f)); }); }
                if self.home.is_empty() { return; }
                ui.add_space(14.0);
                head(ui, t("Your projects"));
                let (mut open, mut gone, mut twin) = (None, None, None);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                    for (n, k) in self.home.iter().enumerate() {
                        let (r, a) = ui.allocate_exact_size(vec2(216.0, 164.0), Sense::click());
                        if !ui.is_rect_visible(r) { continue; }
                        ui.painter().rect(r, 10.0, PANEL, Stroke::new(1.0, if a.hovered() || a.has_focus() { AMBER } else { LINE }), StrokeKind::Inside);
                        let q = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(214.0, 118.0));
                        ui.painter().rect_filled(q, 9.0, BACK);
                        let c = self.covers.entry(k.id.clone()).or_insert_with(|| { let i = image::open(&k.cover).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1)); ui.ctx().load_texture("cover", ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), TextureOptions::LINEAR) });
                        let s = c.size_vec2();
                        if s.x > 1.0 { let z = (q.width() / s.x).min(q.height() / s.y); ui.painter().image(c.id(), Rect::from_center_size(q.center(), s * z), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                        ui.painter().with_clip_rect(r.shrink(8.0)).text(pos2(r.left() + 11.0, r.bottom() - 30.0), Align2::LEFT_CENTER, &k.name, FontId::proportional(13.0), TEXT);
                        ui.painter().text(pos2(r.left() + 11.0, r.bottom() - 13.0), Align2::LEFT_CENTER, short(k.length), FontId::proportional(11.0), DIM);
                        a.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &k.name));
                        if a.clicked() { open = Some(n); }
                        a.context_menu(|ui| { if ui.button(t("Duplicate")).clicked() { twin = Some(n); ui.close(); } if ui.button(t("Delete the project")).clicked() { gone = Some(n); ui.close(); } });
                    }
                });
                dim(ui, t("Right-click a project to duplicate or delete it."));
                if let Some(n) = open { let f = self.home[n].path.clone(); self.open_file(&f); }
                if let Some(n) = twin && let Ok(mut p) = files::read(&self.home[n].path) { p.id = vidiem_core::model::new_id(); p.name += " 2"; p.changed = vidiem_core::model::now_ms(); if let Err(e) = files::save(&p) { self.toast(e.to_string(), true); } self.home = files::list(); }
                if let Some(n) = gone { match files::remove(&self.home[n]) { Ok(()) => { self.home.remove(n); self.toast(t("Moved to the folder \"deleted\" beside the projects."), false); } Err(e) => self.toast(e.to_string(), true) } }
            });
        });
    }
}

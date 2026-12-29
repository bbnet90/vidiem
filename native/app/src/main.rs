mod ai; mod app; mod bin; mod captions; mod export;
mod fetch; mod extras; mod fall; mod files; mod home; mod icons; mod inspector; mod jobs; mod people; mod pin; mod record; mod stage; mod theme; mod timeline; mod tone; mod tr;
#[cfg(feature = "driver")] mod driver;
use std::sync::Arc;

fn main() -> eframe::Result {
    let args: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(std::path::PathBuf::from).collect();
    if args.first().is_some_and(|a| a == "--version") { println!("ViDiem {}", env!("CARGO_PKG_VERSION")); return Ok(()); }
    let args = args.into_iter().filter(|a| a.exists()).map(|a| a.canonicalize().unwrap_or(a)).collect();
    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    if let egui_wgpu::WgpuSetup::CreateNew(s) = &mut wgpu_options.wgpu_setup {
        s.power_preference = if std::env::var_os("VIDIEM_LOW").is_some() { wgpu::PowerPreference::LowPower } else { wgpu::PowerPreference::HighPerformance };
        s.device_descriptor = Arc::new(vidiem_engine::compositor::needs);
    }
    // The hidden desktop of the tests cannot wait for pictures
    #[cfg(feature = "driver")] { wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync; }
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).map(|i| { let i = i.to_rgba8(); egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() } }).unwrap_or_default();
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("ViDiem").with_app_id("io.github.bbnet90.ViDiem").with_inner_size([1440.0, 900.0]).with_min_inner_size([960.0, 600.0]).with_icon(icon).with_drag_and_drop(true), renderer: eframe::Renderer::Wgpu, wgpu_options, persist_window: false, ..Default::default() };
    eframe::run_native("ViDiem", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, args)))))
}

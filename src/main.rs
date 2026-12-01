#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod app;
mod camera;
mod checks;
mod copilot;
mod gltf;
mod ik;
mod io;
mod library;
mod llm;
mod mcp;
mod mesh;
mod openrouter;
mod prims;
mod refpose;
mod render;
mod rig;
mod settings;
mod templates;
mod voice;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([960.0, 640.0])
        .with_title("Puppeteer RS");
    // Title bar / taskbar icon (the .exe icon itself is embedded by build.rs).
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/puppeteer-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        depth_buffer: 24,
        multisampling: 4,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("Puppeteer RS", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

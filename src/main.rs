#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod adb;
mod app;
mod audio;
mod settings;
mod stream;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("SepScreen")
            .with_inner_size([320.0, 290.0])
            .with_icon(eframe::egui::IconData { rgba: include_bytes!("../assets/icon_128.rgba").to_vec(), width: 128, height: 128 })
            .with_min_inner_size([240.0, 240.0]),
        ..Default::default()
    };
    eframe::run_native("SepScreen", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

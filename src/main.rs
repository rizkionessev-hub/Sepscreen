#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod adb;
mod app;
mod audio;
#[cfg(windows)]
mod d3d11;
#[cfg(not(windows))]
#[path = "d3d11_stub.rs"]
mod d3d11;
mod fg_cpu;
mod hud;
mod overlay;
mod settings;
mod stream;
mod sysinfo;
mod yuv;
#[cfg(windows)]
mod win;
#[cfg(not(windows))]
mod win {
    /// Overlay layered hanya ada di Windows; di OS lain tidak menampilkan apa pun.
    pub struct Overlay;
    impl Overlay {
        pub fn new(_main_title: &str) -> Option<Overlay> {
            None
        }
        pub fn present(&mut self, _x: i32, _y: i32, _w: i32, _h: i32, _bgra: &[u8]) {}
    }
    pub fn ensure_high_perf_gpu() {}
}

fn main() -> eframe::Result {
    // paksa Windows memakai GPU performa tinggi (NVIDIA/AMD), bukan grafis bawaan Intel
    win::ensure_high_perf_gpu();
    let menu = app::menu_size();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(app::MAIN_TITLE)
            .with_inner_size(menu)
            .with_decorations(false) // titlebar digambar sendiri (kecil, ada ikon setting)
            .with_resizable(false) // menu ukurannya fix; jadi bisa diubah hanya saat layar HP tampil
            .with_icon(eframe::egui::IconData { rgba: include_bytes!("../assets/icon_128.rgba").to_vec(), width: 128, height: 128 })
            .with_min_inner_size([100.0, 100.0]),
        ..Default::default()
    };
    eframe::run_native(app::MAIN_TITLE, options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod adb;
mod app;
mod audio;
mod hud;
mod settings;
mod stream;
mod sysinfo;
mod yuv;
#[cfg(windows)]
mod win;
#[cfg(not(windows))]
mod win {
    pub fn setup_hud(_hud_title: &str, _main_title: &str) -> bool {
        true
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
            // wajib: eframe hanya meminta framebuffer beralpha kalau jendela utama transparan.
            // Tanpa ini jendela overlay statistik tidak bisa tembus pandang (jadi kotak hitam).
            // Jendela utama tetap menggambar penuh sendiri, jadi tampilannya tidak berubah.
            .with_transparent(true)
            .with_decorations(false) // titlebar digambar sendiri (kecil, ada ikon setting)
            .with_resizable(false) // menu ukurannya fix; jadi bisa diubah hanya saat layar HP tampil
            .with_icon(eframe::egui::IconData { rgba: include_bytes!("../assets/icon_128.rgba").to_vec(), width: 128, height: 128 })
            .with_min_inner_size([100.0, 100.0]),
        ..Default::default()
    };
    eframe::run_native(app::MAIN_TITLE, options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

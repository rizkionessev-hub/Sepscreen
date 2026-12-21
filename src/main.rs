#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod adb;
mod app;
mod audio;
mod glass;
mod hud;
mod overlay;
mod settings;
mod stream;
mod sysinfo;
mod wvideo;
mod yuv;
#[cfg(windows)]
mod win;
#[cfg(not(windows))]
mod win {
    /// Overlay layered hanya ada di Windows; di OS lain tidak menampilkan apa pun.
    pub struct Overlay;
    impl Overlay {
        pub fn new(_main_title: &str, _hide_from_capture: bool) -> Option<Overlay> {
            None
        }
        pub fn present(&mut self, _x: i32, _y: i32, _w: i32, _h: i32, _bgra: &[u8]) {}
    }
    pub fn clear_gpu_preference() {}
}

/// Opsi jendela; `api` memilih backend grafis: OpenGL (glow) atau wgpu (Direct3D 12 / Vulkan).
fn native_options(api: u8) -> eframe::NativeOptions {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew};
    let mut o = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(app::MAIN_TITLE)
            .with_inner_size(app::menu_size())
            .with_decorations(false) // titlebar digambar sendiri (kecil, ada ikon setting)
            .with_resizable(false) // menu ukurannya fix; jadi bisa diubah hanya saat layar HP tampil
            .with_icon(eframe::egui::IconData { rgba: include_bytes!("../assets/icon_128.rgba").to_vec(), width: 128, height: 128 })
            .with_min_inner_size([100.0, 100.0]),
        ..Default::default()
    };
    // Jika fitur glow dan wgpu sama-sama aktif, eframe memilih wgpu sebagai default: OpenGL/Software harus eksplisit Glow.
    o.renderer = eframe::Renderer::Glow;
    if api == settings::API_D3D12 || api == settings::API_VULKAN {
        o.renderer = eframe::Renderer::Wgpu;
        let mut setup = WgpuSetupCreateNew::default();
        setup.instance_descriptor.backends =
            if api == settings::API_D3D12 { eframe::wgpu::Backends::DX12 } else { eframe::wgpu::Backends::VULKAN };
        // pilihan GPU biasa (tidak dipaksa ke GPU diskrit), supaya satu GPU dengan OBS dan penangkapan jendela normal
        setup.power_preference = eframe::wgpu::PowerPreference::None;
        o.wgpu_options.wgpu_setup = WgpuSetup::CreateNew(setup);
    }
    o
}

fn main() -> eframe::Result {
    // versi lama memaksa GPU performa tinggi lewat registry Windows; cabut supaya OBS bisa menangkap jendela ini
    win::clear_gpu_preference();
    let api = settings::Settings::load().renderer;
    let res = eframe::run_native(app::MAIN_TITLE, native_options(api), Box::new(|cc| Ok(Box::new(app::App::new(cc)))));
    match res {
        // backend wgpu yang dipilih gagal dimulai (driver/GPU tidak mendukung): kembali ke OpenGL dan beri tahu pengguna
        Err(e) if api == settings::API_D3D12 || api == settings::API_VULKAN => {
            let name = if api == settings::API_D3D12 { "Direct3D 12" } else { "Vulkan" };
            let mut s = settings::Settings::load();
            s.renderer = settings::API_GL;
            s.save();
            app::set_startup_notice(format!("{name} gagal dimulai ({e}). Kembali ke OpenGL."));
            eframe::run_native(
                app::MAIN_TITLE,
                native_options(settings::API_GL),
                Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
            )
        }
        other => other,
    }
}

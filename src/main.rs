#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod adb;
mod app;
mod audio;
mod control;
mod glass;
mod hud;
mod log;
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

/// Opsi jendela; `api` memilih backend grafis: wgpu (Direct3D 12 / Vulkan) atau OpenGL lewat glow
/// (OpenGL, OpenGL ES, dan Direct3D 11 lewat ANGLE; jenis konteksnya dipilih lewat variabel SEPSCREEN_GL_API).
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

/// Urutan API yang dicoba. Otomatis: OpenGL dulu, lalu yang lain sampai ada yang bisa jalan. Software memakai OpenGL untuk UI.
fn plan(api: u8) -> Vec<u8> {
    use settings::*;
    let mut v = match api {
        API_AUTO => {
            let mut v = vec![API_GL, API_GLES, API_D3D12, API_VULKAN];
            if cfg!(windows) && angle_present() {
                v.push(API_D3D11);
            }
            v
        }
        API_SOFT => vec![API_GL],
        x => vec![x],
    };
    if !v.contains(&API_GL) {
        v.push(API_GL); // cadangan terakhir
    }
    v
}

fn set_gl_env(api: u8) {
    match api {
        settings::API_D3D11 => std::env::set_var("SEPSCREEN_GL_API", "d3d11"),
        settings::API_GLES => std::env::set_var("SEPSCREEN_GL_API", "gles"),
        _ => std::env::remove_var("SEPSCREEN_GL_API"),
    }
}

fn main() -> eframe::Result {
    use settings::*;
    // versi lama memaksa GPU performa tinggi lewat registry Windows; cabut supaya OBS bisa menangkap jendela ini
    win::clear_gpu_preference();
    log::rotate();
    log::sys(&format!("SepScreen {} mulai", app::VERSION_TAG));

    let mut s = Settings::load();
    let mut notice = String::new();
    // pengaman: start terakhir dengan API non-default tidak pernah sempat menggambar satu frame (crash/hang) -> kembali ke OpenGL
    if s.boot_check == 1 && matches!(s.renderer, API_D3D11 | API_D3D12 | API_VULKAN | API_GLES) {
        notice = format!("{} gagal dimulai pada percobaan sebelumnya. Kembali ke OpenGL.", api_name(s.renderer));
        log::sys(&notice);
        s.renderer = API_GL;
    }
    if s.renderer == API_D3D11 && !(cfg!(windows) && angle_present()) {
        notice = "Direct3D 11 butuh libEGL.dll dan libGLESv2.dll (ANGLE) di folder SepScreen. Kembali ke OpenGL.".into();
        log::sys(&notice);
        s.renderer = API_GL;
    }
    s.boot_check = if matches!(s.renderer, API_D3D11 | API_D3D12 | API_VULKAN | API_GLES) { 1 } else { 0 };
    s.save();

    let chosen = s.renderer;
    let mut last: Option<eframe::Result> = None;
    for api in plan(chosen) {
        set_gl_env(api);
        if !notice.is_empty() {
            app::set_startup_notice(notice.clone());
        }
        log::sys(&format!("Mencoba API grafis: {}", api_name(api)));
        match eframe::run_native(app::MAIN_TITLE, native_options(api), Box::new(|cc| Ok(Box::new(app::App::new(cc))))) {
            Ok(()) => {
                last = Some(Ok(()));
                break;
            }
            Err(e) => {
                log::sys(&format!("{} gagal dimulai: {e}", api_name(api)));
                notice = format!("{} gagal dimulai ({e}). Dicoba API lain.", api_name(api));
                if chosen != API_AUTO && api != API_GL {
                    // pilihan tetap yang gagal: ingat OpenGL supaya start berikutnya langsung normal
                    let mut c = Settings::load();
                    c.renderer = API_GL;
                    c.boot_check = 0;
                    c.save();
                    notice = format!("{} gagal dimulai ({e}). Kembali ke OpenGL.", api_name(api));
                }
                last = Some(Err(e));
            }
        }
    }
    // tutup semua yang dibuka SepScreen: server ADB (adb.exe) ikut dimatikan
    adb::shutdown();
    log::sys("SepScreen ditutup.");
    last.unwrap_or(Ok(()))
}

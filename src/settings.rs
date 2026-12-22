//! Pengaturan yang disimpan di sepscreen.cfg (sebelah exe).
use std::path::PathBuf;

/// Pilihan API grafis (disimpan di `renderer`): 0 OpenGL, 1 Software (CPU), 2 Direct3D 12, 3 Vulkan,
/// 4 Otomatis, 5 Direct3D 11 (lewat ANGLE), 6 OpenGL ES.
pub const API_GL: u8 = 0;
pub const API_SOFT: u8 = 1;
pub const API_D3D12: u8 = 2;
pub const API_VULKAN: u8 = 3;
pub const API_AUTO: u8 = 4;
pub const API_D3D11: u8 = 5;
pub const API_GLES: u8 = 6;

pub fn api_name(api: u8) -> &'static str {
    match api {
        API_SOFT => "Software",
        API_D3D12 => "Direct3D 12",
        API_VULKAN => "Vulkan",
        API_AUTO => "Otomatis",
        API_D3D11 => "Direct3D 11",
        API_GLES => "OpenGL ES",
        _ => "OpenGL",
    }
}

/// Direct3D 11 dijalankan lewat ANGLE: butuh libEGL.dll dan libGLESv2.dll di folder yang sama dengan sepscreen.exe.
pub fn angle_present() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("libEGL.dll").exists() && d.join("libGLESv2.dll").exists()))
        .unwrap_or(false)
}

pub const SIZES: [u32; 9] = [480, 720, 1024, 1280, 1600, 1920, 2560, 3840, 0]; // sisi terpanjang; 0 = ukuran asli HP
pub const FPS: [u32; 8] = [15, 24, 30, 45, 60, 90, 120, 144];
pub const BITRATES: [u32; 12] = [1, 2, 3, 4, 6, 8, 12, 16, 20, 30, 40, 50]; // Mbps

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub max_size: u32,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub audio: bool,
    /// HP boleh dikendalikan dari PC (mouse, keyboard, scroll); mati = hanya melihat
    pub control: bool,
    /// 0 = GPU (shader), 1 = CPU
    pub renderer: u8,
    /// 1 = start terakhir dengan API non-default belum sempat menggambar satu frame pun (pengaman crash)
    pub boot_check: u8,
    /// Overlay statistik dikecualikan dari semua capture (WDA_EXCLUDEFROMCAPTURE). Default mati: overlay adalah jendela terpisah,
    /// jadi Window Capture OBS atas jendela utama tidak menangkapnya; pengecualian ini hanya perlu kalau memakai Display Capture.
    pub hud_hide_capture: bool,
    // overlay statistik (jendela terpisah)
    pub hud_on: bool,
    pub hud_fps: bool,
    pub hud_ping: bool,
    pub hud_delay: bool,
    pub hud_render: bool,
    pub hud_graph: bool,
    /// 0 kiri atas, 1 kanan atas, 2 kiri bawah, 3 kanan bawah
    pub hud_corner: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            max_size: 1024,
            fps: 30,
            bitrate_mbps: 6,
            audio: true,
            control: true,
            renderer: 0,
            boot_check: 0,
            hud_hide_capture: false,
            hud_on: true,
            hud_fps: true,
            hud_ping: true,
            hud_delay: true,
            hud_render: false,
            hud_graph: false,
            hud_corner: 0,
        }
    }
}

pub fn size_label(s: u32) -> String {
    match s {
        0 => "Asli HP".into(),
        2560 => "2K".into(),
        3840 => "4K".into(),
        _ => format!("{s}p"),
    }
}

fn path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("sepscreen.cfg")))
        .unwrap_or_else(|| PathBuf::from("sepscreen.cfg"))
}

impl Settings {
    /// Dipanggil setelah frame pertama tergambar: API grafis yang dipilih terbukti jalan.
    pub fn clear_boot_check() {
        let mut s = Settings::load();
        if s.boot_check != 0 {
            s.boot_check = 0;
            s.save();
        }
    }

    pub fn load() -> Settings {
        let mut s = Settings::default();
        if let Ok(txt) = std::fs::read_to_string(path()) {
            for line in txt.lines() {
                let Some((k, v)) = line.split_once('=') else { continue };
                match (k.trim(), v.trim()) {
                    ("max_size", v) => s.max_size = v.parse().unwrap_or(s.max_size),
                    ("fps", v) => s.fps = v.parse().unwrap_or(s.fps),
                    ("bitrate_mbps", v) => s.bitrate_mbps = v.parse().unwrap_or(s.bitrate_mbps),
                    ("audio", v) => s.audio = v != "0",
                    ("control", v) => s.control = v != "0",
                    ("renderer", v) => s.renderer = v.parse::<u8>().map(|c| c.min(API_GLES)).unwrap_or(s.renderer),
                    ("boot_check", v) => s.boot_check = if v == "1" { 1 } else { 0 },
                    ("hide_capture", v) => s.hud_hide_capture = v == "1",
                    ("hud_on", v) => s.hud_on = v != "0",
                    ("hud_fps", v) => s.hud_fps = v != "0",
                    ("hud_ping", v) => s.hud_ping = v != "0",
                    ("hud_delay", v) => s.hud_delay = v != "0",
                    ("hud_render", v) => s.hud_render = v != "0",
                    ("hud_graph", v) => s.hud_graph = v != "0",
                    ("hud_corner", v) => s.hud_corner = v.parse::<u8>().map(|c| c.min(3)).unwrap_or(s.hud_corner),
                    _ => {}
                }
            }
        }
        s
    }

    pub fn save(&self) {
        let txt = format!(
            "max_size={}\nfps={}\nbitrate_mbps={}\naudio={}\ncontrol={}\nrenderer={}\nboot_check={}\nhide_capture={}\nhud_on={}\nhud_fps={}\nhud_ping={}\nhud_delay={}\nhud_render={}\nhud_graph={}\nhud_corner={}\n",
            self.max_size,
            self.fps,
            self.bitrate_mbps,
            self.audio as u8,
            self.control as u8,
            self.renderer,
            self.boot_check,
            self.hud_hide_capture as u8,
            self.hud_on as u8,
            self.hud_fps as u8,
            self.hud_ping as u8,
            self.hud_delay as u8,
            self.hud_render as u8,
            self.hud_graph as u8,
            self.hud_corner
        );
        let _ = std::fs::write(path(), txt);
    }
}

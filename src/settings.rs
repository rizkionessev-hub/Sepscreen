//! Pengaturan yang disimpan di sepscreen.cfg (sebelah exe).
use std::path::PathBuf;

/// Pilihan API grafis (disimpan di `renderer`): 0 OpenGL, 1 Software (CPU), 2 Direct3D 12, 3 Vulkan.
pub const API_GL: u8 = 0;
pub const API_SOFT: u8 = 1;
pub const API_D3D12: u8 = 2;
pub const API_VULKAN: u8 = 3;

pub const SIZES: [u32; 9] = [480, 720, 1024, 1280, 1600, 1920, 2560, 3840, 0]; // sisi terpanjang; 0 = ukuran asli HP
pub const FPS: [u32; 8] = [15, 24, 30, 45, 60, 90, 120, 144];
pub const BITRATES: [u32; 12] = [1, 2, 3, 4, 6, 8, 12, 16, 20, 30, 40, 50]; // Mbps
/// Anti-aliasing: 0 = mati, selain itu jumlah sampel per piksel layar
pub const AA_LEVELS: [u32; 5] = [0, 2, 4, 8, 16];
/// Frame generation: 0 = mati, selain itu jumlah frame yang ditampilkan per frame asli
pub const FG_LEVELS: [u32; 4] = [0, 2, 3, 4];

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub max_size: u32,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub audio: bool,
    /// 0 = GPU (shader), 1 = CPU
    pub renderer: u8,
    pub aa: u32,
    pub fg: u32,
    /// Auto Optimize: tuas AA/FG diturunkan otomatis kalau renderer kewalahan
    pub auto_opt: bool,
    /// Overlay statistik dikecualikan dari capture (OBS tidak melihatnya). Mati = overlay ikut tertangkap.
    pub hud_hide_obs: bool,
    /// Windows: setel SepScreen ke GPU performa tinggi (NVIDIA/AMD). Mati = pengaturan itu dihapus lagi.
    pub force_gpu: bool,
    // overlay statistik (jendela terpisah, tidak ikut tertangkap Window Capture)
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
            renderer: 0,
            aa: 0,
            fg: 0,
            auto_opt: true,
            hud_hide_obs: true,
            force_gpu: true,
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

pub fn fg_label(f: u32) -> String {
    if f == 0 { "Mati".into() } else { format!("{f}x") }
}

pub fn aa_label(a: u32) -> String {
    if a == 0 { "Mati".into() } else { format!("{a}x") }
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
                    ("aa", v) => s.aa = v.parse::<u32>().ok().filter(|a| AA_LEVELS.contains(a)).unwrap_or(s.aa),
                    ("autoopt", v) => s.auto_opt = v == "1",
                    ("hudobs", v) => s.hud_hide_obs = v == "1",
                    ("forcegpu", v) => s.force_gpu = v == "1",
                    ("fg", v) => s.fg = v.parse::<u32>().ok().filter(|a| FG_LEVELS.contains(a)).unwrap_or(s.fg),
                    ("renderer", v) => s.renderer = v.parse::<u8>().map(|c| c.min(API_VULKAN)).unwrap_or(s.renderer),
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
            "max_size={}\nfps={}\nbitrate_mbps={}\naudio={}\nrenderer={}\naa={}\nfg={}\nautoopt={}\nhudobs={}\nforcegpu={}\nhud_on={}\nhud_fps={}\nhud_ping={}\nhud_delay={}\nhud_render={}\nhud_graph={}\nhud_corner={}\n",
            self.max_size,
            self.fps,
            self.bitrate_mbps,
            self.audio as u8,
            self.renderer,
            self.aa,
            self.fg,
            self.auto_opt as u8,
            self.hud_hide_obs as u8,
            self.force_gpu as u8,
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

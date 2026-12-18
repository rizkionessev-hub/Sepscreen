//! Pengaturan yang disimpan di sepscreen.cfg (sebelah exe).
use std::path::PathBuf;

pub const SIZES: [u32; 7] = [480, 720, 1024, 1280, 1600, 1920, 0]; // 0 = ukuran asli HP
pub const FPS: [u32; 5] = [15, 24, 30, 45, 60];
pub const BITRATES: [u32; 9] = [1, 2, 3, 4, 6, 8, 12, 16, 20]; // Mbps

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub max_size: u32,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub audio: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { max_size: 1024, fps: 30, bitrate_mbps: 6, audio: true }
    }
}

pub fn size_label(s: u32) -> String {
    if s == 0 { "Asli HP".into() } else { format!("{s}p") }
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
                    _ => {}
                }
            }
        }
        s
    }

    pub fn save(&self) {
        let txt = format!(
            "max_size={}\nfps={}\nbitrate_mbps={}\naudio={}\n",
            self.max_size, self.fps, self.bitrate_mbps, self.audio as u8
        );
        let _ = std::fs::write(path(), txt);
    }
}

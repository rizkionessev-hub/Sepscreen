//! Pembungkus perintah ADB: daftar perangkat, koneksi WiFi (debugging nirkabel), pairing.
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub serial: String,
    pub name: String,
    pub wifi: bool,
    pub ready: bool,
}

/// Cari adb: folder `adb/` di sebelah exe, lalu sebelah exe, terakhir PATH.
pub fn adb_path() -> PathBuf {
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            for p in [dir.join("adb").join(exe), dir.join(exe)] {
                if p.exists() {
                    return p;
                }
            }
        }
    }
    PathBuf::from(exe)
}

pub fn command(args: &[&str]) -> Command {
    let mut c = Command::new(adb_path());
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

pub fn run(args: &[&str]) -> Result<String, String> {
    let out = command(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("adb tidak ditemukan ({e}). Taruh folder 'adb' di sebelah sepscreen."))?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(s)
}

pub fn devices() -> Vec<Device> {
    let Ok(txt) = run(&["devices", "-l"]) else { return vec![] };
    let mut list: Vec<Device> = Vec::new();
    for line in txt.lines().skip(1) {
        let mut it = line.split_whitespace();
        let (Some(serial), Some(state)) = (it.next(), it.next()) else { continue };
        if serial.starts_with('*') {
            continue;
        }
        let mut model = String::new();
        for tok in line.split_whitespace() {
            if let Some(m) = tok.strip_prefix("model:") {
                model = m.replace('_', " ");
            }
        }
        let wifi = serial.contains(':') || serial.contains("_adb-tls");
        let ready = state == "device";
        let name = if !model.is_empty() {
            model
        } else if state == "unauthorized" {
            "Belum diizinkan (cek layar HP)".into()
        } else {
            serial.to_string()
        };
        list.push(Device { serial: serial.to_string(), name, wifi, ready });
    }
    // buang duplikat WiFi (nama mdns "adb-xxx" dan ip:port untuk HP yang sama)
    let snapshot = list.clone();
    list.retain(|d| {
        !(d.wifi
            && d.serial.starts_with("adb-")
            && snapshot.iter().any(|o| o.wifi && o.serial != d.serial && o.name == d.name))
    });
    list
}

/// Cari HP yang menyalakan Debugging nirkabel (mDNS) lalu `adb connect`. Mengembalikan jumlah yang tersambung.
pub fn connect_wifi() -> Result<usize, String> {
    let txt = run(&["mdns", "services"])?;
    let mut n = 0;
    for line in txt.lines() {
        if !line.contains("_adb-tls-connect") {
            continue;
        }
        if let Some(addr) = line.split_whitespace().last() {
            if addr.contains(':') {
                let out = run(&["connect", addr])?;
                if out.contains("connected to") || out.contains("already connected") {
                    n += 1;
                }
            }
        }
    }
    Ok(n)
}

pub fn pair(addr: &str, code: &str) -> Result<String, String> {
    run(&["pair", addr.trim(), code.trim()]).map(|s| s.trim().to_string())
}

/// Tutup server ADB (adb.exe di latar belakang) saat SepScreen keluar, dan catat di sepscreen.log.
pub fn shutdown() {
    crate::log::sys("Menutup ADB (adb kill-server)...");
    match run(&["kill-server"]) {
        Ok(out) if out.trim().is_empty() => crate::log::sys("ADB ditutup."),
        Ok(out) => crate::log::sys(&format!("ADB ditutup. ({})", out.trim().replace('\n', " "))),
        Err(e) => crate::log::sys(&format!("ADB tidak bisa ditutup: {e}")),
    }
}

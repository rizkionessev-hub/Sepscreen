//! Catatan singkat ke sepscreen.log (sebelah exe): mulai/tutup aplikasi, sesi mirroring, dan penutupan ADB.
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

fn path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("sepscreen.log")))
        .unwrap_or_else(|| PathBuf::from("sepscreen.log"))
}

#[cfg(windows)]
fn now() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}.{:02}.{:02}", t.wHour, t.wMinute, t.wSecond)
}

#[cfg(not(windows))]
fn now() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86_400;
    format!("{:02}.{:02}.{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// Mulai log baru bila file sudah besar (dipanggil sekali saat start).
pub fn rotate() {
    if let Ok(m) = std::fs::metadata(path()) {
        if m.len() > 200_000 {
            let _ = std::fs::remove_file(path());
        }
    }
}

pub fn sys(msg: &str) {
    let _g = LOCK.lock();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path()) {
        let _ = writeln!(f, "{} [SISTEM] {}", now(), msg);
    }
}

//! Windows: pembersihan pengaturan GPU yang ditulis versi lama SepScreen.
fn reg(args: &[&str]) -> Option<(bool, String)> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    Some((out.status.success(), String::from_utf8_lossy(&out.stdout).to_string()))
}

/// Versi lama SepScreen menyetel dirinya ke GPU "Performa tinggi" lewat registry (Pengaturan > Tampilan > Grafis). Kalau OBS
/// jalan di GPU lain, OBS bisa gagal menangkap jendela SepScreen. Fungsi ini menghapus nilai itu (hanya yang ditulis SepScreen,
/// GpuPreference=2) supaya Windows memilih GPU seperti biasa. Pilihan GPU berlaku untuk proses baru, jadi SepScreen menjalankan
/// dirinya sekali lagi lalu keluar (sebelum jendela muncul).
pub fn clear_gpu_preference() {
    if std::env::var_os("SEPSCREEN_GPU_RELAUNCH").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let exe_s = exe.to_string_lossy().to_string();
    let key = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";
    let has = matches!(reg(&["query", key, "/v", &exe_s]), Some((true, out)) if out.contains("GpuPreference=2"));
    if has
        && matches!(reg(&["delete", key, "/v", &exe_s, "/f"]), Some((true, _)))
        && std::process::Command::new(&exe).env("SEPSCREEN_GPU_RELAUNCH", "1").spawn().is_ok()
    {
        std::process::exit(0);
    }
}

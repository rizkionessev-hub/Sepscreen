//! Trik Windows untuk jendela overlay statistik:
//! - dikecualikan dari semua capture (OBS Window/Display Capture, screenshot): WDA_EXCLUDEFROMCAPTURE
//! - dimiliki jendela utama (selalu di atasnya, ikut minimize, tapi tidak melayang di atas aplikasi lain)
//! - tidak bisa diklik (klik tembus), tidak muncul di taskbar, tidak mencuri fokus
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, GWLP_HWNDPARENT, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};

struct Find {
    pid: u32,
    title: Vec<u16>,
    found: Option<HWND>,
}

unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
    let f = &mut *(lp as *mut Find);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != f.pid {
        return 1;
    }
    let mut buf = [0u16; 128];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n > 0 && buf[..n as usize] == f.title[..] {
        f.found = Some(hwnd);
        return 0;
    }
    1
}

/// Cari jendela milik proses ini berdasarkan judul persis.
fn find(title: &str) -> Option<HWND> {
    let mut f = Find { pid: unsafe { GetCurrentProcessId() }, title: title.encode_utf16().collect(), found: None };
    unsafe {
        EnumWindows(Some(each), &mut f as *mut Find as LPARAM);
    }
    f.found
}

/// Pasang semua sifat overlay. Mengembalikan true kalau jendela sudah ketemu dan
/// pengecualian capture berhasil dipasang (Windows 10 versi 2004 ke atas).
pub fn setup_hud(hud_title: &str, main_title: &str) -> bool {
    let (Some(hud), Some(main)) = (find(hud_title), find(main_title)) else { return false };
    unsafe {
        SetWindowLongPtrW(hud, GWLP_HWNDPARENT, main as isize);
        let ex = GetWindowLongPtrW(hud, GWL_EXSTYLE);
        let add = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        SetWindowLongPtrW(hud, GWL_EXSTYLE, ex | add as isize);
        SetWindowPos(hud, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        SetWindowDisplayAffinity(hud, WDA_EXCLUDEFROMCAPTURE) != 0
    }
}

// Petunjuk driver: pakai GPU diskrit (laptop Optimus / AMD hybrid). Diekspor dari exe lewat build.rs.
#[no_mangle]
#[used]
#[allow(non_upper_case_globals)]
pub static NvOptimusEnablement: u32 = 1;
#[no_mangle]
#[used]
#[allow(non_upper_case_globals)]
pub static AmdPowerXpressRequestHighPerformance: u32 = 1;

fn reg(args: &[&str]) -> Option<(bool, String)> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .ok()?;
    Some((out.status.success(), String::from_utf8_lossy(&out.stdout).to_string()))
}

/// Windows memilih GPU per aplikasi (Pengaturan > Tampilan > Grafis). Untuk PC dengan grafis Intel bawaan
/// + kartu NVIDIA/AMD, OpenGL biasanya jatuh ke Intel. Fungsi ini menyetel SepScreen ke "Performa tinggi"
/// (kunci HKCU, tidak butuh admin). Pilihan baru berlaku untuk proses baru, jadi kalau baru saja diubah,
/// SepScreen menjalankan dirinya sekali lagi lalu keluar (sebelum jendela muncul).
pub fn ensure_high_perf_gpu() {
    if std::env::var_os("SEPSCREEN_GPU_RELAUNCH").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let exe_s = exe.to_string_lossy().to_string();
    let key = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";
    if let Some((true, out)) = reg(&["query", key, "/v", &exe_s]) {
        if out.contains("GpuPreference=2") {
            return;
        }
    }
    let ok = matches!(reg(&["add", key, "/v", &exe_s, "/t", "REG_SZ", "/d", "GpuPreference=2;", "/f"]), Some((true, _)));
    if ok && std::process::Command::new(&exe).env("SEPSCREEN_GPU_RELAUNCH", "1").spawn().is_ok() {
        std::process::exit(0);
    }
}

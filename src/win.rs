//! Windows: overlay statistik sebagai jendela "layered" dengan bitmap alpha per-piksel (UpdateLayeredWindow),
//! cara standar overlay (MSI Afterburner, Rainmeter). Tidak bergantung pada OpenGL/driver/GPU, jadi pasti tembus pandang.
//! - dikecualikan dari semua capture (OBS Window/Display Capture, screenshot): WDA_EXCLUDEFROMCAPTURE
//! - dimiliki jendela utama (selalu di atasnya, ikut minimize, tapi tidak melayang di atas aplikasi lain)
//! - klik tembus (WS_EX_TRANSPARENT + WM_NCHITTEST), tidak muncul di taskbar, tidak mencuri fokus
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
    RegisterClassW, SetWindowDisplayAffinity, ShowWindow, UpdateLayeredWindow, HTTRANSPARENT, MA_NOACTIVATE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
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

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Jendela overlay: dibuat di thread UI (pesannya dilayani event loop winit), dihancurkan saat di-drop.
pub struct Overlay {
    hwnd: HWND,
    shown: bool,
}

impl Overlay {
    /// `main_title`: judul jendela utama, dijadikan pemilik overlay.
    pub fn new(main_title: &str, hide_from_capture: bool) -> Option<Overlay> {
        let owner = find(main_title)?;
        unsafe {
            let hinst = GetModuleHandleW(null());
            let class = wide("SepScreenHudLayer");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(overlay_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc); // 0 kalau kelas sudah terdaftar: tidak masalah
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                owner,
                null_mut(),
                hinst,
                null::<c_void>(),
            );
            if hwnd.is_null() {
                return None;
            }
            // Windows 10 versi 2004 ke atas; di versi lama gagal dan overlay ikut tertangkap capture (tidak fatal).
            // Bisa dimatikan dari menu ("Sembunyikan overlay dari OBS") kalau OBS ikut terganggu.
            if hide_from_capture {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            Some(Overlay { hwnd, shown: false })
        }
    }

    /// Tampilkan bitmap BGRA (premultiplied alpha) berukuran w x h di posisi layar (x, y) dalam piksel.
    pub fn present(&mut self, x: i32, y: i32, w: i32, h: i32, bgra: &[u8]) {
        if w <= 0 || h <= 0 || bgra.len() < (w * h * 4) as usize {
            return;
        }
        unsafe {
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // negatif = baris pertama di atas
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !dib.is_null() && !bits.is_null() {
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, (w * h * 4) as usize);
                let old = SelectObject(mem, dib);
                let dst = POINT { x, y };
                let size = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(self.hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mem, old);
            }
            if !dib.is_null() {
                DeleteObject(dib);
            }
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            if !self.shown {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
        }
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
    let has = matches!(reg(&["query", key, "/v", &exe_s]), Some((true, out)) if out.contains("GpuPreference=2"));
    let force = crate::settings::Settings::load().force_gpu;
    let changed = if force && !has {
        matches!(reg(&["add", key, "/v", &exe_s, "/t", "REG_SZ", "/d", "GpuPreference=2;", "/f"]), Some((true, _)))
    } else if !force && has {
        // dimatikan pengguna: hapus nilai yang kita tulis supaya Windows kembali memilih GPU sendiri
        matches!(reg(&["delete", key, "/v", &exe_s, "/f"]), Some((true, _)))
    } else {
        false
    };
    if changed && std::process::Command::new(&exe).env("SEPSCREEN_GPU_RELAUNCH", "1").spawn().is_ok() {
        std::process::exit(0);
    }
}

use crate::adb::{self, Device};
use crate::hud::{self, Stats};
use crate::settings::{self, Settings};
use crate::stream::Session;
use crate::yuv::{Pending, YuvRenderer};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// tema "liquid glass" hitam: warna dan penggambar kaca ada di glass.rs
use crate::win;
use crate::glass::{
    self, backdrop, connect_button, glass_card, BtnMode, glass_shape, ACCENT, ACCENT_HI, ACCENT_LO, BG_DARK, CARD, ERR, LINE, MUTED, TEXT,
};
static STARTUP_NOTICE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Pesan untuk menu saat start (mis. backend grafis gagal dan kembali ke OpenGL).
pub fn set_startup_notice(msg: String) {
    *STARTUP_NOTICE.lock().unwrap() = msg;
}

/// Jalankan ulang SepScreen (dipakai saat pindah backend grafis: backend hanya bisa dipilih saat start).
fn relaunch() -> ! {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
    }
    std::process::exit(0)
}

pub const MAIN_TITLE: &str = "SepScreen";
/// Naikkan tiap rilis; tampil di titlebar.
pub const VERSION_TAG: &str = "v0.9.7";
/// tinggi titlebar kecil buatan sendiri
const TITLE_H: f32 = 24.0;

/// Potong teks panjang dengan "…" supaya combo tidak melebar melewati kolomnya.
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let t: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{t}…")
    }
}

/// Opsi tekstur jalur CPU: anti-aliasing aktif -> mipmap trilinear (halus saat video diperkecil).
/// Lebar menu tetap; tinggi menyesuaikan isi (dihitung tiap frame, lihat `App::menu`).
const MENU_W: f32 = 352.0;
const MENU_H_DEFAULT: f32 = TITLE_H + 268.0;

pub fn menu_size() -> Vec2 {
    Vec2::new(MENU_W, MENU_H_DEFAULT)
}

/// Ikon robot Android: kepala setengah lingkaran + antena + mata, badan, lengan, kaki.
fn icon_android(p: &egui::Painter, c: Pos2, col: Color32, eye: Color32) {
    let st = Stroke::new(1.1_f32, col);
    // kepala (setengah lingkaran)
    let hc = c + Vec2::new(0.0, -1.5);
    let pts: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = (180.0_f32 + 180.0 * i as f32 / 12.0).to_radians();
            hc + Vec2::new(a.cos(), a.sin()) * 5.5
        })
        .collect();
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    // antena
    p.line_segment([hc + Vec2::new(-2.6, -3.6), hc + Vec2::new(-4.0, -6.0)], st);
    p.line_segment([hc + Vec2::new(2.6, -3.6), hc + Vec2::new(4.0, -6.0)], st);
    // mata
    p.circle_filled(hc + Vec2::new(-2.0, -2.0), 0.9, eye);
    p.circle_filled(hc + Vec2::new(2.0, -2.0), 0.9, eye);
    // badan, lengan, kaki
    p.rect_filled(Rect::from_min_size(c + Vec2::new(-5.5, -0.2), Vec2::new(11.0, 7.0)), 1.0_f32, col);
    p.rect_filled(Rect::from_min_size(c + Vec2::new(-8.2, -0.2), Vec2::new(2.0, 5.5)), 1.0_f32, col);
    p.rect_filled(Rect::from_min_size(c + Vec2::new(6.2, -0.2), Vec2::new(2.0, 5.5)), 1.0_f32, col);
    p.rect_filled(Rect::from_min_size(c + Vec2::new(-3.6, 6.4), Vec2::new(2.2, 3.0)), 1.0_f32, col);
    p.rect_filled(Rect::from_min_size(c + Vec2::new(1.4, 6.4), Vec2::new(2.2, 3.0)), 1.0_f32, col);
}

/// Ikon WiFi: titik + tiga busur.
fn icon_wifi(p: &egui::Painter, c: Pos2, col: Color32) {
    let st = Stroke::new(1.6_f32, col);
    let o = c + Vec2::new(0.0, 5.0);
    p.circle_filled(o, 1.5, col);
    for r in [4.5_f32, 8.0, 11.5] {
        let pts: Vec<Pos2> = (0..=12)
            .map(|i| {
                let a = (-135.0_f32 + 90.0 * i as f32 / 12.0).to_radians();
                o + Vec2::new(a.cos(), a.sin()) * r
            })
            .collect();
        p.add(egui::Shape::line(pts, st));
    }
}

/// Ikon USB: batang dengan ujung panah, cabang kotak dan bulat.
fn icon_usb(p: &egui::Painter, c: Pos2, col: Color32) {
    let st = Stroke::new(1.5_f32, col);
    let bot = c + Vec2::new(0.0, 7.0);
    let top = c + Vec2::new(0.0, -8.0);
    p.circle_filled(bot, 2.4, col);
    p.line_segment([bot, top + Vec2::new(0.0, 2.0)], st);
    p.add(egui::Shape::convex_polygon(
        vec![top, top + Vec2::new(-3.0, 4.0), top + Vec2::new(3.0, 4.0)],
        col,
        Stroke::NONE,
    ));
    // cabang kiri -> kotak
    let l = c + Vec2::new(-5.5, -2.5);
    p.line_segment([c + Vec2::new(0.0, 2.0), c + Vec2::new(-5.5, 0.0)], st);
    p.line_segment([c + Vec2::new(-5.5, 0.0), l], st);
    p.rect_filled(Rect::from_center_size(l + Vec2::new(0.0, -1.0), Vec2::splat(3.4)), 0.0, col);
    // cabang kanan -> bulat
    let r = c + Vec2::new(5.5, -4.5);
    p.line_segment([c + Vec2::new(0.0, -1.0), c + Vec2::new(5.5, -3.0)], st);
    p.line_segment([c + Vec2::new(5.5, -3.0), r], st);
    p.circle_filled(r + Vec2::new(0.0, -1.0), 2.0, col);
}

fn apply_theme(ctx: &egui::Context) {
    glass::apply_theme(ctx);
}

#[derive(Clone, Copy, PartialEq)]
enum Tb {
    None,
    Gear,
    Min,
    Close,
}

/// Titlebar mini: area seret + tombol [minimize] [setting] [X], semuanya kecil. Mengembalikan tombol yang diklik.
fn titlebar(ui: &mut egui::Ui, bar: Rect, title: bool) -> Tb {
    let ctx = ui.ctx().clone();
    let drag = ui.interact(bar, egui::Id::new("tb_drag"), egui::Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if title {
        let cy = bar.center().y;
        ui.painter().circle_filled(Pos2::new(bar.left() + 12.0, cy), 3.0, ACCENT);
        let t = ui.painter().text(
            Pos2::new(bar.left() + 22.0, cy),
            egui::Align2::LEFT_CENTER,
            MAIN_TITLE.to_uppercase(),
            egui::FontId::proportional(11.0),
            MUTED,
        );
        // penanda versi: supaya jelas build mana yang sedang jalan
        ui.painter().text(Pos2::new(t.right() + 6.0, cy), egui::Align2::LEFT_CENTER, VERSION_TAG, egui::FontId::proportional(9.5), ACCENT_LO);
    }
    let bw = 28.0;
    let mut act = Tb::None;
    for (i, kind) in [Tb::Close, Tb::Gear, Tb::Min].into_iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(bar.right() - bw * (i as f32 + 1.0), bar.top()), Vec2::new(bw, bar.height()));
        let resp = ui.interact(r, egui::Id::new(("tb_btn", i)), egui::Sense::click());
        let hot = resp.hovered();
        let p = ui.painter();
        if hot {
            let bg = if kind == Tb::Close { Color32::from_rgb(196, 43, 28) } else { glass::wg(60.0) };
            p.circle_filled(r.center(), 9.5, bg);
        }
        let col = if hot { Color32::WHITE } else { Color32::from_gray(170) };
        let st = Stroke::new(1.3_f32, col);
        let c = r.center();
        match kind {
            Tb::Close => {
                let d = 3.6;
                p.line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], st);
                p.line_segment([c + Vec2::new(-d, d), c + Vec2::new(d, -d)], st);
            }
            Tb::Min => {
                p.line_segment([c + Vec2::new(-4.0, 2.5), c + Vec2::new(4.0, 2.5)], st);
            }
            Tb::Gear => {
                p.circle_stroke(c, 2.0, Stroke::new(1.2_f32, col));
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    let d = Vec2::new(a.cos(), a.sin());
                    p.line_segment([c + d * 3.2, c + d * 4.6], Stroke::new(1.5_f32, col));
                }
            }
            Tb::None => {}
        }
        if resp.clicked() {
            act = kind;
        }
    }
    act
}

/// Tepi/sudut bawah jendela (area seret untuk ubah ukuran saat layar HP tampil, karena tidak ada bingkai Windows).
fn edge_resize(ui: &egui::Ui, rect: Rect) -> Option<egui::ResizeDirection> {
    use egui::ResizeDirection as D;
    let p = ui.input(|i| i.pointer.hover_pos())?;
    if !rect.contains(p) {
        return None;
    }
    let m = 6.0;
    let (l, r, b) = (p.x - rect.left() < m, rect.right() - p.x < m, rect.bottom() - p.y < m);
    let d = match (l, r, b) {
        (true, _, true) => D::SouthWest,
        (_, true, true) => D::SouthEast,
        (true, _, _) => D::West,
        (_, true, _) => D::East,
        (_, _, true) => D::South,
        _ => return None,
    };
    let icon = match d {
        D::West | D::East => egui::CursorIcon::ResizeHorizontal,
        D::South | D::North => egui::CursorIcon::ResizeVertical,
        D::SouthWest | D::NorthEast => egui::CursorIcon::ResizeNeSw,
        D::SouthEast | D::NorthWest => egui::CursorIcon::ResizeNwSe,
    };
    ui.ctx().set_cursor_icon(icon);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
    }
    Some(d)
}

enum Job {
    Pair(Receiver<Result<String, String>>),
}

pub struct App {
    devices: Arc<Mutex<Vec<Device>>>,
    paused: Arc<AtomicBool>,
    selected: Option<String>,
    session: Option<Session>,
    tex: Option<egui::TextureHandle>,
    status: String,
    job: Option<Job>,
    settings: Settings,
    last_dims: Option<(usize, usize)>,
    audio_seen: Option<f64>,
    notice_last: String,
    touch_down: bool,
    last_touch: (i32, i32),
    show_pair: bool,
    pair_addr: String,
    pair_code: String,
    resized: bool,
    menu_h: f32,
    active_renderer: u8,
    stats: Stats,
    gpu: String,
    cpu: String,
    show_hud_menu: bool,
    gear_toggled: bool,
    soft: crate::overlay::SoftHud,
    hud_overlay: Option<win::Overlay>,
    hud_overlay_hidden: bool,
    hud_img: Option<crate::overlay::Image>,
    hud_placed: Option<(i32, i32)>,
    hud_rows: Vec<hud::Row>,
    hud_graph: bool,
    hud_ppp: f32,
    yuv: Option<Arc<Mutex<YuvRenderer>>>,
    gpu_frame: bool,
    /// serah-terima frame ke backend wgpu (None kalau berjalan di OpenGL)
    wslot: Option<crate::wvideo::Slot>,
    /// backend yang sedang berjalan: settings::API_GL / API_D3D12 / API_VULKAN
    running_api: u8,
    boot_confirmed: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);

        // renderer GPU (shader); kalau driver tidak mendukung, otomatis jatuh ke CPU
        let yuv = cc.gl.as_ref().and_then(|gl| YuvRenderer::new(gl).ok()).map(|r| Arc::new(Mutex::new(r)));

        // backend wgpu (Direct3D 12 / Vulkan): jalur video WGSL didaftarkan ke egui-wgpu
        let (mut wslot, mut running_api, mut wgpu_name) = (None, settings::API_GL, None);
        if let Some(rs) = &cc.wgpu_render_state {
            rs.renderer.write().callback_resources.insert(crate::wvideo::Resources::new(&rs.device, rs.target_format));
            wslot = Some(Arc::new(Mutex::new(None)));
            let info = rs.adapter.get_info();
            running_api = if info.backend == eframe::wgpu::Backend::Vulkan { settings::API_VULKAN } else { settings::API_D3D12 };
            wgpu_name = Some(hud::clean_gpu(&info.name));
        }
        if let Some(gl) = cc.gl.as_ref() {
            use eframe::glow::HasContext;
            let (ver, rend) = unsafe { (gl.get_parameter_string(eframe::glow::VERSION), gl.get_parameter_string(eframe::glow::RENDERER)) };
            running_api = if rend.contains("ANGLE") {
                settings::API_D3D11
            } else if ver.starts_with("OpenGL ES") {
                settings::API_GLES
            } else {
                settings::API_GL
            };
            crate::log::sys(&format!("Grafis OpenGL aktif: {ver} | {rend}"));
        }
        let gpu = wgpu_name.unwrap_or_else(|| {
            cc.gl
                .as_ref()
                .map(|gl| {
                    use eframe::glow::HasContext;
                    hud::clean_gpu(&unsafe { gl.get_parameter_string(eframe::glow::RENDERER) })
                })
                .unwrap_or_else(|| "OpenGL".into())
        });

        let devices = Arc::new(Mutex::new(Vec::new()));
        let paused = Arc::new(AtomicBool::new(false));
        {
            let (d, p, ctx) = (devices.clone(), paused.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || {
                let mut n: u32 = 0;
                loop {
                    if !p.load(Ordering::Relaxed) {
                        // HP dengan debugging nirkabel dicari & disambung otomatis (tiap ~6 detik), jadi muncul di daftar
                        if n % 3 == 0 {
                            let _ = adb::connect_wifi();
                        }
                        let list = adb::devices();
                        let mut g = d.lock().unwrap();
                        if *g != list {
                            *g = list;
                            ctx.request_repaint();
                        }
                    }
                    n = n.wrapping_add(1);
                    std::thread::sleep(Duration::from_millis(2000));
                }
            });
        }
        App {
            devices,
            paused,
            selected: None,
            session: None,
            tex: None,
            status: STARTUP_NOTICE.lock().unwrap().clone(),
            job: None,
            settings: Settings::load(),
            last_dims: None,
            audio_seen: None,
            notice_last: String::new(),
            touch_down: false,
            last_touch: (0, 0),
            show_pair: false,
            pair_addr: String::new(),
            pair_code: String::new(),
            resized: false,
            menu_h: 0.0,
            active_renderer: 0,
            stats: Stats::new(""),
            gpu,
            cpu: crate::sysinfo::cpu_name(),
            show_hud_menu: false,
            gear_toggled: false,
            soft: crate::overlay::SoftHud::new(),
            hud_overlay: None,
            hud_overlay_hidden: false,
            hud_img: None,
            hud_placed: None,
            hud_rows: Vec::new(),
            hud_graph: false,
            hud_ppp: 1.0,
            yuv,
            gpu_frame: false,
            wslot,
            running_api,
            boot_confirmed: false,
        }
    }

    fn start(&mut self, serial: String, ctx: &egui::Context) {
        self.status = "Menghubungkan...".into();
        self.stats = Stats::new(&serial);
        self.paused.store(true, Ordering::Relaxed);
        let mut st = self.settings.clone();
        // jalur GPU = OpenGL (shader GLSL) atau wgpu (WGSL); Software = konversi warna di CPU
        let gpu_path = self.yuv.is_some() || self.wslot.is_some();
        st.renderer = if st.renderer == settings::API_SOFT || !gpu_path { 1 } else { 0 };
        self.active_renderer = st.renderer;
        self.session = Some(Session::start(serial, st, ctx.clone()));
    }

    fn stop(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
        self.paused.store(false, Ordering::Relaxed);
        self.tex = None;
        self.gpu_frame = false;
        self.resized = false;
        self.last_dims = None;
        self.audio_seen = None;
        self.notice_last.clear();
        self.touch_down = false;
        // menu: ukuran fix, tidak bisa digedein
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(100.0, 100.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.menu_size()));
    }

    fn menu_size(&self) -> Vec2 {
        if self.menu_h > 0.0 { Vec2::new(MENU_W, self.menu_h) } else { menu_size() }
    }

    fn poll_job(&mut self) {
        let Some(Job::Pair(rx)) = &self.job else { return };
        if let Ok(res) = rx.try_recv() {
            self.job = None;
            self.status = match res {
                Ok(m) | Err(m) => m,
            };
        }
    }

    fn menu(&mut self, ctx: &egui::Context) {
        let connecting = self.session.is_some();
        let busy = connecting || self.job.is_some();
        let mut act = Tb::None;
        egui::TopBottomPanel::top("titlebar")
            .exact_height(TITLE_H)
            .frame(egui::Frame::NONE.fill(BG_DARK))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                act = titlebar(ui, bar, true);
            });
        self.handle_titlebar(ctx, act);
        let mut used_bottom = 0.0_f32;
        egui::CentralPanel::default().show(ctx, |ui| {
            backdrop(ui.painter(), ui.max_rect());
            // daftar HP: tiap baris = ikon (USB/WiFi) + nama + tombol hijau Connect
            glass_card(ui, 22.0, 6.0, |ui| {
                    ui.set_min_height(104.0);
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(104.0).show(ui, |ui| {
                        let list = self.devices.lock().unwrap().clone();
                        if list.is_empty() {
                            ui.add_space(36.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("BELUM ADA HP TERDETEKSI").small().color(MUTED));
                            });
                        }
                        for d in list {
                            let sel = self.selected.as_deref() == Some(&d.serial);
                            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), egui::Sense::click());
                            if sel {
                                ui.painter().add(glass_shape(rect.shrink2(Vec2::new(1.0, 0.0)), 16.0, 1.25));
                            } else if r.hovered() {
                                ui.painter().rect_filled(rect, 16.0, CARD);
                            }
                            let icon_col = if sel { ACCENT_HI } else { MUTED };
                            let cy = rect.center().y;
                            let btn_w = 68.0;
                            let btn = Rect::from_center_size(Pos2::new(rect.right() - 8.0 - btn_w / 2.0, cy), Vec2::new(btn_w, 22.0));
                            let link_c = Pos2::new(btn.left() - 12.0 - 10.0, cy);
                            // 1) logo Android
                            icon_android(ui.painter(), Pos2::new(rect.left() + 22.0, cy), icon_col, Color32::BLACK);
                            // 2) nama HP (dipotong kalau panjang)
                            let name_clip = Rect::from_min_max(Pos2::new(rect.left() + 40.0, rect.top()), Pos2::new(link_c.x - 16.0, rect.bottom()));
                            ui.painter().with_clip_rect(name_clip).text(
                                Pos2::new(rect.left() + 40.0, cy),
                                egui::Align2::LEFT_CENTER,
                                &d.name,
                                egui::FontId::proportional(14.0),
                                TEXT,
                            );
                            // 3) ikon jalur: WiFi atau USB
                            if d.wifi {
                                icon_wifi(ui.painter(), link_c, icon_col);
                            } else {
                                icon_usb(ui.painter(), link_c, icon_col);
                            }
                            // 4) tombol Connect
                            // saat HP ini sedang dihubungkan, tombolnya berubah jadi Batal (tidak ada tombol tambahan di bawah)
                            let this_connecting = connecting && sel;
                            let mode = if this_connecting {
                                BtnMode::Cancel
                            } else if !busy && d.ready {
                                BtnMode::Connect
                            } else {
                                BtnMode::Disabled
                            };
                            let go = connect_button(ui, egui::Id::new(("connect", &d.serial)), btn, mode);
                            if go.clicked() && this_connecting {
                                self.status.clear();
                                self.stop(ctx);
                            } else if go.clicked() {
                                self.selected = Some(d.serial.clone());
                                self.start(d.serial.clone(), ctx);
                            } else if r.clicked() {
                                self.selected = Some(d.serial.clone());
                            }
                            if r.double_clicked() && !busy && d.ready {
                                self.start(d.serial.clone(), ctx);
                            }
                        }
                    });
                });

            ui.add_space(4.0);
            let color = if self.status.contains("gagal") || self.status.contains("Tidak") || self.status.contains("terputus") {
                ERR
            } else {
                MUTED
            };
            // satu baris selalu dipesan supaya tinggi jendela tidak loncat-loncat saat status muncul/hilang
            let msg = if self.status.is_empty() { " ".to_string() } else { self.status.clone() };
            ui.add(egui::Label::new(RichText::new(msg).small().color(color)).wrap());

            ui.add_space(4.0);
            glass_card(ui, 22.0, 12.0, |ui| {
            let before = self.settings.clone();
            let gap = 6.0_f32;
            let aw = ui.available_width();
            let w3 = ((aw - 2.0 * gap) / 3.0).floor();
            // baris 1: resolusi | fps | bitrate (tiga kolom sama lebar)
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                egui::ComboBox::from_id_salt("res")
                    .width(w3)
                    .selected_text(settings::size_label(self.settings.max_size))
                    .show_ui(ui, |ui| {
                        for v in settings::SIZES {
                            ui.selectable_value(&mut self.settings.max_size, v, settings::size_label(v));
                        }
                    });
                egui::ComboBox::from_id_salt("fps")
                    .width(w3)
                    .selected_text(format!("{} fps", self.settings.fps))
                    .show_ui(ui, |ui| {
                        for v in settings::FPS {
                            ui.selectable_value(&mut self.settings.fps, v, format!("{v} fps"));
                        }
                    });
                egui::ComboBox::from_id_salt("bitrate")
                    .width(w3)
                    .selected_text(format!("{} Mbps", self.settings.bitrate_mbps))
                    .show_ui(ui, |ui| {
                        for v in settings::BITRATES {
                            ui.selectable_value(&mut self.settings.bitrate_mbps, v, format!("{v} Mbps"));
                        }
                    });
            });
            // baris 2: API grafis (seperti pengaturan game)
            let gpu_n = self.gpu.clone();
            let angle_ok = cfg!(windows) && settings::angle_present();
            let apis: [(u8, String, bool, &str); 7] = [
                (settings::API_AUTO, "Otomatis (pilih yang bisa jalan)".to_string(), true, ""),
                (
                    settings::API_D3D11,
                    format!("Direct3D 11 ({gpu_n}, ANGLE)"),
                    angle_ok,
                    "Butuh libEGL.dll dan libGLESv2.dll (ANGLE) di folder yang sama dengan sepscreen.exe. Versi dari GitHub Actions sudah menyertakannya. Hanya di Windows.",
                ),
                (settings::API_D3D12, format!("Direct3D 12 ({gpu_n})"), cfg!(windows), "Hanya tersedia di Windows."),
                (settings::API_VULKAN, format!("Vulkan ({gpu_n})"), cfg!(any(windows, target_os = "linux")), "Hanya tersedia di Windows dan Linux."),
                (settings::API_GL, format!("OpenGL ({gpu_n})"), true, ""),
                (settings::API_GLES, format!("OpenGL ES ({gpu_n})"), true, ""),
                (settings::API_SOFT, format!("Software ({})", self.cpu), true, ""),
            ];
            let r_w = aw.floor();
            // teks yang terlalu panjang mendorong combo keluar kartu: potong sesuai lebar yang tersedia
            let max_chars = (((r_w - 34.0) / 6.3).floor() as usize).max(12);
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let shown = apis.iter().find(|a| a.0 == self.settings.renderer).map(|a| a.1.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("renderer")
                    .width(r_w)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(clip(&shown, max_chars))
                    .show_ui(ui, |ui| {
                        for (id, label, ok, why) in &apis {
                            let r = ui.add_enabled(*ok, egui::SelectableLabel::new(self.settings.renderer == *id, label.as_str()));
                            if r.clicked() {
                                self.settings.renderer = *id;
                            }
                            if !*ok {
                                r.on_disabled_hover_text(*why);
                            }
                        }
                    })
                    .response
                    .on_hover_text("API grafis untuk menggambar: Otomatis, Direct3D 11 (lewat ANGLE), Direct3D 12, Vulkan, OpenGL, OpenGL ES, atau Software. Pindah API perlu restart (ada tombol Restart). Kalau API yang dipilih gagal dimulai, SepScreen kembali ke OpenGL. Software = konversi warna oleh prosesor.");
            });
            // pindah backend (OpenGL <-> Direct3D 12 <-> Vulkan) hanya bisa saat start
            let want = self.settings.renderer;
            if want != settings::API_SOFT && want != settings::API_AUTO && want != self.running_api {
                let name = apis.iter().find(|a| a.0 == want).map(|a| a.1.clone()).unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Perlu restart untuk memakai API ini.").small().color(MUTED));
                    if ui.small_button("Restart").clicked() {
                        self.settings.save();
                        let _ = name;
                        relaunch();
                    }
                });
            }
            ui.add_space(2.0);
            ui.checkbox(&mut self.settings.audio, "Suara HP (Android 11+)");
            ui.checkbox(&mut self.settings.control, "Kendalikan HP lewat PC");
            if self.settings != before {
                self.settings.save();
            }
            ui.checkbox(&mut self.settings.hud_hide_capture, "Sembunyikan overlay dari Display Capture").on_hover_text(
                "Mati (disarankan): overlay FPS adalah jendela terpisah, jadi Window Capture OBS atas jendela SepScreen tidak menangkapnya dan capture normal.\nNyalakan hanya kalau OBS memakai Display Capture (tangkap seluruh layar) dan kamu tidak ingin overlay terlihat. Pengecualian ini bisa mengganggu Window Capture.",
            );
            });
            ui.add_space(8.0);

            // pairing WiFi (sekali saja per PC): disembunyikan, dibuka dari link kecil ini
            let arrow = if self.show_pair { "v" } else { ">" };
            let toggle = ui
                .add(egui::Label::new(RichText::new(format!("{arrow} PAIRING WIFI (SEKALI SAJA)")).small().color(MUTED)).sense(egui::Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if toggle.clicked() {
                self.show_pair = !self.show_pair;
            }
            // tinggi isi diukur dari widget terakhir (min_rect ikut melar mengikuti tinggi jendela, jadi tidak dipakai)
            let mut last_bottom = toggle.rect.bottom();
            if self.show_pair {
                ui.add(egui::TextEdit::singleline(&mut self.pair_addr).hint_text("IP:port pairing").desired_width(f32::INFINITY));
                let row = ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.pair_code).hint_text("Kode 6 digit").desired_width(110.0));
                    if ui.add_enabled(!busy && !self.pair_addr.is_empty(), egui::Button::new("Pair")).clicked() {
                        let (a, c) = (self.pair_addr.clone(), self.pair_code.clone());
                        let (tx, rx) = channel();
                        let cx = ctx.clone();
                        std::thread::spawn(move || {
                            let r = adb::pair(&a, &c);
                            if r.is_ok() {
                                let _ = adb::connect_wifi();
                            }
                            let _ = tx.send(r);
                            cx.request_repaint();
                        });
                        self.job = Some(Job::Pair(rx));
                        self.status = "Pairing...".into();
                    }
                });
                last_bottom = row.response.rect.bottom();
            }
            used_bottom = last_bottom;
        });

        // pangkas jendela sesuai isi: tidak ada area kosong di bawah
        let want = (used_bottom + 8.0).ceil();
        if want > TITLE_H + 40.0 {
            self.menu_h = want;
            let cur = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
            let off = cur.is_none_or(|c| (c.x - MENU_W).abs() > 1.0 || (c.y - want).abs() > 1.0);
            if off {
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(100.0, 100.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(MENU_W, want)));
            }
        }

        // garis tepi tipis (jendela tanpa bingkai Windows); hanya di menu supaya tidak ikut tertangkap OBS
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_border"))).rect_stroke(
            ctx.screen_rect().shrink(0.5),
            0.0,
            Stroke::new(1.0_f32, LINE),
            egui::StrokeKind::Inside,
        );
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_accent"))).line_segment(
            [Pos2::new(16.0, 0.5), Pos2::new(ctx.screen_rect().right() - 16.0, 0.5)],
            Stroke::new(1.0_f32, glass::wg(130.0)),
        );
    }

    fn handle_titlebar(&mut self, ctx: &egui::Context, act: Tb) {
        match act {
            Tb::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Tb::Min => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            Tb::Gear => {
                self.show_hud_menu = !self.show_hud_menu;
                self.gear_toggled = true;
            }
            Tb::None => {}
        }
    }

    /// Popup setting overlay (ikon gear di titlebar).
    fn hud_menu(&mut self, ctx: &egui::Context) {
        let toggled = std::mem::take(&mut self.gear_toggled);
        if !self.show_hud_menu {
            return;
        }
        let before = self.settings.clone();
        let st = &mut self.settings;
        let ar = egui::Area::new(egui::Id::new("hud_menu"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-6.0, TITLE_H + 3.0))
            .show(ctx, |ui| {
                egui::Frame::NONE.fill(Color32::from_rgb(18, 18, 22)).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(16.0).inner_margin(12.0).show(ui, |ui| {
                    ui.set_width(190.0);
                    ui.label(RichText::new("OVERLAY STATISTIK").small().strong().color(ACCENT));
                    ui.add_space(2.0);
                    ui.checkbox(&mut st.hud_on, "Tampilkan overlay");
                    ui.add_enabled_ui(st.hud_on, |ui| {
                        ui.checkbox(&mut st.hud_fps, "FPS");
                        ui.checkbox(&mut st.hud_ping, "Ping (WiFi)");
                        ui.checkbox(&mut st.hud_delay, "Delay");
                        ui.checkbox(&mut st.hud_render, "Renderer");
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut st.hud_graph, false, "Teks saja");
                            ui.selectable_value(&mut st.hud_graph, true, "Grafik");
                        });
                        ui.add_space(2.0);
                        egui::Grid::new("hud_corner").spacing([4.0, 4.0]).show(ui, |ui| {
                            for (i, name) in ["Kiri atas", "Kanan atas", "Kiri bawah", "Kanan bawah"].into_iter().enumerate() {
                                ui.selectable_value(&mut st.hud_corner, i as u8, name);
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(RichText::new("Overlay tidak ikut tertangkap Window Capture.").small().color(MUTED));
                });
            });
        if self.settings != before {
            self.settings.save();
        }
        if ar.response.clicked_elsewhere() && !toggled {
            self.show_hud_menu = false;
        }
    }

    /// Jendela overlay terpisah di atas jendela utama. Karena bukan bagian dari jendela utama
    /// dan dikecualikan dari capture lewat Windows API, FPS/ping tidak terbaca di OBS.
    /// Overlay statistik: digambar di CPU ke bitmap alpha, ditampilkan sebagai jendela layered Windows di atas
    /// jendela utama. Per-piksel tembus pandang, klik tembus, tidak ikut tertangkap OBS.
    fn hud_window(&mut self, ctx: &egui::Context, streaming: bool) {
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        let renderer_name = if self.active_renderer != 0 {
            self.cpu.clone()
        } else if self.wslot.is_some() {
            format!("{} ({})", self.gpu, if self.running_api == settings::API_VULKAN { "Vulkan" } else { "Direct3D 12" })
        } else if self.running_api == settings::API_D3D11 || self.running_api == settings::API_GLES {
            format!("{} ({})", self.gpu, settings::api_name(self.running_api))
        } else {
            self.gpu.clone()
        };
        let rows = hud::rows(&self.settings, &self.stats, &renderer_name);
        if !streaming || minimized || !self.settings.hud_on || rows.is_empty() {
            self.hud_overlay = None; // jendela dihancurkan
            self.hud_img = None;
            self.hud_rows.clear();
            self.hud_placed = None;
            return;
        }
        let Some(inner) = ctx.input(|i| i.viewport().inner_rect) else { return };
        let ppp = ctx.pixels_per_point();
        let graph = self.settings.hud_graph;
        if self.hud_img.is_none() || self.hud_rows != rows || self.hud_graph != graph || (self.hud_ppp - ppp).abs() > 0.001 {
            self.hud_img = self.soft.render(&rows, graph, ppp);
            self.hud_rows = rows;
            self.hud_graph = graph;
            self.hud_ppp = ppp;
            self.hud_placed = None; // gambar baru: tampilkan ulang
        }
        let Some(img) = &self.hud_img else { return };
        let size = Vec2::new(img.w as f32 / ppp, img.h as f32 / ppp);
        let (m, top) = (8.0, inner.top() + TITLE_H + 2.0);
        let pos = match self.settings.hud_corner {
            0 => Pos2::new(inner.left() + m, top),
            1 => Pos2::new(inner.right() - size.x - m, top),
            2 => Pos2::new(inner.left() + m, inner.bottom() - size.y - m),
            _ => Pos2::new(inner.right() - size.x - m, inner.bottom() - size.y - m),
        };
        let px = ((pos.x * ppp).round() as i32, (pos.y * ppp).round() as i32);
        // pengaturan "sembunyikan dari OBS" berubah: buat ulang jendela overlay
        if self.hud_overlay.is_some() && self.hud_overlay_hidden != self.settings.hud_hide_capture {
            self.hud_overlay = None;
        }
        if self.hud_overlay.is_none() {
            self.hud_overlay = win::Overlay::new(MAIN_TITLE, self.settings.hud_hide_capture);
            self.hud_overlay_hidden = self.settings.hud_hide_capture;
            self.hud_placed = None;
        }
        if let Some(o) = &mut self.hud_overlay {
            if self.hud_placed != Some(px) {
                o.present(px.0, px.1, img.w, img.h, &img.bgra);
                self.hud_placed = Some(px);
            }
        }
    }

    /// Teruskan mouse/keyboard ke HP (seperti scrcpy): kiri = sentuh/geser, kanan = Back, tengah = Home, roda = scroll,
    /// ketikan = teks, Enter/Backspace/Delete/Tab/panah = tombol. Ctrl+H Home, Ctrl+B Back, Ctrl+S Recent, Ctrl+N panel notifikasi
    /// (Ctrl+Shift+N tutup), Ctrl+P Power.
    fn send_input(&mut self, ctx: &egui::Context, rect: Rect, top: Rect, title_vis: bool, edge_hit: bool) {
        use crate::control as c;
        let Some(sess) = &self.session else { return };
        let Some((fw, fh)) = self.last_dims else { return };
        if fw == 0 || fh == 0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let sh = sess.shared.clone();
        let (w16, h16) = (fw.min(65535) as u16, fh.min(65535) as u16);
        let map = |p: egui::Pos2| -> (i32, i32) {
            let x = ((p.x - rect.left()) / rect.width() * fw as f32).clamp(0.0, (fw - 1) as f32) as i32;
            let y = ((p.y - rect.top()) / rect.height() * fh as f32).clamp(0.0, (fh - 1) as f32) as i32;
            (x, y)
        };
        let blocked = self.show_hud_menu;
        let usable = |p: egui::Pos2| rect.contains(p) && !(title_vis && top.contains(p)) && !edge_hit && !blocked;
        let events = ctx.input(|i| i.events.clone());
        let hover = ctx.input(|i| i.pointer.hover_pos());
        for ev in events {
            match ev {
                egui::Event::PointerButton { pos, button, pressed, .. } => match button {
                    egui::PointerButton::Primary => {
                        if pressed {
                            if usable(pos) {
                                let (x, y) = map(pos);
                                self.last_touch = (x, y);
                                self.touch_down = true;
                                sh.send_control(c::touch(c::ACTION_DOWN, x, y, w16, h16));
                            }
                        } else if self.touch_down {
                            let (x, y) = map(pos);
                            self.touch_down = false;
                            sh.send_control(c::touch(c::ACTION_UP, x, y, w16, h16));
                        }
                    }
                    egui::PointerButton::Secondary if pressed && usable(pos) => {
                        sh.send_control(c::back_or_screen_on(c::ACTION_DOWN));
                        sh.send_control(c::back_or_screen_on(c::ACTION_UP));
                    }
                    egui::PointerButton::Middle if pressed && usable(pos) => {
                        sh.send_control(c::key(c::ACTION_DOWN, c::KEY_HOME, 0));
                        sh.send_control(c::key(c::ACTION_UP, c::KEY_HOME, 0));
                    }
                    _ => {}
                },
                egui::Event::PointerMoved(pos) if self.touch_down => {
                    let (x, y) = map(pos);
                    if (x, y) != self.last_touch {
                        self.last_touch = (x, y);
                        sh.send_control(c::touch(c::ACTION_MOVE, x, y, w16, h16));
                    }
                }
                egui::Event::PointerGone if self.touch_down => {
                    self.touch_down = false;
                    let (x, y) = self.last_touch;
                    sh.send_control(c::touch(c::ACTION_UP, x, y, w16, h16));
                }
                egui::Event::MouseWheel { unit, delta, .. } => {
                    if let Some(p) = hover.filter(|p| usable(*p)) {
                        let k = match unit {
                            egui::MouseWheelUnit::Line => 1.0,
                            egui::MouseWheelUnit::Point => 1.0 / 40.0,
                            egui::MouseWheelUnit::Page => 8.0,
                        };
                        let (x, y) = map(p);
                        sh.send_control(c::scroll(x, y, w16, h16, delta.x * k, delta.y * k));
                    }
                }
                egui::Event::Text(t) if !blocked => {
                    if !ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command) {
                        sh.send_control(c::text(&t));
                    }
                }
                egui::Event::Key { key, pressed, repeat, modifiers, .. } if !blocked => {
                    use egui::Key as K;
                    if modifiers.ctrl || modifiers.command {
                        if pressed && !repeat {
                            match key {
                                K::H => {
                                    sh.send_control(c::key(c::ACTION_DOWN, c::KEY_HOME, 0));
                                    sh.send_control(c::key(c::ACTION_UP, c::KEY_HOME, 0));
                                }
                                K::B => {
                                    sh.send_control(c::back_or_screen_on(c::ACTION_DOWN));
                                    sh.send_control(c::back_or_screen_on(c::ACTION_UP));
                                }
                                K::S => {
                                    sh.send_control(c::key(c::ACTION_DOWN, c::KEY_APP_SWITCH, 0));
                                    sh.send_control(c::key(c::ACTION_UP, c::KEY_APP_SWITCH, 0));
                                }
                                K::P => {
                                    sh.send_control(c::key(c::ACTION_DOWN, c::KEY_POWER, 0));
                                    sh.send_control(c::key(c::ACTION_UP, c::KEY_POWER, 0));
                                }
                                K::N => sh.send_control(c::simple(if modifiers.shift { 7 } else { 5 })),
                                _ => {}
                            }
                        }
                        continue;
                    }
                    let code = match key {
                        K::Enter => 66,
                        K::Backspace => 67,
                        K::Delete => 112,
                        K::Tab => 61,
                        K::ArrowUp => 19,
                        K::ArrowDown => 20,
                        K::ArrowLeft => 21,
                        K::ArrowRight => 22,
                        K::Home => 122,
                        K::End => 123,
                        K::PageUp => 92,
                        K::PageDown => 93,
                        _ => continue,
                    };
                    sh.send_control(c::key(if pressed { c::ACTION_DOWN } else { c::ACTION_UP }, code, if repeat { 1 } else { 0 }));
                }
                _ => {}
            }
        }
    }

    fn viewer(&mut self, ctx: &egui::Context) {
        if let Some(sess) = &self.session {
            if let Some(f) = sess.shared.frame.lock().unwrap().take() {
                match f.yuv {
                    Some(y) => {
                        // renderer GPU: bidang YUV diunggah apa adanya, shader yang mengubah ke RGB
                        if let Some(r) = &self.yuv {
                            r.lock().unwrap().pending = Some(Pending { w: f.w, h: f.h, y: y.y, u: y.u, v: y.v });
                        } else if let Some(w) = &self.wslot {
                            *w.lock().unwrap() = Some(Pending { w: f.w, h: f.h, y: y.y, u: y.u, v: y.v });
                        }
                        self.gpu_frame = true;
                    }
                    None => {
                        let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                        let opts = egui::TextureOptions::LINEAR;
                        match &mut self.tex {
                            Some(t) => t.set(img, opts),
                            None => self.tex = Some(ctx.load_texture("layar", img, opts)),
                        }
                        self.gpu_frame = false;
                    }
                }
                if self.last_dims != Some((f.w, f.h)) {
                    if self.last_dims.is_none() {
                        // layar HP tampil: jendela boleh diubah ukurannya
                        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(240.0, 260.0)));
                    }
                    // HP diputar (atau baru tersambung): pertahankan tinggi jendela, lebar mengikuti bentuk layar
                    let a = f.w as f32 / f.h as f32;
                    let (cur_h, mon) = ctx.input(|i| {
                        let v = i.viewport();
                        (v.inner_rect.map(|r| r.height()), v.monitor_size)
                    });
                    let mon = mon.unwrap_or(Vec2::new(1920.0, 1080.0));
                    let mut h = if self.last_dims.is_some() { cur_h.unwrap_or(640.0) } else { 640.0 };
                    h = h.clamp(320.0, mon.y * 0.88);
                    let mut w = h * a;
                    if w > mon.x * 0.92 {
                        w = mon.x * 0.92;
                        h = w / a;
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w.max(200.0), h.max(200.0))));
                    self.last_dims = Some((f.w, f.h));
                }
            }
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut act = Tb::None;
        let control_on = self.session.as_ref().is_some_and(|s| s.shared.control_ready());
        let mut vrect: Option<Rect> = None;
        let mut edge_hit = false;
        let mut title_vis = false;
        let mut top_rect = Rect::NOTHING;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ctx, |ui| {
            let avail = ui.max_rect();
            let ts = if self.gpu_frame {
                self.last_dims.map(|(w, h)| Vec2::new(w as f32, h as f32))
            } else {
                self.tex.as_ref().map(|t| t.size_vec2())
            };
            if let Some(ts) = ts {
                let k = (avail.width() / ts.x).min(avail.height() / ts.y);
                let rect = egui::Rect::from_center_size(avail.center(), ts * k);
                vrect = Some(rect);
                if self.gpu_frame {
                    if let Some(r) = self.yuv.clone() {
                        let cb = eframe::egui_glow::CallbackFn::new(move |info, painter| {
                            let v = info.viewport_in_pixels();
                            r.lock().unwrap().paint(painter.gl(), v.width_px, v.height_px, 0, 0);
                        });
                        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
                    } else if let Some(w) = &self.wslot {
                        let ppp = ctx.pixels_per_point();
                        ui.painter().add(eframe::egui_wgpu::Callback::new_paint_callback(
                            rect,
                            crate::wvideo::VideoCallback { pending: w.clone(), aa: 0, rect_px: [rect.width() * ppp, rect.height() * ppp] },
                        ));
                    }
                } else if let Some(t) = &self.tex {
                    ui.painter().image(
                        t.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
            // pesan audio (hilang sendiri setelah 7 detik)
            if let Some(sess) = &self.session {
                let msg = sess.shared.audio_msg.lock().unwrap().clone();
                if !msg.is_empty() {
                    let now = ui.ctx().input(|i| i.time);
                    if msg != self.notice_last {
                        self.notice_last = msg.clone();
                        self.audio_seen = Some(now);
                    }
                    let t0 = self.audio_seen.unwrap_or(now);
                    if now - t0 < 7.0 {
                        ui.painter().text(
                            avail.left_bottom() + Vec2::new(8.0, -8.0),
                            egui::Align2::LEFT_BOTTOM,
                            msg,
                            egui::FontId::proportional(12.0),
                            Color32::from_rgb(250, 204, 21),
                        );
                        ui.ctx().request_repaint_after(Duration::from_millis(500));
                    }
                }
            }
            // seret layar HP untuk memindah jendela; tepi bawah/kiri/kanan untuk mengubah ukuran
            // (saat HP dikendalikan dari PC, seret = geser layar HP; pindah jendela lewat titlebar di tepi atas)
            let edge = edge_resize(ui, avail);
            edge_hit = edge.is_some();
            if edge.is_none() && !control_on {
                let body = ui.interact(avail, egui::Id::new("body_drag"), egui::Sense::drag());
                if body.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
            // titlebar mini hanya muncul saat mouse di atas (supaya bersih di OBS)
            let top = Rect::from_min_size(avail.min, Vec2::new(avail.width(), TITLE_H));
            let hover = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| top.contains(p));
            top_rect = top;
            title_vis = hover || self.show_hud_menu;
            if title_vis {
                ui.painter().rect_filled(top, 0.0, Color32::from_black_alpha(165));
                act = titlebar(ui, top, false);
            }
        });
        if let (true, Some(r)) = (control_on, vrect) {
            self.send_input(ctx, r, top_rect, title_vis, edge_hit);
        }
        self.handle_titlebar(ctx, act);
        if esc {
            if self.show_hud_menu {
                self.show_hud_menu = false;
            } else {
                self.status.clear();
                self.stop(ctx);
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.boot_confirmed {
            // API grafis ini sudah menggambar satu frame: aman, hapus pengaman crash
            self.boot_confirmed = true;
            Settings::clear_boot_check();
        }
        self.poll_job();

        // Tombol X saat tersambung: jangan keluar, kembali ke jendela awal
        if self.session.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status.clear();
            self.stop(ctx);
        }

        if let Some(s) = &self.session {
            let err = s.shared.error.lock().unwrap().take();
            let done = s.shared.finished.load(Ordering::Relaxed);
            if let Some(e) = err {
                self.status = e;
                self.stop(ctx);
            } else if done {
                self.status = "Koneksi terputus.".into();
                self.stop(ctx);
            } else if !s.shared.got_video.load(Ordering::Relaxed) {
                self.status = s.shared.status.lock().unwrap().clone();
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }

        let streaming = self.session.as_ref().is_some_and(|s| s.shared.got_video.load(Ordering::Relaxed));
        if streaming {
            if let Some(s) = &self.session {
                let _ = self.stats.update(&s.shared);
            }
            // sampel statistik tetap jalan walau layar HP diam (tidak ada frame baru)
            ctx.request_repaint_after(Duration::from_millis(500));
            self.viewer(ctx);
        } else {
            self.menu(ctx);
        }
        self.hud_menu(ctx);
        self.hud_window(ctx, streaming && self.session.is_some());
    }

    // jendela utama opaque (overlay statistik adalah jendela layered terpisah, tidak lewat OpenGL)
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        glass::CLEAR
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
    }
}

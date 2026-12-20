use crate::adb::{self, Device};
use crate::d3d11::{self, D3d11};
use crate::fg_cpu::{CpuFg, Img};
use crate::hud::{self, Stats};
use crate::settings::{self, Settings};
use crate::stream::Session;
use crate::win;
use crate::yuv::{Pending, YuvRenderer};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// tema dari logo: hijau emerald gelap + mint, sudut tajam ala menu Valorant
const ACCENT: Color32 = Color32::from_rgb(5, 186, 145);
const ACCENT_HI: Color32 = Color32::from_rgb(52, 214, 176);
const ACCENT_LO: Color32 = Color32::from_rgb(2, 140, 108);
const BG: Color32 = Color32::from_rgb(9, 24, 22);
const BG_DARK: Color32 = Color32::from_rgb(5, 15, 14);
const CARD: Color32 = Color32::from_rgb(14, 37, 33);
const CARD_HI: Color32 = Color32::from_rgb(21, 54, 48);
const LINE: Color32 = Color32::from_rgb(34, 70, 62);
const TEXT: Color32 = Color32::from_rgb(226, 245, 239);
const MUTED: Color32 = Color32::from_rgb(118, 150, 141);
const ERR: Color32 = Color32::from_rgb(255, 99, 99);
pub const MAIN_TITLE: &str = "SepScreen";
/// Naikkan tiap rilis; tampil di titlebar.
pub const VERSION_TAG: &str = "v0.6";
/// tinggi titlebar kecil buatan sendiri
const TITLE_H: f32 = 24.0;

/// Opsi tekstur jalur CPU: anti-aliasing aktif -> mipmap trilinear (halus saat video diperkecil).
fn tex_opts(aa: u32) -> egui::TextureOptions {
    if aa > 0 {
        egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR }
    } else {
        egui::TextureOptions::LINEAR
    }
}

/// Renderer yang benar-benar dipakai (sama dengan keputusan di `App::start`):
/// 0 = OpenGL, 1 = Software, 2 = Direct3D 11. Yang diminta tapi tidak tersedia jatuh ke OpenGL, lalu Software.
fn effective_renderer(want: u8, d3d_ok: bool, gl_ok: bool) -> u8 {
    match want {
        2 if d3d_ok => 2,
        1 => 1,
        _ if gl_ok => 0,
        _ => 1,
    }
}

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

/// Tombol hijau kecil "Connect" (dua sudut dipotong) di kanan baris HP.
fn connect_button(ui: &mut egui::Ui, id: egui::Id, rect: Rect, enabled: bool) -> egui::Response {
    let resp = ui.interact(rect, id, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let fill = if !enabled {
        Color32::from_rgb(24, 58, 51)
    } else if resp.is_pointer_button_down_on() {
        ACCENT_LO
    } else if resp.hovered() {
        ACCENT_HI
    } else {
        ACCENT
    };
    let c = 6.0;
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let pts = vec![Pos2::new(l, t + c), Pos2::new(l + c, t), Pos2::new(r, t), Pos2::new(r, b - c), Pos2::new(r - c, b), Pos2::new(l, b)];
    ui.painter().add(egui::Shape::convex_polygon(pts, fill, Stroke::NONE));
    let tc = if enabled { BG_DARK } else { Color32::from_gray(120) };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Connect", egui::FontId::proportional(12.0), tc);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow::NONE;
    v.panel_fill = BG;
    v.window_fill = BG;
    v.extreme_bg_color = BG_DARK;
    v.faint_bg_color = CARD;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = ACCENT;
    v.widgets.noninteractive.bg_fill = BG;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::ZERO;
    }
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.bg_fill = CARD_HI;
    v.widgets.hovered.weak_bg_fill = CARD_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.bg_fill = ACCENT_LO;
    v.widgets.active.weak_bg_fill = ACCENT_LO;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.open.bg_fill = CARD;
    v.widgets.open.weak_bg_fill = CARD;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    ctx.set_visuals(v);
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
        ui.painter().rect_filled(Rect::from_center_size(Pos2::new(bar.left() + 12.0, cy), Vec2::splat(6.0)), 0.0, ACCENT);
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
            let bg = if kind == Tb::Close { Color32::from_rgb(196, 43, 28) } else { Color32::from_white_alpha(24) };
            p.rect_filled(r, 0.0, bg);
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
    hud_img: Option<crate::overlay::Image>,
    hud_rows: Vec<hud::Row>,
    hud_graph: bool,
    hud_ppp: f32,
    hud_placed: Option<(i32, i32)>,
    yuv: Option<Arc<Mutex<YuvRenderer>>>,
    gpu_frame: bool,
    /// renderer Direct3D 11 yang aktif (hanya selama tersambung dan renderer = 2)
    d3d: Option<D3d11>,
    /// hasil pemeriksaan di thread terpisah saat startup: None = belum selesai, Some(None) = tidak tersedia,
    /// Some(Some((nama GPU, frame generation bisa)))
    d3d_probe: Arc<Mutex<Option<Option<(String, bool)>>>>,
    /// frame generation di CPU (renderer Software)
    cpu_fg: CpuFg,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);

        // renderer GPU (shader); kalau driver tidak mendukung, otomatis jatuh ke CPU
        let yuv = cc.gl.as_ref().and_then(|gl| YuvRenderer::new(gl).ok()).map(|r| Arc::new(Mutex::new(r)));

        let gpu = cc
            .gl
            .as_ref()
            .map(|gl| {
                use eframe::glow::HasContext;
                hud::clean_gpu(&unsafe { gl.get_parameter_string(eframe::glow::RENDERER) })
            })
            .unwrap_or_else(|| "OpenGL".into());

        // Direct3D 11: cek ketersediaan di thread sendiri supaya startup tidak tertahan kompilasi shader
        let d3d_probe = Arc::new(Mutex::new(None));
        {
            let (pr, ctx) = (d3d_probe.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || {
                let r = d3d11::probe();
                *pr.lock().unwrap() = Some(r);
                ctx.request_repaint();
            });
        }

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
            status: String::new(),
            job: None,
            settings: Settings::load(),
            last_dims: None,
            audio_seen: None,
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
            hud_img: None,
            hud_rows: Vec::new(),
            hud_graph: false,
            hud_ppp: 1.0,
            hud_placed: None,
            yuv,
            gpu_frame: false,
            d3d: None,
            d3d_probe,
            cpu_fg: CpuFg::new(),
        }
    }

    fn start(&mut self, serial: String, ctx: &egui::Context) {
        self.status = "Menghubungkan...".into();
        self.stats = Stats::new(&serial);
        self.paused.store(true, Ordering::Relaxed);
        let mut st = self.settings.clone();
        self.d3d = None;
        if st.renderer == 2 {
            match D3d11::new() {
                Ok(d) => self.d3d = Some(d),
                Err(e) => {
                    self.status = format!("Direct3D 11 gagal ({e}); memakai OpenGL");
                    st.renderer = 0;
                }
            }
        }
        if st.renderer == 0 && self.yuv.is_none() {
            st.renderer = 1;
        }
        self.active_renderer = st.renderer;
        self.cpu_fg.reset();
        self.session = Some(Session::start(serial, st, ctx.clone()));
    }

    fn stop(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
        self.paused.store(false, Ordering::Relaxed);
        self.tex = None;
        self.d3d = None;
        self.cpu_fg.reset();
        self.gpu_frame = false;
        self.resized = false;
        self.last_dims = None;
        self.audio_seen = None;
        // menu: ukuran fix, tidak bisa digedein
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(Vec2::new(100.0, 100.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.menu_size()));
    }

    /// Direct3D 11 gagal saat berjalan: lanjut dengan OpenGL kalau ada (frame YUV sama), kalau tidak kembali ke menu.
    fn d3d_failed(&mut self, ctx: &egui::Context, e: String) {
        self.d3d = None;
        if self.yuv.is_some() {
            self.active_renderer = 0;
            self.status = format!("Direct3D 11 gagal ({e}); beralih ke OpenGL");
        } else {
            self.status = format!("Direct3D 11 gagal: {e}");
            self.stop(ctx);
        }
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
            // daftar HP: tiap baris = ikon (USB/WiFi) + nama + tombol hijau Connect
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0_f32, LINE))
                .inner_margin(4.0)
                .show(ui, |ui| {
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
                                ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(5, 186, 145, 38));
                                ui.painter().rect_filled(Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())), 0.0, ACCENT);
                            } else if r.hovered() {
                                ui.painter().rect_filled(rect, 0.0, CARD_HI);
                            }
                            let icon_col = if sel { ACCENT_HI } else { MUTED };
                            let cy = rect.center().y;
                            let btn_w = 68.0;
                            let btn = Rect::from_center_size(Pos2::new(rect.right() - 8.0 - btn_w / 2.0, cy), Vec2::new(btn_w, 22.0));
                            let link_c = Pos2::new(btn.left() - 12.0 - 10.0, cy);
                            // 1) logo Android
                            icon_android(ui.painter(), Pos2::new(rect.left() + 22.0, cy), icon_col, if sel { CARD } else { CARD });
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
                            let go = connect_button(ui, egui::Id::new(("connect", &d.serial)), btn, !busy && d.ready);
                            if go.clicked() {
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
            if connecting && ui.button("Batal").clicked() {
                self.status.clear();
                self.stop(ctx);
            }

            ui.add_space(4.0);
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
            // baris 2: renderer (nama CPU/GPU sesuai PC) | anti-aliasing
            let probe = self.d3d_probe.lock().unwrap().clone();
            let d3d_ok = matches!(probe, Some(Some(_)));
            let d3d_label = match &probe {
                Some(Some((name, _))) => format!("Direct3D 11 ({})", hud::clean_gpu(name)),
                Some(None) => "Direct3D 11 (tidak tersedia)".to_string(),
                None => "Direct3D 11 (memeriksa...)".to_string(),
            };
            let gl_label = format!("OpenGL ({})", self.gpu);
            let sw_label = format!("Software ({})", self.cpu);
            let gl_ok = self.yuv.is_some();
            let eff = effective_renderer(self.settings.renderer, d3d_ok, gl_ok);
            let aa_w = 92.0_f32;
            let r_w = (aw - gap - aa_w).floor();
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let shown = match eff {
                    2 => d3d_label.clone(),
                    0 => gl_label.clone(),
                    _ => sw_label.clone(),
                };
                egui::ComboBox::from_id_salt("renderer")
                    .width(r_w)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.add_enabled_ui(d3d_ok, |ui| {
                            ui.selectable_value(&mut self.settings.renderer, 2, d3d_label.clone());
                        });
                        ui.add_enabled_ui(gl_ok, |ui| {
                            ui.selectable_value(&mut self.settings.renderer, 0, gl_label.clone());
                        });
                        ui.selectable_value(&mut self.settings.renderer, 1, sw_label.clone());
                        if !gl_ok {
                            ui.label(RichText::new("OpenGL tidak didukung driver").small().color(MUTED));
                        }
                    })
                    .response
                    .on_hover_text("Direct3D 11 dan OpenGL = gambar, warna, dan Frame Generation diproses kartu grafis (lebih ringan di CPU). Software = diproses prosesor. Berlaku saat sambung ulang.");
                egui::ComboBox::from_id_salt("aa")
                    .width(aa_w)
                    .selected_text(format!("AA {}", settings::aa_label(self.settings.aa)))
                    .show_ui(ui, |ui| {
                        for v in settings::AA_LEVELS {
                            ui.selectable_value(&mut self.settings.aa, v, settings::aa_label(v));
                        }
                    })
                    .response
                    .on_hover_text("Anti-aliasing. GPU: supersampling 2x/4x/8x/16x sampel per piksel. CPU: mipmap (aktif jika tidak Mati). Terasa saat video diperkecil.");
            });
            // baris 3: frame generation (interpolasi frame berbasis gerak; GPU untuk OpenGL/Direct3D 11, CPU untuk Software)
            ui.add_space(2.0);
            let fg_ok = match eff {
                2 => matches!(probe, Some(Some((_, true)))),
                0 => self.yuv.as_ref().is_some_and(|y| y.lock().unwrap().fg_ok),
                _ => true,
            };
            ui.add_enabled_ui(fg_ok, |ui| {
                let txt = if fg_ok {
                    format!("Frame Generation: {}", settings::fg_label(self.settings.fg))
                } else {
                    "Frame Generation: tidak didukung driver".to_string()
                };
                egui::ComboBox::from_id_salt("fg")
                    .width(aw)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(txt)
                    .show_ui(ui, |ui| {
                        for v in settings::FG_LEVELS {
                            ui.selectable_value(&mut self.settings.fg, v, settings::fg_label(v));
                        }
                    })
                    .response
                    .on_hover_text(
                        "Menyisipkan frame buatan di antara frame HP (interpolasi gerak, bukan AI neural) supaya gerakan terlihat lebih halus.\nOpenGL / Direct3D 11: dihitung di GPU. Software: dihitung di CPU (lebih berat, video besar diproses lebih kecil).\nMenambah delay sekitar setengah interval frame. Tidak bisa membuat frame yang tidak pernah sampai (patah karena jaringan).",
                    );
            });
            ui.checkbox(&mut self.settings.audio, "Suara HP (Android 11+)");
            if self.settings != before {
                self.settings.save();
            }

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
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_accent")))
            .rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::new(30.0, 2.0)), 0.0, ACCENT);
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
                egui::Frame::NONE.fill(BG).stroke(Stroke::new(1.0_f32, LINE)).inner_margin(10.0).show(ui, |ui| {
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
        let renderer_name = match self.active_renderer {
            0 => format!("OpenGL {}", self.gpu),
            2 => format!("D3D11 {}", self.d3d.as_ref().map(|d| hud::clean_gpu(d.adapter())).unwrap_or_default()),
            _ => format!("Software {}", self.cpu),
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
        if self.hud_overlay.is_none() {
            self.hud_overlay = win::Overlay::new(MAIN_TITLE);
            self.hud_placed = None;
        }
        if let Some(o) = &mut self.hud_overlay {
            if self.hud_placed != Some(px) {
                o.present(px.0, px.1, img.w, img.h, &img.bgra);
                self.hud_placed = Some(px);
            }
        }
    }

    fn viewer(&mut self, ctx: &egui::Context) {
        let mut d3d_err: Option<String> = None;
        if let Some(sess) = &self.session {
            if let Some(f) = sess.shared.frame.lock().unwrap().take() {
                let fg_set = self.settings.fg;
                match f.yuv {
                    Some(y) => {
                        // renderer GPU: bidang YUV diunggah apa adanya, shader yang mengubah ke RGB
                        let p = Pending { w: f.w, h: f.h, y: y.y, u: y.u, v: y.v };
                        if self.active_renderer == 2 {
                            if let Some(d) = self.d3d.as_mut() {
                                if let Err(e) = d.push(&p, fg_set) {
                                    d3d_err = Some(e);
                                }
                            }
                            if d3d_err.is_some() {
                                // lanjut dengan frame yang sama di OpenGL (kalau ada), supaya layar tidak kosong
                                if let Some(r) = &self.yuv {
                                    r.lock().unwrap().pending = Some(p);
                                }
                            }
                        } else if let Some(r) = &self.yuv {
                            r.lock().unwrap().pending = Some(p);
                        }
                        self.gpu_frame = true;
                    }
                    None => {
                        if self.active_renderer == 1 && fg_set > 1 {
                            // Software + frame generation: frame disimpan, yang tampil dijadwalkan di bawah
                            self.cpu_fg.push(Img { w: f.w, h: f.h, rgba: f.rgba });
                        } else {
                            let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                            match &mut self.tex {
                                Some(t) => t.set(img, tex_opts(self.settings.aa)),
                                None => self.tex = Some(ctx.load_texture("layar", img, tex_opts(self.settings.aa))),
                            }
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
        if let Some(e) = d3d_err.take() {
            self.d3d_failed(ctx, e);
            if self.session.is_none() {
                return;
            }
        }
        // Software + frame generation: ambil frame (asli atau sisipan) yang sedang giliran tampil
        let soft_fg = self.active_renderer == 1 && self.settings.fg > 1;
        if soft_fg {
            if let Some(img) = self.cpu_fg.next(self.settings.fg) {
                let ci = egui::ColorImage::from_rgba_premultiplied([img.w, img.h], &img.rgba);
                match &mut self.tex {
                    Some(t) => t.set(ci, tex_opts(self.settings.aa)),
                    None => self.tex = Some(ctx.load_texture("layar", ci, tex_opts(self.settings.aa))),
                }
            }
            ctx.request_repaint();
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut act = Tb::None;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ctx, |ui| {
            let avail = ui.max_rect();
            let ts = if self.gpu_frame || soft_fg {
                self.last_dims.map(|(w, h)| Vec2::new(w as f32, h as f32))
            } else {
                self.tex.as_ref().map(|t| t.size_vec2())
            };
            if let Some(ts) = ts {
                let k = (avail.width() / ts.x).min(avail.height() / ts.y);
                let rect = egui::Rect::from_center_size(avail.center(), ts * k);
                if self.gpu_frame && self.active_renderer == 2 {
                    // Direct3D 11: GPU menggambar sebesar area tampil, hasilnya jadi tekstur egui 1:1
                    let ppp = ctx.pixels_per_point();
                    let wp = (rect.width() * ppp).round().max(1.0) as u32;
                    let hp = (rect.height() * ppp).round().max(1.0) as u32;
                    let (aa, fg) = (self.settings.aa, self.settings.fg);
                    if fg > 1 {
                        ctx.request_repaint();
                    }
                    if let Some(d) = self.d3d.as_mut() {
                        match d.render(wp, hp, aa, fg) {
                            Ok(Some(rgba)) => {
                                let ci = egui::ColorImage::from_rgba_premultiplied([wp as usize, hp as usize], &rgba);
                                match &mut self.tex {
                                    Some(t) => t.set(ci, egui::TextureOptions::NEAREST),
                                    None => self.tex = Some(ctx.load_texture("layar", ci, egui::TextureOptions::NEAREST)),
                                }
                            }
                            Ok(None) => {}
                            Err(e) => d3d_err = Some(e),
                        }
                    }
                    if let Some(t) = &self.tex {
                        ui.painter().image(
                            t.id(),
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                } else if self.gpu_frame {
                    if let Some(r) = self.yuv.clone() {
                        let aa = self.settings.aa as i32;
                        let fg = if self.active_renderer == 0 { self.settings.fg } else { 0 };
                        if fg > 1 {
                            // frame sisipan dijadwalkan per interval/n: repaint terus selama frame generation aktif
                            ctx.request_repaint();
                        }
                        let cb = eframe::egui_glow::CallbackFn::new(move |info, painter| {
                            let v = info.viewport_in_pixels();
                            r.lock().unwrap().paint(painter.gl(), v.width_px, v.height_px, aa, fg);
                        });
                        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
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
                    let t0 = *self.audio_seen.get_or_insert(now);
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
            if edge_resize(ui, avail).is_none() {
                let body = ui.interact(avail, egui::Id::new("body_drag"), egui::Sense::drag());
                if body.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
            // titlebar mini hanya muncul saat mouse di atas (supaya bersih di OBS)
            let top = Rect::from_min_size(avail.min, Vec2::new(avail.width(), TITLE_H));
            let hover = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| top.contains(p));
            if hover || self.show_hud_menu {
                ui.painter().rect_filled(top, 0.0, Color32::from_black_alpha(165));
                act = titlebar(ui, top, false);
            }
        });
        if let Some(e) = d3d_err.take() {
            self.d3d_failed(ctx, e);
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
                self.stats.update(&s.shared);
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
        [0.035, 0.094, 0.086, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
    }
}

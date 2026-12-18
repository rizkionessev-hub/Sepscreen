use crate::adb::{self, Device};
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

// tema ala menu Valorant: navy gelap, merah #FF4655, putih tulang, sudut tajam
const RED: Color32 = Color32::from_rgb(255, 70, 85);
const BG: Color32 = Color32::from_rgb(15, 25, 35);
const BG_DARK: Color32 = Color32::from_rgb(10, 17, 25);
const CARD: Color32 = Color32::from_rgb(24, 36, 49);
const LINE: Color32 = Color32::from_rgb(52, 66, 80);
const TEXT: Color32 = Color32::from_rgb(236, 232, 225);
const MUTED: Color32 = Color32::from_rgb(129, 139, 148);
pub const MAIN_TITLE: &str = "SepScreen";
const HUD_TITLE: &str = "SepScreen HUD";
/// tinggi titlebar kecil buatan sendiri
const TITLE_H: f32 = 24.0;

/// Ukuran jendela menu (fix, tidak bisa diubah). Tinggi sudah termasuk titlebar.
pub fn menu_size(pair: bool) -> Vec2 {
    Vec2::new(352.0, TITLE_H + if pair { 400.0 } else { 290.0 })
}

/// Tombol merah dengan dua sudut dipotong (kiri atas, kanan bawah) seperti tombol di Valorant.
fn valo_button(ui: &mut egui::Ui, size: Vec2, text: &str, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let down = enabled && resp.is_pointer_button_down_on();
    let fill = if !enabled {
        Color32::from_rgb(70, 40, 50)
    } else if down {
        Color32::from_rgb(214, 52, 66)
    } else if resp.hovered() {
        Color32::from_rgb(255, 98, 111)
    } else {
        RED
    };
    let c = 10.0;
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let pts = vec![Pos2::new(l, t + c), Pos2::new(l + c, t), Pos2::new(r, t), Pos2::new(r, b - c), Pos2::new(r - c, b), Pos2::new(l, b)];
    ui.painter().add(egui::Shape::convex_polygon(pts, fill, Stroke::NONE));
    let tc = if enabled { Color32::WHITE } else { Color32::from_gray(140) };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(16.0), tc);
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
    v.selection.bg_fill = RED;
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = RED;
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
    v.widgets.hovered.bg_fill = Color32::from_rgb(33, 48, 64);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(33, 48, 64);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, RED);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.bg_fill = Color32::from_rgb(214, 52, 66);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(214, 52, 66);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, RED);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.open.bg_fill = CARD;
    v.widgets.open.weak_bg_fill = CARD;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, RED);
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
        ui.painter().rect_filled(Rect::from_center_size(Pos2::new(bar.left() + 12.0, cy), Vec2::splat(6.0)), 0.0, RED);
        ui.painter().text(
            Pos2::new(bar.left() + 22.0, cy),
            egui::Align2::LEFT_CENTER,
            MAIN_TITLE.to_uppercase(),
            egui::FontId::proportional(11.0),
            MUTED,
        );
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
                p.circle_stroke(c, 3.3, st);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    let d = Vec2::new(a.cos(), a.sin());
                    p.line_segment([c + d * 4.4, c + d * 6.3], Stroke::new(2.0_f32, col));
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
    Wifi(Receiver<Result<usize, String>>),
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
    stats: Stats,
    gpu: String,
    show_hud_menu: bool,
    gear_toggled: bool,
    hud_ready: bool,
    hud_tries: u32,
    hud_geo: Option<(Pos2, Vec2)>,
    yuv: Option<Arc<Mutex<YuvRenderer>>>,
    gpu_frame: bool,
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

        let devices = Arc::new(Mutex::new(Vec::new()));
        let paused = Arc::new(AtomicBool::new(false));
        {
            let (d, p, ctx) = (devices.clone(), paused.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || loop {
                if !p.load(Ordering::Relaxed) {
                    let list = adb::devices();
                    let mut g = d.lock().unwrap();
                    if *g != list {
                        *g = list;
                        ctx.request_repaint();
                    }
                }
                std::thread::sleep(Duration::from_millis(2000));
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
            stats: Stats::new(""),
            gpu,
            show_hud_menu: false,
            gear_toggled: false,
            hud_ready: false,
            hud_tries: 0,
            hud_geo: None,
            yuv,
            gpu_frame: false,
        }
    }

    fn start(&mut self, serial: String, ctx: &egui::Context) {
        self.status = "Menghubungkan...".into();
        self.stats = Stats::new(&serial);
        self.paused.store(true, Ordering::Relaxed);
        let mut st = self.settings.clone();
        if self.yuv.is_none() {
            st.renderer = 1;
        }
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
        // menu: ukuran fix, tidak bisa digedein
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.menu_size()));
    }

    fn menu_size(&self) -> Vec2 {
        menu_size(self.show_pair)
    }

    fn set_pair(&mut self, ctx: &egui::Context, on: bool) {
        self.show_pair = on;
        if self.session.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.menu_size()));
        }
    }

    fn pick(&self, wifi: bool) -> Option<String> {
        let list = self.devices.lock().unwrap();
        if let Some(sel) = &self.selected {
            if let Some(d) = list.iter().find(|d| &d.serial == sel && d.wifi == wifi && d.ready) {
                return Some(d.serial.clone());
            }
        }
        list.iter().find(|d| d.wifi == wifi && d.ready).map(|d| d.serial.clone())
    }

    fn click_usb(&mut self, ctx: &egui::Context) {
        match self.pick(false) {
            Some(s) => self.start(s, ctx),
            None => self.status = "Tidak ada HP lewat USB. Colok kabel & aktifkan USB debugging.".into(),
        }
    }

    fn click_wifi(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.pick(true) {
            return self.start(s, ctx);
        }
        self.status = "Mencari HP (debugging nirkabel)...".into();
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(adb::connect_wifi());
            c.request_repaint();
        });
        self.job = Some(Job::Wifi(rx));
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        match job {
            Job::Wifi(rx) => {
                if let Ok(res) = rx.try_recv() {
                    self.job = None;
                    *self.devices.lock().unwrap() = adb::devices();
                    match res {
                        Ok(_) => match self.pick(true) {
                            Some(s) => self.start(s, ctx),
                            None => {
                                self.status = "HP WiFi tidak ditemukan. Nyalakan Debugging nirkabel; kalau baru pertama, isi pairing di bawah.".into();
                                self.set_pair(ctx, true);
                            }
                        },
                        Err(e) => self.status = e,
                    }
                }
            }
            Job::Pair(rx) => {
                if let Ok(res) = rx.try_recv() {
                    self.job = None;
                    self.status = match res {
                        Ok(m) | Err(m) => m,
                    };
                }
            }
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
        egui::CentralPanel::default().show(ctx, |ui| {
            // daftar HP
            egui::Frame::NONE
                .fill(CARD)
                .stroke(Stroke::new(1.0_f32, LINE))
                .inner_margin(4.0)
                .show(ui, |ui| {
                    ui.set_min_height(110.0);
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                        let list = self.devices.lock().unwrap().clone();
                        if list.is_empty() {
                            ui.add_space(38.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("BELUM ADA HP TERDETEKSI").small().color(MUTED));
                            });
                        }
                        for d in list {
                            let sel = self.selected.as_deref() == Some(&d.serial);
                            let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), egui::Sense::click());
                            let p = ui.painter();
                            if sel {
                                p.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(255, 70, 85, 38));
                                p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())), 0.0, RED);
                            } else if r.hovered() {
                                p.rect_filled(rect, 0.0, Color32::from_rgb(33, 48, 64));
                            }
                            let tag = if d.wifi { "WIFI" } else { "USB" };
                            p.text(rect.left_center() + Vec2::new(12.0, 0.0), egui::Align2::LEFT_CENTER, &d.name, egui::FontId::proportional(14.0), TEXT);
                            p.text(rect.right_center() - Vec2::new(8.0, 0.0), egui::Align2::RIGHT_CENTER, tag, egui::FontId::proportional(11.0), if sel { RED } else { MUTED });
                            if r.clicked() {
                                self.selected = Some(d.serial.clone());
                            }
                            if r.double_clicked() && !busy && d.ready {
                                self.start(d.serial.clone(), ctx);
                            }
                        }
                    });
                });

            ui.add_space(6.0);
            let color = if self.status.contains("gagal") || self.status.contains("Tidak") || self.status.contains("terputus") {
                RED
            } else {
                MUTED
            };
            ui.add(egui::Label::new(RichText::new(&self.status).small().color(color)).wrap());
            ui.add_space(4.0);

            // dua tombol
            let w = (ui.available_width() - 8.0) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if valo_button(ui, Vec2::new(w, 40.0), "USB", !busy).clicked() {
                    self.click_usb(ctx);
                }
                if valo_button(ui, Vec2::new(w, 40.0), "WIFI", !busy).clicked() {
                    self.click_wifi(ctx);
                }
            });
            if connecting && ui.button("Batal").clicked() {
                self.status.clear();
                self.stop(ctx);
            }

            ui.add_space(6.0);
            let before = self.settings.clone();
            let w = (ui.available_width() - 18.0) / 4.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                egui::ComboBox::from_id_salt("res")
                    .width(w - 18.0)
                    .selected_text(settings::size_label(self.settings.max_size))
                    .show_ui(ui, |ui| {
                        for v in settings::SIZES {
                            ui.selectable_value(&mut self.settings.max_size, v, settings::size_label(v));
                        }
                    });
                egui::ComboBox::from_id_salt("fps")
                    .width(w - 18.0)
                    .selected_text(format!("{} fps", self.settings.fps))
                    .show_ui(ui, |ui| {
                        for v in settings::FPS {
                            ui.selectable_value(&mut self.settings.fps, v, format!("{v} fps"));
                        }
                    });
                egui::ComboBox::from_id_salt("bitrate")
                    .width(w - 18.0)
                    .selected_text(format!("{} Mbps", self.settings.bitrate_mbps))
                    .show_ui(ui, |ui| {
                        for v in settings::BITRATES {
                            ui.selectable_value(&mut self.settings.bitrate_mbps, v, format!("{v} Mbps"));
                        }
                    });
                egui::ComboBox::from_id_salt("renderer")
                    .width(w - 18.0)
                    .selected_text(settings::renderer_label(self.settings.renderer))
                    .show_ui(ui, |ui| {
                        let gpu_ok = self.yuv.is_some();
                        ui.add_enabled_ui(gpu_ok, |ui| {
                            ui.selectable_value(&mut self.settings.renderer, 0, "GPU (VGA)");
                        });
                        ui.selectable_value(&mut self.settings.renderer, 1, "CPU");
                        if !gpu_ok {
                            ui.label(RichText::new("GPU tidak didukung driver").small().color(MUTED));
                        }
                    })
                    .response
                    .on_hover_text("Renderer: GPU = ubah warna di kartu grafis (lebih ringan). Berlaku saat sambung ulang.");
            });
            ui.checkbox(&mut self.settings.audio, "Suara HP (Android 11+)");
            if self.settings != before {
                self.settings.save();
            }

            if self.show_pair {
                ui.separator();
                ui.add_space(4.0);
                ui.label(RichText::new("PAIRING (SEKALI SAJA)").small().color(MUTED));
                ui.add(egui::TextEdit::singleline(&mut self.pair_addr).hint_text("IP:port pairing").desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.pair_code).hint_text("Kode 6 digit").desired_width(110.0));
                    if ui.add_enabled(!busy && !self.pair_addr.is_empty(), egui::Button::new("Pair")).clicked() {
                        let (a, c) = (self.pair_addr.clone(), self.pair_code.clone());
                        let (tx, rx) = channel();
                        let cx = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(adb::pair(&a, &c));
                            cx.request_repaint();
                        });
                        self.job = Some(Job::Pair(rx));
                        self.status = "Pairing...".into();
                    }
                });
            }
        });
        // garis tepi tipis (jendela tanpa bingkai Windows); hanya di menu supaya tidak ikut tertangkap OBS
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_border"))).rect_stroke(
            ctx.screen_rect().shrink(0.5),
            0.0,
            Stroke::new(1.0_f32, LINE),
            egui::StrokeKind::Inside,
        );
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("win_accent")))
            .rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::new(30.0, 2.0)), 0.0, RED);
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
                    ui.label(RichText::new("OVERLAY STATISTIK").small().strong().color(RED));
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
    fn hud_window(&mut self, ctx: &egui::Context, streaming: bool) {
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        let rows = hud::rows(&self.settings, &self.stats, &self.gpu);
        if !streaming || minimized || !self.settings.hud_on || rows.is_empty() || ctx.embed_viewports() {
            self.hud_ready = false;
            self.hud_tries = 0;
            self.hud_geo = None;
            return;
        }
        let Some(inner) = ctx.input(|i| i.viewport().inner_rect) else { return };
        let graph = self.settings.hud_graph;
        let size = hud::size(ctx, &rows, graph);
        let (m, top) = (8.0, inner.top() + TITLE_H + 2.0);
        let pos = match self.settings.hud_corner {
            0 => Pos2::new(inner.left() + m, top),
            1 => Pos2::new(inner.right() - size.x - m, top),
            2 => Pos2::new(inner.left() + m, inner.bottom() - size.y - m),
            _ => Pos2::new(inner.right() - size.x - m, inner.bottom() - size.y - m),
        };
        let changed = self.hud_geo != Some((pos, size));
        self.hud_geo = Some((pos, size));

        let builder = egui::ViewportBuilder::default()
            .with_title(HUD_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_mouse_passthrough(true)
            .with_position(pos)
            .with_inner_size(size);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("sepscreen_hud"), builder, |hctx, _class| {
            if changed {
                hctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                hctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(hctx, |ui| {
                let r = ui.max_rect();
                hud::paint(ui.painter(), r, &rows, graph);
            });
        });
        if !self.hud_ready && self.hud_tries < 120 {
            self.hud_tries += 1;
            if win::setup_hud(HUD_TITLE, MAIN_TITLE) {
                self.hud_ready = true;
                // jendela overlay tidak boleh merebut fokus dari jendela utama
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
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
                        }
                        self.gpu_frame = true;
                    }
                    None => {
                        let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                        match &mut self.tex {
                            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                            None => self.tex = Some(ctx.load_texture("layar", img, egui::TextureOptions::LINEAR)),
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
                if self.gpu_frame {
                    if let Some(r) = self.yuv.clone() {
                        let cb = eframe::egui_glow::CallbackFn::new(move |_info, painter| {
                            r.lock().unwrap().paint(painter.gl());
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
        self.poll_job(ctx);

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

    // latar transparan penuh: dibutuhkan jendela overlay; jendela utama selalu menggambar penuh sendiri
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
    }
}

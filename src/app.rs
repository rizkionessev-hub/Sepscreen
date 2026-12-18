use crate::adb::{self, Device};
use crate::stream::{Preset, Session};
use eframe::egui::{self, Color32, CornerRadius, RichText, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ACCENT: Color32 = Color32::from_rgb(45, 212, 191);
const MENU_SIZE: Vec2 = Vec2::new(320.0, 320.0);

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
    preset: Preset,
    show_opts: bool,
    pair_addr: String,
    pair_code: String,
    resized: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut v = egui::Visuals::dark();
        v.window_corner_radius = CornerRadius::same(10);
        v.panel_fill = Color32::from_rgb(18, 20, 24);
        v.selection.bg_fill = Color32::from_rgb(20, 90, 84);
        cc.egui_ctx.set_visuals(v);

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
            preset: Preset::Seimbang,
            show_opts: false,
            pair_addr: String::new(),
            pair_code: String::new(),
            resized: false,
        }
    }

    fn start(&mut self, serial: String, ctx: &egui::Context) {
        self.status = "Menghubungkan...".into();
        self.paused.store(true, Ordering::Relaxed);
        self.session = Some(Session::start(serial, self.preset, ctx.clone()));
    }

    fn stop(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
        self.paused.store(false, Ordering::Relaxed);
        self.tex = None;
        self.resized = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(MENU_SIZE));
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
                                self.status = "HP WiFi tidak ditemukan. Nyalakan Debugging nirkabel; kalau baru pertama, lakukan pairing di Opsi.".into();
                                self.show_opts = true;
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
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("SepScreen").strong().size(17.0).color(ACCENT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Opsi").clicked() {
                        self.show_opts = !self.show_opts;
                    }
                });
            });
            ui.add_space(6.0);

            // daftar HP
            egui::Frame::NONE
                .fill(Color32::from_rgb(27, 30, 36))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_min_height(110.0);
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(110.0).show(ui, |ui| {
                        let list = self.devices.lock().unwrap().clone();
                        if list.is_empty() {
                            ui.add_space(30.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Belum ada HP terdeteksi").weak());
                            });
                        }
                        for d in list {
                            let sel = self.selected.as_deref() == Some(&d.serial);
                            let tag = if d.wifi { "WiFi" } else { "USB" };
                            let text = format!("{}   {}", d.name, tag);
                            let r = ui.add_sized(
                                [ui.available_width(), 26.0],
                                egui::SelectableLabel::new(sel, RichText::new(text)),
                            );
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
                Color32::from_rgb(248, 113, 113)
            } else {
                Color32::GRAY
            };
            ui.add(egui::Label::new(RichText::new(&self.status).small().color(color)).wrap());
            ui.add_space(4.0);

            // dua tombol
            let w = (ui.available_width() - 8.0) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let b = |t: &str| egui::Button::new(RichText::new(t).strong().size(16.0).color(Color32::BLACK)).fill(ACCENT);
                if ui.add_enabled_ui(!busy, |ui| ui.add_sized([w, 40.0], b("USB"))).inner.clicked() {
                    self.click_usb(ctx);
                }
                if ui.add_enabled_ui(!busy, |ui| ui.add_sized([w, 40.0], b("WiFi"))).inner.clicked() {
                    self.click_wifi(ctx);
                }
            });
            if connecting && ui.button("Batal").clicked() {
                self.status.clear();
                self.stop(ctx);
            }

            if self.show_opts {
                ui.separator();
                egui::ComboBox::from_label("Kualitas")
                    .selected_text(self.preset.label().split(' ').next().unwrap_or(""))
                    .show_ui(ui, |ui| {
                        for p in Preset::ALL {
                            ui.selectable_value(&mut self.preset, p, p.label());
                        }
                    });
                ui.label(RichText::new("Pairing (sekali saja)").small().weak());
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
    }

    fn viewer(&mut self, ctx: &egui::Context) {
        if let Some(sess) = &self.session {
            if let Some(f) = sess.shared.frame.lock().unwrap().take() {
                let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                match &mut self.tex {
                    Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                    None => self.tex = Some(ctx.load_texture("layar", img, egui::TextureOptions::LINEAR)),
                }
                if !self.resized {
                    self.resized = true;
                    let a = f.w as f32 / f.h as f32;
                    let size = if a < 1.0 { Vec2::new(640.0 * a, 640.0) } else { Vec2::new(960.0, 960.0 / a) };
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                }
            }
        }
        let close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ctx, |ui| {
            let avail = ui.max_rect();
            if let Some(t) = &self.tex {
                let ts = t.size_vec2();
                let k = (avail.width() / ts.x).min(avail.height() / ts.y);
                let rect = egui::Rect::from_center_size(avail.center(), ts * k);
                ui.painter().image(
                    t.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            let _ = avail;
        });
        if close {
            self.status.clear();
            self.stop(ctx);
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
            self.viewer(ctx);
        } else {
            self.menu(ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = self.session.take() {
            s.stop();
        }
    }
}

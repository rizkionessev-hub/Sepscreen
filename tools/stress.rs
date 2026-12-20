//! Uji beban: renderer GPU asli (YuvRenderer) + Optimizer asli, sumber video 60 fps yang tidak menunggu renderer.
#![allow(dead_code, unused)]
#[path = "../optimizer.rs"] mod optimizer;
#[path = "../yuv.rs"] mod yuv;
use eframe::egui::{self, Pos2, Rect, Vec2};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Src { slot: Mutex<Option<yuv::Pending>>, decoded: AtomicU64, dropped: AtomicU64, stop: AtomicBool }
struct P {
    r: Arc<Mutex<yuv::YuvRenderer>>, src: Arc<Src>, t0: Instant, last: Instant, last_dec: u64, last_drp: u64, shown: u64, last_shown: u64,
    opt: optimizer::Optimizer, auto: bool, base: optimizer::Knobs, dur: f32, csv: Vec<String>,
}
impl eframe::App for P {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let t = self.t0.elapsed().as_secs_f32();
        if t > self.dur {
            let mut f = std::fs::File::create(std::env::var("OUT").unwrap()).unwrap();
            writeln!(f, "t,shown_fps,decoded_fps,drop_pct,level,aa,fg,scene").unwrap();
            for l in &self.csv { writeln!(f, "{l}").unwrap(); }
            std::process::exit(0);
        }
        if let Some(p) = self.src.slot.lock().unwrap().take() {
            self.r.lock().unwrap().pending = Some(p);
            self.shown += 1;
        }
        // adegan: 0-15 s ringan (480x270), 15-40 s berat (960x540), 40+ s ringan lagi
        let big = (15.0..40.0).contains(&t);
        let size = if big { Vec2::new(960.0, 540.0) } else { Vec2::new(480.0, 270.0) };
        let k = if self.auto { self.opt.knobs() } else { self.base };
        let (aa, fg) = (k.aa as i32, k.fg);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let r = self.r.clone();
            let cb = eframe::egui_glow::CallbackFn::new(move |info, painter| {
                let v = info.viewport_in_pixels();
                r.lock().unwrap().paint(painter.gl(), v.width_px, v.height_px, aa, fg);
            });
            ui.painter().add(egui::PaintCallback { rect: Rect::from_min_size(Pos2::ZERO, size), callback: Arc::new(cb) });
        });
        let el = self.last.elapsed().as_secs_f32();
        if el >= 0.5 {
            let dec = self.src.decoded.load(Ordering::Relaxed);
            let drp = self.src.dropped.load(Ordering::Relaxed);
            let s = optimizer::Sample { dt: el, decoded: (dec - self.last_dec) as u32, dropped: (drp - self.last_drp) as u32, delay_ms: 30.0 };
            self.csv.push(format!("{:.1},{:.1},{:.1},{:.0},{},{},{},{}", t, (self.shown - self.last_shown) as f32 / el, s.decoded as f32 / el,
                100.0 * s.dropped as f32 / s.decoded.max(1) as f32, self.opt.level(), k.aa, k.fg, if big { "berat" } else { "ringan" }));
            if self.auto { self.opt.update(s); }
            self.last_dec = dec; self.last_drp = drp; self.last_shown = self.shown; self.last = Instant::now();
        }
        ctx.request_repaint();
    }
}
fn main() -> eframe::Result {
    let auto = std::env::var("AUTO").map(|v| v == "1").unwrap_or(false);
    let dur: f32 = std::env::var("DUR").ok().and_then(|s| s.parse().ok()).unwrap_or(45.0);
    let o = eframe::NativeOptions { renderer: eframe::Renderer::Glow, viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 540.0]).with_position([0.0, 0.0]).with_decorations(false).with_resizable(false), ..Default::default() };
    eframe::run_native("stress", o, Box::new(move |cc| {
        let r = Arc::new(Mutex::new(yuv::YuvRenderer::new(cc.gl.as_ref().unwrap()).unwrap()));
        let src = Arc::new(Src { slot: Mutex::new(None), decoded: AtomicU64::new(0), dropped: AtomicU64::new(0), stop: AtomicBool::new(false) });
        let (y, u, v) = (std::fs::read("/tmp/st.y").unwrap(), std::fs::read("/tmp/st.u").unwrap(), std::fs::read("/tmp/st.v").unwrap());
        let s2 = src.clone();
        std::thread::spawn(move || {
            let mut next = Instant::now();
            loop {
                next += Duration::from_micros(16667);
                if let Some(d) = next.checked_duration_since(Instant::now()) { std::thread::sleep(d); }
                let p = yuv::Pending { w: 960, h: 540, y: y.clone(), u: u.clone(), v: v.clone() };
                let mut slot = s2.slot.lock().unwrap();
                if slot.is_some() { s2.dropped.fetch_add(1, Ordering::Relaxed); }
                *slot = Some(p);
                s2.decoded.fetch_add(1, Ordering::Relaxed);
            }
        });
        let base = optimizer::Knobs { aa: 16, fg: 4 };
        Ok(Box::new(P { r, src, t0: Instant::now(), last: Instant::now(), last_dec: 0, last_drp: 0, shown: 0, last_shown: 0,
            opt: optimizer::Optimizer::new(base), auto, base, dur, csv: Vec::new() }))
    }))
}

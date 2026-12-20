//! Overlay statistik (FPS, ping, delay, renderer) seperti di game.
//! Digambar di jendela terpisah (lihat app.rs + win.rs) supaya tidak ikut tertangkap Window Capture.
use crate::settings::Settings;
use crate::stream::Shared;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const HIST: usize = 60; // 60 sampel x 0,5 detik = 30 detik riwayat
/// Hijau-toska nilai angka, seperti overlay statistik Valorant
const TEAL: Color32 = Color32::from_rgb(92, 226, 208);
const WHITE: Color32 = Color32::from_rgb(244, 250, 248);
const LINE_COL: Color32 = Color32::from_rgb(214, 240, 240);
const PAD: f32 = 3.0;
const TITLE_H: f32 = 14.0; // baris judul di atas grafik
const GRAPH_W: f32 = 118.0;
const GRAPH_H: f32 = 30.0;
const ROW_TEXT: f32 = 16.0;
const GAP: f32 = 7.0;
const TITLE_FONT: f32 = 12.0;
const SCALE_FONT: f32 = 9.5;

pub struct Stats {
    pub fps: f32,
    pub ping_ms: Option<f32>,
    pub delay_ms: f32,
    fps_hist: VecDeque<f32>,
    ping_hist: VecDeque<f32>,
    delay_hist: VecDeque<f32>,
    last_t: Instant,
    last_frames: u64,
    /// teks yang tampil kalau ping tidak ada ("USB" kalau lewat kabel)
    no_ping: &'static str,
}

impl Stats {
    pub fn new(serial: &str) -> Stats {
        let usb = !serial.contains(':') && !serial.starts_with("adb-");
        Stats {
            fps: 0.0,
            ping_ms: None,
            delay_ms: 0.0,
            fps_hist: VecDeque::new(),
            ping_hist: VecDeque::new(),
            delay_hist: VecDeque::new(),
            last_t: Instant::now(),
            last_frames: 0,
            no_ping: if usb { "USB" } else { "-" },
        }
    }

    /// Ambil sampel baru tiap 0,5 detik. Mengembalikan lama sampel (detik) kalau sampel baru diambil.
    pub fn update(&mut self, sh: &Shared) -> Option<f32> {
        let el = self.last_t.elapsed();
        if el < Duration::from_millis(500) {
            return None;
        }
        let n = sh.frames.load(Ordering::Relaxed);
        self.fps = n.saturating_sub(self.last_frames) as f32 / el.as_secs_f32();
        self.last_frames = n;
        self.last_t = Instant::now();

        let p = sh.ping_us.load(Ordering::Relaxed);
        self.ping_ms = (p != u32::MAX).then(|| p as f32 / 1000.0);
        self.delay_ms = sh.delay_us.load(Ordering::Relaxed) as f32 / 1000.0;

        push(&mut self.fps_hist, self.fps);
        if let Some(p) = self.ping_ms {
            push(&mut self.ping_hist, p);
        }
        push(&mut self.delay_hist, self.delay_ms);
        Some(el.as_secs_f32())
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HIST {
        q.pop_front();
    }
    q.push_back(v);
}

#[derive(Clone, PartialEq)]
pub struct Row {
    label: &'static str,
    value: String,
    color: Color32,
    hist: Option<Vec<f32>>,
    /// skala minimum sumbu Y grafik
    floor: f32,
}

fn ping_color(ms: f32) -> Color32 {
    if ms < 40.0 {
        TEAL
    } else if ms < 100.0 {
        Color32::from_rgb(250, 204, 21)
    } else {
        Color32::from_rgb(248, 113, 113)
    }
}

/// Nama GPU dari string GL_RENDERER, dirapikan ("NVIDIA GeForce GTX 1650/PCIe/SSE2" -> "NVIDIA GeForce GTX 1650").
pub fn clean_gpu(raw: &str) -> String {
    let s = raw.split('/').next().unwrap_or("").replace("(R)", "").replace("(TM)", "");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() {
        return "OpenGL".into();
    }
    if s.chars().count() > 28 {
        let cut: String = s.chars().take(27).collect();
        format!("{cut}…")
    } else {
        s
    }
}

/// `opt`: (teks, perlu perhatian) dari Auto Optimize; None = fitur mati.
pub fn rows(st: &Settings, s: &Stats, gpu: &str, opt: Option<(String, bool)>) -> Vec<Row> {
    let mut v = Vec::new();
    if st.hud_fps {
        v.push(Row {
            label: "FPS",
            value: format!("{:.0}", s.fps),
            color: TEAL,
            hist: Some(s.fps_hist.iter().copied().collect()),
            floor: st.fps as f32,
        });
    }
    if st.hud_ping {
        let (value, color, hist) = match s.ping_ms {
            Some(p) => (format!("{p:.0} ms"), ping_color(p), Some(s.ping_hist.iter().copied().collect())),
            None => (s.no_ping.to_string(), Color32::from_rgb(190, 200, 198), None),
        };
        v.push(Row { label: "Ping", value, color, hist, floor: 40.0 });
    }
    if st.hud_delay {
        v.push(Row {
            label: "Delay",
            value: format!("{:.0} ms", s.delay_ms),
            color: TEAL,
            hist: Some(s.delay_hist.iter().copied().collect()),
            floor: 20.0,
        });
    }
    if st.hud_render {
        v.push(Row { label: "Render", value: gpu.to_string(), color: TEAL, hist: None, floor: 0.0 });
    }
    if let Some((text, warn)) = opt {
        let color = if warn { Color32::from_rgb(250, 204, 21) } else { TEAL };
        v.push(Row { label: "Optimize", value: text, color, hist: None, floor: 0.0 });
    }
    v
}

fn row_h(r: &Row, graph: bool) -> f32 {
    if graph && r.hist.is_some() { TITLE_H + GRAPH_H } else { ROW_TEXT }
}

fn text_w(ctx: &egui::Context, text: &str, size: f32) -> f32 {
    ctx.fonts(|f| f.layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE).size().x)
}

/// Ukuran jendela overlay (dalam point) untuk baris yang aktif.
pub fn size(ctx: &egui::Context, rows: &[Row], graph: bool) -> Vec2 {
    let mut w: f32 = 0.0;
    let mut h: f32 = 0.0;
    for r in rows {
        let lw = text_w(ctx, r.label, TITLE_FONT) + 1.0;
        let vw = text_w(ctx, &r.value, TITLE_FONT) + 1.0;
        let rw = if graph && r.hist.is_some() { lw.max(GRAPH_W + 5.0 + vw) } else { lw + 5.0 + vw };
        w = w.max(rw);
        h += row_h(r, graph) + GAP;
    }
    Vec2::new((w + PAD * 2.0 + 2.0).ceil(), (h - GAP + PAD * 2.0).ceil())
}

/// Teks tebal (digambar dua kali, geser setengah piksel) dengan garis tepi gelap tipis:
/// terbaca di atas game tanpa kotak latar, seperti overlay statistik Valorant.
fn bold_text(p: &Painter, pos: Pos2, align: Align2, text: &str, size: f32, color: Color32) -> Rect {
    let font = FontId::proportional(size);
    let o = Color32::from_black_alpha(200);
    for d in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (1.0, 1.0)] {
        p.text(pos + Vec2::new(d.0, d.1), align, text, font.clone(), o);
    }
    p.text(pos + Vec2::new(0.6, 0.0), align, text, font.clone(), color);
    p.text(pos, align, text, font, color)
}

pub fn paint(p: &Painter, area: Rect, rows: &[Row], graph: bool) {
    // tidak ada kotak latar sama sekali: hanya teks, bingkai tipis dan garis di atas layar yang tembus pandang
    let mut y = area.top() + PAD;
    for r in rows {
        let x = area.left() + PAD;
        if let (true, Some(hist)) = (graph, &r.hist) {
            // judul, lalu grafik berbingkai tipis: angka skala di dalam kiri, nilai sekarang di kanan (toska)
            bold_text(p, Pos2::new(x, y + TITLE_H / 2.0 - 1.0), Align2::LEFT_CENTER, r.label, TITLE_FONT, WHITE);
            let g = Rect::from_min_size(Pos2::new(x, y + TITLE_H), Vec2::new(GRAPH_W, GRAPH_H));
            let max = hist.iter().cloned().fold(r.floor, f32::max).max(1.0);
            p.rect_stroke(g.expand(1.0), 0.0, Stroke::new(1.0_f32, Color32::from_black_alpha(120)), StrokeKind::Outside);
            p.rect_stroke(g, 0.0, Stroke::new(1.0_f32, Color32::from_white_alpha(235)), StrokeKind::Inside);
            bold_text(p, Pos2::new(g.left() + 3.0, g.top() + 2.0), Align2::LEFT_TOP, &format!("{max:.0}"), SCALE_FONT, WHITE);
            bold_text(p, Pos2::new(g.left() + 3.0, g.bottom() - 2.0), Align2::LEFT_BOTTOM, "0", SCALE_FONT, WHITE);
            bold_text(p, Pos2::new(g.right() + 5.0, g.center().y), Align2::LEFT_CENTER, &r.value, TITLE_FONT - 1.0, r.color);
            if hist.len() >= 2 {
                let step = g.width() / (HIST as f32 - 1.0);
                let n = hist.len();
                let pts: Vec<Pos2> = hist
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let px = g.right() - (n - 1 - i) as f32 * step;
                        let py = g.bottom() - 1.0 - (v / max).clamp(0.0, 1.0) * (g.height() - 2.0);
                        Pos2::new(px, py)
                    })
                    .collect();
                p.add(Shape::line(pts.clone(), Stroke::new(2.6_f32, Color32::from_black_alpha(90))));
                p.add(Shape::line(pts, Stroke::new(1.2_f32, LINE_COL)));
            }
        } else {
            // satu baris: "Judul  nilai" (judul putih, nilai toska)
            let r1 = bold_text(p, Pos2::new(x, y + ROW_TEXT / 2.0), Align2::LEFT_CENTER, r.label, TITLE_FONT, WHITE);
            bold_text(p, Pos2::new(r1.right() + 5.0, y + ROW_TEXT / 2.0), Align2::LEFT_CENTER, &r.value, TITLE_FONT, r.color);
        }
        y += row_h(r, graph) + GAP;
    }
}

//! Overlay statistik (FPS, ping, delay, renderer) seperti di game.
//! Digambar di jendela terpisah (lihat app.rs + win.rs) supaya tidak ikut tertangkap Window Capture.
use crate::settings::Settings;
use crate::stream::Shared;
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const HIST: usize = 60; // 60 sampel x 0,5 detik = 30 detik riwayat
const GOOD: Color32 = Color32::from_rgb(96, 230, 180);
const TEXT: Color32 = Color32::from_rgb(226, 245, 239);
const LINE_COL: Color32 = Color32::from_rgb(120, 245, 214); // mint dari logo
const PAD: f32 = 4.0;
const LABEL_W: f32 = 44.0;
const SCALE_W: f32 = 28.0; // angka skala (maks / 0) di kiri grafik
const GRAPH_W: f32 = 118.0;
const GRAPH_H: f32 = 22.0;
const ROW_TEXT: f32 = 17.0;
const ROW_GRAPH: f32 = 17.0 + GRAPH_H + 3.0;
const GAP: f32 = 3.0;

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

    /// Ambil sampel baru tiap 0,5 detik.
    pub fn update(&mut self, sh: &Shared) {
        let el = self.last_t.elapsed();
        if el < Duration::from_millis(500) {
            return;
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
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HIST {
        q.pop_front();
    }
    q.push_back(v);
}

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
        GOOD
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

pub fn rows(st: &Settings, s: &Stats, gpu: &str) -> Vec<Row> {
    let mut v = Vec::new();
    if st.hud_fps {
        v.push(Row {
            label: "FPS",
            value: format!("{:.0}", s.fps),
            color: TEXT,
            hist: Some(s.fps_hist.iter().copied().collect()),
            floor: st.fps as f32,
        });
    }
    if st.hud_ping {
        let (value, color, hist) = match s.ping_ms {
            Some(p) => (format!("{p:.0} ms"), ping_color(p), Some(s.ping_hist.iter().copied().collect())),
            None => (s.no_ping.to_string(), Color32::GRAY, None),
        };
        v.push(Row { label: "Ping", value, color, hist, floor: 40.0 });
    }
    if st.hud_delay {
        v.push(Row {
            label: "Delay",
            value: format!("{:.0} ms", s.delay_ms),
            color: TEXT,
            hist: Some(s.delay_hist.iter().copied().collect()),
            floor: 20.0,
        });
    }
    if st.hud_render {
        v.push(Row { label: "Render", value: gpu.to_string(), color: TEXT, hist: None, floor: 0.0 });
    }
    v
}

fn row_h(r: &Row, graph: bool) -> f32 {
    if graph && r.hist.is_some() { ROW_GRAPH } else { ROW_TEXT }
}

/// Ukuran jendela overlay (dalam point) untuk baris yang aktif.
pub fn size(ctx: &egui::Context, rows: &[Row], graph: bool) -> Vec2 {
    let font = FontId::proportional(13.0);
    let mut w: f32 = 0.0;
    let mut h: f32 = 0.0;
    for r in rows {
        let vw = ctx.fonts(|f| f.layout_no_wrap(r.value.clone(), font.clone(), Color32::WHITE).size().x);
        let rw = if graph && r.hist.is_some() {
            (SCALE_W + GRAPH_W).max(LABEL_W + vw)
        } else {
            LABEL_W.max(if graph { 52.0 } else { 0.0 }) + vw
        };
        w = w.max(rw);
        h += row_h(r, graph) + GAP;
    }
    Vec2::new((w + PAD * 2.0 + 2.0).ceil(), (h - GAP + PAD * 2.0).ceil())
}

/// Teks dengan garis tepi gelap tipis: terbaca di atas game tanpa kotak latar (transparan seperti overlay FPS Valorant).
fn outline_text(p: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32) {
    let o = Color32::from_black_alpha(215);
    for d in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (1.0, 1.0), (-1.0, -1.0)] {
        p.text(pos + Vec2::new(d.0, d.1), align, text, font.clone(), o);
    }
    p.text(pos, align, text, font, color);
}

pub fn paint(p: &Painter, _area: Rect, rows: &[Row], graph: bool) {
    // tidak ada kotak latar: hanya teks dan garis di atas layar yang tembus pandang
    let font = FontId::proportional(13.0);
    let small = FontId::proportional(10.0);
    let dim = Color32::from_rgb(190, 214, 206);
    let area = _area;
    let mut y = area.top() + PAD;
    for r in rows {
        let h = row_h(r, graph);
        let x = area.left() + PAD;
        let has_graph = graph && r.hist.is_some();
        let mid = y + ROW_TEXT / 2.0;
        outline_text(p, Pos2::new(x, mid), Align2::LEFT_CENTER, r.label, font.clone(), dim);
        let vx = x + if has_graph { LABEL_W } else { LABEL_W.max(if graph { 52.0 } else { 0.0 }) };
        outline_text(p, Pos2::new(vx, mid), Align2::LEFT_CENTER, &r.value, font.clone(), r.color);

        if let (true, Some(hist)) = (graph, &r.hist) {
            // grafik garis seperti Valorant: bingkai tipis, angka skala di kiri, terbaru di kanan
            let g = Rect::from_min_size(Pos2::new(x + SCALE_W, y + ROW_TEXT + 1.0), Vec2::new(GRAPH_W, GRAPH_H));
            let max = hist.iter().cloned().fold(r.floor, f32::max).max(1.0);
            // bayangan bingkai lalu bingkai putih transparan
            p.rect_stroke(g.expand(1.0), 0.0, Stroke::new(1.0_f32, Color32::from_black_alpha(140)), StrokeKind::Outside);
            p.rect_stroke(g, 0.0, Stroke::new(1.0_f32, Color32::from_white_alpha(120)), StrokeKind::Inside);
            outline_text(p, Pos2::new(g.left() - 3.0, g.top() + 4.0), Align2::RIGHT_CENTER, &format!("{max:.0}"), small.clone(), dim);
            outline_text(p, Pos2::new(g.left() - 3.0, g.bottom() - 4.0), Align2::RIGHT_CENTER, "0", small.clone(), dim);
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
                p.add(Shape::line(pts.clone(), Stroke::new(3.0_f32, Color32::from_black_alpha(110))));
                p.add(Shape::line(pts, Stroke::new(1.5_f32, LINE_COL)));
            }
        }
        y += h + GAP;
    }
}

//! Tema "liquid glass" hitam untuk menu: latar hampir hitam dengan cahaya lembut, kartu kaca tembus pandang
//! (gradien putih tipis, garis tepi terang, kilau tipis di tepi atas), tombol berbentuk kapsul, teks putih.
//! Semua digambar dengan shape egui biasa (mesh gradien), jadi jalan di semua backend (OpenGL, Direct3D 12, Vulkan).
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};

pub const ACCENT: Color32 = Color32::from_rgb(246, 246, 248);
pub const ACCENT_HI: Color32 = Color32::from_rgb(255, 255, 255);
pub const ACCENT_LO: Color32 = Color32::from_rgb(150, 150, 158);
pub const BG: Color32 = Color32::from_rgb(10, 10, 12);
pub const BG_DARK: Color32 = Color32::from_rgb(0, 0, 0);
/// permukaan kaca (putih tipis di atas hitam). egui menyimpan warna premultiplied dengan rgb dalam ruang gamma dan
/// alpha linear, jadi (g, g, g, a) = abu-abu setara kecerahan `g` di atas hitam. Lihat `wg` untuk versi dinamis.
pub const CARD: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 2);
pub const CARD_HI: Color32 = Color32::from_rgba_premultiplied(52, 52, 52, 8);
pub const LINE: Color32 = Color32::from_rgba_premultiplied(70, 70, 70, 15);
pub const TEXT: Color32 = Color32::from_rgb(242, 242, 246);
pub const MUTED: Color32 = Color32::from_rgb(138, 138, 148);
pub const ERR: Color32 = Color32::from_rgb(255, 99, 99);
/// warna latar jendela (untuk clear_color)
pub const CLEAR: [f32; 4] = [0.02, 0.02, 0.025, 1.0];

/// Putih tembus pandang dengan kecerahan sRGB `g` (0..255) di atas hitam: lebih mudah ditakar daripada alpha linear egui.
pub fn wg(g: f32) -> Color32 {
    let g = g.clamp(0.0, 255.0);
    let a = ((g / 255.0).powf(2.2) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = g.round() as u8;
    Color32::from_rgba_premultiplied(g, g, g, a)
}

fn lerp_c(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// Persegi bulat berisi gradien vertikal (mesh per irisan). Tepinya tidak di-antialias, jadi selalu ditutup garis tepi.
pub fn glass_mesh(rect: Rect, r: f32, top: Color32, bot: Color32) -> egui::Mesh {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    const N: usize = 8;
    let step = |i: usize| i as f32 / N as f32 * std::f32::consts::FRAC_PI_2;
    let mut rows: Vec<(f32, f32)> = Vec::with_capacity(2 * (N + 1)); // (y, inset kiri/kanan)
    for i in 0..=N {
        let th = step(i);
        rows.push((rect.top() + r * (1.0 - th.cos()), r * (1.0 - th.sin())));
    }
    for i in (0..=N).rev() {
        let th = step(i);
        rows.push((rect.bottom() - r * (1.0 - th.cos()), r * (1.0 - th.sin())));
    }
    let h = rect.height().max(1.0);
    let mut m = egui::Mesh::default();
    for (y, inset) in &rows {
        let c = lerp_c(top, bot, ((y - rect.top()) / h).clamp(0.0, 1.0));
        m.colored_vertex(Pos2::new(rect.left() + inset, *y), c);
        m.colored_vertex(Pos2::new(rect.right() - inset, *y), c);
    }
    for i in 0..rows.len() - 1 {
        let k = (i * 2) as u32;
        m.add_triangle(k, k + 1, k + 2);
        m.add_triangle(k + 1, k + 3, k + 2);
    }
    m
}

/// Kaca: gradien putih tipis (terang di atas), garis tepi, dan kilau tipis di tepi atas. `lift` = kecerahan (1.0 normal).
pub fn glass_shape(rect: Rect, r: f32, lift: f32) -> egui::Shape {
    let mesh = glass_mesh(rect, r, wg(58.0 * lift), wg(20.0 * lift));
    let edge = Stroke::new(1.0_f32, wg(92.0 * lift));
    let hi = Stroke::new(1.0_f32, wg(170.0 * lift));
    let y = rect.top() + 0.5;
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0);
    egui::Shape::Vec(vec![
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(rect, CornerRadius::same(r.round() as u8), edge, egui::StrokeKind::Inside),
        egui::Shape::line_segment([Pos2::new(rect.left() + r, y), Pos2::new(rect.right() - r, y)], hi),
    ])
}

/// Kartu kaca yang membungkus isi: kaca digambar di belakang isi setelah ukuran isi diketahui.
pub fn glass_card<R>(ui: &mut egui::Ui, radius: f32, margin: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let slot = ui.painter().add(egui::Shape::Noop);
    let out = egui::Frame::NONE.inner_margin(margin).show(ui, add);
    ui.painter().set(slot, glass_shape(out.response.rect, radius, 1.0));
    out.inner
}

/// Cahaya lembut melingkar (tengah terang, tepi hilang), seperti gelembung cahaya di belakang kaca.
pub fn glow(p: &egui::Painter, c: Pos2, radius: f32, g: f32) {
    const N: usize = 40;
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, wg(g));
    for (rr, k) in [(0.5_f32, 0.4_f32), (1.0, 0.0)] {
        let col = wg(g * k);
        for i in 0..N {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            m.colored_vertex(c + Vec2::new(a.cos(), a.sin()) * radius * rr, col);
        }
    }
    for i in 0..N {
        let (a, b) = (1 + i, 1 + (i + 1) % N);
        let (oa, ob) = (1 + N + i, 1 + N + (i + 1) % N);
        m.add_triangle(0, a as u32, b as u32);
        m.add_triangle(a as u32, oa as u32, ob as u32);
        m.add_triangle(a as u32, ob as u32, b as u32);
    }
    p.add(egui::Shape::mesh(m));
}

/// Latar menu: beberapa cahaya abu-abu lembut di belakang kartu kaca.
pub fn backdrop(p: &egui::Painter, rect: Rect) {
    glow(p, Pos2::new(rect.right() - 30.0, rect.top() + 40.0), 250.0, 34.0);
    glow(p, Pos2::new(rect.left() + 20.0, rect.bottom() - 30.0), 230.0, 26.0);
    glow(p, Pos2::new(rect.center().x, rect.top() + 120.0), 200.0, 16.0);
}

/// Isi tombol di kanan baris HP: Connect (putih), Batal (kaca, saat sedang menghubungkan), atau nonaktif.
#[derive(Clone, Copy, PartialEq)]
pub enum BtnMode {
    Connect,
    Cancel,
    Disabled,
}

/// Tombol kapsul di kanan baris HP. Ukurannya tetap sama untuk semua mode, jadi tata letak tidak bergeser.
pub fn connect_button(ui: &mut egui::Ui, id: egui::Id, rect: Rect, mode: BtnMode) -> egui::Response {
    let enabled = mode != BtnMode::Disabled;
    let resp = ui.interact(rect, id, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let (top, bot, tc, edge) = match mode {
        BtnMode::Disabled => (wg(40.0), wg(22.0), Color32::from_gray(110), wg(60.0)),
        BtnMode::Cancel => {
            if resp.is_pointer_button_down_on() {
                (wg(90.0), wg(60.0), Color32::WHITE, wg(190.0))
            } else if resp.hovered() {
                (wg(120.0), wg(80.0), Color32::WHITE, wg(210.0))
            } else {
                (wg(78.0), wg(46.0), Color32::WHITE, wg(160.0))
            }
        }
        BtnMode::Connect => {
            if resp.is_pointer_button_down_on() {
                (Color32::from_gray(200), Color32::from_gray(172), Color32::BLACK, wg(200.0))
            } else if resp.hovered() {
                (Color32::from_gray(255), Color32::from_gray(236), Color32::BLACK, Color32::WHITE)
            } else {
                (Color32::from_gray(250), Color32::from_gray(212), Color32::BLACK, wg(225.0))
            }
        }
    };
    let r = rect.height() / 2.0;
    let p = ui.painter();
    p.add(egui::Shape::mesh(glass_mesh(rect, r, top, bot)));
    p.rect_stroke(rect, CornerRadius::same(r.round() as u8), Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
    let label = if mode == BtnMode::Cancel { "Batal" } else { "Connect" };
    p.text(rect.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(12.0), tc);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    let pill = CornerRadius::same(10);
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(14);
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(150) };
    v.panel_fill = BG;
    v.window_fill = Color32::from_rgb(20, 20, 24);
    v.extreme_bg_color = BG_DARK;
    v.faint_bg_color = CARD;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.selection.bg_fill = wg(70.0);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = ACCENT;
    v.widgets.noninteractive.bg_fill = BG;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, wg(50.0));
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = pill;
    }
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, wg(78.0));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.hovered.bg_fill = CARD_HI;
    v.widgets.hovered.weak_bg_fill = CARD_HI;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, wg(140.0));
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.bg_fill = wg(80.0);
    v.widgets.active.weak_bg_fill = wg(80.0);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, wg(190.0));
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.open.bg_fill = wg(60.0);
    v.widgets.open.weak_bg_fill = wg(60.0);
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, wg(140.0));
    ctx.set_visuals(v);
}

//! Overlay statistik digambar di CPU ke bitmap RGBA (tanpa OpenGL), lalu ditampilkan sebagai jendela layered Windows.
//! Isi digambar oleh `hud::paint` lewat egui::Context pribadi (font sama), hasil tessellation-nya dirasterisasi
//! sendiri: segitiga bertekstur + warna vertex, blending premultiplied di ruang gamma (sama seperti egui_glow).
use crate::hud::{self, Row};
use eframe::egui::{
    self,
    epaint::{ImageData, Primitive, Vertex},
    Color32, Pos2, Rect, TextureId, Vec2,
};
use std::collections::HashMap;

/// Bitmap BGRA premultiplied, siap untuk UpdateLayeredWindow.
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}

struct Tex {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

pub struct SoftHud {
    ctx: egui::Context,
    tex: HashMap<TextureId, Tex>,
}

fn edge(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (c.0 - a.0) * (b.1 - a.1) - (c.1 - a.1) * (b.0 - a.0)
}

fn texel(t: &Tex, x: i32, y: i32) -> [f32; 4] {
    let x = x.clamp(0, t.w as i32 - 1) as usize;
    let y = y.clamp(0, t.h as i32 - 1) as usize;
    let c = t.px[y * t.w + x];
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, c.a() as f32 / 255.0]
}

/// Sampel bilinear (sama dengan filter LINEAR di GPU).
fn sample(t: &Tex, u: f32, v: f32) -> [f32; 4] {
    let fx = u * t.w as f32 - 0.5;
    let fy = v * t.h as f32 - 0.5;
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let (a, b, c, d) = (texel(t, x0, y0), texel(t, x0 + 1, y0), texel(t, x0, y0 + 1), texel(t, x0 + 1, y0 + 1));
    let mut o = [0.0; 4];
    for i in 0..4 {
        let top = a[i] + (b[i] - a[i]) * tx;
        let bot = c[i] + (d[i] - c[i]) * tx;
        o[i] = top + (bot - top) * ty;
    }
    o
}

fn raster_tri(buf: &mut [[f32; 4]], w: i32, tex: &Tex, v: [&Vertex; 3], ppp: f32, clip: (i32, i32, i32, i32)) {
    let p = [(v[0].pos.x * ppp, v[0].pos.y * ppp), (v[1].pos.x * ppp, v[1].pos.y * ppp), (v[2].pos.x * ppp, v[2].pos.y * ppp)];
    let area = edge(p[0], p[1], p[2]);
    if area.abs() < 1e-6 {
        return;
    }
    let minx = (p[0].0.min(p[1].0).min(p[2].0).floor() as i32).max(clip.0);
    let maxx = (p[0].0.max(p[1].0).max(p[2].0).ceil() as i32).min(clip.2);
    let miny = (p[0].1.min(p[1].1).min(p[2].1).floor() as i32).max(clip.1);
    let maxy = (p[0].1.max(p[1].1).max(p[2].1).ceil() as i32).min(clip.3);
    let col = |c: Color32| [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, c.a() as f32 / 255.0];
    let (c0, c1, c2) = (col(v[0].color), col(v[1].color), col(v[2].color));
    for y in miny..maxy {
        for x in minx..maxx {
            let c = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = edge(p[1], p[2], c) / area;
            let w1 = edge(p[2], p[0], c) / area;
            let w2 = edge(p[0], p[1], c) / area;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let u = w0 * v[0].uv.x + w1 * v[1].uv.x + w2 * v[2].uv.x;
            let vv = w0 * v[0].uv.y + w1 * v[1].uv.y + w2 * v[2].uv.y;
            let t = sample(tex, u, vv);
            let d = &mut buf[(y * w + x) as usize];
            let mut src = [0.0f32; 4];
            for i in 0..4 {
                src[i] = (w0 * c0[i] + w1 * c1[i] + w2 * c2[i]) * t[i];
            }
            let inv = 1.0 - src[3];
            for i in 0..4 {
                d[i] = src[i] + d[i] * inv;
            }
        }
    }
}

impl SoftHud {
    pub fn new() -> Self {
        SoftHud { ctx: egui::Context::default(), tex: HashMap::new() }
    }

    /// Gambar overlay ke bitmap. `ppp` = skala layar (piksel per point). Mengembalikan None kalau tidak ada yang digambar.
    pub fn render(&mut self, rows: &[Row], graph: bool, ppp: f32) -> Option<Image> {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 1400.0)));
        raw.viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo { native_pixels_per_point: Some(ppp), ..Default::default() },
        );
        let mut size = Vec2::ZERO;
        let out = self.ctx.run(raw, |ctx| {
            size = hud::size(ctx, rows, graph);
            let painter = ctx.layer_painter(egui::LayerId::background());
            hud::paint(&painter, Rect::from_min_size(Pos2::ZERO, size), rows, graph);
        });
        for (id, delta) in &out.textures_delta.set {
            let (w, h, px): (usize, usize, Vec<Color32>) = match &delta.image {
                ImageData::Color(c) => (c.size[0], c.size[1], c.pixels.clone()),
                ImageData::Font(f) => (f.size[0], f.size[1], f.srgba_pixels(None).collect()),
            };
            match delta.pos {
                None => {
                    self.tex.insert(*id, Tex { w, h, px });
                }
                Some([x0, y0]) => {
                    if let Some(t) = self.tex.get_mut(id) {
                        for yy in 0..h {
                            for xx in 0..w {
                                if (y0 + yy) < t.h && (x0 + xx) < t.w {
                                    t.px[(y0 + yy) * t.w + x0 + xx] = px[yy * w + xx];
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in &out.textures_delta.free {
            self.tex.remove(id);
        }
        let ppp_out = out.pixels_per_point;
        let prims = self.ctx.tessellate(out.shapes, ppp_out);
        let wpx = (size.x * ppp_out).ceil() as i32;
        let hpx = (size.y * ppp_out).ceil() as i32;
        if wpx <= 0 || hpx <= 0 || wpx > 2000 || hpx > 2000 {
            return None;
        }
        let mut buf = vec![[0.0f32; 4]; (wpx * hpx) as usize];
        for cp in &prims {
            let Primitive::Mesh(mesh) = &cp.primitive else { continue };
            let Some(tex) = self.tex.get(&mesh.texture_id) else { continue };
            let r = cp.clip_rect;
            let clip = (
                ((r.min.x * ppp_out).floor() as i32).max(0),
                ((r.min.y * ppp_out).floor() as i32).max(0),
                ((r.max.x * ppp_out).ceil() as i32).min(wpx),
                ((r.max.y * ppp_out).ceil() as i32).min(hpx),
            );
            for t in mesh.indices.chunks_exact(3) {
                let v = [&mesh.vertices[t[0] as usize], &mesh.vertices[t[1] as usize], &mesh.vertices[t[2] as usize]];
                raster_tri(&mut buf, wpx, tex, v, ppp_out, clip);
            }
        }
        let mut bgra = Vec::with_capacity(buf.len() * 4);
        for p in &buf {
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            bgra.extend_from_slice(&[q(p[2]), q(p[1]), q(p[0]), q(p[3])]);
        }
        Some(Image { w: wpx, h: hpx, bgra })
    }
}

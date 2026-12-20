//! Frame generation di CPU (renderer Software): interpolasi frame berbasis gerak, tanpa GPU.
//! Idenya sama dengan versi shader (yuv.rs / d3d11.rs), bukan jaringan neural:
//!  1. luma frame diperkecil 4x,
//!  2. block-matching simetris (blok 8x8 di luma kecil) menghasilkan peta gerak. Pencarian kasar tiap 2 piksel
//!     (+-12), lalu dirapikan +-1 piksel (setengah piksel di sisi frame),
//!  3. frame di antara dua frame asli digambar dengan menggeser kedua frame sepanjang gerak itu lalu dicampur.
//!     Tempat yang gerakannya tidak cocok memakai frame terdekat, bukan campuran.
//! Pekerjaan dibagi ke beberapa thread (std::thread::scope). Video yang sangat besar diproses pada ukuran lebih
//! kecil (maks ~1 juta piksel) supaya CPU tidak kewalahan.
use std::time::Instant;

const BLK: usize = 8; // ukuran blok gerak (piksel luma kecil)
const R: i32 = 12; // jangkauan pencarian kasar (piksel kecil per frame); kelipatan 4 piksel video
const MAX_GAP: f32 = 0.12; // jeda antar frame yang masih diinterpolasi (detik)
const MAX_PIXELS: usize = 1_000_000;

pub struct Img {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

struct Luma {
    w: usize,
    h: usize,
    d: Vec<u8>,
}

fn luma_small(img: &Img) -> Luma {
    let (sw, sh) = (img.w.div_ceil(4), img.h.div_ceil(4));
    let mut d = vec![0u8; sw * sh];
    for sy in 0..sh {
        for sx in 0..sw {
            let (mut sum, mut n) = (0u32, 0u32);
            for y in sy * 4..(sy * 4 + 4).min(img.h) {
                for x in sx * 4..(sx * 4 + 4).min(img.w) {
                    let p = &img.rgba[(y * img.w + x) * 4..];
                    sum += (77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32) >> 8;
                    n += 1;
                }
            }
            d[sy * sw + sx] = (sum / n.max(1)) as u8;
        }
    }
    Luma { w: sw, h: sh, d }
}

#[inline]
fn px(l: &Luma, x: i32, y: i32) -> f32 {
    let x = x.clamp(0, l.w as i32 - 1) as usize;
    let y = y.clamp(0, l.h as i32 - 1) as usize;
    l.d[y * l.w + x] as f32
}

#[inline]
fn bil(l: &Luma, x: f32, y: f32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (xi, yi) = (x0 as i32, y0 as i32);
    let top = px(l, xi, yi) * (1.0 - fx) + px(l, xi + 1, yi) * fx;
    let bot = px(l, xi, yi + 1) * (1.0 - fx) + px(l, xi + 1, yi + 1) * fx;
    top * (1.0 - fy) + bot * fy
}

/// SAD pada gerak (vx, vy) genap: semua posisi sampel bulat, jalur cepat. Berhenti lebih awal kalau sudah >= `limit`.
fn sad_even(prev: &Luma, cur: &Luma, ox: i32, oy: i32, vx: i32, vy: i32, limit: f32) -> f32 {
    let (hx, hy) = (vx / 2, vy / 2);
    let mut s = 0.0;
    for j in 0..4 {
        for i in 0..4 {
            let (qx, qy) = (ox + 1 + 2 * i, oy + 1 + 2 * j);
            s += (px(prev, qx - hx, qy - hy) - px(cur, qx + hx, qy + hy)).abs();
        }
        if s >= limit {
            return s;
        }
    }
    s
}

/// SAD untuk gerak sembarang (boleh ganjil = setengah piksel), sampel bilinear.
fn sad_any(prev: &Luma, cur: &Luma, ox: i32, oy: i32, vx: i32, vy: i32) -> f32 {
    let (hx, hy) = (vx as f32 * 0.5, vy as f32 * 0.5);
    let mut s = 0.0;
    for j in 0..4 {
        for i in 0..4 {
            let (qx, qy) = ((ox + 1 + 2 * i) as f32, (oy + 1 + 2 * j) as f32);
            s += (bil(prev, qx - hx, qy - hy) - bil(cur, qx + hx, qy + hy)).abs();
        }
    }
    s
}

/// Gerak satu blok: (vx, vy) dalam piksel kecil per frame, dan keyakinan 0..1.
fn block_motion(prev: &Luma, cur: &Luma, bx: usize, by: usize) -> [f32; 3] {
    let (ox, oy) = ((bx * BLK) as i32, (by * BLK) as i32);
    let zsad = sad_even(prev, cur, ox, oy, 0, 0, f32::MAX);
    let (mut best, mut bv, mut bsad) = (f32::MAX, (0i32, 0i32), 0.0f32);
    for dy in (-R..=R).step_by(2) {
        for dx in (-R..=R).step_by(2) {
            let pen = 1.02 * ((dx * dx + dy * dy) as f32).sqrt();
            let s = sad_even(prev, cur, ox, oy, dx, dy, best - pen);
            if s + pen < best {
                best = s + pen;
                bv = (dx, dy);
                bsad = s;
            }
        }
    }
    let (cx, cy) = bv;
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let (vx, vy) = (cx + dx, cy + dy);
            let pen = 1.02 * ((vx * vx + vy * vy) as f32).sqrt();
            let s = sad_any(prev, cur, ox, oy, vx, vy);
            if s + pen < best {
                best = s + pen;
                bv = (vx, vy);
                bsad = s;
            }
        }
    }
    if bsad > zsad * 0.97 {
        bv = (0, 0);
        bsad = zsad;
    }
    let conf = (1.0 - (bsad / 16.0 / 255.0) / 0.10).clamp(0.0, 1.0);
    [bv.0 as f32, bv.1 as f32, conf]
}

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8)
}

fn estimate(prev: &Luma, cur: &Luma) -> (Vec<[f32; 3]>, usize, usize) {
    let (mw, mh) = (cur.w.div_ceil(BLK), cur.h.div_ceil(BLK));
    let mut out = vec![[0.0f32; 3]; mw * mh];
    let rows_per = mh.div_ceil(threads()).max(1);
    std::thread::scope(|s| {
        for (ci, chunk) in out.chunks_mut(rows_per * mw).enumerate() {
            s.spawn(move || {
                for (k, slot) in chunk.iter_mut().enumerate() {
                    let idx = ci * rows_per * mw + k;
                    *slot = block_motion(prev, cur, idx % mw, idx / mw);
                }
            });
        }
    });
    (out, mw, mh)
}

#[inline]
fn rgb_at(img: &Img, x: i32, y: i32) -> [f32; 3] {
    let x = x.clamp(0, img.w as i32 - 1) as usize;
    let y = y.clamp(0, img.h as i32 - 1) as usize;
    let p = &img.rgba[(y * img.w + x) * 4..];
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

/// Sampel bilinear; (x, y) dalam indeks piksel (bilangan bulat = tepat di piksel itu).
#[inline]
fn rgb_bil(img: &Img, x: f32, y: f32) -> [f32; 3] {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (xi, yi) = (x0 as i32, y0 as i32);
    let (a, b, c, d) = (rgb_at(img, xi, yi), rgb_at(img, xi + 1, yi), rgb_at(img, xi, yi + 1), rgb_at(img, xi + 1, yi + 1));
    let mut o = [0.0; 3];
    for k in 0..3 {
        let top = a[k] * (1.0 - fx) + b[k] * fx;
        let bot = c[k] * (1.0 - fx) + d[k] * fx;
        o[k] = top * (1.0 - fy) + bot * fy;
    }
    o
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub struct CpuFg {
    prev: Option<Img>,
    cur: Option<Img>,
    luma_prev: Option<Luma>,
    luma_cur: Option<Luma>,
    mot: Vec<[f32; 3]>,
    mw: usize,
    mh: usize,
    have_motion: bool,
    t_arrive: Instant,
    interval: f32,
    seq: u64,
    shown: Option<(u64, u32)>,
}

impl Default for CpuFg {
    fn default() -> Self {
        CpuFg::new()
    }
}

impl CpuFg {
    pub fn new() -> CpuFg {
        CpuFg {
            prev: None,
            cur: None,
            luma_prev: None,
            luma_cur: None,
            mot: Vec::new(),
            mw: 0,
            mh: 0,
            have_motion: false,
            t_arrive: Instant::now(),
            interval: 1.0 / 30.0,
            seq: 0,
            shown: None,
        }
    }

    pub fn reset(&mut self) {
        *self = CpuFg::new();
    }

    /// Frame asli baru dari HP. Menghitung peta gerak dari frame sebelumnya.
    pub fn push(&mut self, img: Img) {
        let now = Instant::now();
        let dt = now.duration_since(self.t_arrive).as_secs_f32();
        let same = self.cur.as_ref().is_some_and(|c| c.w == img.w && c.h == img.h);
        let ok_gap = dt < MAX_GAP;
        self.prev = self.cur.take();
        self.luma_prev = self.luma_cur.take();
        let l = luma_small(&img);
        self.have_motion = false;
        if same && ok_gap {
            if let Some(p) = &self.luma_prev {
                let (m, mw, mh) = estimate(p, &l);
                self.mot = m;
                self.mw = mw;
                self.mh = mh;
                self.have_motion = true;
            }
        }
        if same && ok_gap {
            self.interval = 0.8 * self.interval + 0.2 * dt.clamp(0.004, 0.1);
        }
        if !same {
            self.prev = None;
            self.luma_prev = None;
        }
        self.luma_cur = Some(l);
        self.cur = Some(img);
        self.t_arrive = now;
        self.seq += 1;
    }

    /// Gambar yang harus tampil sekarang, atau None kalau sama dengan yang terakhir diberikan.
    /// `fg`: 2..4 = jumlah frame yang ditampilkan per frame asli.
    pub fn next(&mut self, fg: u32) -> Option<Img> {
        self.cur.as_ref()?;
        let mut t = 1.0f32;
        let mut k = fg.max(1) - 1;
        if fg > 1 && self.prev.is_some() && self.have_motion {
            let step = self.interval.clamp(0.008, 0.1) / fg as f32;
            k = ((self.t_arrive.elapsed().as_secs_f32() / step) as u32).min(fg - 1);
            t = (k + 1) as f32 / fg as f32;
        }
        let key = (self.seq, k);
        if self.shown == Some(key) {
            return None;
        }
        self.shown = Some(key);
        Some(self.render(t))
    }

    fn scale(&self) -> usize {
        let c = self.cur.as_ref().unwrap();
        let n = c.w * c.h;
        if n <= MAX_PIXELS {
            1
        } else {
            ((n as f32 / MAX_PIXELS as f32).sqrt().ceil() as usize).max(1)
        }
    }

    fn render(&self, t: f32) -> Img {
        let cur = self.cur.as_ref().unwrap();
        let s = self.scale();
        let (ow, oh) = ((cur.w / s).max(1), (cur.h / s).max(1));
        let mut out = vec![255u8; ow * oh * 4];
        if s == 1 && t >= 0.999 {
            return Img { w: cur.w, h: cur.h, rgba: cur.rgba.clone() };
        }
        let interp = t < 0.999;
        let prev = if interp { self.prev.as_ref() } else { None };
        let rows_per = oh.div_ceil(threads()).max(1);
        std::thread::scope(|sc| {
            for (ci, chunk) in out.chunks_mut(rows_per * ow * 4).enumerate() {
                sc.spawn(move || {
                    for (ri, row) in chunk.chunks_mut(ow * 4).enumerate() {
                        let oy = ci * rows_per + ri;
                        self.shade_row(prev, t, s, oy, ow, row);
                    }
                });
            }
        });
        Img { w: ow, h: oh, rgba: out }
    }

    fn motion_at(&self, x: f32, y: f32) -> [f32; 3] {
        // blok: pusat blok b ada di (b + 0.5) * 32 piksel video
        let bu = ((x + 0.5) / (BLK as f32 * 4.0) - 0.5).clamp(0.0, self.mw as f32 - 1.0);
        let bv = ((y + 0.5) / (BLK as f32 * 4.0) - 0.5).clamp(0.0, self.mh as f32 - 1.0);
        let (x0, y0) = (bu.floor() as usize, bv.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.mw - 1), (y0 + 1).min(self.mh - 1));
        let (fx, fy) = (bu - x0 as f32, bv - y0 as f32);
        let g = |xx: usize, yy: usize| self.mot[yy * self.mw + xx];
        let (a, b, c, d) = (g(x0, y0), g(x1, y0), g(x0, y1), g(x1, y1));
        let mut o = [0.0; 3];
        for k in 0..3 {
            let top = a[k] * (1.0 - fx) + b[k] * fx;
            let bot = c[k] * (1.0 - fx) + d[k] * fx;
            o[k] = top * (1.0 - fy) + bot * fy;
        }
        o
    }

    fn shade_row(&self, prev: Option<&Img>, t: f32, s: usize, oy: usize, ow: usize, row: &mut [u8]) {
        let cur = self.cur.as_ref().unwrap();
        let y = (oy as f32 + 0.5) * s as f32 - 0.5;
        for ox in 0..ow {
            let x = (ox as f32 + 0.5) * s as f32 - 0.5;
            let rgb = match prev {
                None => {
                    if s == 1 {
                        rgb_at(cur, x as i32, y as i32)
                    } else {
                        rgb_bil(cur, x, y)
                    }
                }
                Some(prev) => {
                    let m = self.motion_at(x, y);
                    // piksel kecil -> piksel video (x4), dikali keyakinan
                    let (vx, vy) = (m[0] * m[2] * 4.0, m[1] * m[2] * 4.0);
                    let a = rgb_bil(prev, x - t * vx, y - t * vy);
                    let b = rgb_bil(cur, x + (1.0 - t) * vx, y + (1.0 - t) * vy);
                    let nearest = if t < 0.5 { rgb_bil(prev, x, y) } else { rgb_bil(cur, x, y) };
                    let diff = (0..3).map(|k| (a[k] - b[k]).abs() / 255.0).fold(0.0f32, f32::max);
                    let w = smoothstep(0.12, 0.35, diff);
                    let mut o = [0.0; 3];
                    for k in 0..3 {
                        let mc = a[k] * (1.0 - t) + b[k] * t;
                        o[k] = mc * (1.0 - w) + nearest[k] * w;
                    }
                    o
                }
            };
            let p = &mut row[ox * 4..ox * 4 + 4];
            p[0] = rgb[0].round().clamp(0.0, 255.0) as u8;
            p[1] = rgb[1].round().clamp(0.0, 255.0) as u8;
            p[2] = rgb[2].round().clamp(0.0, 255.0) as u8;
            p[3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: usize, h: usize, sq_x: usize) -> Img {
        let mut rgba = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let bg = (20 + (x * 3 + y * 2) % 40) as u8; // latar bertekstur supaya pencocokan blok punya pegangan
                let inside = x >= sq_x && x < sq_x + 32 && y >= 32 && y < 64;
                let v = if inside { 240 } else { bg };
                let p = &mut rgba[(y * w + x) * 4..];
                p[0] = v;
                p[1] = v;
                p[2] = v;
            }
        }
        Img { w, h, rgba }
    }

    fn lum(i: &Img, x: usize, y: usize) -> u8 {
        i.rgba[(y * i.w + x) * 4]
    }

    #[test]
    fn interpolasi_mengikuti_gerak() {
        let mut fg = CpuFg::new();
        fg.push(scene(192, 96, 40));
        std::thread::sleep(std::time::Duration::from_millis(30));
        fg.push(scene(192, 96, 60)); // bergeser 20 piksel
        assert!(fg.have_motion);
        let mid = fg.render(0.5);
        // kotak tengah: x 50..82. Tepi kiri frame awal (x 40..49) dan tepi kanan frame akhir (x 82..91) harus gelap
        assert!(lum(&mid, 66, 48) > 200, "tengah kotak harus terang: {}", lum(&mid, 66, 48));
        assert!(lum(&mid, 43, 48) < 100, "bekas posisi awal harus gelap, bukan campuran: {}", lum(&mid, 43, 48));
        assert!(lum(&mid, 88, 48) < 100, "posisi akhir belum terisi di t=0.5: {}", lum(&mid, 88, 48));
        let q = fg.render(0.25);
        assert!(lum(&q, 48, 48) > 200, "di t=0.25 kotak ada di x 45..77: {}", lum(&q, 48, 48));
    }

    #[test]
    fn tanpa_gerak_tidak_berubah() {
        let mut fg = CpuFg::new();
        fg.push(scene(96, 64, 10));
        std::thread::sleep(std::time::Duration::from_millis(30));
        fg.push(scene(96, 64, 10));
        let mid = fg.render(0.5);
        let cur = scene(96, 64, 10);
        assert_eq!(mid.rgba, cur.rgba);
    }

    #[test]
    fn jadwal_frame_dan_ukuran_berubah() {
        let mut fg = CpuFg::new();
        fg.push(scene(96, 64, 10));
        assert!(fg.next(2).is_some());
        assert!(fg.next(2).is_none()); // belum ada yang berubah
        fg.push(scene(128, 64, 10)); // ukuran berubah: tidak boleh panik, tanpa interpolasi
        let f = fg.next(2).unwrap();
        assert_eq!((f.w, f.h), (128, 64));
    }
}

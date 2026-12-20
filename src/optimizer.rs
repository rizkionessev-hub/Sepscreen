//! Auto Optimize: pengendali umpan-balik (feedback) yang menjaga FPS tetap stabil saat renderer kewalahan.
//! Bukan jaringan neural: murni pengukuran + aturan dengan histeresis dan backoff, jadi perilakunya bisa diuji.
//!
//! Sinyal beban (tiap sampel ~0,5 detik):
//!  - drop  = frame yang tertimpa di "kotak surat" sebelum sempat digambar (renderer/UI tidak mengejar decoder)
//!  - delay = waktu NAL diterima sampai frame siap; naik kalau decoder/konversi warna tertinggal
//!
//! Tuas (diturunkan berurutan dari yang paling mahal ke paling murah, naik lagi saat beban hilang):
//!  Frame Generation -> Anti-aliasing (16x -> 8x -> 4x -> 2x -> mati).
//!
//! Aturan:
//!  - Turun satu tingkat kalau overload >= 2 sampel berturut-turut dan sudah lewat masa tunggu setelah perubahan terakhir.
//!  - Naik satu tingkat hanya setelah tenang cukup lama (`hold`). Kalau naiknya langsung overload lagi, `hold` digandakan
//!    (backoff) supaya tidak bolak-balik; `hold` kembali normal setelah stabil lama.
//!  - Kalau sudah di tingkat terendah dan masih overload, penyebabnya bukan renderer (jaringan/decoder): ditandai `Floor`.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Knobs {
    pub aa: u32,
    pub fg: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// lama sampel (detik)
    pub dt: f32,
    /// frame yang masuk ke kotak surat pada sampel ini
    pub decoded: u32,
    /// dari itu, yang tertimpa sebelum digambar
    pub dropped: u32,
    /// delay decoder->siap tampil (ms)
    pub delay_ms: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// pengaturan pengguna dipakai penuh
    Normal,
    /// beberapa tuas diturunkan
    Reduced,
    /// sudah paling ringan tapi masih overload: bottleneck di luar renderer
    Floor,
}

const DROP_HI: f32 = 0.07; // di atas ini = overload (4 dari 60 frame/detik tertimpa)
const DROP_LO: f32 = 0.02; // di bawah ini = tenang
const DELAY_HI: f32 = 180.0; // ms
const DELAY_LO: f32 = 90.0;
const MIN_FRAMES: u32 = 6; // sampel dengan frame lebih sedikit dari ini tidak dinilai
const COOLDOWN: f32 = 1.5; // detik setelah perubahan sebelum perubahan berikutnya
const HOLD_BASE: f32 = 8.0;
const HOLD_MAX: f32 = 90.0;
const PROBATION: f32 = 15.0; // overload dalam waktu ini setelah naik tingkat = percobaan gagal
const RESET_AFTER: f32 = 120.0; // tenang selama ini -> hold kembali ke dasar

pub struct Optimizer {
    ladder: Vec<Knobs>,
    level: usize,
    over_streak: u32,
    floor_secs: f32,
    calm: f32,
    hold: f32,
    since_change: f32,
    since_recover: f32,
    stable_secs: f32,
    pub status: Status,
    pub changes: u32,
}

/// Tangga tuas dari pengaturan pengguna ke yang paling ringan: FG dulu (paling mahal), lalu AA.
fn build_ladder(base: Knobs) -> Vec<Knobs> {
    let mut v = vec![base];
    let mut k = base;
    while k.fg > 0 {
        k.fg = if k.fg > 2 { 2 } else { 0 };
        v.push(k);
    }
    while k.aa > 0 {
        k.aa = if k.aa > 2 { k.aa / 2 } else { 0 };
        v.push(k);
    }
    v
}

impl Optimizer {
    pub fn new(base: Knobs) -> Optimizer {
        Optimizer {
            ladder: build_ladder(base),
            level: 0,
            over_streak: 0,
            floor_secs: 0.0,
            calm: 0.0,
            hold: HOLD_BASE,
            since_change: COOLDOWN,
            since_recover: 1e9,
            stable_secs: 0.0,
            status: Status::Normal,
            changes: 0,
        }
    }

    pub fn knobs(&self) -> Knobs {
        self.ladder[self.level]
    }

    #[allow(dead_code)]
    pub fn level(&self) -> usize {
        self.level
    }

    pub fn max_level(&self) -> usize {
        self.ladder.len() - 1
    }

    /// Ringkasan untuk overlay: kosong kalau semua normal.
    pub fn label(&self) -> String {
        let k = self.knobs();
        let fg = if k.fg == 0 { "FG mati".to_string() } else { format!("FG {}x", k.fg) };
        let aa = if k.aa == 0 { "AA mati".to_string() } else { format!("AA {}x", k.aa) };
        match self.status {
            Status::Normal => "Normal".to_string(),
            Status::Reduced => format!("L{} {} {}", self.level, aa, fg),
            Status::Floor => format!("L{} paling ringan, bottleneck di luar renderer", self.level),
        }
    }

    fn set_level(&mut self, l: usize) {
        self.level = l.min(self.max_level());
        self.since_change = 0.0;
        self.over_streak = 0;
        self.changes += 1;
    }

    /// Masukkan satu sampel. Mengembalikan tuas baru kalau berubah.
    pub fn update(&mut self, s: Sample) -> Option<Knobs> {
        let before = self.knobs();
        self.since_change += s.dt;
        self.since_recover += s.dt;
        let judged = s.decoded >= MIN_FRAMES;
        let drop = if s.decoded > 0 { s.dropped as f32 / s.decoded as f32 } else { 0.0 };
        let over = (judged && drop > DROP_HI) || s.delay_ms > DELAY_HI;
        let calm = judged && drop < DROP_LO && s.delay_ms < DELAY_LO;

        if over {
            self.calm = 0.0;
            self.stable_secs = 0.0;
            self.over_streak += 1;
            if self.since_recover < PROBATION && self.level < self.max_level() {
                // percobaan naik tadi gagal: batalkan seketika (stutter hanya ~1 sampel) dan perlambat percobaan berikutnya
                self.hold = (self.hold * 2.0).min(HOLD_MAX);
                self.since_recover = 1e9;
                self.set_level(self.level + 1);
            } else if self.over_streak >= 2 && self.since_change >= COOLDOWN {
                if self.level < self.max_level() {
                    self.set_level(self.level + 1);
                    self.floor_secs = 0.0;
                } else {
                    self.floor_secs += s.dt;
                }
            }
        } else {
            self.over_streak = 0;
            self.floor_secs = 0.0;
            if calm {
                self.calm += s.dt;
                self.stable_secs += s.dt;
                if self.stable_secs >= RESET_AFTER {
                    self.hold = HOLD_BASE;
                }
                if self.level > 0 && self.calm >= self.hold && self.since_change >= COOLDOWN {
                    self.set_level(self.level - 1);
                    self.calm = 0.0;
                    self.since_recover = 0.0;
                }
            }
        }
        self.status = if self.level == self.max_level() && self.max_level() > 0 && self.floor_secs >= 4.0 {
            Status::Floor
        } else if self.level == 0 {
            Status::Normal
        } else {
            Status::Reduced
        };
        // basis tanpa tuas yang bisa diturunkan (aa=0, fg=0): overload di floor tetap dilaporkan
        if self.max_level() == 0 && self.floor_secs >= 4.0 {
            self.status = Status::Floor;
        }
        let after = self.knobs();
        (after != before).then_some(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Model "pabrik": biaya render per frame (ms) bergantung pada tuas; sumber 60 fps.
    struct Plant {
        scene_ms: f32,
        aa_ms: f32,
        fg_ms: f32,
    }
    impl Plant {
        fn cost(&self, k: Knobs) -> f32 {
            self.scene_ms + self.aa_ms * k.aa as f32 + self.fg_ms * k.fg as f32
        }
        /// Satu sampel 0,5 detik: kalau biaya > anggaran frame, sebagian frame tertimpa.
        fn sample(&self, k: Knobs, src_fps: f32, dt: f32) -> Sample {
            let budget = 1000.0 / src_fps;
            let cost = self.cost(k);
            let decoded = (src_fps * dt).round() as u32;
            let shown = if cost <= budget { decoded } else { ((1000.0 / cost) * dt).floor() as u32 };
            Sample { dt, decoded, dropped: decoded.saturating_sub(shown), delay_ms: 30.0 }
        }
    }

    fn run(o: &mut Optimizer, p: &Plant, secs: f32) -> (f32, f32) {
        // kembalikan (detik overload, detik total)
        let mut over = 0.0;
        let mut t = 0.0;
        while t < secs {
            let s = p.sample(o.knobs(), 60.0, 0.5);
            if s.dropped as f32 / s.decoded as f32 > DROP_HI {
                over += 0.5;
            }
            o.update(s);
            t += 0.5;
        }
        (over, secs)
    }

    #[test]
    fn ladder_orders_fg_before_aa() {
        let l = build_ladder(Knobs { aa: 16, fg: 4 });
        assert_eq!(l.first(), Some(&Knobs { aa: 16, fg: 4 }));
        assert_eq!(l.last(), Some(&Knobs { aa: 0, fg: 0 }));
        let first_aa_drop = l.iter().position(|k| k.aa < 16).unwrap();
        assert!(l[..first_aa_drop].iter().all(|k| k.aa == 16));
        assert_eq!(l[first_aa_drop - 1].fg, 0, "FG harus habis sebelum AA disentuh");
    }

    #[test]
    fn heavy_renderer_converges_quickly_and_stays_stable() {
        // 6 + 1*aa + 4*fg ms: awal (16x, FG 4x) = 38 ms, anggaran 16,7 ms
        let p = Plant { scene_ms: 6.0, aa_ms: 1.0, fg_ms: 4.0 };
        let mut o = Optimizer::new(Knobs { aa: 16, fg: 4 });
        let (over, _) = run(&mut o, &p, 8.0);
        assert!(p.cost(o.knobs()) <= 1000.0 / 60.0, "belum konvergen: {:?}", o.knobs());
        assert_eq!(o.knobs(), Knobs { aa: 8, fg: 0 });
        assert!(over <= 5.0, "terlalu lama overload saat konvergen: {over}s");
        // sesudah konvergen: percobaan naik yang gagal makin jarang (backoff), overload total kecil
        let (over2, total) = run(&mut o, &p, 240.0);
        assert!(over2 / total < 0.02, "overload {:.1}% dari waktu", 100.0 * over2 / total);
        assert!(o.changes <= 18, "terlalu banyak perubahan (flapping): {}", o.changes);
    }

    #[test]
    fn recovers_when_load_disappears() {
        let mut p = Plant { scene_ms: 6.0, aa_ms: 1.0, fg_ms: 4.0 };
        let base = Knobs { aa: 16, fg: 4 };
        let mut o = Optimizer::new(base);
        run(&mut o, &p, 20.0);
        assert!(o.level() > 0);
        p.scene_ms = 0.5;
        p.aa_ms = 0.1;
        p.fg_ms = 0.3; // beban hilang (mis. aplikasi berat lain ditutup)
        run(&mut o, &p, 90.0);
        assert_eq!(o.knobs(), base, "harus kembali ke pengaturan pengguna");
        assert_eq!(o.status, Status::Normal);
    }

    #[test]
    fn external_bottleneck_hits_floor_without_flapping() {
        // biaya dasar 40 ms: tuas apa pun tidak membantu
        let p = Plant { scene_ms: 40.0, aa_ms: 0.1, fg_ms: 0.1 };
        let mut o = Optimizer::new(Knobs { aa: 8, fg: 2 });
        run(&mut o, &p, 60.0);
        assert_eq!(o.level(), o.max_level());
        assert_eq!(o.status, Status::Floor);
        let c = o.changes;
        run(&mut o, &p, 120.0);
        assert_eq!(o.changes, c, "tidak boleh berubah-ubah saat bottleneck bukan di renderer");
    }

    #[test]
    fn light_load_never_touches_settings() {
        let p = Plant { scene_ms: 2.0, aa_ms: 0.2, fg_ms: 0.5 };
        let mut o = Optimizer::new(Knobs { aa: 16, fg: 4 });
        run(&mut o, &p, 300.0);
        assert_eq!(o.changes, 0);
        assert_eq!(o.status, Status::Normal);
    }

    #[test]
    fn single_hiccup_is_ignored() {
        let mut o = Optimizer::new(Knobs { aa: 8, fg: 0 });
        o.update(Sample { dt: 0.5, decoded: 30, dropped: 20, delay_ms: 30.0 });
        for _ in 0..40 {
            o.update(Sample { dt: 0.5, decoded: 30, dropped: 0, delay_ms: 30.0 });
        }
        assert_eq!(o.changes, 0, "satu sampel buruk tidak boleh memicu penurunan");
    }

    #[test]
    fn rising_delay_alone_triggers_reduction() {
        // renderer CPU: konversi warna di thread decoder membuat delay naik walau tidak ada drop
        let mut o = Optimizer::new(Knobs { aa: 4, fg: 0 });
        for _ in 0..6 {
            o.update(Sample { dt: 0.5, decoded: 30, dropped: 0, delay_ms: 300.0 });
        }
        assert!(o.level() > 0);
    }
}


//! Renderer GPU: frame YUV (I420) dikirim apa adanya ke GPU, dan shader OpenGL yang mengubahnya ke RGB.
//! CPU tidak perlu lagi mengonversi warna dan mengirim 4 byte per piksel (RGBA); cukup 1,5 byte per piksel.
//!
//! Frame generation (interpolasi frame berbasis gerak, bukan jaringan neural): tiap frame baru
//!  1. luma diperkecil 4x ke tekstur kecil,
//!  2. block-matching simetris di tekstur kecil (blok 8x8, jangkauan +-10 piksel kecil) menghasilkan peta gerak,
//!  3. frame di antara dua frame asli digambar dengan menggeser kedua frame sepanjang gerak itu lalu dicampur.
//! Tempat yang gerakannya tidak cocok (muncul/tertutup objek) otomatis memakai frame terdekat, bukan campuran.
use eframe::glow::{self, HasContext};
use std::time::Instant;

pub struct Pending {
    pub w: usize,
    pub h: usize,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

const BLK: i32 = 8; // ukuran blok gerak (piksel tekstur kecil); jangkauan +-10 ada di shader (10 x 4 = 40 piksel video per frame)

pub struct YuvRenderer {
    p_direct: glow::Program,
    p_interp: glow::Program,
    p_down: glow::Program,
    p_motion: glow::Program,
    vao: glow::VertexArray,
    sets: [[glow::Texture; 3]; 2],
    small: [glow::Texture; 2],
    mot: glow::Texture,
    fbo_small: [glow::Framebuffer; 2],
    fbo_mot: glow::Framebuffer,
    cur: usize,
    dims: (usize, usize),
    small_dims: (i32, i32),
    mot_dims: (i32, i32),
    have_prev: bool,
    mot_valid: bool,
    t_arrive: Instant,
    interval: f32,
    /// Jeda terpanjang antar dua frame yang masih diinterpolasi (di atas itu = adegan beku lalu berubah, tidak diinterpolasi).
    pub max_gap: f32,
    /// Untuk diagnosis/pengujian: paksa posisi waktu interpolasi (0..1) alih-alih mengikuti jam.
    pub force_t: Option<f32>,
    /// false kalau driver menolak shader interpolasi (frame generation tidak tersedia).
    pub fg_ok: bool,
    pub pending: Option<Pending>,
}

const VERT: &str = r#"#version 140
out vec2 uv;
void main() {
    vec2 p = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    uv = vec2(p.x, 1.0 - p.y);
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

// untuk render ke tekstur: baris 0 = atas gambar, sama dengan tekstur video (tanpa balik vertikal)
const VERT_FBO: &str = r#"#version 140
out vec2 uv;
void main() {
    vec2 p = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    uv = p;
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

// BT.601 rentang terbatas (sama seperti jalur CPU).
// Anti-aliasing = supersampling: `aa` sampel per piksel layar disebar (pola spiral emas) di dalam area satu piksel,
// lalu dirata-rata. Menghaluskan tepi bergerigi dan teks saat video diperkecil ke jendela.
const FRAG: &str = r#"#version 140
uniform sampler2D ty;
uniform sampler2D tu;
uniform sampler2D tv;
uniform int aa;
uniform vec2 px;
in vec2 uv;
out vec4 color;
vec3 rgb(vec2 c) {
    float y = (texture(ty, c).r - 0.0625) * 1.1643836;
    float u = texture(tu, c).r - 0.5;
    float v = texture(tv, c).r - 0.5;
    return vec3(y + 1.5960268 * v, y - 0.3917623 * u - 0.8129676 * v, y + 2.0172321 * u);
}
void main() {
    if (aa <= 1) {
        color = vec4(rgb(uv), 1.0);
        return;
    }
    vec3 sum = vec3(0.0);
    for (int i = 0; i < aa; i++) {
        float r = sqrt((float(i) + 0.5) / float(aa)) * 0.7;
        float a = float(i) * 2.3999632;
        sum += rgb(uv + vec2(cos(a), sin(a)) * r * px);
    }
    color = vec4(sum / float(aa), 1.0);
}
"#;

// langkah 1: luma diperkecil 4x (rata-rata kotak 4x4 lewat 4 sampel bilinear)
const FRAG_DOWN: &str = r#"#version 140
uniform sampler2D ty;
uniform vec2 texel;
in vec2 uv;
out vec4 color;
void main() {
    float s = texture(ty, uv + vec2(-1.0, -1.0) * texel).r + texture(ty, uv + vec2(1.0, -1.0) * texel).r
            + texture(ty, uv + vec2(-1.0, 1.0) * texel).r + texture(ty, uv + vec2(1.0, 1.0) * texel).r;
    color = vec4(vec3(s * 0.25), 1.0);
}
"#;

// langkah 2: satu fragmen = satu blok. Cari gerak v (prev -> cur, dalam piksel tekstur kecil) yang paling cocok:
// prev(q - v/2) vs cur(q + v/2) pada 16 titik contoh di blok. Keluaran: (vx, vy, keyakinan) terkode 8-bit.
const FRAG_MOTION: &str = r#"#version 140
uniform sampler2D sp;
uniform sampler2D sc;
uniform vec2 ssize;
in vec2 uv;
out vec4 color;
const int R = 10;
void main() {
    vec2 org = floor(gl_FragCoord.xy) * 8.0;
    float best = 1e9;
    float bsad = 0.0;
    float zsad = 0.0;
    vec2 bv = vec2(0.0);
    for (int dy = -R; dy <= R; dy++) {
        for (int dx = -R; dx <= R; dx++) {
            vec2 v = vec2(float(dx), float(dy));
            float sad = 0.0;
            for (int j = 0; j < 4; j++) {
                for (int i = 0; i < 4; i++) {
                    vec2 q = org + vec2(1.5 + 2.0 * float(i), 1.5 + 2.0 * float(j));
                    sad += abs(texture(sp, (q - v * 0.5) / ssize).r - texture(sc, (q + v * 0.5) / ssize).r);
                }
            }
            if (dx == 0 && dy == 0) { zsad = sad; }
            float cost = sad + 0.004 * length(v);
            if (cost < best) { best = cost; bv = v; bsad = sad; }
        }
    }
    if (bsad > zsad * 0.97) { bv = vec2(0.0); bsad = zsad; }
    float conf = clamp(1.0 - (bsad / 16.0) / 0.10, 0.0, 1.0);
    color = vec4((bv + float(R)) / (2.0 * float(R)), conf, 1.0);
}
"#;

// langkah 3: gambar frame di antara prev dan cur pada waktu t (0..1)
const FRAG_INTERP: &str = r#"#version 140
uniform sampler2D py;
uniform sampler2D pu;
uniform sampler2D pv;
uniform sampler2D cy;
uniform sampler2D cu;
uniform sampler2D cv;
uniform sampler2D mot;
uniform float t;
uniform int aa;
uniform vec2 px;
uniform vec2 ssize;
in vec2 uv;
out vec4 color;
const int R = 10;
vec3 conv(float y0, float u0, float v0) {
    float y = (y0 - 0.0625) * 1.1643836;
    float u = u0 - 0.5;
    float v = v0 - 0.5;
    return vec3(y + 1.5960268 * v, y - 0.3917623 * u - 0.8129676 * v, y + 2.0172321 * u);
}
vec3 prevc(vec2 c) { return conv(texture(py, c).r, texture(pu, c).r, texture(pv, c).r); }
vec3 curc(vec2 c) { return conv(texture(cy, c).r, texture(cu, c).r, texture(cv, c).r); }
vec3 shade(vec2 c) {
    vec3 m = texture(mot, c).rgb;
    vec2 v = ((m.xy * 2.0 - 1.0) * float(R)) * m.z / ssize;
    vec3 a = prevc(c - t * v);
    vec3 b = curc(c + (1.0 - t) * v);
    vec3 mc = mix(a, b, t);
    vec3 nearest = (t < 0.5) ? prevc(c) : curc(c);
    vec3 d = abs(a - b);
    float diff = max(d.r, max(d.g, d.b));
    return mix(mc, nearest, smoothstep(0.12, 0.35, diff));
}
void main() {
    if (aa <= 1) {
        color = vec4(shade(uv), 1.0);
        return;
    }
    vec3 sum = vec3(0.0);
    for (int i = 0; i < aa; i++) {
        float r = sqrt((float(i) + 0.5) / float(aa)) * 0.7;
        float a = float(i) * 2.3999632;
        sum += shade(uv + vec2(cos(a), sin(a)) * r * px);
    }
    color = vec4(sum / float(aa), 1.0);
}
"#;

unsafe fn build(gl: &glow::Context, vert: &str, frag: &str) -> Result<glow::Program, String> {
    let prog = gl.create_program()?;
    let mut shaders = Vec::new();
    // OpenGL ES (termasuk ANGLE / Direct3D 11): sintaks sama, hanya header versi dan presisi yang beda
    let es = gl.version().is_embedded;
    let fix = |s: &str| {
        if es {
            s.replacen("#version 140", "#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;", 1)
        } else {
            s.to_string()
        }
    };
    for (kind, src) in [(glow::VERTEX_SHADER, fix(vert)), (glow::FRAGMENT_SHADER, fix(frag))] {
        let sh = gl.create_shader(kind)?;
        gl.shader_source(sh, &src);
        gl.compile_shader(sh);
        if !gl.get_shader_compile_status(sh) {
            return Err(gl.get_shader_info_log(sh));
        }
        gl.attach_shader(prog, sh);
        shaders.push(sh);
    }
    gl.link_program(prog);
    let ok = gl.get_program_link_status(prog);
    for sh in shaders {
        gl.detach_shader(prog, sh);
        gl.delete_shader(sh);
    }
    if !ok {
        return Err(gl.get_program_info_log(prog));
    }
    Ok(prog)
}

unsafe fn new_tex(gl: &glow::Context) -> Result<glow::Texture, String> {
    let t = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(t));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    Ok(t)
}

unsafe fn alloc(gl: &glow::Context, t: glow::Texture, w: i32, h: i32, internal: u32, format: u32) {
    gl.bind_texture(glow::TEXTURE_2D, Some(t));
    gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
    gl.tex_image_2d(glow::TEXTURE_2D, 0, internal as i32, w, h, 0, format, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
}

unsafe fn make_fbo(gl: &glow::Context, tex: glow::Texture) -> Result<glow::Framebuffer, String> {
    let f = gl.create_framebuffer()?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
    Ok(f)
}

impl YuvRenderer {
    /// Mengembalikan Err kalau GPU/driver tidak mendukung; aplikasi lalu otomatis memakai renderer CPU.
    pub fn new(gl: &glow::Context) -> Result<YuvRenderer, String> {
        unsafe {
            let p_direct = build(gl, VERT, FRAG)?;
            // program frame generation boleh gagal tanpa mematikan renderer GPU: kalau gagal, hanya interpolasi yang tidak tersedia
            let fg = (|| -> Result<_, String> {
                Ok((
                    build(gl, VERT, FRAG_INTERP).map_err(|e| format!("interp: {e}"))?,
                    build(gl, VERT_FBO, FRAG_DOWN).map_err(|e| format!("down: {e}"))?,
                    build(gl, VERT_FBO, FRAG_MOTION).map_err(|e| format!("motion: {e}"))?,
                ))
            })();
            let fg_ok = fg.is_ok();
            let (p_interp, p_down, p_motion) = fg.unwrap_or((p_direct, p_direct, p_direct));
            let vao = gl.create_vertex_array()?;
            let mk = || -> Result<[glow::Texture; 3], String> { Ok([new_tex(gl)?, new_tex(gl)?, new_tex(gl)?]) };
            let sets = [mk()?, mk()?];
            let small = [new_tex(gl)?, new_tex(gl)?];
            let mot = new_tex(gl)?;
            // framebuffer butuh tekstur yang sudah dialokasikan: ukuran kecil dulu, dialokasi ulang saat ukuran video diketahui
            for t in small {
                alloc(gl, t, 1, 1, glow::R8, glow::RED);
            }
            alloc(gl, mot, 1, 1, glow::RGBA8, glow::RGBA);
            let fbo_small = [make_fbo(gl, small[0])?, make_fbo(gl, small[1])?];
            let fbo_mot = make_fbo(gl, mot)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            Ok(YuvRenderer {
                p_direct,
                p_interp,
                p_down,
                p_motion,
                vao,
                sets,
                small,
                mot,
                fbo_small,
                fbo_mot,
                cur: 0,
                dims: (0, 0),
                small_dims: (1, 1),
                mot_dims: (1, 1),
                have_prev: false,
                mot_valid: false,
                t_arrive: Instant::now(),
                interval: 1.0 / 30.0,
                max_gap: 0.12,
                force_t: None,
                fg_ok,
                pending: None,
            })
        }
    }

    unsafe fn upload(&mut self, gl: &glow::Context, p: &Pending) {
        let (cw, ch) = (p.w.div_ceil(2), p.h.div_ceil(2));
        let realloc = self.dims != (p.w, p.h);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        if realloc {
            for set in &self.sets {
                for (i, (w, h)) in [(p.w, p.h), (cw, ch), (cw, ch)].into_iter().enumerate() {
                    alloc(gl, set[i], w as i32, h as i32, glow::R8, glow::RED);
                }
            }
            self.small_dims = ((p.w as i32 + 3) / 4, (p.h as i32 + 3) / 4);
            self.mot_dims = ((self.small_dims.0 + BLK - 1) / BLK, (self.small_dims.1 + BLK - 1) / BLK);
            for t in self.small {
                alloc(gl, t, self.small_dims.0, self.small_dims.1, glow::R8, glow::RED);
            }
            alloc(gl, self.mot, self.mot_dims.0, self.mot_dims.1, glow::RGBA8, glow::RGBA);
            self.have_prev = false;
            self.mot_valid = false;
            self.cur = 1; // frame pertama masuk ke set 0 (setelah dibalik)
        }
        let dst = 1 - self.cur;
        for (i, (data, w, h)) in [(&p.y, p.w, p.h), (&p.u, cw, ch), (&p.v, cw, ch)].into_iter().enumerate() {
            if data.len() < w * h {
                continue;
            }
            gl.active_texture(glow::TEXTURE0 + i as u32);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.sets[dst][i]));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                w as i32,
                h as i32,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&data[..w * h])),
            );
        }
        self.cur = dst;
        self.dims = (p.w, p.h);
    }

    unsafe fn fullscreen(&self, gl: &glow::Context) {
        gl.bind_vertex_array(Some(self.vao));
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
    }

    /// Luma frame terbaru diperkecil; kalau `motion`, peta gerak dihitung dari frame sebelumnya.
    unsafe fn analyse(&mut self, gl: &glow::Context, motion: bool) {
        let mut vp = [0i32; 4];
        gl.get_parameter_i32_slice(glow::VIEWPORT, &mut vp);
        let scissor = gl.is_enabled(glow::SCISSOR_TEST);
        let blend = gl.is_enabled(glow::BLEND);
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);

        // 1) perkecil luma
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo_small[self.cur]));
        gl.viewport(0, 0, self.small_dims.0, self.small_dims.1);
        gl.use_program(Some(self.p_down));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(self.sets[self.cur][0]));
        gl.uniform_1_i32(gl.get_uniform_location(self.p_down, "ty").as_ref(), 0);
        gl.uniform_2_f32(
            gl.get_uniform_location(self.p_down, "texel").as_ref(),
            1.0 / self.dims.0.max(1) as f32,
            1.0 / self.dims.1.max(1) as f32,
        );
        self.fullscreen(gl);

        // 2) peta gerak
        if motion {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo_mot));
            gl.viewport(0, 0, self.mot_dims.0, self.mot_dims.1);
            gl.use_program(Some(self.p_motion));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.small[1 - self.cur]));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.small[self.cur]));
            gl.uniform_1_i32(gl.get_uniform_location(self.p_motion, "sp").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(self.p_motion, "sc").as_ref(), 1);
            gl.uniform_2_f32(
                gl.get_uniform_location(self.p_motion, "ssize").as_ref(),
                self.small_dims.0 as f32,
                self.small_dims.1 as f32,
            );
            self.fullscreen(gl);
        }

        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.viewport(vp[0], vp[1], vp[2], vp[3]);
        if scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
        if blend {
            gl.enable(glow::BLEND);
        }
        gl.active_texture(glow::TEXTURE0);
    }

    /// Dipanggil dari paint callback egui: unggah frame terbaru (kalau ada) lalu gambar.
    /// `w_px`/`h_px`: ukuran area gambar di layar (piksel); `aa`: 0 = mati, selain itu jumlah sampel;
    /// `fg`: frame generation (0/1 = mati, 2..4 = jumlah frame yang ditampilkan per frame asli).
    pub fn paint(&mut self, gl: &glow::Context, w_px: i32, h_px: i32, aa: i32, fg: u32) {
        let fg = if self.fg_ok { fg } else { 0 };
        unsafe {
            if let Some(p) = self.pending.take() {
                let now = Instant::now();
                let dt = now.duration_since(self.t_arrive).as_secs_f32();
                self.upload(gl, &p);
                let ok_gap = dt < self.max_gap;
                let want_motion = fg > 1 && self.have_prev && ok_gap;
                self.analyse(gl, want_motion);
                self.mot_valid = want_motion;
                if ok_gap {
                    self.interval = 0.8 * self.interval + 0.2 * dt.clamp(0.004, 0.1);
                }
                self.t_arrive = now;
                self.have_prev = true;
            }
            if self.dims == (0, 0) {
                return;
            }
            // posisi waktu frame yang ditampilkan: t = (k+1)/n, k naik tiap interval/n sejak frame asli tiba
            let mut t = 1.0f32;
            if fg > 1 && self.have_prev && self.mot_valid {
                let n = fg as f32;
                let step = self.interval.clamp(0.008, 0.1) / n;
                let k = ((self.t_arrive.elapsed().as_secs_f32() / step) as u32).min(fg - 1);
                t = (k + 1) as f32 / n;
            }
            if let Some(f) = self.force_t {
                if self.have_prev && self.mot_valid {
                    t = f;
                }
            }
            let (pxw, pxh) = (1.0 / w_px.max(1) as f32, 1.0 / h_px.max(1) as f32);
            if t >= 0.999 {
                gl.use_program(Some(self.p_direct));
                for i in 0..3 {
                    gl.active_texture(glow::TEXTURE0 + i as u32);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.sets[self.cur][i]));
                }
                gl.uniform_1_i32(gl.get_uniform_location(self.p_direct, "ty").as_ref(), 0);
                gl.uniform_1_i32(gl.get_uniform_location(self.p_direct, "tu").as_ref(), 1);
                gl.uniform_1_i32(gl.get_uniform_location(self.p_direct, "tv").as_ref(), 2);
                gl.uniform_1_i32(gl.get_uniform_location(self.p_direct, "aa").as_ref(), aa);
                gl.uniform_2_f32(gl.get_uniform_location(self.p_direct, "px").as_ref(), pxw, pxh);
            } else {
                gl.use_program(Some(self.p_interp));
                let prev = 1 - self.cur;
                for i in 0..3 {
                    gl.active_texture(glow::TEXTURE0 + i as u32);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.sets[prev][i]));
                    gl.active_texture(glow::TEXTURE3 + i as u32);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.sets[self.cur][i]));
                }
                gl.active_texture(glow::TEXTURE6);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.mot));
                for (i, name) in ["py", "pu", "pv", "cy", "cu", "cv", "mot"].into_iter().enumerate() {
                    gl.uniform_1_i32(gl.get_uniform_location(self.p_interp, name).as_ref(), i as i32);
                }
                gl.uniform_1_f32(gl.get_uniform_location(self.p_interp, "t").as_ref(), t);
                gl.uniform_1_i32(gl.get_uniform_location(self.p_interp, "aa").as_ref(), aa);
                gl.uniform_2_f32(gl.get_uniform_location(self.p_interp, "px").as_ref(), pxw, pxh);
                gl.uniform_2_f32(
                    gl.get_uniform_location(self.p_interp, "ssize").as_ref(),
                    self.small_dims.0 as f32,
                    self.small_dims.1 as f32,
                );
            }
            self.fullscreen(gl);
            gl.active_texture(glow::TEXTURE0);
        }
    }
}

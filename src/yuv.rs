//! Renderer GPU: frame YUV (I420) dikirim apa adanya ke GPU, dan shader OpenGL yang mengubahnya ke RGB.
//! CPU tidak perlu lagi mengonversi warna dan mengirim 4 byte per piksel (RGBA); cukup 1,5 byte per piksel.
use eframe::glow::{self, HasContext};

pub struct Pending {
    pub w: usize,
    pub h: usize,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

pub struct YuvRenderer {
    prog: glow::Program,
    vao: glow::VertexArray,
    tex: [glow::Texture; 3],
    loc: [Option<glow::UniformLocation>; 3],
    loc_aa: Option<glow::UniformLocation>,
    loc_px: Option<glow::UniformLocation>,
    dims: (usize, usize),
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

impl YuvRenderer {
    /// Mengembalikan Err kalau GPU/driver tidak mendukung; aplikasi lalu otomatis memakai renderer CPU.
    pub fn new(gl: &glow::Context) -> Result<YuvRenderer, String> {
        unsafe {
            let prog = gl.create_program()?;
            let mut shaders = Vec::new();
            for (kind, src) in [(glow::VERTEX_SHADER, VERT), (glow::FRAGMENT_SHADER, FRAG)] {
                let sh = gl.create_shader(kind)?;
                gl.shader_source(sh, src);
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
            let vao = gl.create_vertex_array()?;
            let mut tex = Vec::new();
            for _ in 0..3 {
                let t = gl.create_texture()?;
                gl.bind_texture(glow::TEXTURE_2D, Some(t));
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
                tex.push(t);
            }
            let loc = [
                gl.get_uniform_location(prog, "ty"),
                gl.get_uniform_location(prog, "tu"),
                gl.get_uniform_location(prog, "tv"),
            ];
            let loc_aa = gl.get_uniform_location(prog, "aa");
            let loc_px = gl.get_uniform_location(prog, "px");
            Ok(YuvRenderer { prog, vao, tex: [tex[0], tex[1], tex[2]], loc, loc_aa, loc_px, dims: (0, 0), pending: None })
        }
    }

    /// Dipanggil dari paint callback egui: unggah frame terbaru (kalau ada) lalu gambar.
    /// `w_px`/`h_px`: ukuran area gambar di layar (piksel); `aa`: 0 = mati, selain itu jumlah sampel.
    pub fn paint(&mut self, gl: &glow::Context, w_px: i32, h_px: i32, aa: i32) {
        unsafe {
            if let Some(p) = self.pending.take() {
                let (cw, ch) = (p.w.div_ceil(2), p.h.div_ceil(2));
                let realloc = self.dims != (p.w, p.h);
                gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
                for (i, (data, w, h)) in [(&p.y, p.w, p.h), (&p.u, cw, ch), (&p.v, cw, ch)].into_iter().enumerate() {
                    if data.len() < w * h {
                        continue;
                    }
                    gl.active_texture(glow::TEXTURE0 + i as u32);
                    gl.bind_texture(glow::TEXTURE_2D, Some(self.tex[i]));
                    if realloc {
                        gl.tex_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            glow::R8 as i32,
                            w as i32,
                            h as i32,
                            0,
                            glow::RED,
                            glow::UNSIGNED_BYTE,
                            glow::PixelUnpackData::Slice(Some(&data[..w * h])),
                        );
                    } else {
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
                }
                self.dims = (p.w, p.h);
            }
            if self.dims == (0, 0) {
                return;
            }
            gl.use_program(Some(self.prog));
            for i in 0..3 {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex[i]));
                gl.uniform_1_i32(self.loc[i].as_ref(), i as i32);
            }
            gl.uniform_1_i32(self.loc_aa.as_ref(), aa);
            gl.uniform_2_f32(self.loc_px.as_ref(), 1.0 / w_px.max(1) as f32, 1.0 / h_px.max(1) as f32);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.active_texture(glow::TEXTURE0);
        }
    }
}

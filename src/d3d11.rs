//! Renderer Direct3D 11 (khusus Windows).
//!
//! Seluruh pengolahan video dikerjakan GPU lewat Direct3D 11 + shader HLSL: frame YUV (I420) diunggah apa adanya,
//! shader mengubahnya ke RGB, menerapkan anti-aliasing (supersampling) dan frame generation (interpolasi gerak,
//! algoritmanya sama dengan versi OpenGL di yuv.rs). Hasil digambar pada ukuran area tampil (bukan ukuran video),
//! lalu dibaca balik ke CPU yang kecil itu dan ditampilkan egui sebagai tekstur. Jadi jendela tetap digambar oleh
//! egui (OpenGL) supaya titlebar mini dan overlay tetap tampil, tetapi pekerjaan beratnya ada di Direct3D 11.
use crate::yuv::Pending;
use std::time::Instant;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

const COMMON: &str = include_str!("shaders/common.hlsl");
const VS: &str = include_str!("shaders/vs.hlsl");
const PS_DIRECT: &str = include_str!("shaders/ps_direct.hlsl");
const PS_DOWN: &str = include_str!("shaders/ps_down.hlsl");
const PS_MOTION: &str = include_str!("shaders/ps_motion.hlsl");
const PS_INTERP: &str = include_str!("shaders/ps_interp.hlsl");

const BLK: u32 = 8; // ukuran blok gerak (piksel tekstur kecil)

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

struct Tex {
    tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    rtv: Option<ID3D11RenderTargetView>,
}

struct Gpu {
    sets: [[Tex; 3]; 2],
    small: [Tex; 2],
    mot: Tex,
    small_dims: (u32, u32),
    mot_dims: (u32, u32),
}

struct Out {
    tex: Tex,
    staging: ID3D11Texture2D,
    w: u32,
    h: u32,
}

pub struct D3d11 {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    adapter: String,
    vs: ID3D11VertexShader,
    ps_direct: ID3D11PixelShader,
    ps_fg: Option<(ID3D11PixelShader, ID3D11PixelShader, ID3D11PixelShader)>, // (interp, down, motion)
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    cbuf: ID3D11Buffer,
    g: Option<Gpu>,
    out: Option<Out>,
    cur: usize,
    dims: (usize, usize),
    have_prev: bool,
    mot_valid: bool,
    t_arrive: Instant,
    interval: f32,
    max_gap: f32,
    seq: u64,
    last_key: Option<(u64, u32, u32, u32, u32)>,
}

fn compile(src: &str, target: &str) -> Result<Vec<u8>, String> {
    let full = format!("{COMMON}\n{src}");
    let mut code = None;
    let mut errs = None;
    let tgt = format!("{target}\0");
    let r = unsafe {
        D3DCompile(
            full.as_ptr() as *const _,
            full.len(),
            windows::core::PCSTR::null(),
            None,
            None,
            windows::core::s!("main"),
            windows::core::PCSTR(tgt.as_ptr()),
            0,
            0,
            &mut code,
            Some(&mut errs),
        )
    };
    if let Err(e) = r {
        let msg = errs
            .map(|b| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).to_string() })
            .unwrap_or_default();
        return Err(format!("{e} {msg}"));
    }
    let b = code.ok_or("D3DCompile tanpa hasil")?;
    Ok(unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec() })
}

fn tex2d(dev: &ID3D11Device, w: u32, h: u32, fmt: DXGI_FORMAT, usage: D3D11_USAGE, bind: u32, cpu: u32) -> Result<ID3D11Texture2D, String> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w.max(1),
        Height: h.max(1),
        MipLevels: 1,
        ArraySize: 1,
        Format: fmt,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: usage,
        BindFlags: bind,
        CPUAccessFlags: cpu,
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t)) }.map_err(err)?;
    t.ok_or_else(|| "CreateTexture2D gagal".to_string())
}

fn srv_of(dev: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView, String> {
    let mut v = None;
    unsafe { dev.CreateShaderResourceView(t, None, Some(&mut v)) }.map_err(err)?;
    v.ok_or_else(|| "CreateShaderResourceView gagal".to_string())
}

/// Tekstur yang ditulis CPU tiap frame (bidang Y/U/V, 1 byte per piksel).
fn plane(dev: &ID3D11Device, w: u32, h: u32) -> Result<Tex, String> {
    let tex = tex2d(dev, w, h, DXGI_FORMAT_R8_UNORM, D3D11_USAGE_DYNAMIC, D3D11_BIND_SHADER_RESOURCE.0 as u32, D3D11_CPU_ACCESS_WRITE.0 as u32)?;
    let srv = srv_of(dev, &tex)?;
    Ok(Tex { tex, srv, rtv: None })
}

/// Tekstur tujuan render (bisa juga dibaca shader).
fn target(dev: &ID3D11Device, w: u32, h: u32, fmt: DXGI_FORMAT) -> Result<Tex, String> {
    let tex = tex2d(dev, w, h, fmt, D3D11_USAGE_DEFAULT, (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, 0)?;
    let srv = srv_of(dev, &tex)?;
    let mut rtv = None;
    unsafe { dev.CreateRenderTargetView(&tex, None, Some(&mut rtv)) }.map_err(err)?;
    Ok(Tex { tex, srv, rtv })
}

fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut dev = None;
    let mut ctx = None;
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
    }
    .map_err(err)?;
    match (dev, ctx) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err("perangkat Direct3D 11 tidak dibuat".into()),
    }
}

fn adapter_name(dev: &ID3D11Device) -> String {
    let name = (|| -> Option<String> {
        let dxgi: IDXGIDevice = dev.cast().ok()?;
        let ad = unsafe { dxgi.GetAdapter() }.ok()?;
        let mut d = DXGI_ADAPTER_DESC::default();
        unsafe { ad.GetDesc(&mut d) }.ok()?;
        let n = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
        Some(String::from_utf16_lossy(&d.Description[..n]))
    })();
    name.unwrap_or_else(|| "Direct3D 11".into())
}

/// Dipakai saat startup (di thread terpisah) untuk tahu apakah Direct3D 11 tersedia dan apakah frame generation bisa.
pub fn probe() -> Option<(String, bool)> {
    D3d11::new().ok().map(|d| (d.adapter.clone(), d.fg_ok()))
}

impl D3d11 {
    pub fn new() -> Result<D3d11, String> {
        let (dev, ctx) = create_device()?;
        let adapter = adapter_name(&dev);
        let mk_vs = |src: &str| -> Result<ID3D11VertexShader, String> {
            let bc = compile(src, "vs_4_0")?;
            let mut s = None;
            unsafe { dev.CreateVertexShader(&bc, None, Some(&mut s)) }.map_err(err)?;
            s.ok_or_else(|| "CreateVertexShader gagal".to_string())
        };
        let mk_ps = |src: &str| -> Result<ID3D11PixelShader, String> {
            let bc = compile(src, "ps_4_0")?;
            let mut s = None;
            unsafe { dev.CreatePixelShader(&bc, None, Some(&mut s)) }.map_err(err)?;
            s.ok_or_else(|| "CreatePixelShader gagal".to_string())
        };
        let vs = mk_vs(VS)?;
        let ps_direct = mk_ps(PS_DIRECT)?;
        // shader frame generation boleh gagal tanpa mematikan renderer: hanya interpolasi yang tidak tersedia
        let ps_fg = (|| -> Result<_, String> { Ok((mk_ps(PS_INTERP)?, mk_ps(PS_DOWN)?, mk_ps(PS_MOTION)?)) })().ok();

        let sd = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MinLOD: 0.0,
            MaxLOD: D3D11_FLOAT32_MAX,
            ..Default::default()
        };
        let mut sampler = None;
        unsafe { dev.CreateSamplerState(&sd, Some(&mut sampler)) }.map_err(err)?;
        // tanpa cull: segi empat layar penuh digambar berlawanan arah jarum jam
        let rd = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let mut raster = None;
        unsafe { dev.CreateRasterizerState(&rd, Some(&mut raster)) }.map_err(err)?;
        let bd = D3D11_BUFFER_DESC {
            ByteWidth: 32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let mut cbuf = None;
        unsafe { dev.CreateBuffer(&bd, None, Some(&mut cbuf)) }.map_err(err)?;
        Ok(D3d11 {
            dev,
            ctx,
            adapter,
            vs,
            ps_direct,
            ps_fg,
            sampler: sampler.ok_or("CreateSamplerState gagal")?,
            raster: raster.ok_or("CreateRasterizerState gagal")?,
            cbuf: cbuf.ok_or("CreateBuffer gagal")?,
            g: None,
            out: None,
            cur: 0,
            dims: (0, 0),
            have_prev: false,
            mot_valid: false,
            t_arrive: Instant::now(),
            interval: 1.0 / 30.0,
            max_gap: 0.12,
            seq: 0,
            last_key: None,
        })
    }

    pub fn adapter(&self) -> &str {
        &self.adapter
    }

    pub fn fg_ok(&self) -> bool {
        self.ps_fg.is_some()
    }

    fn alloc(&mut self, w: usize, h: usize) -> Result<(), String> {
        let (cw, ch) = (w.div_ceil(2) as u32, h.div_ceil(2) as u32);
        let d = &self.dev;
        let mk = |a: u32, b: u32| -> Result<[Tex; 3], String> { Ok([plane(d, w as u32, h as u32)?, plane(d, a, b)?, plane(d, a, b)?]) };
        let sets = [mk(cw, ch)?, mk(cw, ch)?];
        let small_dims = ((w as u32).div_ceil(4), (h as u32).div_ceil(4));
        let mot_dims = (small_dims.0.div_ceil(BLK), small_dims.1.div_ceil(BLK));
        let small = [target(d, small_dims.0, small_dims.1, DXGI_FORMAT_R8_UNORM)?, target(d, small_dims.0, small_dims.1, DXGI_FORMAT_R8_UNORM)?];
        let mot = target(d, mot_dims.0, mot_dims.1, DXGI_FORMAT_R8G8B8A8_UNORM)?;
        self.g = Some(Gpu { sets, small, mot, small_dims, mot_dims });
        self.have_prev = false;
        self.mot_valid = false;
        self.cur = 1; // frame pertama masuk ke set 0 (setelah dibalik)
        self.last_key = None;
        Ok(())
    }

    fn write_plane(&self, t: &Tex, data: &[u8], w: usize, h: usize) -> Result<(), String> {
        if data.len() < w * h {
            return Ok(());
        }
        unsafe {
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t.tex, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m)).map_err(err)?;
            let (pitch, dst) = (m.RowPitch as usize, m.pData as *mut u8);
            for y in 0..h {
                std::ptr::copy_nonoverlapping(data.as_ptr().add(y * w), dst.add(y * pitch), w);
            }
            self.ctx.Unmap(&t.tex, 0);
        }
        Ok(())
    }

    fn set_cb(&self, v: [f32; 8]) {
        unsafe { self.ctx.UpdateSubresource(&self.cbuf, 0, None, v.as_ptr() as *const _, 0, 0) };
    }

    /// Satu lintasan layar penuh ke `rtv` seukuran `(w, h)`, memakai `ps` dan tekstur `srvs` (slot 0, 1, ...).
    fn pass(&self, rtv: &ID3D11RenderTargetView, size: (u32, u32), ps: &ID3D11PixelShader, srvs: &[&ID3D11ShaderResourceView]) {
        unsafe {
            let c = &self.ctx;
            let views: Vec<Option<ID3D11ShaderResourceView>> = srvs.iter().map(|s| Some((*s).clone())).collect();
            c.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            c.RSSetState(&self.raster);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: size.0 as f32,
                Height: size.1 as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetShader(ps, None);
            c.PSSetShaderResources(0, Some(&views));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.cbuf.clone())]));
            c.Draw(4, 0);
            // lepas tekstur dari slot supaya tidak bentrok saat dipakai sebagai tujuan render berikutnya
            let none: Vec<Option<ID3D11ShaderResourceView>> = vec![None; srvs.len()];
            c.PSSetShaderResources(0, Some(&none));
        }
    }

    /// Frame baru dari HP: unggah, perkecil luma, dan (kalau `fg` > 1) hitung peta gerak dari frame sebelumnya.
    pub fn push(&mut self, p: &Pending, fg: u32) -> Result<(), String> {
        let now = Instant::now();
        let dt = now.duration_since(self.t_arrive).as_secs_f32();
        if self.dims != (p.w, p.h) || self.g.is_none() {
            self.alloc(p.w, p.h)?;
        }
        let (cw, ch) = (p.w.div_ceil(2), p.h.div_ceil(2));
        let dst = 1 - self.cur;
        {
            let g = self.g.as_ref().unwrap();
            self.write_plane(&g.sets[dst][0], &p.y, p.w, p.h)?;
            self.write_plane(&g.sets[dst][1], &p.u, cw, ch)?;
            self.write_plane(&g.sets[dst][2], &p.v, cw, ch)?;
        }
        self.cur = dst;
        self.dims = (p.w, p.h);
        let ok_gap = dt < self.max_gap;
        let want_motion = self.ps_fg.is_some() && fg > 1 && self.have_prev && ok_gap;
        self.analyse(want_motion);
        self.mot_valid = want_motion;
        if ok_gap {
            self.interval = 0.8 * self.interval + 0.2 * dt.clamp(0.004, 0.1);
        }
        self.t_arrive = now;
        self.have_prev = true;
        self.seq += 1;
        Ok(())
    }

    fn analyse(&self, motion: bool) {
        let (Some(g), Some((_, p_down, p_motion))) = (self.g.as_ref(), self.ps_fg.as_ref()) else { return };
        let cur = self.cur;
        // 1) luma diperkecil 4x
        self.set_cb([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0 / self.dims.0.max(1) as f32, 1.0 / self.dims.1.max(1) as f32]);
        self.pass(g.small[cur].rtv.as_ref().unwrap(), g.small_dims, p_down, &[&g.sets[cur][0].srv]);
        // 2) peta gerak
        if motion {
            self.set_cb([0.0, 0.0, 0.0, 0.0, g.small_dims.0 as f32, g.small_dims.1 as f32, 0.0, 0.0]);
            self.pass(g.mot.rtv.as_ref().unwrap(), g.mot_dims, p_motion, &[&g.small[1 - cur].srv, &g.small[cur].srv]);
        }
    }

    /// Gambar frame untuk area tampil `w_px` x `h_px` piksel. Mengembalikan RGBA (w_px * h_px * 4 byte) kalau ada yang
    /// berubah sejak panggilan terakhir (frame baru, langkah frame generation berikutnya, atau ukuran berubah), selain itu None.
    pub fn render(&mut self, w_px: u32, h_px: u32, aa: u32, fg: u32) -> Result<Option<Vec<u8>>, String> {
        if self.dims == (0, 0) || self.g.is_none() {
            return Ok(None);
        }
        let (w_px, h_px) = (w_px.max(1), h_px.max(1));
        let fg = if self.ps_fg.is_some() { fg } else { 0 };
        // posisi waktu frame yang ditampilkan: t = (k+1)/n, k naik tiap interval/n sejak frame asli tiba
        let mut t = 1.0f32;
        if fg > 1 && self.have_prev && self.mot_valid {
            let n = fg as f32;
            let step = self.interval.clamp(0.008, 0.1) / n;
            let k = ((self.t_arrive.elapsed().as_secs_f32() / step) as u32).min(fg - 1);
            t = (k + 1) as f32 / n;
        }
        let key = (self.seq, (t * 1000.0) as u32, w_px, h_px, aa);
        if self.last_key == Some(key) {
            return Ok(None);
        }
        if self.out.as_ref().map_or(true, |o| o.w != w_px || o.h != h_px) {
            let tex = target(&self.dev, w_px, h_px, DXGI_FORMAT_R8G8B8A8_UNORM)?;
            let staging = tex2d(&self.dev, w_px, h_px, DXGI_FORMAT_R8G8B8A8_UNORM, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32)?;
            self.out = Some(Out { tex, staging, w: w_px, h: h_px });
        }
        let (g, o) = (self.g.as_ref().unwrap(), self.out.as_ref().unwrap());
        let (pxw, pxh) = (1.0 / w_px as f32, 1.0 / h_px as f32);
        let rtv = o.tex.rtv.as_ref().unwrap();
        let cur = self.cur;
        if t >= 0.999 {
            self.set_cb([1.0, aa as f32, pxw, pxh, 0.0, 0.0, 0.0, 0.0]);
            self.pass(rtv, (w_px, h_px), &self.ps_direct, &[&g.sets[cur][0].srv, &g.sets[cur][1].srv, &g.sets[cur][2].srv]);
        } else {
            let (p_interp, _, _) = self.ps_fg.as_ref().unwrap();
            let prev = 1 - cur;
            self.set_cb([t, aa as f32, pxw, pxh, g.small_dims.0 as f32, g.small_dims.1 as f32, 0.0, 0.0]);
            self.pass(
                rtv,
                (w_px, h_px),
                p_interp,
                &[&g.sets[prev][0].srv, &g.sets[prev][1].srv, &g.sets[prev][2].srv, &g.sets[cur][0].srv, &g.sets[cur][1].srv, &g.sets[cur][2].srv, &g.mot.srv],
            );
        }
        // baca balik ke CPU (ukuran area tampil, kecil)
        let mut buf = vec![0u8; (w_px * h_px * 4) as usize];
        unsafe {
            self.ctx.CopyResource(&o.staging, &o.tex.tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&o.staging, 0, D3D11_MAP_READ, 0, Some(&mut m)).map_err(err)?;
            let (pitch, src) = (m.RowPitch as usize, m.pData as *const u8);
            let row = (w_px * 4) as usize;
            for y in 0..h_px as usize {
                std::ptr::copy_nonoverlapping(src.add(y * pitch), buf.as_mut_ptr().add(y * row), row);
            }
            self.ctx.Unmap(&o.staging, 0);
        }
        self.last_key = Some(key);
        Ok(Some(buf))
    }
}

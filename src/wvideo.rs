//! Jalur video GPU untuk backend wgpu (Direct3D 12 / Vulkan): bidang YUV (I420) diunggah apa adanya ke tekstur R8,
//! shader WGSL mengubahnya ke RGB (BT.601 rentang terbatas, sama dengan jalur OpenGL) dengan anti-aliasing supersampling opsional.
use crate::yuv::Pending;
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;
use std::sync::{Arc, Mutex};

/// Tempat serah-terima frame dari UI ke callback render.
pub type Slot = Arc<Mutex<Option<Pending>>>;

const SHADER: &str = r#"
@group(0) @binding(0) var ty: texture_2d<f32>;
@group(0) @binding(1) var tu: texture_2d<f32>;
@group(0) @binding(2) var tv: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;
@group(0) @binding(4) var<uniform> prm: vec4<f32>; // x = jumlah sampel AA, yz = ukuran 1 piksel layar dalam uv

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    let p = vec2<f32>(f32(i & 1u), f32((i >> 1u) & 1u));
    var o: VOut;
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

fn yuv_to_rgb(c: vec2<f32>) -> vec3<f32> {
    let y = (textureSampleLevel(ty, smp, c, 0.0).r - 0.0625) * 1.1643836;
    let u = textureSampleLevel(tu, smp, c, 0.0).r - 0.5;
    let v = textureSampleLevel(tv, smp, c, 0.0).r - 0.5;
    return vec3<f32>(y + 1.5960268 * v, y - 0.3917623 * u - 0.8129676 * v, y + 2.0172321 * u);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let aa = i32(prm.x + 0.5);
    if (aa <= 1) {
        return vec4<f32>(yuv_to_rgb(in.uv), 1.0);
    }
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < aa; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / f32(aa)) * 0.7;
        let a = f32(i) * 2.3999632;
        sum = sum + yuv_to_rgb(in.uv + vec2<f32>(cos(a), sin(a)) * r * prm.yz);
    }
    return vec4<f32>(sum / f32(aa), 1.0);
}
"#;

struct FrameTex {
    w: usize,
    h: usize,
    planes: [wgpu::Texture; 3],
    bind: wgpu::BindGroup,
}

/// Disimpan di `callback_resources` milik egui-wgpu.
pub struct Resources {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    frame: Option<FrameTex>,
}

impl Resources {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Resources {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sep_video"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sep_video_bgl"),
            entries: &[
                tex(0),
                tex(1),
                tex(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sep_video_pl"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sep_video_pipeline"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: target_format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sep_video_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sep_video_uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Resources { pipeline, layout, sampler, uniform, frame: None }
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, p: &Pending) {
        let (cw, ch) = (p.w.div_ceil(2), p.h.div_ceil(2));
        let dims = [(p.w, p.h), (cw, ch), (cw, ch)];
        if self.frame.as_ref().map(|f| (f.w, f.h)) != Some((p.w, p.h)) {
            let mk = |(w, h): (usize, usize)| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("sep_video_plane"),
                    size: wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            };
            let planes = [mk(dims[0]), mk(dims[1]), mk(dims[2])];
            let views: Vec<wgpu::TextureView> = planes.iter().map(|t| t.create_view(&wgpu::TextureViewDescriptor::default())).collect();
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("sep_video_bg"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&views[0]) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[1]) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[2]) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    wgpu::BindGroupEntry { binding: 4, resource: self.uniform.as_entire_binding() },
                ],
            });
            self.frame = Some(FrameTex { w: p.w, h: p.h, planes, bind });
        }
        let Some(f) = &self.frame else { return };
        for (i, data) in [&p.y, &p.u, &p.v].into_iter().enumerate() {
            let (w, h) = dims[i];
            if data.len() < w * h {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &f.planes[i],
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &data[..w * h],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w as u32), rows_per_image: Some(h as u32) },
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            );
        }
    }
}

/// Satu callback per frame UI: membawa frame baru (kalau ada), jumlah sampel AA, dan ukuran area gambar (piksel).
pub struct VideoCallback {
    pub pending: Slot,
    pub aa: u32,
    pub rect_px: [f32; 2],
}

impl CallbackTrait for VideoCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = resources.get_mut::<Resources>() else { return Vec::new() };
        if let Some(p) = self.pending.lock().unwrap().take() {
            r.upload(device, queue, &p);
        }
        let mut bytes = [0u8; 16];
        let vals = [self.aa as f32, 1.0 / self.rect_px[0].max(1.0), 1.0 / self.rect_px[1].max(1.0), 0.0];
        for (i, v) in vals.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        queue.write_buffer(&r.uniform, 0, &bytes);
        Vec::new()
    }

    fn paint(&self, _info: eframe::egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        let Some(r) = resources.get::<Resources>() else { return };
        let Some(f) = &r.frame else { return };
        pass.set_pipeline(&r.pipeline);
        pass.set_bind_group(0, &f.bind, &[]);
        pass.draw(0..4, 0..1);
    }
}

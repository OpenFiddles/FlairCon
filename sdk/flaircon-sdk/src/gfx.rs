//! Graphics: one API over Vulkan (primary), OpenGL/GLES
//! (fallback) and a CPU software rasterizer (last resort).
//! Powered by wgpu — write WGSL once, run on Vulkan or GL.
//!
//! ```no_run
//! use flaircon_sdk::{Renderer, Scene, BackendPreference};
//! let mut r = Renderer::new_headless(BackendPreference::Auto, 1280, 720).unwrap();
//! println!("{}", r.capabilities().summary()); // honest backend
//! r.draw(&Scene::default());
//! r.save_png(std::path::Path::new("frame.png")).unwrap();
//! ```

use crate::backend::{is_software_adapter, BackendKind, BackendPreference, Capabilities};
use crate::software::SoftwareRenderer;
use std::sync::Arc;

#[derive(Clone)]
pub struct Scene {
    pub clear: [f32; 4],
    /// Triangle rotation, radians.
    pub angle: f32,
    /// Triangle center offset in NDC-ish units (-1..1).
    pub offset: [f32; 2],
    /// Optional PNG-decoded texture for the quad (checker if None).
    pub texture: Option<image::RgbaImage>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            clear: [0.05, 0.07, 0.12, 1.0], // deep FlairCon navy
            angle: 0.0,
            offset: [0.0, 0.0],
            texture: None,
        }
    }
}

impl Scene {
    pub fn with_texture_png(mut self, path: &std::path::Path) -> Result<Self, String> {
        self.texture = Some(
            image::open(path)
                .map_err(|e| e.to_string())?
                .to_rgba8(),
        );
        Ok(self)
    }
}

const SHADER: &str = r#"
struct Uniforms { angle: f32, aspect: f32, offset: vec2<f32> };
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) color: vec3<f32>,
  @location(1) uv: vec2<f32>,
  @location(2) use_tex: f32,
};
@vertex
fn vs_main(@location(0) position: vec2<f32>, @location(1) color: vec3<f32>,
           @location(2) uv: vec2<f32>, @location(3) use_tex: f32) -> VsOut {
  var out: VsOut;
  var p = position;
  if (use_tex < 0.5) {
    let c = cos(u.angle); let s = sin(u.angle);
    p = vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c);
    p = p + u.offset;
  }
  p.x = p.x / u.aspect;
  out.pos = vec4<f32>(p, 0.0, 1.0);
  out.color = color; out.uv = uv; out.use_tex = use_tex;
  return out;
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  if (in.use_tex > 0.5) {
    return textureSample(tex, samp, in.uv);
  }
  return vec4<f32>(in.color, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    color: [f32; 3],
    uv: [f32; 2],
    use_tex: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    angle: f32,
    aspect: f32,
    offset: [f32; 2],
}

fn vertices() -> Vec<Vertex> {
    // Ember triangle (orange / sky / gold) + textured quad.
    let tri = [
        Vertex { pos: [0.0, 0.55], color: [1.0, 0.54, 0.30], uv: [0.0, 0.0], use_tex: 0.0 },
        Vertex { pos: [-0.5, -0.4], color: [0.53, 0.81, 0.98], uv: [0.0, 0.0], use_tex: 0.0 },
        Vertex { pos: [0.5, -0.4], color: [1.0, 0.80, 0.43], uv: [0.0, 0.0], use_tex: 0.0 },
    ];
    let (x0, y0, x1, y1) = (0.55, -0.85, 1.05, -0.35);
    let quad = [
        Vertex { pos: [x0, y0], color: [1.0; 3], uv: [0.0, 1.0], use_tex: 1.0 },
        Vertex { pos: [x1, y0], color: [1.0; 3], uv: [1.0, 1.0], use_tex: 1.0 },
        Vertex { pos: [x1, y1], color: [1.0; 3], uv: [1.0, 0.0], use_tex: 1.0 },
        Vertex { pos: [x0, y0], color: [1.0; 3], uv: [0.0, 1.0], use_tex: 1.0 },
        Vertex { pos: [x1, y1], color: [1.0; 3], uv: [1.0, 0.0], use_tex: 1.0 },
        Vertex { pos: [x0, y1], color: [1.0; 3], uv: [0.0, 0.0], use_tex: 1.0 },
    ];
    tri.into_iter().chain(quad).collect()
}

fn checker_texture() -> image::RgbaImage {
    let mut img = image::RgbaImage::new(128, 128);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = if ((x / 16) + (y / 16)) % 2 == 0 {
            image::Rgba([135, 206, 250, 255])
        } else {
            image::Rgba([255, 138, 76, 255])
        };
    }
    img
}

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    texture: wgpu::Texture,
    texture_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bind_layout: wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    caps: Capabilities,
    tex_size: (u32, u32),
}

enum Inner {
    Gpu(Box<Gpu>),
    Software(SoftwareRenderer),
}

pub struct Renderer {
    inner: Inner,
    pub width: u32,
    pub height: u32,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    instance: Option<wgpu::Instance>,
    last_offscreen: Option<wgpu::Texture>,
}

fn backends_for(kind: BackendKind) -> wgpu::Backends {
    match kind {
        BackendKind::Vulkan => wgpu::Backends::VULKAN,
        BackendKind::OpenGl => wgpu::Backends::GL,
        BackendKind::Software => wgpu::Backends::empty(),
    }
}


fn make_instance(kind: BackendKind) -> wgpu::Instance {
    // OpenGL/GLES needs a display handle to find adapters; Vulkan
    // does not. Grab one from a throwaway winit event loop when a
    // display server is reachable (X11/Wayland), else go without.
    let mut desc = wgpu::InstanceDescriptor {
        backends: backends_for(kind),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    };
    if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        // winit can panic on missing system libs (e.g. no
        // libxkbcommon-x11 in a minimal sandbox); catch and fall
        // through to the next backend instead of crashing games.
        let handle = std::panic::catch_unwind(|| {
            winit::event_loop::EventLoop::new()
                .ok()
                .map(|el| el.owned_display_handle())
        });
        if let Ok(Some(handle)) = handle {
            desc = desc.with_display_handle(Box::new(handle));
        }
    }
    wgpu::Instance::new(desc)
}

fn try_gpu(
    kind: BackendKind,
    surface: Option<&wgpu::Surface<'static>>,
) -> Option<(wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue, Capabilities)> {
    let instance = make_instance(kind);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .ok()?;
    let info = adapter.get_info();
    let device_type = format!("{:?}", info.device_type);
    let caps = Capabilities {
        backend: kind,
        adapter_name: info.name.clone(),
        hardware_accelerated: !is_software_adapter(&info.name, &device_type),
        device_type,
        max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some((instance, adapter, device, queue, caps))
}

impl Gpu {
    fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        caps: Capabilities,
        format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("flaircon-sdk"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2, 1 => Float32x3, 2 => Float32x2, 3 => Float32
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        use wgpu::util::DeviceExt;
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&vertices()),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (texture, texture_view, tex_size) = Self::upload_texture(&device, &queue, &checker_texture());
        let bind_group = Self::make_bind_group(
            &device,
            &bind_layout,
            &uniform_buffer,
            &texture_view,
            &sampler,
        );
        Self {
            device,
            queue,
            pipeline,
            vertex_buffer,
            uniform_buffer,
            bind_group,
            texture,
            texture_view,
            sampler,
            bind_layout,
            format,
            caps,
            tex_size,
        }
    }

    fn upload_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        img: &image::RgbaImage,
    ) -> (wgpu::Texture, wgpu::TextureView, (u32, u32)) {
        let (w, h) = (img.width(), img.height());
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            img.as_raw(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let view = texture.create_view(&Default::default());
        (texture, view, (w, h))
    }

    fn make_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        uniform: &wgpu::Buffer,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        })
    }

    fn set_texture(&mut self, img: &image::RgbaImage) {
        if self.tex_size == (img.width(), img.height()) {
            // Same size: just re-upload pixels.
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                img.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(img.width() * 4),
                    rows_per_image: Some(img.height()),
                },
                wgpu::Extent3d { width: img.width(), height: img.height(), depth_or_array_layers: 1 },
            );
            return;
        }
        let (texture, view, size) = Self::upload_texture(&self.device, &self.queue, img);
        self.texture = texture;
        self.texture_view = view;
        self.tex_size = size;
        self.bind_group = Self::make_bind_group(
            &self.device,
            &self.bind_layout,
            &self.uniform_buffer,
            &self.texture_view,
            &self.sampler,
        );
    }

    fn render_to(&mut self, view: &wgpu::TextureView, scene: &Scene, w: u32, h: u32) {
        if let Some(tex) = &scene.texture {
            self.set_texture(tex);
        }
        let uniforms = Uniforms {
            angle: scene.angle,
            aspect: w as f32 / h as f32,
            offset: scene.offset,
        };
        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: scene.clear[0] as f64,
                            g: scene.clear[1] as f64,
                            b: scene.clear[2] as f64,
                            a: scene.clear[3] as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.draw(0..9, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}

impl Renderer {
    /// Headless renderer (offscreen). Tries backends in preference
    /// order; software rasterizer guarantees success.
    pub fn new_headless(pref: BackendPreference, width: u32, height: u32) -> Result<Self, String> {
        for kind in pref.try_order() {
            if *kind == BackendKind::Software {
                return Ok(Self {
                    inner: Inner::Software(SoftwareRenderer::new(width, height)),
                    width,
                    height,
                    surface: None,
                    surface_config: None,
                    instance: None,
                    last_offscreen: None,
                });
            }
            if let Some((instance, _adapter, device, queue, caps)) = try_gpu(*kind, None) {
                let gpu = Gpu::new(device, queue, caps, wgpu::TextureFormat::Rgba8UnormSrgb);
                return Ok(Self {
                    inner: Inner::Gpu(Box::new(gpu)),
                    width,
                    height,
                    surface: None,
                    surface_config: None,
                    instance: Some(instance),
                    last_offscreen: None,
                });
            }
        }
        Err("no graphics backend available".into())
    }

    /// Window renderer for a winit window. `vsync` picks
    /// Fifo (vsync) vs Immediate present mode when available.
    pub fn new_window(
        pref: BackendPreference,
        window: Arc<winit::window::Window>,
        vsync: bool,
    ) -> Result<Self, String> {
        let size = window.inner_size();
        let (width, height) = (size.width.max(1), size.height.max(1));
        for kind in pref.try_order() {
            if *kind == BackendKind::Software {
                return Ok(Self {
                    inner: Inner::Software(SoftwareRenderer::new(width, height)),
                    width,
                    height,
                    surface: None,
                    surface_config: None,
                    instance: None,
                    last_offscreen: None,
                });
            }
            // Surface must be created from the same instance that
            // picks the adapter, so build instance first here.
            let instance = wgpu::Instance::new(
                wgpu::InstanceDescriptor {
                    backends: backends_for(*kind),
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                }
                .with_display_handle(Box::new(window.clone())),
            );
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let adapter = match pollster::block_on(instance.request_adapter(
                &wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                    ..Default::default()
                },
            )) {
                Ok(a) => a,
                Err(_) => continue,
            };
            let info = adapter.get_info();
            let device_type = format!("{:?}", info.device_type);
            let caps = Capabilities {
                backend: *kind,
                adapter_name: info.name.clone(),
                hardware_accelerated: !is_software_adapter(&info.name, &device_type),
                device_type,
                max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
            };
            let (device, queue) = match pollster::block_on(
                adapter.request_device(&wgpu::DeviceDescriptor::default()),
            ) {
                Ok(dq) => dq,
                Err(_) => continue,
            };
            let surface_caps = surface.get_capabilities(&adapter);
            let format = surface_caps
                .formats
                .iter()
                .copied()
                .find(|f| f.is_srgb())
                .unwrap_or(surface_caps.formats[0]);
            let present_mode = if vsync {
                wgpu::PresentMode::Fifo
            } else if surface_caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
                wgpu::PresentMode::Immediate
            } else {
                wgpu::PresentMode::Fifo
            };
            let config = wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                color_space: wgpu::SurfaceColorSpace::Auto,
                width,
                height,
                present_mode,
                alpha_mode: surface_caps.alpha_modes[0],
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
            };
            surface.configure(&device, &config);
            let gpu = Gpu::new(device, queue, caps, format);
            return Ok(Self {
                inner: Inner::Gpu(Box::new(gpu)),
                width,
                height,
                surface: Some(surface),
                surface_config: Some(config),
                instance: Some(instance),
                last_offscreen: None,
            });
        }
        Err("no graphics backend available".into())
    }

    pub fn capabilities(&self) -> Capabilities {
        match &self.inner {
            Inner::Gpu(g) => g.caps.clone(),
            Inner::Software(_) => Capabilities::software(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        if let (Inner::Gpu(g), Some(surface), Some(config)) =
            (&self.inner, &self.surface, &mut self.surface_config)
        {
            config.width = self.width;
            config.height = self.height;
            surface.configure(&g.device, config);
        }
        if let Inner::Software(sw) = &mut self.inner {
            *sw = SoftwareRenderer::new(self.width, self.height);
        }
    }

    /// Draw one frame. Window mode presents; headless renders
    /// offscreen (read back with [`Renderer::save_png`]).
    pub fn draw(&mut self, scene: &Scene) {
        match &mut self.inner {
            Inner::Software(sw) => sw.draw(scene),
            Inner::Gpu(gpu) => {
                if let Some(surface) = &self.surface {
                    use wgpu::CurrentSurfaceTexture as Cst;
                    match surface.get_current_texture() {
                        Cst::Success(frame) | Cst::Suboptimal(frame) => {
                            let view = frame.texture.create_view(&Default::default());
                            gpu.render_to(&view, scene, self.width, self.height);
                            gpu.queue.present(frame);
                        }
                        Cst::Outdated | Cst::Lost => {
                            if let Some(config) = &self.surface_config {
                                surface.configure(&gpu.device, config);
                            }
                        }
                        _ => {}
                    }
                } else {
                    // Offscreen: render into a fresh texture, keep
                    // pixels for save_png via readback in draw_offscreen.
                    let (w, h) = (self.width, self.height);
                    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: None,
                        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: gpu.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&Default::default());
                    gpu.render_to(&view, scene, w, h);
                    self.last_offscreen = Some(texture);
                }
            }
        }
    }

    /// Save the last drawn frame as PNG (headless mode).
    pub fn save_png(&mut self, path: &std::path::Path) -> Result<(), String> {
        match &mut self.inner {
            Inner::Software(sw) => sw.save_png(path),
            Inner::Gpu(gpu) => {
                let texture = self
                    .last_offscreen
                    .take()
                    .ok_or("draw() before save_png()")?;
                let (w, h) = (self.width, self.height);
                let bytes_per_row = (w * 4 + 255) & !255;
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: (bytes_per_row * h) as u64,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let mut encoder = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(bytes_per_row),
                            rows_per_image: Some(h),
                        },
                    },
                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                );
                gpu.queue.submit([encoder.finish()]);
                let slice = buffer.slice(..);
                let (tx, rx) = std::sync::mpsc::channel();
                slice.map_async(wgpu::MapMode::Read, move |r| {
                    let _ = tx.send(r);
                });
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                rx.recv()
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
                let mut pixels = Vec::with_capacity((w * h * 4) as usize);
                for row in 0..h {
                    let start = (row * bytes_per_row) as usize;
                    pixels.extend_from_slice(&data[start..start + (w * 4) as usize]);
                }
                drop(data);
                buffer.unmap();
                // BGRA surface formats need a channel swap; our
                // offscreen format is RGBA, so this is a no-op guard.
                if gpu.format == wgpu::TextureFormat::Bgra8UnormSrgb
                    || gpu.format == wgpu::TextureFormat::Bgra8Unorm
                {
                    for px in pixels.chunks_exact_mut(4) {
                        px.swap(0, 2);
                    }
                }
                let img = image::RgbaImage::from_raw(w, h, pixels).ok_or("bad readback")?;
                img.save(path).map_err(|e| e.to_string())
            }
        }
    }
}

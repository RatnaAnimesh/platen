//! Draws a product with its artwork, for the screen and for export, through the same code.

use crate::mesh::{Material, Mesh, Panel, Vertex};
use crate::products::{Method, Product};
use crate::sew::live::{Look, SKIN};
use crate::sew::trim::owner;
use bytemuck::{Pod, Zeroable};
use glam::camera::rh::{proj::directx as proj, view::look_to_mat4};
use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3, vec4};
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

mod fine;
mod photo;

/// Stored sRGB so that blending happens in linear light.
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The same bytes as egui expects them.
const COLOR_RAW: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const SHADOW_SIZE: u32 = 2048;
/// Vertical field of view, radians: a long lens, as product photographers use.
pub const FOV: f32 = 0.40;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Globals {
    view_proj: Mat4,
    light_proj: Mat4,
    model: Mat4,
    eye: Vec4,
    light: Vec4,
    fabric: Vec4,
    backdrop: Vec4,
    scale: Vec4,
    fold: Vec4,
    right: Vec4,
    up: Vec4,
    ahead: Vec4,
    /// One lamp of a photograph: its light, with 1 in w, and what comes from there instead where cloth is in the way.
    lamp: Vec4,
    bounce: Vec4,
    /// What the wall and the floor get from all lamps together, and a number that differs from lamp to lamp.
    paper: Vec4,
}

#[derive(Clone, Copy, Default, Pod, Zeroable)]
#[repr(C)]
struct Piece {
    offset: Vec2,
    material: u32,
    stitch: u32,
    tint: Vec4,
    centre: Vec2,
    half: Vec2,
    turn: Vec2,
    method: u32,
    inside: u32,
    area: Vec4,
    accent: Vec4,
}

/// One artwork on one panel, all lengths in pattern centimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Decal {
    pub art: u64,
    pub panel: &'static str,
    pub centre: Vec2,
    pub half: Vec2,
    pub angle: f32,
    pub method: Method,
    pub inside: bool,
    /// Ink outside this rectangle is not printed.
    pub area: (Vec2, Vec2),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    /// cm, in the plane of the screen.
    pub pan: Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Self { yaw: 0.0, pitch: 0.04, zoom: 1.0, pan: Vec2::ZERO }
    }
}

/// The printable rectangle, and the selected artwork's outline, drawn on the cloth.
#[derive(Clone, Debug, PartialEq)]
pub struct Guides {
    pub panel: &'static str,
    pub area: (Vec2, Vec2),
    pub inside: bool,
    pub selected: Option<(Vec2, Vec2, f32)>,
    /// Being dragged: show the centre line once it has snapped to it.
    pub moving: bool,
    pub accent: [u8; 3],
}

#[derive(Clone)]
pub struct Scene {
    pub product: &'static Product,
    pub size: usize,
    pub color: [u8; 3],
    pub heather: bool,
    pub decals: Vec<Decal>,
    pub camera: Camera,
    /// 0 draped, 1 laid flat as its sewing pattern.
    pub unfold: f32,
    /// The panel the unfolded view centres on.
    pub focus: &'static str,
    /// `None` renders on transparency, for compositing elsewhere.
    pub backdrop: Option<[u8; 3]>,
    pub guides: Option<Guides>,
    /// Outline texture for die-cut products.
    pub cut: Option<u64>,
    /// The part of the picture to centre the product in: left, top, right, bottom, 0..1.
    /// The backdrop always fills the whole picture.
    pub window: [f32; 4],
    /// A garment whose pattern is being changed, as it hangs now. It is shown instead of the product.
    pub live: Option<Arc<Look>>,
}

impl Scene {
    /// Whether some of the artwork is printed over the whole garment rather than in a box.
    fn all_over(&self) -> bool {
        self.decals.iter().any(|d| d.method == Method::AllOver)
    }

    fn mesh(&self) -> Arc<Mesh> {
        self.live.as_ref().map_or_else(|| self.product.mesh(), |l| l.mesh.clone())
    }

    /// The space the product takes up.
    fn bounds(&self, mesh: &Mesh) -> (Vec3, Vec3) {
        self.live.as_ref().map_or_else(|| mesh.bounds(), |l| l.frame)
    }

    /// What is being sewn is cut in the size it is shown in.
    fn scale(&self) -> Vec2 {
        if self.live.is_some() { Vec2::ONE } else { self.product.scale(self.size) }
    }

    /// The colour of a panel that does not come in the product's.
    fn tint(&self, n: usize, panel: &str) -> Option<[u8; 3]> {
        self.live.as_ref().map_or_else(|| self.product.tint(panel), |l| l.tints.get(n).copied().flatten())
    }
}

/// A place on a product.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub panel: &'static str,
    /// On the pattern piece, in real centimetres of this garment size.
    pub at: Vec2,
    /// The inside of the cloth, seen through an opening.
    pub inside: bool,
    /// On the surface itself, cm in the size the pattern was cut in.
    pub pos: Vec3,
}

/// The whole picture.
pub const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

impl PartialEq for Scene {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self.product, o.product)
            && (self.size, self.color, self.heather, self.focus, self.backdrop, self.cut)
                == (o.size, o.color, o.heather, o.focus, o.backdrop, o.cut)
            && (self.camera, self.unfold, self.window) == (o.camera, o.unfold, o.window)
            && self.live.as_ref().map(Arc::as_ptr) == o.live.as_ref().map(Arc::as_ptr)
            && self.decals == o.decals
            && self.guides == o.guides
    }
}

/// An image with its mipmaps: RGBA, premultiplied in linear light, stored as sRGB bytes.
#[derive(Clone)]
pub struct Texture {
    pub levels: Vec<(u32, u32, Vec<u8>)>,
}

struct Model {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    /// What this is the model of: a product of one's own keeps its name while it changes.
    product: &'static Product,
    mesh: Arc<Mesh>,
    panels: Vec<Panel>,
    low: Vec3,
    high: Vec3,
}

/// A scene on the graphics card, waiting to be lit.
struct Ready {
    view: View,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    pieces: wgpu::BindGroup,
    bases: Vec<(u32, std::ops::Range<u32>)>,
    inks: Vec<(u32, std::ops::Range<u32>, wgpu::BindGroup)>,
    guides: Option<(u32, std::ops::Range<u32>)>,
    cut: wgpu::BindGroup,
    wall: bool,
}

struct Target<'a> {
    view: &'a wgpu::TextureView,
    resolve: Option<&'a wgpu::TextureView>,
    depth: &'a wgpu::TextureView,
}

/// Somewhere to draw. Kept between frames so nothing is reallocated while you work.
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    texture: wgpu::Texture,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Canvas {
    /// The view to hand to egui.
    pub fn view(&self) -> wgpu::TextureView {
        self.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(COLOR_RAW), ..Default::default() })
    }
}

struct Pipes {
    shadow: wgpu::RenderPipeline,
    cloth: wgpu::RenderPipeline,
    ink: wgpu::RenderPipeline,
    guide: wgpu::RenderPipeline,
    wall: wgpu::RenderPipeline,
}

impl Pipes {
    fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        [globals, shadow_only, piece, art]: [&wgpu::BindGroupLayout; 4],
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> Self {
        let attributes =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32x2];
        let mesh_buffer = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        struct Kind<'a> {
            first: &'a wgpu::BindGroupLayout,
            vertex: &'a str,
            fragment: &'a str,
            color: Option<Option<wgpu::BlendState>>,
            depth_write: bool,
            compare: wgpu::CompareFunction,
            mesh: bool,
            cover: bool,
        }
        let pipe = |k: Kind| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(k.first), Some(piece), Some(art)],
                immediate_size: 0,
            });
            let targets: Vec<_> = k
                .color
                .map(|blend| Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL }))
                .into_iter()
                .collect();
            let buffers = if k.mesh { vec![Some(mesh_buffer.clone())] } else { vec![] };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(k.fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(k.vertex),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(k.depth_write),
                    depth_compare: Some(k.compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: if k.color.is_some() { samples } else { 1 },
                    mask: !0,
                    alpha_to_coverage_enabled: k.cover,
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(k.fragment),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction as C;
        let over = Some(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING));
        let on_cloth = |fragment| Kind {
            first: globals,
            vertex: "vs",
            fragment,
            color: over,
            depth_write: false,
            compare: C::LessEqual,
            mesh: true,
            cover: false,
        };
        // Compiling shaders is most of the very first start, so do it all at once.
        use rayon::join;
        let shadow = Kind {
            first: shadow_only,
            vertex: "vs_shadow",
            fragment: "fs_shadow",
            color: None,
            depth_write: true,
            compare: C::Less,
            mesh: true,
            cover: false,
        };
        let cloth =
            Kind { color: Some(None), depth_write: true, compare: C::Less, cover: samples > 1, ..on_cloth("fs_cloth") };
        let wall = Kind { vertex: "vs_wall", color: Some(None), mesh: false, ..on_cloth("fs_wall") };
        let ((cloth, ink), (shadow, (guide, wall))) = join(
            || join(|| pipe(cloth), || pipe(on_cloth("fs_ink"))),
            || join(|| pipe(shadow), || join(|| pipe(on_cloth("fs_guides")), || pipe(wall))),
        );
        Self { shadow, cloth, ink, guide, wall }
    }
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    globals_layout: wgpu::BindGroupLayout,
    piece_layout: wgpu::BindGroupLayout,
    art_layout: wgpu::BindGroupLayout,
    shadow_layout: wgpu::BindGroupLayout,
    shader: wgpu::ShaderModule,
    pipes: Pipes,
    /// The same for photographs, once one has been taken. `Err` where the graphics card cannot.
    photo: Option<Result<photo::Camera, String>>,
    shadow_view: wgpu::TextureView,
    compare: wgpu::Sampler,
    nearest: wgpu::Sampler,
    art_sampler: wgpu::Sampler,
    blank: wgpu::BindGroup,
    art: HashMap<u64, wgpu::BindGroup>,
    /// By product, and whether it is the finer one for photographs.
    models: HashMap<(&'static str, bool), Model>,
}

pub fn to_linear(c: [u8; 3]) -> Vec3 {
    Vec3::from(c.map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    }))
}

/// How a panel's edge distances are drawn.
fn stitch(name: &str, material: Material) -> u32 {
    match (name, material) {
        ("visor", _) => 2,
        ("sticker", _) => 3,
        ("pocket", _) => 4,
        (_, Material::Jersey | Material::Fleece | Material::Canvas) => 1,
        _ => 0,
    }
}

fn entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None }
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        use wgpu::{BindingType as B, ShaderStages as S};
        let shader = device.create_shader_module(wgpu::include_wgsl!("cloth.wgsl"));
        let uniform = |dynamic| B::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
        };
        let depth_texture = B::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let globals_layout = layout(&[
            entry(0, S::VERTEX_FRAGMENT, uniform(false)),
            entry(1, S::FRAGMENT, depth_texture),
            entry(2, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::Comparison)),
            entry(3, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::NonFiltering)),
        ]);
        // While the shadow map is being drawn it cannot also be bound, so that pass sees less.
        let shadow_layout = layout(&[entry(0, S::VERTEX_FRAGMENT, uniform(false))]);
        let piece_layout = layout(&[entry(0, S::VERTEX_FRAGMENT, uniform(true))]);
        let art_layout = layout(&[
            entry(
                0,
                S::FRAGMENT,
                B::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(1, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::Filtering)),
        ]);

        let layouts = [&globals_layout, &shadow_layout, &piece_layout, &art_layout];
        let pipes = Pipes::new(device, &shader, layouts, COLOR, SAMPLES);
        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow"),
                size: wgpu::Extent3d { width: SHADOW_SIZE, height: SHADOW_SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let linear = wgpu::FilterMode::Linear;
        let compare = device.create_sampler(&wgpu::SamplerDescriptor {
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: linear,
            min_filter: linear,
            ..Default::default()
        });
        let nearest = device.create_sampler(&Default::default());
        let art_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: linear,
            min_filter: linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            // Mesa's software renderer scatters stray pixels when asked for this, and is slow at it.
            anisotropy_clamp: if device.adapter_info().device_type == wgpu::DeviceType::Cpu { 1 } else { 8 },
            ..Default::default()
        });
        let blank =
            bind_texture(device, queue, &art_layout, &art_sampler, &Texture { levels: vec![(1, 1, vec![0; 4])] });
        Self {
            device: device.clone(),
            queue: queue.clone(),
            globals_layout,
            piece_layout,
            art_layout,
            shadow_layout,
            shader,
            pipes,
            photo: None,
            shadow_view,
            compare,
            nearest,
            art_sampler,
            blank,
            art: HashMap::new(),
            models: HashMap::new(),
        }
    }

    /// A renderer with no window, for exports from the command line and for tests.
    pub fn headless() -> Result<Self, String> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    ..Default::default()
                })
                .await
                .map_err(|e| format!("no usable graphics adapter: {e}"))?;
            let (device, queue) = adapter
                .request_device(&device_descriptor(&adapter))
                .await
                .map_err(|e| format!("the graphics adapter refused to start: {e}"))?;
            Ok(Self::new(&device, &queue))
        })
    }

    /// Whether there is a graphics card at all, or the processor stands in for one. A photograph would take minutes then.
    pub fn is_quick(&self) -> bool {
        self.device.adapter_info().device_type != wgpu::DeviceType::Cpu
    }

    pub fn max_texture(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    pub fn has_art(&self, key: u64) -> bool {
        self.art.contains_key(&key)
    }

    pub fn set_art(&mut self, key: u64, texture: &Texture) {
        let bound = bind_texture(&self.device, &self.queue, &self.art_layout, &self.art_sampler, texture);
        self.art.insert(key, bound);
    }

    pub fn keep_art(&mut self, keep: impl Fn(u64) -> bool) {
        self.art.retain(|k, _| keep(*k));
    }

    pub fn canvas(&self, width: u32, height: u32) -> Canvas {
        self.canvas_beside(width, height, None)
    }

    /// A canvas that shares its working memory with another of the same size. Only finished
    /// pictures are kept, so a page of thumbnails costs little more than one.
    pub fn canvas_beside(&self, width: u32, height: u32, other: Option<&Canvas>) -> Canvas {
        let (width, height) = (width.clamp(1, self.max_texture()), height.clamp(1, self.max_texture()));
        let make = |format, sample_count, usage, view_formats: &[_]| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("canvas"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats,
            })
        };
        use wgpu::TextureUsages as U;
        // Never read back, so a tile-based GPU need not store them at all.
        let scratch = |format| {
            make(format, SAMPLES, U::RENDER_ATTACHMENT | U::TRANSIENT_ATTACHMENT, &[]).create_view(&Default::default())
        };
        let (msaa, depth) = match other.filter(|o| (o.width, o.height) == (width, height)) {
            Some(o) => (o.msaa.clone(), o.depth.clone()),
            None => (scratch(COLOR), scratch(DEPTH)),
        };
        let texture = make(COLOR, 1, U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC, &[COLOR_RAW]);
        Canvas { width, height, texture, msaa, depth }
    }

    /// Put what the scene shows on the graphics card, and say what it is called there.
    fn load(&mut self, scene: &Scene, fine: bool) -> (&'static str, bool) {
        let product = scene.product;
        let id = (if scene.live.is_some() { "on the body" } else { product.id }, fine);
        let same = |m: &Model| match &scene.live {
            Some(l) => Arc::ptr_eq(&m.mesh, &l.mesh),
            None => std::ptr::eq(m.product, product),
        };
        if self.models.get(&id).is_some_and(same) {
            return id;
        }
        let mesh = scene.mesh();
        let (low, high) = scene.bounds(&mesh);
        let buffer = |contents, usage| {
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents, usage })
        };
        let finer = fine.then(|| fine::finer(&mesh));
        let shown = finer.as_ref().unwrap_or(&mesh);
        let model = Model {
            vertices: buffer(bytemuck::cast_slice(&shown.vertices), wgpu::BufferUsages::VERTEX),
            indices: buffer(bytemuck::cast_slice(&shown.indices), wgpu::BufferUsages::INDEX),
            product,
            panels: shown.panels.clone(),
            mesh,
            low,
            high,
        };
        self.models.insert(id, model);
        id
    }

    pub fn draw(&mut self, canvas: &Canvas, scene: &Scene) {
        let ready = self.prepare(scene, canvas.width as f32 / canvas.height as f32, false);
        let globals = ready.view.globals(scene, vec3(-0.50, 0.80, 0.95).normalize());
        let picture = canvas.texture.create_view(&Default::default());
        let to = Target { view: &canvas.msaa, resolve: Some(&picture), depth: &canvas.depth };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.passes(&mut encoder, &self.pipes, &ready, &globals, to);
        self.queue.submit([encoder.finish()]);
    }

    /// Everything about a scene that stays the same however it is lit.
    fn prepare(&mut self, scene: &Scene, aspect: f32, fine: bool) -> Ready {
        let id = self.load(scene, fine);
        let model = &self.models[&id];
        let panels = &model.panels;
        let view = View::new(scene, panels, (model.low, model.high), aspect);

        // Uniforms for every draw, spaced as dynamic offsets need.
        let stride = self
            .device
            .limits()
            .min_uniform_buffer_offset_alignment
            .max(size_of::<Piece>() as u32)
            .next_multiple_of(256);
        let mut pieces: Vec<u8> = vec![];
        let mut add = |p: Piece| {
            let offset = pieces.len() as u32;
            pieces.extend_from_slice(bytemuck::bytes_of(&p));
            pieces.resize((offset + stride) as usize, 0);
            offset
        };
        let all = scene.all_over();
        let size = scene.scale();
        let heat = scene.live.as_ref().is_some_and(|l| l.heat);
        let plain = |n: usize, p: &Panel| {
            let tint = scene.tint(n, p.name);
            Piece {
                offset: p.flat,
                material: p.material as u32,
                stitch: if heat && p.name != SKIN { 5 } else { stitch(p.name, p.material) },
                tint: to_linear(tint.unwrap_or_default()).extend(if tint.is_some() { 1.0 } else { 0.0 }),
                // Laid flat, one piece is worked on and its neighbours step back.
                accent: Vec4::new(0.0, 0.0, 0.0, if all || p.name == scene.focus { 0.0 } else { scene.unfold * 0.8 }),
                area: Vec4::new(p.uv_min.x * size.x, p.uv_min.y * size.y, p.uv_max.x * size.x, p.uv_max.y * size.y),
                ..Default::default()
            }
        };
        let bases: Vec<(u32, std::ops::Range<u32>)> =
            panels.iter().enumerate().map(|(n, p)| (add(plain(n, p)), p.indices.clone())).collect();
        let mut inks = vec![];
        for d in &scene.decals {
            let Some((n, p)) = panels.iter().enumerate().find(|p| p.1.name == d.panel).filter(|_| !heat) else {
                continue;
            };
            let Some(art) = self.art.get(&d.art) else {
                continue;
            };
            let offset = add(Piece {
                centre: d.centre,
                half: d.half,
                turn: Vec2::new(d.angle.cos(), d.angle.sin()),
                method: match d.method {
                    Method::Dtg | Method::AllOver => 0,
                    Method::Dtf => 1,
                    Method::Screen => 2,
                    Method::Embroidery => 3,
                    Method::Print => 4,
                },
                inside: d.inside.into(),
                area: Vec4::new(d.area.0.x, d.area.0.y, d.area.1.x, d.area.1.y),
                ..plain(n, p)
            });
            inks.push((offset, p.indices.clone(), art.clone()));
        }
        let guides = scene.guides.as_ref().and_then(|g| {
            let (n, p) = panels.iter().enumerate().find(|p| p.1.name == g.panel)?;
            let (centre, half, angle) = g.selected.unwrap_or_default();
            let accent = to_linear(g.accent).extend(if g.selected.is_none() {
                0.0
            } else if g.moving {
                2.0
            } else {
                1.0
            });
            let offset = add(Piece {
                centre,
                half,
                turn: Vec2::new(angle.cos(), angle.sin()),
                inside: g.inside.into(),
                area: Vec4::new(g.area.0.x, g.area.0.y, g.area.1.x, g.area.1.y),
                accent,
                ..plain(n, p)
            });
            Some((offset, p.indices.clone()))
        });
        let pieces = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &pieces,
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let piece_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.piece_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &pieces,
                    offset: 0,
                    size: wgpu::BufferSize::new(size_of::<Piece>() as u64),
                }),
            }],
        });
        Ready {
            view,
            vertices: model.vertices.clone(),
            indices: model.indices.clone(),
            pieces: piece_group,
            bases,
            inks,
            guides,
            cut: scene.cut.and_then(|k| self.art.get(&k)).unwrap_or(&self.blank).clone(),
            wall: scene.backdrop.is_some(),
        }
    }

    /// Draw it once, lit as `globals` says.
    fn passes(&self, encoder: &mut wgpu::CommandEncoder, pipes: &Pipes, ready: &Ready, globals: &Globals, to: Target) {
        let globals = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(globals),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = |layout, entries: &[wgpu::BindGroupEntry]| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries })
        };
        let at = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let shadow_group = bind(&self.shadow_layout, &[at(0, globals.as_entire_binding())]);
        let globals_group = bind(
            &self.globals_layout,
            &[
                at(0, globals.as_entire_binding()),
                at(1, wgpu::BindingResource::TextureView(&self.shadow_view)),
                at(2, wgpu::BindingResource::Sampler(&self.compare)),
                at(3, wgpu::BindingResource::Sampler(&self.nearest)),
            ],
        );

        let depth_to = |view, store| {
            Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }),
                stencil_ops: None,
            })
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                depth_stencil_attachment: depth_to(&self.shadow_view, wgpu::StoreOp::Store),
                ..Default::default()
            });
            pass.set_pipeline(&pipes.shadow);
            pass.set_bind_group(0, &shadow_group, &[]);
            pass.set_bind_group(2, &ready.cut, &[]);
            pass.set_vertex_buffer(0, ready.vertices.slice(..));
            pass.set_index_buffer(ready.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (offset, range) in &ready.bases {
                pass.set_bind_group(1, &ready.pieces, &[*offset]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("product"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: to.view,
                    depth_slice: None,
                    resolve_target: to.resolve,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: if to.resolve.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                    },
                })],
                depth_stencil_attachment: depth_to(to.depth, wgpu::StoreOp::Discard),
                ..Default::default()
            });
            pass.set_bind_group(0, &globals_group, &[]);
            pass.set_vertex_buffer(0, ready.vertices.slice(..));
            pass.set_index_buffer(ready.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_bind_group(2, &ready.cut, &[]);
            if ready.wall {
                pass.set_bind_group(1, &ready.pieces, &[0]);
                pass.set_pipeline(&pipes.wall);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&pipes.cloth);
            for (offset, range) in &ready.bases {
                pass.set_bind_group(1, &ready.pieces, &[*offset]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
            pass.set_pipeline(&pipes.ink);
            for (offset, range, art) in &ready.inks {
                pass.set_bind_group(1, &ready.pieces, &[*offset]);
                pass.set_bind_group(2, art, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
            if let Some((offset, range)) = &ready.guides {
                pass.set_pipeline(&pipes.guide);
                pass.set_bind_group(1, &ready.pieces, &[*offset]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
    }

    /// Render to an ordinary image, at any size the graphics card allows.
    pub fn image(&mut self, scene: &Scene, width: u32, height: u32) -> Result<image::RgbaImage, String> {
        let canvas = self.canvas(width, height);
        self.draw(&canvas, scene);
        let mut out = self.read(&canvas.texture, 4, 0..canvas.height)?;
        if scene.backdrop.is_none() {
            crate::art::unpremultiply(&mut out);
        }
        Ok(image::RgbaImage::from_raw(canvas.width, canvas.height, out).expect("as large as the canvas"))
    }

    /// Bring some rows of a picture back from the graphics card, `each` bytes a pixel.
    fn read(&self, texture: &wgpu::Texture, each: u32, rows: std::ops::Range<u32>) -> Result<Vec<u8>, String> {
        let size = wgpu::Extent3d { height: rows.len() as u32, ..texture.size() };
        let row = (size.width * each).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(row) * u64::from(size.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x: 0, y: rows.start, z: 0 },
                ..texture.as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            size,
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| drop(tx.send(r)));
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        rx.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let data = buffer.get_mapped_range(..).map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(size.width as usize * size.height as usize * each as usize);
        for line in data.chunks_exact(row as usize) {
            out.extend_from_slice(&line[..(size.width * each) as usize]);
        }
        Ok(out)
    }

    /// What lies under a point of the picture (0..1 from its top left).
    pub fn pick(&self, scene: &Scene, aspect: f32, at: Vec2) -> Option<Hit> {
        let mesh = scene.mesh();
        let view = View::new(scene, &mesh.panels, scene.bounds(&mesh), aspect);
        let (origin, dir) = view.ray(at);
        let scale = scene.scale();
        let back = view.model.inverse();
        let (o, d) = (back.transform_point3(origin), back.transform_vector3(dir));
        if scene.unfold > 0.5 {
            // Laid flat, everything is in the plane z = 0.
            let p = (o - d * (o.z / d.z)).truncate() + view.flat_centre;
            return mesh.panels.iter().find_map(|panel| {
                let uv = p / scale - panel.flat;
                (uv.cmpge(panel.uv_min).all() && uv.cmple(panel.uv_max).all()).then(|| Hit {
                    panel: owner(panel.name),
                    at: uv * scale,
                    inside: false,
                    pos: mesh.at(panel, uv).unwrap_or_default().0,
                })
            });
        }
        let s = vec3(scale.x, scale.y, scale.x);
        let (i, uv, t) = mesh.raycast(o / s, d / s)?;
        let inside = mesh.at(&mesh.panels[i], uv).is_some_and(|(_, n)| n.dot(d) > 0.0);
        Some(Hit { panel: owner(mesh.panels[i].name), at: uv * scale, inside, pos: (o + d * t) / s })
    }

    /// How far back the camera stands at zoom 1, cm. Equalise it to show sizes at one scale.
    pub fn distance(scene: &Scene, aspect: f32) -> f32 {
        let mesh = scene.mesh();
        let v = View::new(scene, &mesh.panels, scene.bounds(&mesh), aspect);
        v.eye.distance(v.axes[0] * scene.camera.pan.x + v.axes[1] * scene.camera.pan.y) * scene.camera.zoom
    }

    /// Where a point of the product gets to when it is pulled to another place in the picture, no nearer and no farther.
    pub fn pull(&self, scene: &Scene, aspect: f32, from: Vec3, at: Vec2) -> Vec3 {
        let mesh = scene.mesh();
        let view = View::new(scene, &mesh.panels, scene.bounds(&mesh), aspect);
        let (origin, dir) = view.ray(at);
        let far = (view.model.transform_point3(from) - origin).dot(view.axes[2]) / dir.dot(view.axes[2]);
        view.model.inverse().transform_point3(origin + dir * far)
    }

    /// Where a point of the product's own space appears in the picture, hidden or not.
    pub fn project(&self, scene: &Scene, aspect: f32, pos: Vec3) -> Vec2 {
        let mesh = scene.mesh();
        let view = View::new(scene, &mesh.panels, scene.bounds(&mesh), aspect);
        let scale = scene.scale();
        let ndc = (view.view_proj * view.model).project_point3(pos * vec3(scale.x, scale.y, scale.x));
        vec2((ndc.x + 1.0) / 2.0, (1.0 - ndc.y) / 2.0)
    }

    /// The reverse of `pick`: where a point of a panel appears in the picture, if it faces us.
    pub fn locate(&self, scene: &Scene, aspect: f32, panel: &str, at: Vec2) -> Option<Vec2> {
        let mesh = scene.mesh();
        let view = View::new(scene, &mesh.panels, scene.bounds(&mesh), aspect);
        let scale = scene.scale();
        let p = mesh.panel(panel)?;
        let world = if scene.unfold > 0.5 {
            (at + p.flat * scale - view.flat_centre).extend(0.0)
        } else {
            let (pos, normal) = mesh.at(p, at / scale)?;
            let world = view.model.transform_point3(pos * vec3(scale.x, scale.y, scale.x));
            if view.model.transform_vector3(normal).dot(view.eye - world) <= 0.0 {
                return None;
            }
            world
        };
        let ndc = view.view_proj.project_point3(world);
        Some(vec2((ndc.x + 1.0) / 2.0, (1.0 - ndc.y) / 2.0))
    }
}

/// Device settings shared by the window and headless use.
pub fn device_descriptor(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("platen"),
        required_limits: wgpu::Limits {
            // As large as the card goes, so mockups export at print resolution.
            max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
            ..wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits())
        },
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    }
}

fn bind_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    t: &Texture,
) -> wgpu::BindGroup {
    let (width, height, _) = t.levels[0];
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("artwork"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: t.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (w, h, data)) in t.levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
            wgpu::Extent3d { width: *w, height: *h, depth_or_array_layers: 1 },
        );
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
            },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

/// Camera and light for one frame, shared by drawing and picking so they cannot disagree.
struct View {
    view_proj: Mat4,
    model: Mat4,
    eye: Vec3,
    axes: [Vec3; 3],
    /// Where the middle of the picture looks, and how far its edges reach to either side.
    ahead: Vec3,
    extent: Vec2,
    radius: f32,
    low: Vec3,
    flat_centre: Vec2,
}

impl View {
    fn new(scene: &Scene, panels: &[Panel], (low, high): (Vec3, Vec3), aspect: f32) -> Self {
        let [x0, y0, x1, y1] = scene.window;
        let (part, off) = (Vec2::new(x1 - x0, y1 - y0), Vec2::new(x0 + x1 - 1.0, 1.0 - y0 - y1));
        let aspect = aspect * part.x / part.y;
        let s = scene.scale();
        let (low, high) = (low * vec3(s.x, s.y, s.x), high * vec3(s.x, s.y, s.x));
        let t = scene.unfold;
        let focus = panels.iter().find(|p| p.name == scene.focus).unwrap_or(&panels[0]);
        let all = scene.all_over();
        let (lo, hi) = panels
            .iter()
            .filter(|p| all || std::ptr::eq(*p, focus))
            .fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(p.flat + p.uv_min), b.max(p.flat + p.uv_max)));
        let (flat_centre, flat_half) = ((lo + hi) / 2.0 * s, (hi - lo) / 2.0 * s * 1.06);

        // Frame the widest the product gets as it turns, so it never jumps or clips.
        let tan = (FOV / 2.0).tan();
        let wide = high.x.abs().max(low.x.abs()).max(high.z.abs());
        let fit = |half: Vec2| (half.y / tan).max(half.x / (tan * aspect)) * 1.12;
        let draped = fit(Vec2::new(wide, (high.y - low.y) / 2.0)) + high.z.max(0.0);
        let distance = (draped + (fit(flat_half) - draped) * t) / scene.camera.zoom;

        let pitch = scene.camera.pitch * (1.0 - t);
        let turn = glam::Quat::from_rotation_x(-pitch);
        let axes = [turn * Vec3::X, turn * Vec3::Y, turn * Vec3::NEG_Z];
        let target = axes[0] * scene.camera.pan.x + axes[1] * scene.camera.pan.y;
        let eye = target - axes[2] * distance;
        let radius = low.abs().max(high.abs()).length();
        let near = (distance - radius * 3.0).max(1.0);
        let lens = proj::perspective(FOV, aspect, near, distance + radius * 6.0);
        let place = Mat4::from_cols(Vec4::X * part.x, Vec4::Y * part.y, Vec4::Z, vec4(off.x, off.y, 0.0, 1.0));
        let extent = Vec2::new(tan * aspect, tan) / part;
        Self {
            view_proj: place * lens * look_to_mat4(eye, axes[2], axes[1]),
            model: Mat4::from_rotation_y(scene.camera.yaw * (1.0 - t)),
            eye,
            axes,
            ahead: axes[2] - axes[0] * off.x * extent.x - axes[1] * off.y * extent.y,
            extent,
            radius,
            low,
            flat_centre,
        }
    }

    fn ray(&self, at: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0) * self.extent;
        (self.eye, (self.ahead + self.axes[0] * ndc.x + self.axes[1] * ndc.y).normalize())
    }

    fn globals(&self, scene: &Scene, light: Vec3) -> Globals {
        // Whoever wears it is larger than it, has a shadow too, and stands on the floor.
        let (reach, floor) = scene.live.as_ref().map_or((0.0, self.low.y), |l| {
            let (low, high) = l.mesh.bounds();
            (low.abs().max(high.abs()).length(), low.y.min(self.low.y))
        });
        let r = self.radius.max(reach) * 1.05;
        let light_view = look_to_mat4(light * r * 2.0, -light, light.any_orthonormal_vector());
        let light_proj = proj::orthographic(-r, r, -r, r, 0.0, r * 4.0) * light_view;
        let s = scene.scale();
        Globals {
            view_proj: self.view_proj,
            light_proj,
            model: self.model,
            eye: self.eye.extend(1.0),
            light: light.extend(1.0 / SHADOW_SIZE as f32),
            fabric: to_linear(scene.color).extend(if scene.heather { 1.0 } else { 0.0 }),
            backdrop: to_linear(scene.backdrop.unwrap_or_default()).extend(self.radius * 0.42 + 2.0),
            scale: Vec4::new(s.x, s.y, self.flat_centre.x, self.flat_centre.y),
            fold: Vec4::new(scene.unfold, 0.085, floor - 0.05, 0.0),
            right: self.axes[0].extend(self.extent.x),
            up: self.axes[1].extend(self.extent.y),
            ahead: self.ahead.extend(0.0),
            lamp: Vec4::ZERO,
            bounce: Vec4::ZERO,
            paper: Vec4::ZERO,
        }
    }
}

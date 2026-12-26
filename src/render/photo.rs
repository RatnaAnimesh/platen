//! Photographs: the same scene lit by a few hundred lamps, one after the other, and all of it added up.
//!
//! A studio has no point lights. Its softbox, walls and floor all give light, and every fold is in the way of
//! some of it. Each lamp here is a small part of that room and casts a sharp shadow of its own; together
//! they are soft where the room is wide and dark where little of it can be seen.

use super::{DEPTH, Globals, Pipes, Renderer, Scene, Target, to_linear};
use crate::art::encode;
use glam::{Mat4, Vec2, Vec3, Vec4, vec2, vec3};
use rayon::prelude::*;

const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const SUM: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// How many lamps at best and at least, and how many pixels all together may light before there are fewer.
const LAMPS: (f32, f32) = (256.0, 96.0);
const WORK: f32 = 1.1e9;

/// What it takes to photograph anything, made the first time.
pub struct Camera {
    pipes: Pipes,
    add: wgpu::RenderPipeline,
    add_layout: wgpu::BindGroupLayout,
}

struct Lamp {
    way: Vec3,
    light: Vec3,
    /// Light from there when cloth is in the way: what the cloth itself throws back, before it takes its colour.
    bounce: f32,
}

/// Evenly spread over a disc, and over a ball.
fn spread(i: usize, n: usize) -> (f32, f32) {
    ((i as f32 + 0.5) / n as f32, i as f32 * 2.399_963)
}

/// All lamps, and how much light paper gets from them: a wall, a floor, and where the one bends into the other.
fn lamps(paper: Vec3, all: f32) -> (Vec<Lamp>, Vec3) {
    // Some for the softbox, whose shadows are the ones to notice, and some for the room.
    let softbox = (all * 0.44) as usize;
    let room = all as usize - softbox;
    let mut out = vec![];
    let middle = vec3(-0.80, 0.70, 0.62).normalize();
    let (across, up) = middle.any_orthonormal_pair();
    for i in 0..softbox {
        let (r, a) = spread(i, softbox);
        let at = Vec2::from_angle(a) * r.sqrt() * 0.40;
        let way = (middle + across * at.x + up * at.y).normalize();
        out.push(Lamp { way, light: Vec3::splat(1.25 * all / softbox as f32), bounce: 0.0 });
    }
    for i in 0..room {
        let (h, a) = spread(i, room);
        let y = 1.0 - 2.0 * h;
        let flat = Vec2::from_angle(a) * (1.0 - y * y).sqrt();
        let way = vec3(flat.x, y, flat.y);
        // The paper behind and below is lit too and lends its colour. In front is a dim room with a pale ceiling.
        let sheet = paper * if y < -0.15 { 0.42 } else { 0.55 };
        let ahead = Vec3::splat(0.20 + 0.30 * y.max(0.0) + 0.10 * way.x.max(0.0));
        let front = ((way.z + 0.25) / 0.5).clamp(0.0, 1.0) * ((y + 0.35) / 0.3).clamp(0.0, 1.0);
        let each = 4.0 * all / room as f32;
        out.push(Lamp { way, light: sheet.lerp(ahead, front) * each, bounce: 0.42 * each });
    }
    let gets = |out: &[Lamp], n: Vec3| {
        out.iter().map(|l| l.light * l.way.dot(n).max(0.0)).sum::<Vec3>().element_sum() / 3.0 / all
    };
    // Cloth that faces the camera is nearly as bright as its colour says: white needs room for its folds.
    let exposure = 0.82 / gets(&out, Vec3::Z);
    out.iter_mut().for_each(|l| l.light *= exposure);
    let paper = [Vec3::Z, vec3(0.0, 1.0, 1.0).normalize(), Vec3::Y].map(|n| gets(&out, n));
    (out, Vec3::from(paper))
}

/// Highlights roll off gently, as on film; everything darker comes through as it is.
fn tone(c: f32) -> f32 {
    const KNEE: f32 = 0.66;
    if c <= KNEE { c } else { 1.0 - (1.0 - KNEE) * (-(c - KNEE) / (1.0 - KNEE)).exp() }
}

impl Renderer {
    /// Not every graphics card can add up light this finely.
    fn load_camera(&self) -> Result<Camera, String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let layouts = [&self.globals_layout, &self.shadow_layout, &self.piece_layout, &self.art_layout];
        let pipes = Pipes::new(&self.device, &self.shader, layouts, LIGHT, 1);
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let add_layout = self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[texture(0), texture(1)],
        });
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("add"),
            source: wgpu::ShaderSource::Wgsl(
                "@group(0) @binding(0) var one: texture_2d<f32>;
                @group(0) @binding(1) var sum: texture_2d<f32>;
                @vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                    return vec4f(vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0, 0.0, 1.0);
                }
                @fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
                    let p = vec2i(at.xy);
                    return textureLoad(sum, p, 0) + textureLoad(one, p, 0);
                }"
                .into(),
            ),
        });
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&add_layout)],
            immediate_size: 0,
        });
        let add = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("add"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(SUM.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        match pollster::block_on(scope.pop()) {
            Some(e) => Err(e.to_string()),
            None => Ok(Camera { pipes, add, add_layout }),
        }
    }

    /// As [`Self::image`], with the light of a real studio. Takes a second or two.
    pub fn photo(&mut self, scene: &Scene, width: u32, height: u32) -> Result<image::RgbaImage, String> {
        if self.photo.is_none() {
            self.photo = Some(self.load_camera());
        }
        let (width, height) = (width.clamp(1, self.max_texture()), height.clamp(1, self.max_texture()));
        let ready = self.prepare(scene, width as f32 / height as f32, true);
        let Some(Ok(camera)) = &self.photo else { return self.image(scene, width, height) };
        use wgpu::TextureUsages as U;
        let make = |format, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("photo"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | U::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        };
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let (one, depth) = (view(&make(LIGHT, U::TEXTURE_BINDING)), view(&make(DEPTH, U::empty())));
        let sums = [0, 1].map(|_| make(SUM, U::TEXTURE_BINDING | U::COPY_SRC));
        let sum_views = [view(&sums[0]), view(&sums[1])];
        let many = (WORK / (width as f32 * height as f32)).clamp(LAMPS.1, LAMPS.0).round();
        let (lamps, sheet) = lamps(to_linear(scene.backdrop.unwrap_or([200; 3])), many);
        for (i, lamp) in lamps.iter().enumerate() {
            // Each a little to the side, more often near than far: that is all the smoothing of edges there is.
            let aside = |by: f32| {
                let t = (i as f32 * by).fract() * 2.0 - 1.0;
                t.signum() * (1.0 - (1.0 - t.abs()).sqrt()) * 2.0
            };
            let off = vec2(aside(0.754_877_7) / width as f32, aside(0.569_840_3) / height as f32);
            let base = ready.view.globals(scene, lamp.way);
            let globals = Globals {
                view_proj: Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::Z, off.extend(0.0).extend(1.0)) * base.view_proj,
                lamp: lamp.light.extend(1.0),
                // The fewer there are, the wider each of their shadows has to blur to meet the next.
                bounce: (to_linear(scene.color) * lamp.bounce).extend((LAMPS.0 / many).sqrt()),
                paper: sheet.extend(i as f32),
                ..base
            };
            let mut encoder = self.device.create_command_encoder(&Default::default());
            let to = Target { view: &one, resolve: None, depth: &depth };
            self.passes(&mut encoder, &camera.pipes, &ready, &globals, to);
            let entry =
                |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &camera.add_layout,
                entries: &[entry(0, &one), entry(1, &sum_views[i % 2])],
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("add"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &sum_views[1 - i % 2],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&camera.add);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
            self.queue.submit([encoder.finish()]);
            if i % 8 == 7 {
                // The window draws with the same card, and should not have to wait for all of them.
                self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
            }
        }
        let (n, paper) = (lamps.len() as f32, scene.backdrop.is_some());
        let mut out = Vec::with_capacity(width as usize * height as usize * 4);
        // A part at a time: all of a large one is more than a graphics card hands over at once.
        for top in (0..height).step_by(256) {
            let sum = self.read(&sums[lamps.len() % 2], 16, top..(top + 256).min(height))?;
            out.par_extend(sum.par_chunks_exact(16).with_min_len(4096).flat_map_iter(|s| {
                let part = |i: usize| f32::from_le_bytes(s[i * 4..][..4].try_into().expect("four bytes")) / n;
                let a = part(3);
                let colour = [0, 1, 2].map(|i| {
                    let c = part(i);
                    // Paper has nothing to roll off: white stays white. So where it shows, only the cloth's share does.
                    encode(if paper { c + (tone(c) - c) * a } else { tone(c / a.max(1e-4)) * a })
                });
                [colour[0], colour[1], colour[2], if paper { 255 } else { (a * 255.0).round() as u8 }]
            }));
        }
        if !paper {
            crate::art::unpremultiply(&mut out);
        }
        Ok(image::RgbaImage::from_raw(width, height, out).expect("sized above"))
    }
}

//! Draws a scene (scene.rs) with wgpu: lit from above the eye, with normal maps, skinned to the pose it is given, and a ped's hair as
//! strips that face the eye. It goes into a texture of its own with a depth buffer (egui's pass has none), four samples a pixel, which is
//! then copied into the window, as the map does.

use crate::scene::{Follows, Part, Scene, Shown, Vertex, View, M4};
use eframe::egui;
use eframe::egui_wgpu::{self, wgpu, wgpu::util::DeviceExt};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SHADER: &str = r#"
struct Frame { vp: mat4x4<f32>, eye: vec3<f32>, pixel: f32, sun: vec3<f32>, pad: f32 }
struct Part { colour: vec4<f32>, hair: f32, solid: f32, whole: f32, bump: f32 }
@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(1) var bones: texture_2d<f32>;
@group(1) @binding(0) var<uniform> d: Part;
@group(2) @binding(0) var tex: texture_2d<f32>;
@group(2) @binding(1) var bump: texture_2d<f32>;
@group(2) @binding(2) var smp: sampler;

struct P {
    @builtin(position) p: vec4<f32>,
    @location(0) w: vec3<f32>,
    @location(1) out_of: vec3<f32>,
    @location(2) right: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) part: f32,
}

fn place(pos: vec3<f32>, uv: vec2<f32>, normal: vec3<f32>, right: vec4<f32>) -> P {
    var o: P;
    o.w = pos;
    o.out_of = normal;
    o.right = right;
    o.uv = uv;
    o.part = 1.0;
    o.p = f.vp * vec4(pos, 1.0);
    if (d.hair > 0.0) {
        // as the game draws it: a hair faces the eye, and is as many times wider as it stands for others that aren't drawn. One thinner than
        // a pixel gets as wide as a pixel, and covers as much less of it: it would be a few dots
        let mid = pos - right.xyz;
        let over = cross(cross(normal, right.xyz), f.eye - mid);
        let wide = length(right.xyz) * d.hair;
        let least = 0.5 * f.pixel * o.p.w;
        if (dot(over, over) > 0.0) {
            if (d.solid == 0.0) { o.part = min(wide / least, 1.0); }
            o.w = mid + normalize(over) * max(wide, least);
            o.p = f.vp * vec4(o.w, 1.0);
        }
    }
    return o;
}

@vertex fn still(@location(0) pos: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) normal: vec3<f32>, @location(3) right: vec4<f32>) -> P {
    return place(pos, uv, normal, right);
}

// a bone's matrix is four texels in a row, 256 bones a line
fn bone(j: u32) -> mat4x4<f32> {
    let at = vec2<i32>(i32((j & 255u) * 4u), i32(j >> 8u));
    return mat4x4(textureLoad(bones, at, 0), textureLoad(bones, at + vec2(1, 0), 0), textureLoad(bones, at + vec2(2, 0), 0), textureLoad(bones, at + vec2(3, 0), 0));
}

@vertex fn moving(@location(0) pos: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) normal: vec3<f32>, @location(3) right: vec4<f32>,
    @location(4) j0: vec4<u32>, @location(5) j1: vec4<u32>, @location(6) w0: vec4<f32>, @location(7) w1: vec4<f32>) -> P {
    var s = mat4x4<f32>(vec4(0.0), vec4(0.0), vec4(0.0), vec4(0.0));
    var j = array<u32, 8>(j0.x, j0.y, j0.z, j0.w, j1.x, j1.y, j1.z, j1.w);
    var w = array<f32, 8>(w0.x, w0.y, w0.z, w0.w, w1.x, w1.y, w1.z, w1.w);
    for (var k = 0; k < 8; k++) {
        if (w[k] > 0.0) { s = s + bone(j[k]) * w[k]; }
    }
    if (s[3].w <= 0.0) { return place(pos, uv, normal, right); }
    let turn = mat3x3(s[0].xyz, s[1].xyz, s[2].xyz);
    return place((s * vec4(pos, 1.0)).xyz / s[3].w, uv, turn * normal, vec4(turn * right.xyz, right.w));
}

@fragment fn fs(i: P) -> @location(0) vec4<f32> {
    let c = d.colour * textureSample(tex, smp, i.uv);
    let m = textureSample(bump, smp, i.uv).xyz * 2.0 - 1.0;
    // the triangle's own direction, towards the eye. The model's, where it has one, is smooth from a triangle to the next
    var face = normalize(cross(dpdx(i.w), dpdy(i.w)));
    if (dot(face, f.eye - i.w) < 0.0) { face = -face; }
    var n = face;
    if (dot(i.out_of, i.out_of) > 0.0) { n = normalize(i.out_of); }
    let seen = dot(n, face);
    if (d.bump > 0.0) {
        // the normal map's folds and seams: its red goes to its right, its green up
        let x = i.right.xyz - n * dot(n, i.right.xyz);
        if (dot(x, x) > 0.0) {
            let r = normalize(x);
            n = normalize(r * m.x + cross(n, r) * i.right.w * m.y + n * m.z);
        }
    }
    // seen from behind. At a hem the two are only at an angle, and a hair has no other side
    if (seen < -0.5 && d.hair <= 0.0) { n = -n; }
    if (d.whole == 0.0 && c.a < 0.3) { discard; }
    let l = 0.25 + 0.75 * pow(0.5 + 0.5 * dot(n, f.sun), 1.5);
    return vec4(c.rgb * l, i.part);
}
"#;

// the picture into the window: one triangle over the callback's viewport
const BLIT: &str = r#"
@group(0) @binding(0) var tex: texture_2d<f32>;
struct B { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn bv(@builtin(vertex_index) v: u32) -> B {
    let uv = vec2(f32((v << 1u) & 2u), f32(v & 2u));
    var o: B;
    o.p = vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}
@fragment fn bf(i: B) -> @location(0) vec4<f32> {
    let s = vec2<f32>(textureDimensions(tex));
    return textureLoad(tex, vec2<i32>(min(i.uv * s, s - 1.0)), 0);
}
"#;

/// One picture of a scene (uploaded once for each id).
pub struct Draw {
    pub scene: Arc<Scene>,
    pub shown: Vec<Shown>,
    /// what each bone does to a vertex. None: the scene has no animations
    pub bones: Vec<M4>,
    /// the vertices of the parts with shapes, as the shapes have them (`Scene::shaped`)
    pub shaped: Vec<Vertex>,
    pub view: View,
    /// the size in pixels
    pub px: [u32; 2],
    pub bg: [f64; 3],
    /// the window, to show why there is no picture (`Scene::slow`)
    pub window: Option<egui::Context>,
}

/// The scene on the GPU.
struct Loaded {
    id: usize,
    verts: wgpu::Buffer,
    /// what the vertices follow, in a scene with animations
    follows: Option<wgpu::Buffer>,
    idx: wgpu::Buffer,
    /// a `Part` of the shader for each part, STRIDE bytes apart
    parts: wgpu::Buffer,
    parts_bind: wgpu::BindGroup,
    /// each part's picture and normal map
    looks: Vec<wgpu::BindGroup>,
}

/// The texture the scene is drawn into.
struct Target {
    px: [u32; 2],
    /// four samples a pixel, and their depth
    samples: wgpu::TextureView,
    depth: wgpu::TextureView,
    colour: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// What stays on the GPU between pictures.
struct Gpu {
    /// still and solid, still and let through, moving and solid, moving and let through
    draw: [wgpu::RenderPipeline; 4],
    blit: wgpu::RenderPipeline,
    blit_layout: wgpu::BindGroupLayout,
    frame_layout: wgpu::BindGroupLayout,
    part_layout: wgpu::BindGroupLayout,
    look_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uni: wgpu::Buffer,
    loaded: Option<Loaded>,
    target: Option<Target>,
    pieces: Pieces,
}

/// A draw that takes longer than this is stopped. So a scene is drawn in pieces, each after the one before it is done. They
/// start small and grow as long as they are quick. Large triangles on top of each other take the longest, however few bytes
/// they are.
#[derive(Clone, Copy)]
struct Pieces {
    /// indices in the first one
    first: u32,
    /// and at most
    most: u32,
    /// how long all but the last may take
    long: Duration,
}

const PIECES: Pieces = Pieces { first: 3 << 12, most: 3 << 16, long: Duration::from_secs(2) };
impl Pieces {
    /// How many indices come after `size` of them that took `took`: more after a quick piece, fewer after a slow one, always whole triangles.
    fn after(&self, size: u32, took: Duration) -> u32 {
        match took.as_millis() {
            0..10 => (size * 4).min(self.most),
            10..=100 => size,
            _ => (size / 12 * 3).max(3),
        }
    }
}

const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
/// How far apart uniforms with an offset may have to be, at most.
const STRIDE: usize = 256;
/// Texels in a line of the bones' texture: 256 bones.
const LINE: usize = 1024;

fn bytes(f: impl IntoIterator<Item = f32>) -> Vec<u8> {
    f.into_iter().flat_map(f32::to_le_bytes).collect()
}

/// How many bytes a vertex has in the buffers, and what it follows as many again.
const VERTEX: usize = 48;

fn vertices(v: &[Vertex]) -> Vec<u8> {
    bytes(v.iter().flat_map(|&Vertex { pos: p, uv, normal: n, right: r }| [p[0], p[1], p[2], uv[0], uv[1], n[0], n[1], n[2], r[0], r[1], r[2], r[3]]))
}

impl Gpu {
    fn new(device: &wgpu::Device) -> Gpu {
        // the window's format, as the map finds it
        let window = crate::map::WINDOW_FORMAT.get().copied().unwrap_or(if device.adapter_info().backend == wgpu::Backend::Gl { wgpu::TextureFormat::Rgba8Unorm } else { wgpu::TextureFormat::Bgra8Unorm });
        use wgpu::ShaderStages as S;
        let entry = |binding, ty, visibility| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let texture = |filterable| wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let uniform = |has_dynamic_offset, size| wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset, min_binding_size: std::num::NonZeroU64::new(size) };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("scene"), entries });
        let frame_layout = layout(&[entry(0, uniform(false, 96), S::VERTEX_FRAGMENT), entry(1, texture(false), S::VERTEX)]);
        let part_layout = layout(&[entry(0, uniform(true, 32), S::VERTEX_FRAGMENT)]);
        let look_layout = layout(&[entry(0, texture(true), S::FRAGMENT), entry(1, texture(true), S::FRAGMENT), entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), S::FRAGMENT)]);
        let blit_layout = layout(&[entry(0, texture(false), S::FRAGMENT)]);
        let module = |src: &str| device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("scene"), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let pipeline = |module: &wgpu::ShaderModule, groups: &[Option<&wgpu::BindGroupLayout>], vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], depth: Option<wgpu::DepthStencilState>, target: wgpu::ColorTargetState| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: groups, ..Default::default() });
            let multisample = wgpu::MultisampleState { count: if depth.is_some() { SAMPLES } else { 1 }, ..Default::default() };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("scene"),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: Default::default(),
                depth_stencil: depth,
                multisample,
                fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(target)] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let scene = module(SHADER);
        let of_vertex = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x4];
        let of_follows = wgpu::vertex_attr_array![4 => Uint16x4, 5 => Uint16x4, 6 => Float32x4, 7 => Float32x4];
        let draw = [(false, true), (false, false), (true, true), (true, false)].map(|(moving, solid)| {
            let buffers = [
                Some(wgpu::VertexBufferLayout { array_stride: VERTEX as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &of_vertex }),
                Some(wgpu::VertexBufferLayout { array_stride: VERTEX as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &of_follows }),
            ];
            let depth = wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(solid), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: Default::default() };
            let target = wgpu::ColorTargetState { format: COLOUR, blend: (!solid).then_some(wgpu::BlendState::ALPHA_BLENDING), write_mask: Default::default() };
            pipeline(&scene, &[Some(&frame_layout), Some(&part_layout), Some(&look_layout)], if moving { "moving" } else { "still" }, "fs", &buffers[..1 + usize::from(moving)], Some(depth), target)
        });
        let blit = pipeline(&module(BLIT), &[Some(&blit_layout)], "bv", "bf", &[], None, window.into());
        let uni = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 96, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Gpu { draw, blit, blit_layout, frame_layout, part_layout, look_layout, sampler, uni, loaded: None, target: None, pieces: PIECES }
    }

    /// The scene's buffers and pictures (one that could not be read is white).
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, s: &Scene) {
        let max = device.limits().max_texture_dimension_2d;
        let picture = |w: u32, h: u32, levels: &[Vec<u8>]| {
            let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let desc = wgpu::TextureDescriptor { label: Some("scene"), size, mip_level_count: levels.len() as u32, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: COLOUR, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] };
            device.create_texture_with_data(queue, &desc, wgpu::util::TextureDataOrder::LayerMajor, &levels.concat()).create_view(&Default::default())
        };
        let (white, flat) = (picture(1, 1, &[vec![255; 4]]), picture(1, 1, &[vec![128, 128, 255, 255]]));
        let views: Vec<Option<wgpu::TextureView>> = s
            .images
            .iter()
            .map(|im| {
                let im = im.as_ref()?;
                // one the GPU can't hold is drawn from a smaller version
                let k = (0..im.levels.len()).find(|k| im.w >> k <= max && im.h >> k <= max)?;
                Some(picture((im.w >> k).max(1), (im.h >> k).max(1), &im.levels[k..]))
            })
            .collect();
        let view = |i: Option<usize>| i.and_then(|i| views.get(i)).and_then(Option::as_ref);
        let looks = s
            .parts
            .iter()
            .map(|p| {
                let entries = [
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view(p.tex).unwrap_or(&white)) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(view(p.bump).unwrap_or(&flat)) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ];
                device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.look_layout, entries: &entries })
            })
            .collect();
        let buf = |contents: &[u8], usage| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("scene"), contents, usage });
        let verts = vertices(&s.verts);
        let follows: Vec<u8> = s.follows.iter().flat_map(|Follows { bones, weights }| bones.iter().flat_map(|b| b.to_le_bytes()).chain(weights.iter().flat_map(|w| w.to_le_bytes())).collect::<Vec<u8>>()).collect();
        let mut idx = s.idx.clone();
        for p in &s.parts {
            // one with shapes is drawn from its own first vertex on
            if let Some(k) = p.shaped {
                idx[p.start as usize..][..p.count as usize].iter_mut().for_each(|i| *i -= k.first as u32);
            }
        }
        let idx: Vec<u8> = idx.iter().flat_map(|i| i.to_le_bytes()).collect();
        let parts = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (s.parts.len() * STRIDE) as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let one = wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &parts, offset: 0, size: std::num::NonZeroU64::new(32) });
        let parts_bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.part_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: one }] });
        self.loaded = Some(Loaded {
            id: s.id,
            verts: buf(&verts, wgpu::BufferUsages::VERTEX),
            follows: (!follows.is_empty()).then(|| buf(&follows, wgpu::BufferUsages::VERTEX)),
            idx: buf(&idx, wgpu::BufferUsages::INDEX),
            parts,
            parts_bind,
            looks,
        });
    }

    /// Draws the picture into `target`.
    fn picture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, d: &Draw) {
        if self.loaded.as_ref().is_none_or(|m| m.id != d.scene.id) {
            // the last scene's buffers go first
            self.loaded = None;
            self.upload(device, queue, &d.scene);
        }
        if self.target.as_ref().is_none_or(|t| t.px != d.px) {
            let tex = |format, sample_count, usage| {
                let size = wgpu::Extent3d { width: d.px[0], height: d.px[1], depth_or_array_layers: 1 };
                device.create_texture(&wgpu::TextureDescriptor { label: Some("scene"), size, mip_level_count: 1, sample_count, dimension: wgpu::TextureDimension::D2, format, usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[] }).create_view(&Default::default())
            };
            let colour = tex(COLOUR, 1, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.blit_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&colour) }] });
            self.target = Some(Target { px: d.px, samples: tex(COLOUR, SAMPLES, wgpu::TextureUsages::empty()), depth: tex(DEPTH, SAMPLES, wgpu::TextureUsages::empty()), colour, bind });
        }
        let (Some(m), Some(t)) = (&self.loaded, &self.target) else { return };
        let v = &d.view;
        queue.write_buffer(&self.uni, 0, &bytes(v.vp.into_iter().chain(v.from).chain([v.pixel]).chain(v.sun).chain([0.0])));
        for s in &d.shown {
            let p = &d.scene.parts[s.part];
            let flag = |b| f32::from(u8::from(b));
            queue.write_buffer(&m.parts, (s.part * STRIDE) as u64, &bytes(p.colour.into_iter().chain([s.hair, flag(s.solid), flag(p.solid), flag(p.bump.is_some())])));
        }
        // a new texture for each pose: a graphics driver has been seen to draw with one half written over
        let lines = d.bones.len().div_ceil(LINE / 4).max(1);
        let mut bones = bytes(d.bones.iter().flatten().copied());
        bones.resize(lines * LINE * 16, 0);
        let size = wgpu::Extent3d { width: LINE as u32, height: lines as u32, depth_or_array_layers: 1 };
        let desc = wgpu::TextureDescriptor { label: Some("bones"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba32Float, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] };
        let bones = device.create_texture_with_data(queue, &desc, wgpu::util::TextureDataOrder::LayerMajor, &bones).create_view(&Default::default());
        // (and so for the vertices that the shapes move)
        let shaped = (!d.shaped.is_empty()).then(|| device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("shapes"), contents: &vertices(&d.shaped), usage: wgpu::BufferUsages::VERTEX }));
        let frame = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.frame_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: self.uni.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&bones) }],
        });
        // the parts from `at` on, as many indices as `most`, and where the next piece goes on. The first piece starts from the background, and
        // only the last one's samples become the picture
        let piece = |encoder: &mut wgpu::CommandEncoder, at: (usize, u32), most: u32| {
            let mut list = Vec::new();
            let (mut next, mut left) = (at, most);
            while let Some(s) = d.shown.get(next.0).filter(|_| left > 0) {
                let n = (s.count - next.1).min(left);
                list.push((s, next.1, n));
                left -= n;
                next = if next.1 + n == s.count { (next.0 + 1, 0) } else { (next.0, next.1 + n) };
            }
            let (first, last) = (at == (0, 0), next.0 >= d.shown.len());
            let store = if last { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.samples,
                    depth_slice: None,
                    resolve_target: last.then_some(&t.colour),
                    ops: wgpu::Operations { load: if first { wgpu::LoadOp::Clear(wgpu::Color { r: d.bg[0], g: d.bg[1], b: d.bg[2], a: 1.0 }) } else { wgpu::LoadOp::Load }, store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &t.depth, depth_ops: Some(wgpu::Operations { load: if first { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load }, store }), stencil_ops: None }),
                ..Default::default()
            });
            pass.set_bind_group(0, &frame, &[]);
            pass.set_index_buffer(m.idx.slice(..), wgpu::IndexFormat::Uint32);
            for (s, from_index, n) in list {
                let Part { start, shaped: own, .. } = d.scene.parts[s.part];
                let from = |i: usize| (i * VERTEX) as u64..;
                match (own, &shaped) {
                    (Some(k), Some(moved)) => pass.set_vertex_buffer(0, moved.slice(from(k.at))),
                    (Some(k), None) => pass.set_vertex_buffer(0, m.verts.slice(from(k.first))),
                    (None, _) => pass.set_vertex_buffer(0, m.verts.slice(..)),
                }
                if let Some(f) = &m.follows {
                    pass.set_vertex_buffer(1, f.slice(from(own.map_or(0, |k| k.first))));
                }
                pass.set_pipeline(&self.draw[2 * usize::from(m.follows.is_some()) + usize::from(!s.solid)]);
                pass.set_bind_group(1, &m.parts_bind, &[(s.part * STRIDE) as u32]);
                pass.set_bind_group(2, &m.looks[s.part], &[]);
                pass.draw_indexed(start + from_index..start + from_index + n, 0, 0..1);
            }
            (!last).then_some(next)
        };
        let Pieces { first, long, .. } = self.pieces;
        let (mut at, mut size, began) = ((0, 0), first, Instant::now());
        loop {
            let mut own = device.create_command_encoder(&Default::default());
            // (the last goes with the window's own work)
            let left: u64 = d.shown[at.0.min(d.shown.len())..].iter().map(|s| u64::from(s.count)).sum::<u64>() - u64::from(at.1);
            let Some(next) = piece(if left <= u64::from(size) { encoder } else { &mut own }, at, size) else { return };
            let t = Instant::now();
            queue.submit([own.finish()]);
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            if began.elapsed() >= long {
                d.scene.slow.store(true, Relaxed);
                if let Some(w) = &d.window {
                    w.request_repaint();
                }
                return;
            }
            size = self.pieces.after(size, t.elapsed());
            at = next;
        }
    }
}

impl egui_wgpu::CallbackTrait for Draw {
    fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, _s: &egui_wgpu::ScreenDescriptor, encoder: &mut wgpu::CommandEncoder, res: &mut egui_wgpu::CallbackResources) -> Vec<wgpu::CommandBuffer> {
        if !res.contains::<Gpu>() {
            res.insert(Gpu::new(device));
        }
        res.get_mut::<Gpu>().unwrap().picture(device, queue, encoder, self);
        Vec::new()
    }

    fn paint(&self, _info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, res: &egui_wgpu::CallbackResources) {
        if let Some(Gpu { blit, target: Some(t), .. }) = res.get::<Gpu>() {
            pass.set_pipeline(blit);
            pass.set_bind_group(0, &t.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::picture;
    use crate::scene::{read, tests as made, Eye};
    use crate::tests::device;

    const FRONT: Eye = Eye { yaw: 0.0, pitch: 0.0, zoom: 1.0 };

    /// The picture that `d` is, as RGBA, kept as the PNG `name` in the folder VICERPF_APP_PICTURES.
    fn drawn(gpu: &mut Gpu, device: &wgpu::Device, queue: &wgpu::Queue, d: &Draw, name: &str) -> Vec<u8> {
        let [w, h] = d.px;
        assert_eq!(w % 64, 0);
        let mut e = device.create_command_encoder(&Default::default());
        gpu.picture(device, queue, &mut e, d);
        let out = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: u64::from(4 * w * h), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: None };
        e.copy_texture_to_buffer(gpu.target.as_ref().unwrap().colour.texture().as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &out, layout }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        queue.submit([e.finish()]);
        out.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let p = out.get_mapped_range(..).unwrap().to_vec();
        if let Some(to) = std::env::var_os("VICERPF_APP_PICTURES") {
            let f = std::fs::File::create(std::path::Path::new(&to).join(format!("{name}.png"))).unwrap();
            let mut e = png::Encoder::new(f, w, h);
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(&p).unwrap();
        }
        p
    }

    /// Which of red, green and blue is at `x`, `y` metres of a picture from the front whose middle is 0, 1 (`.`: the background).
    fn colour(p: &[u8], px: [u32; 2], x: f32, y: f32) -> char {
        let half = 1.5 * 2.6 * 0.4f32.tan();
        let at = |v: f32, n: u32| ((v / half + 1.0) / 2.0 * n as f32) as usize;
        let i = 4 * (at(1.0 - y, px[1]) * px[0] as usize + at(x, px[0]));
        let c = &p[i..i + 3];
        let most = (0..3).max_by_key(|&k| c[k]).unwrap();
        if c[most] < 60 { '.' } else { ['r', 'g', 'b'][most] }
    }

    /// The parts are where the pose has their bones, in their colours, and without clothes the ones under them are there.
    #[test]
    fn a_picture_has_the_pose_it_is_given() {
        let Some((device, queue)) = device() else { return eprintln!("not tested: nothing here can draw") };
        let (mut gpu, s, px) = (Gpu::new(&device), Arc::new(read(made::moving()).unwrap()), [256, 256]);
        let mut at = |t: f32, off: &[&str], name: &str| {
            let p = drawn(&mut gpu, &device, &queue, &picture(&s, &FRONT, ([0.0, 1.0, 0.0], 1.5), (0, t), &off.iter().copied().collect(), px, [0.0; 3]), name);
            // the body, the hat above it, and where the hat gets to
            [(0.0, 0.3), (0.0, 1.4), (-0.4, 1.0)].map(|(x, y)| colour(&p, px, x, y)).iter().collect::<String>()
        };
        assert_eq!(at(0.0, &[], "start"), "rg.");
        assert_eq!(at(2.0, &[], "end"), "r.g");
        assert_eq!(at(0.0, &["clothes"], "bare"), "b..");
    }

    /// Every part is drawn with its own vertices: the one without shapes as it was made, the two with shapes as the shapes have them.
    #[test]
    fn a_picture_has_the_shapes_of_its_moment() {
        let Some((device, queue)) = device() else { return eprintln!("not tested: nothing here can draw") };
        let (mut gpu, s, px) = (Gpu::new(&device), Arc::new(read(made::talking("LINEAR")).unwrap()), [256, 256]);
        let mut at = |t: f32, name: &str| {
            let p = drawn(&mut gpu, &device, &queue, &picture(&s, &FRONT, ([0.0, 1.0, 0.0], 1.5), (0, t), &Default::default(), px, [0.0; 3]), name);
            // low and high on each of the three
            [(-1.0, 0.3), (-1.0, 1.4), (0.0, 0.3), (0.0, 1.4), (1.0, 0.3), (1.0, 1.4)].map(|(x, y)| colour(&p, px, x, y)).iter().collect::<String>()
        };
        assert_eq!(at(0.0, "closed"), "g.r.bb");
        assert_eq!(at(1.0, "open"), "g.rrbb");
        assert_eq!(at(0.0, "closed again"), "g.r.bb");
    }

    /// Drawn a triangle at a time it is the same picture, and one that takes too long is given up, until it is asked for again.
    #[test]
    fn a_picture_is_drawn_in_pieces() {
        let Some((device, queue)) = device() else { return eprintln!("not tested: nothing here can draw") };
        let (mut gpu, px) = (Gpu::new(&device), [256, 256]);
        for (glb, t, parts) in [(made::moving(), 2.0, 2), (made::talking("LINEAR"), 1.0, 3), (made::pile(), 0.0, 1)] {
            let s = Arc::new(read(glb).unwrap());
            let d = picture(&s, &FRONT, ([0.0, 1.0, 0.0], 1.5), (0, t), &Default::default(), px, [0.0; 3]);
            assert_eq!(d.shown.len(), parts);
            let mut of = |pieces, name: &str| {
                gpu.pieces = pieces;
                drawn(&mut gpu, &device, &queue, &d, name)
            };
            let whole = of(PIECES, "whole");
            assert!(whole.iter().any(|&b| b != whole[0] && b != 255));
            let small = Pieces { first: 3, most: 3, long: Duration::from_secs(60) };
            assert!(of(small, "in pieces") == whole);
            if parts == 1 {
                // the red triangle stays in front of the one after it, and each piece goes on where the last one ended
                assert_eq!([(0.0, 0.9), (0.0, 0.2), (1.1, 1.95)].map(|(x, y)| colour(&whole, px, x, y)), ['r', 'g', 'g']);
            }
            assert!(!s.slow.load(Relaxed));
            of(Pieces { long: Duration::ZERO, ..small }, "given up");
            assert!(s.slow.load(Relaxed));
        }
    }

    /// A quick piece is followed by a larger one and a slow one by a smaller one, down to one triangle.
    #[test]
    fn a_slow_piece_is_followed_by_a_smaller_one() {
        let after = |size, ms| PIECES.after(size, Duration::from_millis(ms));
        assert_eq!([after(PIECES.first, 1), after(PIECES.most, 1), after(300, 50), after(300, 150), after(18, 150), after(3, 150)], [PIECES.first * 4, PIECES.most, 300, 75, 3, 3]);
        let mut size = PIECES.most;
        while size > 3 {
            size = after(size, 500);
            assert_eq!(size % 3, 0);
        }
    }

    /// A model without animations is drawn with its picture.
    #[test]
    fn a_picture_has_the_model_s_texture() {
        let Some((device, queue)) = device() else { return eprintln!("not tested: nothing here can draw") };
        let (mut gpu, s, px) = (Gpu::new(&device), Arc::new(read(made::still()).unwrap()), [256, 256]);
        let view = Eye { yaw: 0.0, pitch: 0.0, zoom: 1.0 }.view([0.0, 1.0, 0.0], 1.5, px);
        let shown = s.shown(&Default::default(), &[], &view.vp, view.pixel);
        let p = drawn(&mut gpu, &device, &queue, &Draw { scene: s, shown, bones: vec![], shaped: vec![], view, px, bg: [0.0; 3], window: None }, "texture");
        // the picture's left half is red, its right half green
        assert_eq!([(0.3, 0.1), (0.7, 0.1), (-0.3, 0.1)].map(|(x, y)| colour(&p, px, x, y)), ['r', 'g', '.']);
    }

    /// Pictures of a glTF binary of the game, VICERPF_APP_GLB, at three moments of its first animation, and how long each step took:
    /// `cargo test --release -- --ignored a_clip_of_the_game --nocapture`, with VICERPF_APP_PICTURES for the PNGs.
    #[test]
    #[ignore = "draws a file of the game"]
    fn a_clip_of_the_game_is_drawn() {
        let (device, queue) = device().unwrap();
        let glb = std::fs::read(std::env::var_os("VICERPF_APP_GLB").expect("VICERPF_APP_GLB")).unwrap();
        let (t, px) = (std::time::Instant::now(), [1280, 960]);
        let s = Arc::new(read(glb).unwrap());
        let read = t.elapsed();
        let (lo, hi) = s.reach(0);
        let (about, r) = crate::scene::frame(lo, hi);
        eprintln!("read {read:?}, framed {:?}: {} vertices, {} triangles, {} parts, {} bones, takes {:?}", t.elapsed() - read, s.verts.len(), s.idx.len() / 3, s.parts.len(), s.pose(0, 0.0).len(), s.takes.iter().map(|t| (&t.name, t.seconds)).collect::<Vec<_>>());
        let view = Eye { yaw: std::f32::consts::PI - 0.6, pitch: 0.15, zoom: 0.8 }.view(about, r, px);
        let mut gpu = Gpu::new(&device);
        for (i, part) in [0.0, 0.5, 0.5, 1.0].into_iter().enumerate() {
            let t = std::time::Instant::now();
            let at = part * s.takes.first().map_or(0.0, |t| t.seconds);
            let (bones, shaped) = (s.pose(0, at), s.shaped(0, at));
            let posed = t.elapsed();
            let shown = s.shown(&Default::default(), &bones, &view.vp, view.pixel);
            let drawn = drawn(&mut gpu, &device, &queue, &Draw { scene: s.clone(), shown, bones, shaped, view, px, bg: [0.02; 3], window: None }, &format!("game{i}"));
            assert!(drawn.iter().any(|&b| b != drawn[0] && b != 255));
            eprintln!("{part}: posed in {posed:?}, drawn and read back in {:?}", t.elapsed() - posed);
        }
    }
}

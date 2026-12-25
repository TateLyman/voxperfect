//! The renderer. One command encoder per frame, no compute, nothing beyond WebGL2-class limits,
//! so the same code runs in the plugin, headless and in a browser.
use crate::dance::Body;
use crate::rig::Dancer;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::collections::HashMap;
use wgpu::*;

pub const HDR: TextureFormat = TextureFormat::Rgba16Float;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const WATER: (u32, u32) = (384, 216);
const FRAME_SIZE: u64 = std::mem::size_of::<Frame>() as u64;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Frame {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub light_vp: [[f32; 4]; 4],
    pub contact_vp: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub fwd: [f32; 4],
    pub screen: [f32; 4],
    pub sound: [f32; 4],
    pub hits: [f32; 4],
    pub scene: [f32; 4],
    pub wall: [f32; 4],
    pub wall2: [f32; 4],
    pub water: [f32; 4],
    pub accent: [f32; 4],
    pub visor: [f32; 4],
    pub amb_top: [f32; 4],
    pub amb_low: [f32; 4],
    pub lights: [[f32; 4]; 16],
    pub mats: [[f32; 4]; 28],
    pub wave: [[f32; 4]; 16],
    pub veil: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PoseRaw {
    bones: [[f32; 4]; 366],
    place: [f32; 4],
    look: [f32; 4],
    lo: [f32; 4],
    span: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct PostRaw {
    a: [f32; 4],
    b: [f32; 4],
    drops: [[f32; 4]; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct UiQuad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub col: [f32; 4],
    pub shape: [f32; 4],
}

/// One dancer in the frame.
#[derive(Clone)]
pub struct Actor {
    pub body: Body,
    pub place: Vec3,
    pub yaw: f32,
    /// Opacity of the contour (echoes only).
    pub alpha: f32,
    /// 0 white contour, 1 accent (echoes only).
    pub tint: f32,
    /// 0 whole, 1 fully turned to dust.
    pub dissolve: f32,
}

pub struct Shot {
    pub frame: Frame,
    pub cast: Vec<Actor>,
    pub echoes: Vec<Actor>,
    /// uv, radius, strength
    pub drops: [[f32; 4]; 8],
    pub water_steps: u32,
    pub bloom: f32,
    pub grain: f32,
    pub vignette: f32,
    /// Whether the floor is in view and has to mirror her.
    pub floor: bool,
}

struct Tex { tex: Texture, view: TextureView, mips: Vec<TextureView>, w: u32, h: u32 }

fn mip_count(w: u32, h: u32, max: u32) -> u32 { (32 - w.max(h).leading_zeros()).clamp(1, max) }

fn make(d: &Device, label: &str, w: u32, h: u32, format: TextureFormat, mips: u32, samples: u32, extra: TextureUsages) -> Tex {
    let (w, h) = (w.max(1), h.max(1));
    let mips = mip_count(w, h, mips);
    let mut usage = TextureUsages::RENDER_ATTACHMENT | extra;
    if samples == 1 { usage |= TextureUsages::TEXTURE_BINDING }
    let tex = d.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: mips,
        sample_count: samples,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = tex.create_view(&Default::default());
    let level = |i| tex.create_view(&TextureViewDescriptor { base_mip_level: i, mip_level_count: Some(1), ..Default::default() });
    Tex { view, mips: (0..mips).map(level).collect(), tex, w, h }
}

pub struct Picture { pub tex: Texture, pub view: TextureView, pub w: u32, pub h: u32 }

/// Size-dependent targets for one output.
pub struct Stage {
    front: Tex,
    back: Tex,
    depth: Tex,
    scene: Tex,
    ms: Tex,
    ms_depth: Tex,
    hdr: Tex,
    mirror: Tex,
    mirror_depth: Tex,
    bloom: Vec<Tex>,
}

/// State that persists between frames for one set: water, light maps, wall type.
pub struct World {
    water: [Tex; 2],
    flip: usize,
    shadow: Tex,
    contact: Tex,
    wall_type: Tex,
}

struct Pipes {
    backdrop: RenderPipeline,
    own: RenderPipeline,
    shape_front: RenderPipeline,
    shape_back: RenderPipeline,
    shadow: RenderPipeline,
    contact: RenderPipeline,
    inner: RenderPipeline,
    dancer: RenderPipeline,
    mirror: RenderPipeline,
    echo: RenderPipeline,
    echo_flat: RenderPipeline,
    dust: RenderPipeline,
    water: RenderPipeline,
    down: RenderPipeline,
    half: RenderPipeline,
    bright: RenderPipeline,
    up: RenderPipeline,
    nv12: RenderPipeline,
}

struct Out { fin: RenderPipeline, desk: RenderPipeline, desk_over: RenderPipeline, ui: RenderPipeline }

pub struct Engine {
    pub device: Device,
    pub queue: Queue,
    samp: Sampler,
    l_frame: BindGroupLayout,
    l_world: BindGroupLayout,
    l_pose: BindGroupLayout,
    l_glass: BindGroupLayout,
    l_post: BindGroupLayout,
    pipes: Pipes,
    outs: HashMap<TextureFormat, Out>,
    post_mod: ShaderModule,
    world_mod: ShaderModule,
    vbuf: Buffer,
    ibuf: Buffer,
    full: std::ops::Range<u32>,
    light: std::ops::Range<u32>,
    vertices: u32,
    lo: [f32; 4],
    span: [f32; 4],
    daw: Option<Tex>,
    black: Tex,
    glyphs: Option<Tex>,
}

fn range(p: &[crate::rig::Part]) -> std::ops::Range<u32> {
    let l = p.last().unwrap();
    p[0].first..l.first + l.count
}

const ALPHA: BlendState = BlendState::PREMULTIPLIED_ALPHA_BLENDING;
const MAXB: BlendState = {
    let c = BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Max };
    BlendState { color: c, alpha: c }
};

struct Kit<'a> {
    d: &'a Device,
}
impl Kit<'_> {
    #[allow(clippy::too_many_arguments)]
    fn pipe(&self, label: &str, layouts: &[&BindGroupLayout], m: &ShaderModule, vs: &str, fs: &str, buffers: &[Option<VertexBufferLayout>], format: TextureFormat, blend: Option<BlendState>, depth: Option<(CompareFunction, bool)>, cull: Option<Face>, samples: u32, strip: bool) -> RenderPipeline {
        let l: Vec<Option<&BindGroupLayout>> = layouts.iter().map(|l| Some(*l)).collect();
        let layout = self.d.create_pipeline_layout(&PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &l, immediate_size: 0 });
        self.d.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: VertexState { module: m, entry_point: Some(vs), compilation_options: Default::default(), buffers },
            primitive: PrimitiveState { topology: if strip { PrimitiveTopology::TriangleStrip } else { PrimitiveTopology::TriangleList }, cull_mode: cull, ..Default::default() },
            depth_stencil: depth.map(|(c, w)| DepthStencilState { format: DEPTH, depth_write_enabled: Some(w), depth_compare: Some(c), stencil: Default::default(), bias: Default::default() }),
            multisample: MultisampleState { count: samples, ..Default::default() },
            fragment: Some(FragmentState { module: m, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL })] }),
            multiview_mask: None,
            cache: None,
        })
    }
}

const VATTR: [VertexAttribute; 4] = vertex_attr_array![0 => Unorm16x4, 1 => Snorm16x4, 2 => Uint8x4, 3 => Unorm8x4];
const UATTR: [VertexAttribute; 4] = vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4];

impl Engine {
    pub fn new(device: Device, queue: Queue, rig: &Dancer) -> Engine {
        let common = include_str!("shaders/common.wgsl");
        let world = include_str!("shaders/world.wgsl");
        let dancer = include_str!("shaders/dancer.wgsl");
        let post = include_str!("shaders/post.wgsl");
        let module = |label, src: String| device.create_shader_module(ShaderModuleDescriptor { label: Some(label), source: ShaderSource::Wgsl(src.into()) });
        let world_mod = module("world", format!("{common}\n{world}\n{DESK_OUT}"));
        let dancer_mod = module("dancer", format!("{common}\n{world}\n{dancer}"));
        let post_mod = module("post", format!("{common}\n{post}"));

        let vis = ShaderStages::VERTEX_FRAGMENT;
        let ub = |b, size: u64| BindGroupLayoutEntry { binding: b, visibility: vis, ty: BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: BufferSize::new(size) }, count: None };
        let tx = |b| BindGroupLayoutEntry { binding: b, visibility: vis, ty: BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension: TextureViewDimension::D2, multisampled: false }, count: None };
        let layout = |label, e: &[BindGroupLayoutEntry]| device.create_bind_group_layout(&BindGroupLayoutDescriptor { label: Some(label), entries: e });
        let l_frame = layout("frame", &[ub(0, FRAME_SIZE), BindGroupLayoutEntry { binding: 1, visibility: vis, ty: BindingType::Sampler(SamplerBindingType::Filtering), count: None }]);
        let l_world = layout("world", &[tx(0), tx(1), tx(2), tx(3), tx(4), tx(5)]);
        let l_pose = layout("pose", &[ub(0, std::mem::size_of::<PoseRaw>() as u64)]);
        let l_glass = layout("glass", &[tx(0), tx(1), tx(2)]);
        let l_post = layout("post", &[ub(0, std::mem::size_of::<PostRaw>() as u64), tx(1), tx(2)]);

        let k = Kit { d: &device };
        let vb = [Some(VertexBufferLayout { array_stride: 24, step_mode: VertexStepMode::Vertex, attributes: &VATTR })];
        let ib = [Some(VertexBufferLayout { array_stride: 24, step_mode: VertexStepMode::Instance, attributes: &VATTR })];
        let (fw, fwp, all) = ([&l_frame, &l_world], [&l_frame, &l_world, &l_pose], [&l_frame, &l_world, &l_pose, &l_glass]);
        let fp = [&l_frame, &l_post];
        let less = Some((CompareFunction::Less, true));
        let test = Some((CompareFunction::LessEqual, false));
        let always = Some((CompareFunction::Always, false));
        let (wm, dm, pm) = (&world_mod, &dancer_mod, &post_mod);
        let pipes = Pipes {
            backdrop: k.pipe("backdrop", &fw, wm, "vs_full", "fs_backdrop", &[], HDR, None, always, None, 1, false),
            own: k.pipe("own", &fw, wm, "vs_full", "fs_own", &[], HDR, None, always, None, SAMPLES, false),
            shape_front: k.pipe("front", &fwp, dm, "vs_dancer", "fs_shape", &vb, HDR, None, less, Some(Face::Back), 1, false),
            shape_back: k.pipe("back", &fwp, dm, "vs_dancer", "fs_shape", &vb, HDR, None, less, Some(Face::Front), 1, false),
            shadow: k.pipe("shadow", &fwp, dm, "vs_shadow", "fs_shadow", &vb, HDR, Some(MAXB), None, None, 1, false),
            contact: k.pipe("contact", &fwp, dm, "vs_contact", "fs_contact", &vb, HDR, Some(MAXB), None, None, 1, false),
            inner: k.pipe("inner", &all, dm, "vs_dancer", "fs_inner", &vb, HDR, None, less, Some(Face::Back), 1, false),
            dancer: k.pipe("dancer", &all, dm, "vs_dancer", "fs_dancer", &vb, HDR, None, less, Some(Face::Back), SAMPLES, false),
            mirror: k.pipe("mirror", &fwp, dm, "vs_dancer", "fs_mirror", &vb, HDR, None, less, Some(Face::Front), 1, false),
            echo: k.pipe("echo", &fwp, dm, "vs_dancer", "fs_echo", &vb, HDR, Some(ALPHA), test, Some(Face::Back), SAMPLES, false),
            echo_flat: k.pipe("echo behind", &fwp, dm, "vs_dancer", "fs_echo", &vb, HDR, Some(ALPHA), test, Some(Face::Back), 1, false),
            dust: k.pipe("dust", &fwp, dm, "vs_dust", "fs_dust", &ib, HDR, Some(ALPHA), test, None, SAMPLES, true),
            water: k.pipe("water", &fp, pm, "vs_full", "fs_water", &[], HDR, None, None, None, 1, false),
            down: k.pipe("down", &fp, pm, "vs_full", "fs_down", &[], HDR, None, None, None, 1, false),
            nv12: k.pipe("nv12", &fp, pm, "vs_full", "fs_nv12", &[], TextureFormat::Rgba8Unorm, None, None, None, 1, false),
            half: k.pipe("half", &fp, pm, "vs_full", "fs_half", &[], HDR, None, None, None, 1, false),
            bright: k.pipe("bright", &fp, pm, "vs_full", "fs_bright", &[], HDR, None, None, None, 1, false),
            up: k.pipe("up", &fp, pm, "vs_full", "fs_up", &[], HDR, Some(BlendState { color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add }, alpha: BlendComponent::REPLACE }), None, None, 1, false),
        };
        let buf = |label, data: &[u8], usage| {
            let b = device.create_buffer(&BufferDescriptor { label: Some(label), size: data.len() as u64, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&b, 0, data);
            b
        };
        let span = rig.hi - rig.lo;
        Engine {
            samp: device.create_sampler(&SamplerDescriptor { mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, mipmap_filter: MipmapFilterMode::Linear, ..Default::default() }),
            vbuf: buf("dancer vertices", rig.vertices, BufferUsages::VERTEX),
            ibuf: buf("dancer indices", rig.indices, BufferUsages::INDEX),
            full: range(&rig.full),
            light: range(&rig.light),
            vertices: rig.vertex_count,
            lo: rig.lo.extend(0.0).into(),
            span: span.extend(0.0).into(),
            black: make(&device, "black", 1, 1, HDR, 1, 1, TextureUsages::empty()),
            daw: None,
            glyphs: None,
            outs: HashMap::new(),
            l_frame, l_world, l_pose, l_glass, l_post, pipes, post_mod, world_mod, device, queue,
        }
    }

    pub fn stage(&self, w: u32, h: u32) -> Stage {
        let d = &self.device;
        let none = TextureUsages::empty();
        let mut bloom = vec![];
        let (mut bw, mut bh) = (w / 2, h / 2);
        while bloom.len() < 6 && bw.min(bh) > 6 {
            bloom.push(make(d, "bloom", bw, bh, HDR, 1, 1, none));
            (bw, bh) = (bw / 2, bh / 2);
        }
        if bloom.is_empty() { bloom.push(make(d, "bloom", 8, 8, HDR, 1, 1, none)) }
        Stage {
            front: make(d, "front", w, h, HDR, 1, 1, none),
            back: make(d, "back", w, h, HDR, 1, 1, none),
            depth: make(d, "depth", w, h, DEPTH, 1, 1, none),
            scene: make(d, "scene", w, h, HDR, 6, 1, none),
            ms: make(d, "ms", w, h, HDR, 1, SAMPLES, none),
            ms_depth: make(d, "ms depth", w, h, DEPTH, 1, SAMPLES, none),
            hdr: make(d, "hdr", w, h, HDR, 1, 1, none),
            mirror: make(d, "mirror", w / 2, h / 2, HDR, 5, 1, none),
            mirror_depth: make(d, "mirror depth", w / 2, h / 2, DEPTH, 1, 1, none),
            bloom,
        }
    }

    pub fn world(&self) -> World {
        let d = &self.device;
        let n = TextureUsages::empty();
        World {
            water: [0, 1].map(|_| make(d, "water", WATER.0, WATER.1, HDR, 1, 1, n)),
            flip: 0,
            shadow: make(d, "shadow", 512, 512, HDR, 7, 1, n),
            contact: make(d, "contact", 256, 256, HDR, 6, 1, n),
            wall_type: make(d, "type", 1, 1, TextureFormat::R8Unorm, 1, 1, TextureUsages::COPY_DST),
        }
    }

    fn put_r8(&self, label: &str, w: u32, h: u32, px: &[u8]) -> Tex {
        let t = make(&self.device, label, w, h, TextureFormat::R8Unorm, 1, 1, TextureUsages::COPY_DST);
        self.write(&t.tex, w, h, 1, px);
        t
    }
    fn write(&self, t: &Texture, w: u32, h: u32, bpp: u32, px: &[u8]) {
        self.queue.write_texture(
            TexelCopyTextureInfo { texture: t, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All },
            px,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bpp), rows_per_image: Some(h) },
            Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
    pub fn set_wall_type(&self, world: &mut World, w: u32, h: u32, px: &[u8]) { world.wall_type = self.put_r8("type", w, h, px) }
    pub fn set_glyphs(&mut self, w: u32, h: u32, px: &[u8]) { self.glyphs = Some(self.put_r8("glyphs", w, h, px)) }

    /// Where the DAW picture goes; `bgra` for Windows captures. Returns the texture to copy into.
    pub fn daw_target(&mut self, w: u32, h: u32, bgra: bool) -> &Texture {
        let format = if bgra { TextureFormat::Bgra8UnormSrgb } else { TextureFormat::Rgba8UnormSrgb };
        if !matches!(&self.daw, Some(t) if t.w == w && t.h == h && t.tex.format() == format) {
            self.daw = Some(make(&self.device, "daw", w, h, format, 9, 1, TextureUsages::COPY_DST));
            self.outs.entry(format).or_insert_with(|| build_out(&self.device, &self.l_frame, &self.l_world, &self.l_post, &self.world_mod, &self.post_mod, format));
        }
        &self.daw.as_ref().unwrap().tex
    }
    pub fn upload_daw(&mut self, w: u32, h: u32, bgra: bool, px: &[u8]) {
        let t = self.daw_target(w, h, bgra).clone();
        self.write(&t, w, h, 4, px);
    }
    pub fn daw_size(&self) -> Option<(u32, u32)> { self.daw.as_ref().map(|d| (d.w, d.h)) }
    pub fn has_daw(&self) -> bool { self.daw.is_some() }
    pub fn drop_daw(&mut self) { self.daw = None }

    fn frame_group(&self, f: &Frame) -> BindGroup {
        let b = self.uniform(bytemuck::bytes_of(f));
        self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("frame"), layout: &self.l_frame,
            entries: &[BindGroupEntry { binding: 0, resource: b.as_entire_binding() }, BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&self.samp) }],
        })
    }
    fn uniform(&self, data: &[u8]) -> Buffer {
        let b = self.device.create_buffer(&BufferDescriptor { label: Some("uniform"), size: data.len() as u64, usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST, mapped_at_creation: false });
        self.queue.write_buffer(&b, 0, data);
        b
    }
    fn textures(&self, l: &BindGroupLayout, v: &[&TextureView]) -> BindGroup {
        let e: Vec<_> = v.iter().enumerate().map(|(i, v)| BindGroupEntry { binding: i as u32, resource: BindingResource::TextureView(v) }).collect();
        self.device.create_bind_group(&BindGroupDescriptor { label: None, layout: l, entries: &e })
    }
    fn post_group(&self, p: PostRaw, a: &TextureView, b: &TextureView) -> BindGroup {
        let u = self.uniform(bytemuck::bytes_of(&p));
        self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("post"), layout: &self.l_post,
            entries: &[BindGroupEntry { binding: 0, resource: u.as_entire_binding() }, BindGroupEntry { binding: 1, resource: BindingResource::TextureView(a) }, BindGroupEntry { binding: 2, resource: BindingResource::TextureView(b) }],
        })
    }
    fn pose_group(&self, a: &Actor, mirror: bool) -> BindGroup {
        let mut p = PoseRaw::zeroed();
        for (i, (n, l)) in a.body.now.iter().zip(a.body.loose.iter()).enumerate() {
            for r in 0..3 {
                p.bones[i * 3 + r] = n[r].into();
                p.bones[183 + i * 3 + r] = l[r].into();
            }
        }
        p.place = [a.place.x, a.place.y, a.place.z, a.yaw];
        p.look = [a.alpha, mirror as u32 as f32, a.dissolve, a.tint];
        p.lo = self.lo;
        p.span = self.span;
        let b = self.uniform(bytemuck::bytes_of(&p));
        self.device.create_bind_group(&BindGroupDescriptor { label: Some("pose"), layout: &self.l_pose, entries: &[BindGroupEntry { binding: 0, resource: b.as_entire_binding() }] })
    }

    fn mesh(&self, p: &mut RenderPass, r: &std::ops::Range<u32>) {
        p.set_vertex_buffer(0, self.vbuf.slice(..));
        p.set_index_buffer(self.ibuf.slice(..), IndexFormat::Uint32);
        p.draw_indexed(r.clone(), 0, 0..1);
    }

    fn screen_pass(&self, e: &mut CommandEncoder, pipe: &RenderPipeline, to: &TextureView, load: LoadOp<Color>, groups: &[&BindGroup]) {
        let mut p = pass(e, "full", to, None, load, None);
        p.set_pipeline(pipe);
        for (i, g) in groups.iter().enumerate() { p.set_bind_group(i as u32, *g, &[]) }
        p.draw(0..3, 0..1);
    }

    fn mip_chain(&self, e: &mut CommandEncoder, fg: &BindGroup, t: &Tex, pipe: &RenderPipeline) {
        for i in 1..t.mips.len() {
            let g = self.post_group(PostRaw::default(), &t.mips[i - 1], &self.black.view);
            self.screen_pass(e, pipe, &t.mips[i], CLEAR, &[fg, &g]);
        }
    }

    fn out(&mut self, format: TextureFormat) {
        self.outs.entry(format).or_insert_with(|| build_out(&self.device, &self.l_frame, &self.l_world, &self.l_post, &self.world_mod, &self.post_mod, format));
    }

    /// Water, shadow, caustics and DAW mips: once per frame, before any drawing.
    pub fn prepare(&mut self, e: &mut CommandEncoder, w: &mut World, s: &Shot, daw_changed: bool) {
        let fg = self.frame_group(&s.frame);
        if let (true, Some(d)) = (daw_changed, &self.daw) { self.mip_chain(e, &fg, d, &self.outs[&d.tex.format()].desk) }
        for i in 0..s.water_steps {
            let mut p = PostRaw { a: [1.70, 0.990, 0.9990, 0.0], ..Default::default() };
            if i == 0 { p.drops = s.drops }
            let (from, to) = (&w.water[w.flip], &w.water[1 - w.flip]);
            let g = self.post_group(p, &from.view, &self.black.view);
            self.screen_pass(e, &self.pipes.water, &to.view, CLEAR, &[&fg, &g]);
            w.flip = 1 - w.flip;
        }
        let b = &self.black.view;
        let wg = self.textures(&self.l_world, &[b, b, b, b, b, b]);
        for (pipe, t) in [(&self.pipes.shadow, &w.shadow), (&self.pipes.contact, &w.contact)] {
            {
                let mut p = pass(e, "cast", &t.mips[0], None, CLEAR, None);
                p.set_pipeline(pipe);
                p.set_bind_group(0, &fg, &[]);
                p.set_bind_group(1, &wg, &[]);
                for a in &s.cast {
                    let pg = self.pose_group(a, false);
                    p.set_bind_group(2, &pg, &[]);
                    self.mesh(&mut p, &self.light);
                }
            }
            self.mip_chain(e, &fg, t, &self.pipes.half);
        }
    }

    fn world_views<'a>(&'a self, w: &'a World, mirror: &'a TextureView) -> [&'a TextureView; 6] {
        [self.daw.as_ref().map_or(&self.black.view, |d| &d.view), &w.water[w.flip].view, &w.shadow.view, &w.contact.view, mirror, &w.wall_type.view]
    }

    /// Ripples, shadow and light over the whole DAW window, straight to a transparent surface.
    pub fn draw_desk(&mut self, e: &mut CommandEncoder, w: &World, frame: &Frame, to: &TextureView, format: TextureFormat) {
        self.out(format);
        let fg = self.frame_group(frame);
        let wg = self.textures(&self.l_world, &self.world_views(w, &self.black.view));
        let k = &self.outs[&format];
        self.screen_pass(e, &k.desk_over, to, CLEAR, &[&fg, &wg]);
    }

    /// Renders the shot. `port` limits it to a rectangle of the target (x, y, w, h in pixels).
    pub fn draw(&mut self, e: &mut CommandEncoder, st: &Stage, w: &World, s: &Shot, to: &TextureView, format: TextureFormat, port: Option<[f32; 4]>) {
        self.out(format);
        let on_desk = s.frame.scene[0] < 0.5;
        let transparent = on_desk && s.frame.water[3] < 0.5;
        let fg = self.frame_group(&s.frame);
        let poses: Vec<BindGroup> = s.cast.iter().map(|a| self.pose_group(a, false)).collect();
        let ghosts: Vec<BindGroup> = s.echoes.iter().map(|a| self.pose_group(a, false)).collect();
        let b = &self.black.view;
        let bare = self.textures(&self.l_world, &self.world_views(w, b));

        // the double in the floor
        let mirrored = !on_desk && s.floor;
        if mirrored {
            let mut p = pass(e, "mirror", &st.mirror.mips[0], None, CLEAR, Some(&st.mirror_depth.view));
            p.set_pipeline(&self.pipes.mirror);
            p.set_bind_group(0, &fg, &[]);
            p.set_bind_group(1, &bare, &[]);
            for a in &s.cast {
                let pg = self.pose_group(a, true);
                p.set_bind_group(2, &pg, &[]);
                self.mesh(&mut p, &self.light);
            }
            drop(p);
            self.mip_chain(e, &fg, &st.mirror, &self.pipes.half);
        }
        let world = self.textures(&self.l_world, &self.world_views(w, if !mirrored { b } else { &st.mirror.view }));

        // where she starts and where she ends
        for (pipe, t) in [(&self.pipes.shape_front, &st.front), (&self.pipes.shape_back, &st.back)] {
            let far = LoadOp::Clear(Color { r: 0.0, g: 0.0, b: 0.0, a: 9.0 });
            let mut p = pass(e, "shape", &t.view, None, far, Some(&st.depth.view));
            p.set_pipeline(pipe);
            p.set_bind_group(0, &fg, &[]);
            p.set_bind_group(1, &bare, &[]);
            for g in &poses {
                p.set_bind_group(2, g, &[]);
                self.mesh(&mut p, &self.full);
            }
        }

        // everything she refracts, including the far side of herself
        {
            let glass = self.textures(&self.l_glass, &[&st.front.view, &st.back.view, b]);
            let mut p = pass(e, "behind", &st.scene.mips[0], None, CLEAR, Some(&st.depth.view));
            p.set_bind_group(0, &fg, &[]);
            p.set_bind_group(1, &world, &[]);
            p.set_pipeline(&self.pipes.backdrop);
            p.draw(0..3, 0..1);
            p.set_pipeline(&self.pipes.echo_flat);
            for g in &ghosts {
                p.set_bind_group(2, g, &[]);
                self.mesh(&mut p, &self.light);
            }
            p.set_pipeline(&self.pipes.inner);
            p.set_bind_group(3, &glass, &[]);
            for g in &poses {
                p.set_bind_group(2, g, &[]);
                self.mesh(&mut p, &self.full);
            }
        }
        self.mip_chain(e, &fg, &st.scene, &self.pipes.half);

        {
            let glass = self.textures(&self.l_glass, &[&st.front.view, &st.back.view, &st.scene.view]);
            let mut p = pass(e, "dancer", &st.ms.view, Some(&st.hdr.view), CLEAR, Some(&st.ms_depth.view));
            p.set_bind_group(0, &fg, &[]);
            p.set_bind_group(1, &world, &[]);
            p.set_pipeline(&self.pipes.own);
            p.draw(0..3, 0..1);
            p.set_pipeline(&self.pipes.dancer);
            p.set_bind_group(3, &glass, &[]);
            for g in &poses {
                p.set_bind_group(2, g, &[]);
                self.mesh(&mut p, &self.full);
            }
            p.set_pipeline(&self.pipes.echo);
            for g in &ghosts {
                p.set_bind_group(2, g, &[]);
                self.mesh(&mut p, &self.light);
            }
            p.set_pipeline(&self.pipes.dust);
            for (a, g) in s.cast.iter().zip(&poses) {
                if a.dissolve > 0.001 {
                    p.set_bind_group(2, g, &[]);
                    p.set_vertex_buffer(0, self.vbuf.slice(..));
                    p.draw(0..4, 0..self.vertices);
                }
            }
        }

        // glow
        let post = |t: &Tex, z: f32| PostRaw { a: [1.0 / t.w as f32, 1.0 / t.h as f32, z, 0.0], ..Default::default() };
        let g = self.post_group(post(&st.hdr, 0.95), &st.hdr.view, b);
        self.screen_pass(e, &self.pipes.bright, &st.bloom[0].view, CLEAR, &[&fg, &g]);
        for i in 1..st.bloom.len() {
            let g = self.post_group(post(&st.bloom[i - 1], 0.0), &st.bloom[i - 1].view, b);
            self.screen_pass(e, &self.pipes.down, &st.bloom[i].view, CLEAR, &[&fg, &g]);
        }
        for i in (1..st.bloom.len()).rev() {
            let g = self.post_group(post(&st.bloom[i], 0.72), &st.bloom[i].view, b);
            self.screen_pass(e, &self.pipes.up, &st.bloom[i - 1].view, LoadOp::Load, &[&fg, &g]);
        }

        let p = PostRaw { a: [s.bloom, s.grain, s.vignette, transparent as u32 as f32], ..Default::default() };
        let g = self.post_group(p, &st.hdr.view, &st.bloom[0].view);
        let o = &self.outs[&format];
        let mut p = pass(e, "final", to, None, if port.is_some() { LoadOp::Load } else { CLEAR }, None);
        if let Some([x, y, w, h]) = port { p.set_viewport(x, y, w, h, 0.0, 1.0) }
        p.set_pipeline(&o.fin);
        p.set_bind_group(0, &fg, &[]);
        p.set_bind_group(1, &g, &[]);
        p.draw(0..3, 0..1);
    }

    /// A colour target that can also be drawn from.
    pub fn picture(&self, w: u32, h: u32) -> Picture {
        let t = make(&self.device, "picture", w, h, TextureFormat::Rgba8Unorm, 1, 1, TextureUsages::COPY_SRC);
        Picture { tex: t.tex, view: t.view, w, h }
    }

    /// Packs a finished picture into NV12 for the video encoder: `to` is w/4 by h*3/2, RGBA8.
    pub fn pack_nv12(&self, e: &mut CommandEncoder, frame: &Frame, from: &TextureView, to: &TextureView, w: u32, h: u32) {
        let fg = self.frame_group(frame);
        let g = self.post_group(PostRaw { a: [w as f32, h as f32, 0.0, 0.0], ..Default::default() }, from, &self.black.view);
        self.screen_pass(e, &self.pipes.nv12, to, CLEAR, &[&fg, &g]);
    }

    /// Interface quads, in pixels of a `w` x `h` target.
    pub fn draw_ui(&mut self, e: &mut CommandEncoder, frame: &Frame, quads: &[UiQuad], pictures: Option<&TextureView>, to: &TextureView, format: TextureFormat, w: u32, h: u32) {
        if quads.is_empty() { return }
        self.out(format);
        let vb = self.device.create_buffer(&BufferDescriptor { label: Some("ui"), size: std::mem::size_of_val(quads) as u64, usage: BufferUsages::VERTEX | BufferUsages::COPY_DST, mapped_at_creation: false });
        self.queue.write_buffer(&vb, 0, bytemuck::cast_slice(quads));
        let fg = self.frame_group(frame);
        let p = PostRaw { a: [1.0 / w as f32, 1.0 / h as f32, 0.0, 0.0], ..Default::default() };
        let g = self.post_group(p, self.glyphs.as_ref().map_or(&self.black.view, |t| &t.view), pictures.unwrap_or(&self.black.view));
        let mut p = pass(e, "ui", to, None, LoadOp::Load, None);
        p.set_pipeline(&self.outs[&format].ui);
        p.set_bind_group(0, &fg, &[]);
        p.set_bind_group(1, &g, &[]);
        p.set_vertex_buffer(0, vb.slice(..));
        p.draw(0..4, 0..quads.len() as u32);
    }
}

const CLEAR: LoadOp<Color> = LoadOp::Clear(Color::TRANSPARENT);

fn pass<'e>(e: &'e mut CommandEncoder, label: &str, view: &TextureView, resolve: Option<&TextureView>, load: LoadOp<Color>, depth: Option<&TextureView>) -> RenderPass<'e> {
    e.begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment { view, depth_slice: None, resolve_target: resolve, ops: Operations { load, store: if resolve.is_some() { StoreOp::Discard } else { StoreOp::Store } } })],
        depth_stencil_attachment: depth.map(|view| RenderPassDepthStencilAttachment { view, depth_ops: Some(Operations { load: LoadOp::Clear(1.0), store: StoreOp::Discard }), stencil_ops: None }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// The whole-window desktop pass writes encoded, premultiplied colour because that is what the
/// Windows compositor blends.
const DESK_OUT: &str = "
fn enc1(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(x, vec3f(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3f(0.0031308));
}
@fragment
fn fs_desk(i: FullOut) -> @location(0) vec4f {
    let r = ray_at(i.uv);
    let o = desk(r.o + r.d * ((f.wall.z - r.o.z) / min(r.d.z, -1e-4))).own;
    let a = clamp(o.a, 0.0, 1.0);
    return vec4f(enc1(o.rgb / max(a, 1e-3)) * a, a) * veiled(i.pos.xy);
}
";

fn build_out(d: &Device, l_frame: &BindGroupLayout, l_world: &BindGroupLayout, l_post: &BindGroupLayout, wm: &ShaderModule, pm: &ShaderModule, format: TextureFormat) -> Out {
    let k = Kit { d };
    let ub = [Some(VertexBufferLayout { array_stride: 64, step_mode: VertexStepMode::Instance, attributes: &UATTR })];
    Out {
        fin: k.pipe("final", &[l_frame, l_post], pm, "vs_full", "fs_final", &[], format, None, None, None, 1, false),
        desk: k.pipe("daw mips", &[l_frame, l_post], pm, "vs_full", "fs_half", &[], format, None, None, None, 1, false),
        desk_over: k.pipe("desk", &[l_frame, l_world], wm, "vs_full", "fs_desk", &[], format, None, None, None, 1, false),
        ui: k.pipe("ui", &[l_frame, l_post], pm, "vs_ui", "fs_ui", &ub, format, Some(ALPHA), None, None, 1, true),
    }
}

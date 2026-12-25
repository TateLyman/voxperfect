// Shared by every ONDA pass.

struct Frame {
    view_proj: mat4x4f,
    inv_view_proj: mat4x4f,
    light_vp: mat4x4f,
    contact_vp: mat4x4f,
    eye: vec4f,        // xyz, time
    fwd: vec4f,        // view direction, distance of the dancer along it
    screen: vec4f,     // width, height, 1/width, 1/height
    sound: vec4f,      // level, bass, mid, air
    hits: vec4f,       // kick, snare, hat, drop
    scene: vec4f,      // set (0 on the DAW, 1 studio, 2 cinema), wave amount, has backdrop, exposure
    wall: vec4f,       // centre x, y, z, half width
    wall2: vec4f,      // half height, brightness, water half-extent x, z
    water: vec4f,      // water centre x, z(or y on the DAW), strength, type ink
    accent: vec4f,     // rgb, visor glow
    visor: vec4f,      // centre y, half height, half width, veil
    amb_top: vec4f,
    amb_low: vec4f,    // rgb, backdrop light on her
    lights: array<vec4f, 16>, // 4 x (dir+intensity, u+half, v+half, colour)
    mats: array<vec4f, 28>,   // 7 x 4
    wave: array<vec4f, 16>,
    veil: vec4f,       // on the DAW: a rectangle in window pixels where visor.w fades her out
};

fn veiled(p: vec2f) -> f32 {
    let d = max(f.veil.xy - p, p - f.veil.zw);
    return 1.0 - f.visor.w * clamp(0.5 - max(d.x, d.y) / 6.0, 0.0, 1.0);
}

@group(0) @binding(0) var<uniform> f: Frame;
@group(0) @binding(1) var samp: sampler;

struct Mat {
    base: vec3f, trans: f32,
    absorb: vec3f, rough: f32,
    metal: f32, ior: f32, disp: f32, irid: f32,
    hollow: f32, coat: f32, sheen: f32, glow: f32,
};

fn material(slot: u32) -> Mat {
    let a = f.mats[slot * 4u];
    let b = f.mats[slot * 4u + 1u];
    let c = f.mats[slot * 4u + 2u];
    let d = f.mats[slot * 4u + 3u];
    return Mat(a.xyz, a.w, b.xyz, b.w, c.x, c.y, c.z, c.w, d.x, d.y, d.z, d.w);
}

fn hash3(p: vec3f) -> f32 {
    var q = fract(p * vec3f(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3f) -> f32 {
    let i = floor(p);
    let u = fract(p);
    let w = u * u * (3.0 - 2.0 * u);
    let a = mix(hash3(i), hash3(i + vec3f(1.0, 0.0, 0.0)), w.x);
    let b = mix(hash3(i + vec3f(0.0, 1.0, 0.0)), hash3(i + vec3f(1.0, 1.0, 0.0)), w.x);
    let c = mix(hash3(i + vec3f(0.0, 0.0, 1.0)), hash3(i + vec3f(1.0, 0.0, 1.0)), w.x);
    let d = mix(hash3(i + vec3f(0.0, 1.0, 1.0)), hash3(i + vec3f(1.0, 1.0, 1.0)), w.x);
    return mix(mix(a, b, w.y), mix(c, d, w.y), w.z);
}

fn luma(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }

struct FullOut { @builtin(position) pos: vec4f, @location(0) uv: vec2f };

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return FullOut(vec4f(p * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), p);
}

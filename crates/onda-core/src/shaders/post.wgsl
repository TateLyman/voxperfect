// Water simulation, mip chains, bloom, grade and the interface layer.

struct Post { a: vec4f, b: vec4f, drops: array<vec4f, 8> };
@group(1) @binding(0) var<uniform> post: Post;
@group(1) @binding(1) var src: texture_2d<f32>;
@group(1) @binding(2) var src2: texture_2d<f32>;

// Damped wave equation. r: height, g: velocity.
@fragment
fn fs_water(i: FullOut) -> @location(0) vec4f {
    let s = vec2f(textureDimensions(src));
    let e = 1.0 / s;
    let c = textureSampleLevel(src, samp, i.uv, 0.0).rg;
    let l = textureSampleLevel(src, samp, i.uv - vec2f(e.x, 0.0), 0.0).r + textureSampleLevel(src, samp, i.uv + vec2f(e.x, 0.0), 0.0).r
          + textureSampleLevel(src, samp, i.uv - vec2f(0.0, e.y), 0.0).r + textureSampleLevel(src, samp, i.uv + vec2f(0.0, e.y), 0.0).r;
    var vel = c.g + (l * 0.25 - c.r) * post.a.x;
    vel *= post.a.y;
    var h = (c.r + vel) * post.a.z;
    let asp = vec2f(s.x / s.y, 1.0);
    for (var k = 0; k < 8; k++) {
        let d = post.drops[k];
        if (d.w == 0.0) { continue; }
        let r = length((i.uv - d.xy) * asp) / d.z;
        h += d.w * (1.0 - r * r) * exp(-r * r * 1.4);
    }
    return vec4f(clamp(h, -2.0, 2.0), clamp(vel, -2.0, 2.0), 0.0, 1.0);
}

// 13-tap downsample; stable under motion
@fragment
fn fs_down(i: FullOut) -> @location(0) vec4f {
    let e = post.a.xy;
    let l = post.a.z;
    var c = textureSampleLevel(src, samp, i.uv, l) * 0.125;
    var o = array<vec2f, 4>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(-1.0, 1.0), vec2f(1.0, 1.0));
    var q = array<vec2f, 4>(vec2f(-2.0, 0.0), vec2f(2.0, 0.0), vec2f(0.0, -2.0), vec2f(0.0, 2.0));
    for (var k = 0; k < 4; k++) {
        c += textureSampleLevel(src, samp, i.uv + o[k] * e, l) * 0.125;
        c += textureSampleLevel(src, samp, i.uv + o[k] * e * 2.0, l) * 0.03125;
        c += textureSampleLevel(src, samp, i.uv + q[k] * e, l) * 0.0625;
    }
    return c;
}

// plain 2x2 box for mip chains
@fragment
fn fs_half(i: FullOut) -> @location(0) vec4f { return textureSampleLevel(src, samp, i.uv, post.a.z); }

@fragment
fn fs_bright(i: FullOut) -> @location(0) vec4f {
    let e = post.a.xy;
    var c = vec3f(0.0);
    var w = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2f(f32(k & 1) * 2.0 - 1.0, f32(k >> 1u) * 2.0 - 1.0);
        let s = textureSampleLevel(src, samp, i.uv + o * e, 0.0).rgb;
        let g = 1.0 / (1.0 + luma(s));   // one hot pixel must not flicker the glow
        c += s * g;
        w += g;
    }
    c /= w;
    let l = luma(c);
    return vec4f(c * smoothstep(post.a.z, post.a.z + 1.2, l), 1.0);
}

@fragment
fn fs_up(i: FullOut) -> @location(0) vec4f {
    let e = post.a.xy;
    var c = textureSampleLevel(src, samp, i.uv, 0.0).rgb * 0.25;
    for (var k = 0; k < 4; k++) {
        let d = vec2f(f32(k & 1) * 2.0 - 1.0, f32(k >> 1u) * 2.0 - 1.0);
        c += textureSampleLevel(src, samp, i.uv + d * e, 0.0).rgb * 0.125;
        c += textureSampleLevel(src, samp, i.uv + vec2f(d.x * f32(1 - (k >> 1u)) , d.x * f32(k >> 1u)) * e * 1.4, 0.0).rgb * 0.0625;
    }
    return vec4f(c * post.a.z, 1.0);
}

// DAW pixels pass through untouched; only real highlights roll off.
fn grade(c0: vec3f) -> vec3f {
    let c = max(c0, vec3f(0.0));
    let p = max(c.r, max(c.g, c.b));
    let s = 0.76;
    if (p <= s) { return c; }
    let d = 1.0 - s;
    let np = 1.0 - d * d / (p + d - s);
    let g = 1.0 - 1.0 / (0.16 * (p - np) + 1.0);
    return mix(c * (np / p), vec3f(np), g);
}
fn enc(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(x, vec3f(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3f(0.0031308));
}

// a: bloom gain, grain, vignette, 1 when the target blends with the desktop   b: uv offset, uv scale
@fragment
fn fs_final(i: FullOut) -> @location(0) vec4f {
    let c = textureSampleLevel(src, samp, i.uv, 0.0);
    let glow = textureSampleLevel(src2, samp, i.uv, 0.0).rgb * post.a.x;
    if (post.a.w > 0.5) {
        let a = clamp(c.a, 0.0, 1.0);
        let solid = enc(grade(c.rgb / max(a, 1e-3) * f.scene.w)) * a;
        let g = enc(grade(glow)) ;
        let edge = smoothstep(vec2f(0.0), vec2f(0.05), i.uv) * smoothstep(vec2f(1.0), vec2f(0.95), i.uv);
        return vec4f(solid + g * (1.0 - solid) * edge.x * edge.y, a) * veiled(i.pos.xy);
    }
    var o = c.rgb * f.scene.w + glow;
    let q = (i.uv - 0.5) * vec2f(1.0, 0.85);
    o *= 1.0 - post.a.z * smoothstep(0.18, 0.85, dot(q, q) * 1.9);
    o = grade(o);
    var s = enc(o);
    let g = hash3(vec3f(floor(i.uv * f.screen.xy), fract(f.eye.w * 7.13) * 61.0)) - 0.5;
    s += g * post.a.y * (0.35 + 0.65 * (1.0 - luma(s)));
    return vec4f(s, 1.0);
}

// ---- interface -------------------------------------------------------------------------------
struct UIn { @location(0) rect: vec4f, @location(1) uv: vec4f, @location(2) col: vec4f, @location(3) shape: vec4f };
struct UOut { @builtin(position) pos: vec4f, @location(0) uv: vec2f, @location(1) col: vec4f, @location(2) @interpolate(flat) shape: vec4f, @location(3) p: vec2f, @location(4) @interpolate(flat) half: vec2f };

@vertex
fn vs_ui(v: UIn, @builtin(vertex_index) k: u32) -> UOut {
    let c = vec2f(f32(k & 1u), f32(k >> 1u));
    let pad = select(0.0, 1.0, v.shape.x < 0.5);
    let sz = v.rect.zw + pad * 2.0;
    let p = v.rect.xy - pad + c * sz;
    let ndc = p * post.a.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    return UOut(vec4f(ndc, 0.0, 1.0), mix(v.uv.xy, v.uv.zw, c), v.col, v.shape, (c - 0.5) * sz, v.rect.zw * 0.5);
}
// shape.x: 0 rounded box (y radius, z stroke), 1 glyph, 2 material ball (y slot-less tint)
@fragment
fn fs_ui(i: UOut) -> @location(0) vec4f {
    var a = 1.0;
    if (i.shape.x > 2.5) {
        // live picture, corners cut to the button
        let q = abs(i.p) - i.half + i.shape.y;
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - i.shape.y;
        let c = textureSampleLevel(src2, samp, i.uv, 0.0).rgb * i.col.rgb;
        let k = clamp(0.5 - d, 0.0, 1.0) * i.col.a;
        return vec4f(c * k, k);
    } else if (i.shape.x > 0.5) {
        a = textureSampleLevel(src, samp, i.uv, 0.0).r;
    } else {
        let q = abs(i.p) - i.half + i.shape.y;
        let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - i.shape.y;
        a = clamp(0.5 - d, 0.0, 1.0);
        if (i.shape.z > 0.0) { a *= clamp(d + i.shape.z + 0.5, 0.0, 1.0); }
    }
    let al = i.col.a * a;
    return vec4f(i.col.rgb * al, al);
}

// NV12 for the video encoder, BT.709 studio range, four bytes to a texel: luma rows, then chroma
fn yuv(p: vec2f) -> vec3f {
    let c = textureSampleLevel(src, samp, p / post.a.xy, 0.0).rgb;
    let y = dot(c, vec3f(0.2126, 0.7152, 0.0722));
    return vec3f(16.0 / 255.0 + y * 219.0 / 255.0, 128.0 / 255.0 + (c.b - y) / 1.8556 * 224.0 / 255.0, 128.0 / 255.0 + (c.r - y) / 1.5748 * 224.0 / 255.0);
}
@fragment
fn fs_nv12(i: FullOut) -> @location(0) vec4f {
    let q = floor(i.pos.xy);
    if (q.y < post.a.y) {
        let p = vec2f(q.x * 4.0 + 0.5, q.y + 0.5);
        return vec4f(yuv(p).x, yuv(p + vec2f(1.0, 0.0)).x, yuv(p + vec2f(2.0, 0.0)).x, yuv(p + vec2f(3.0, 0.0)).x);
    }
    let p = vec2f(q.x * 4.0 + 1.0, (q.y - post.a.y) * 2.0 + 1.0);
    return vec4f(yuv(p).yz, yuv(p + vec2f(2.0, 0.0)).yz);
}

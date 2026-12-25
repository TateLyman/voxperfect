// Her: skinning, thickness, two layers of refraction, chrome, resin, dust.

struct Pose {
    now: array<vec4f, 183>,
    loose: array<vec4f, 183>,
    place: vec4f,   // offset xyz, yaw
    look: vec4f,    // opacity, mirror (1 = flipped through the floor), dissolve, edge-only
    lo: vec4f,
    span: vec4f,
};
@group(2) @binding(0) var<uniform> pose: Pose;

@group(3) @binding(0) var front_tex: texture_2d<f32>;
@group(3) @binding(1) var back_tex: texture_2d<f32>;
@group(3) @binding(2) var scene_tex: texture_2d<f32>;

struct VIn {
    @location(0) pos: vec4f,
    @location(1) nrm: vec4f,
    @location(2) joints: vec4u,
    @location(3) weights: vec4f,
};
struct VOut {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(perspective, centroid) world: vec3f,
    @location(1) @interpolate(perspective, centroid) nrm: vec3f,
    @location(2) rest: vec3f,
    @location(3) occ: f32,
    @location(4) @interpolate(flat) slot: u32,
};

fn turn(v: vec3f) -> vec3f {
    let s = sin(pose.place.w);
    let c = cos(pose.place.w);
    return vec3f(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

struct Skinned { p: vec3f, n: vec3f, rest: vec3f, slot: u32, occ: f32 };

fn skin(v: VIn) -> Skinned {
    let rest = pose.lo.xyz + v.pos.xyz * pose.span.xyz;
    var m0 = vec4f(0.0); var m1 = vec4f(0.0); var m2 = vec4f(0.0);
    for (var k = 0u; k < 4u; k++) {
        let j = v.joints[k] * 3u;
        let w = v.weights[k];
        m0 += mix(pose.now[j], pose.loose[j], v.pos.w) * w;
        m1 += mix(pose.now[j + 1u], pose.loose[j + 1u], v.pos.w) * w;
        m2 += mix(pose.now[j + 2u], pose.loose[j + 2u], v.pos.w) * w;
    }
    let h = vec4f(rest, 1.0);
    var p = vec3f(dot(m0, h), dot(m1, h), dot(m2, h));
    let n = v.nrm.xyz;
    var nn = normalize(vec3f(dot(m0.xyz, n), dot(m1.xyz, n), dot(m2.xyz, n)));
    let code = u32(round(max(v.nrm.w, 0.0) * 32767.0));
    let slot = code / 4096u;
    // the puffer breathes with the low end
    if (slot == 2u) { p += nn * (0.004 * f.sound.y + 0.007 * f.hits.x); }
    p = turn(p) + pose.place.xyz;
    nn = turn(nn);
    if (pose.look.y > 0.5) { p.y = -p.y; nn.y = -nn.y; }
    return Skinned(p, nn, rest, slot, f32(code % 4096u) / 4095.0);
}

@vertex
fn vs_dancer(v: VIn) -> VOut {
    let s = skin(v);
    return VOut(f.view_proj * vec4f(s.p, 1.0), s.p, s.n, s.rest, s.occ, s.slot);
}

fn gone(rest: vec3f) -> bool {
    if (pose.look.z <= 0.001) { return false; }
    let n = noise3(rest * 14.0) * 0.65 + noise3(rest * 47.0) * 0.35;
    return n < pose.look.z * 1.15 - 0.05;
}

fn depth_of(p: vec3f) -> f32 { return dot(p - f.eye.xyz, f.fwd.xyz) - f.fwd.w; }

@fragment
fn fs_shape(i: VOut) -> @location(0) vec4f {
    if (gone(i.rest)) { discard; }
    return vec4f(normalize(i.nrm), depth_of(i.world));
}

// ---- light casters ---------------------------------------------------------------------------
@vertex
fn vs_shadow(v: VIn) -> VOut {
    let s = skin(v);
    return VOut(f.light_vp * vec4f(s.p, 1.0), s.p, s.n, s.rest, s.occ, s.slot);
}
@fragment
fn fs_shadow(i: VOut) -> @location(0) vec4f {
    if (gone(i.rest)) { discard; }
    let m = material(i.slot);
    let l = f.lights[0].xyz;
    let k = abs(dot(normalize(i.nrm), l));
    let tint = exp(-m.absorb * 0.8);
    let lens = pow(k, 9.0) * 1.0 + pow(1.0 - k, 5.0) * 0.55;
    return vec4f(tint * lens * m.trans, 1.0 - m.trans * 0.42);
}
@vertex
fn vs_contact(v: VIn) -> VOut {
    let s = skin(v);
    return VOut(f.contact_vp * vec4f(s.p, 1.0), s.p, s.n, s.rest, s.occ, s.slot);
}
@fragment
fn fs_contact(i: VOut) -> @location(0) vec4f {
    return vec4f(exp(-max(i.world.y, 0.0) * 13.0) + 0.10 * exp(-max(i.world.y, 0.0) * 1.6), 0.0, 0.0, 1.0);
}

// ---- surface ---------------------------------------------------------------------------------
fn film(nv: f32, amt: f32) -> vec3f {
    let x = 1.55 * (1.0 - nv * 0.72) + 0.15;
    return mix(vec3f(1.0), 0.42 + 0.95 * (0.5 + 0.5 * cos(6.2832 * (x * vec3f(1.0, 1.19, 1.42) + vec3f(0.02, 0.10, 0.22)))), amt);
}

fn led(rest: vec3f) -> f32 {
    // dot matrix on the visor drawing the waveform
    let q = vec2f(rest.x / f.visor.z, (rest.y - f.visor.x) / f.visor.y);
    if (rest.z < 0.02 || abs(q.x) > 0.96) { return 0.0; }
    let cells = vec2f(46.0, 9.0);
    let g = q * cells * 0.5;
    let cell = floor(g) + 0.5;
    let u = clamp(cell.x / (cells.x * 0.5) * 0.5 + 0.5, 0.0, 0.999) * 63.0;
    let i = u32(u);
    let a = f.wave[i / 4u][i % 4u];
    let j = min(i + 1u, 63u);
    let w = mix(a, f.wave[j / 4u][j % 4u], fract(u)) * 3.6;
    let on = smoothstep(1.05, 0.55, abs(cell.y - round(w * (1.0 - pow(abs(q.x), 4.0)))));
    let r = length(fract(g) - 0.5);
    return on * smoothstep(0.46, 0.30, r);
}

fn surface(i: VOut, near: bool, px: vec2f) -> vec3f {
    var m = material(i.slot);
    let v = normalize(f.eye.xyz - i.world);
    var n = normalize(i.nrm);
    // where the surface turns faster than the pixels can follow, highlights spread out
    // instead of sparkling
    let turnx = dpdx(n);
    let turny = dpdy(n);
    let fast = min(dot(turnx, turnx) + dot(turny, turny), 1.0);
    m.rough = min(sqrt(m.rough * m.rough + fast * 0.30), 0.75);
    let coat_rough = min(sqrt(0.0016 + fast * 0.30), 0.75);
    let nv0 = dot(n, v);
    if (nv0 < 0.02) { n = normalize(n + v * (0.02 - nv0)); }
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let r = reflect(-v, n);
    let shine = pow(1.0 - nv, 5.0);
    let occ = i.occ;
    let spec_occ = clamp(pow(nv + occ, 1.6) - 1.0 + occ, 0.0, 1.0);

    let f0d = pow((m.ior - 1.0) / (m.ior + 1.0), 2.0);
    let f0 = mix(vec3f(f0d), m.base, m.metal);
    var fr = f0 + (max(vec3f(1.0 - m.rough), f0) - f0) * shine;
    fr *= film(nv, m.irid);
    var spec = env(i.world, r, m.rough) * mix(0.30, 1.0, spec_occ);
    if (m.coat > 0.0) {
        let cf = 0.04 + 0.96 * shine;
        spec = mix(spec, spec * (1.0 - cf) + env(i.world, r, coat_rough) * cf / max(luma(fr), 0.04), m.coat);
    }

    var body = vec3f(0.0);
    if (m.trans < 0.999) {
        let wrap = env(i.world, n, 1.0) * 0.75 + env(i.world, normalize(n + vec3f(0.0, 0.7, 0.3)), 1.0) * 0.45;
        let ao = mix(vec3f(occ), vec3f(1.0), m.base * (1.0 - occ) * 0.6);
        body = m.base * wrap * ao * (1.0 - m.metal);
        body += m.sheen * m.base * pow(1.0 - nv, 2.5) * wrap;
    }
    if (m.trans > 0.001) {
        var t = 0.06;
        var nb = -v;
        if (near) {
            let b = textureLoad(back_tex, vec2i(px), 0);
            if (b.w < 8.0) {
                t = clamp(b.w - depth_of(i.world), 0.004, 0.30);
                nb = b.xyz;
            } else {
                // a sliver of the silhouette with nothing sampled behind it: it is thin there
                t = 0.004;
                nb = normalize(n - 2.0 * nv * v);
            }
        }
        nb = normalize(mix(nb, -v, m.hollow));
        if (dot(nb, v) > -0.05) { nb = normalize(nb - v * (dot(nb, v) + 0.05)); }
        let path = mix(t, min(0.012 / max(nv, 0.10), 0.10), m.hollow * 0.6);
        var sum = vec3f(0.0);
        var wsum = vec3f(0.0);
        let steps = select(1, 7, near);
        for (var k = 0; k < steps; k++) {
            let x = select(0.5, (f32(k) + 0.5) / 7.0, near);
            let ior = m.ior + (x - 0.5) * m.disp;
            let w = select(vec3f(1.0), max(vec3f(0.0), 1.0 - abs(vec3f(x) - vec3f(0.20, 0.50, 0.80)) * vec3f(3.1, 2.9, 3.1)), near);
            let a = refract(-v, n, 1.0 / ior);
            let q = i.world + a * path;
            var o = refract(a, -nb, ior);
            var tir = 0.0;
            if (dot(o, o) < 0.5) { o = reflect(a, -nb); tir = 1.0; }
            // where the bent ray meets whatever is behind her
            let reach = clamp((f.wall.z - q.z) / min(o.z, -0.16), 0.05, 0.62);
            let h = f.view_proj * vec4f(q + o * reach, 1.0);
            let raw = h.xy / h.w * vec2f(0.5, -0.5) + 0.5;
            let uv = 1.0 - abs(1.0 - abs(raw));   // mirror at the frame edge
            var c = vec3f(0.0);
            if (near) { c = textureSampleLevel(scene_tex, samp, uv, max(min(m.rough, 0.35) * 7.0, 0.55)).rgb; }
            else if (f.scene.x < 1.5 && f.scene.x > 0.5) { c = vec3f(0.60) * (1.0 - 0.94 * wall_type(q + o * ((f.wall.z - q.z) / min(o.z, -0.1)))); }
            else { c = env(i.world, o, max(m.rough, 0.05)); }
            // panels seen through the glass
            c = mix(c, env(i.world, o, 0.12), clamp(tir * 0.75 + 0.05, 0.0, 1.0));
            sum += c * w;
            wsum += w;
        }
        var through = sum / wsum;
        through *= exp(-m.absorb * (path * 9.0 + 0.10));
        // glass gathers dark and light at the rim
        through *= mix(1.0, smoothstep(0.0, 0.36, nv), 0.46);
        through += m.absorb.x * 0.0 + exp(-m.absorb * 0.5) * lights_only(normalize(n * 0.7 - v), 0.55) * 0.035;
        body = mix(body, through * mix(vec3f(1.0), m.base, 0.0), m.trans);
    }
    var c = body * (1.0 - clamp(fr, vec3f(0.0), vec3f(1.0))) + spec * fr;

    if (i.slot == 6u) {
        let on = led(i.rest);
        c = mix(c, f.accent.rgb * 0.0 + c * 0.35, on * 0.6) + mix(f.accent.rgb, vec3f(1.0), 0.18) * on * f.accent.w * (0.55 + 1.3 * f.hits.x + 0.6 * f.sound.x);
    }
    c += m.base * m.glow * (0.10 + 0.9 * f.hits.x);
    return min(c, vec3f(7.0));
}

// the layer behind the first one, so you can see her through herself
@fragment
fn fs_inner(i: VOut) -> @location(0) vec4f {
    if (gone(i.rest)) { discard; }
    let first = textureLoad(front_tex, vec2i(i.clip.xy), 0).w;
    if (depth_of(i.world) < first + 0.014) { discard; }
    return vec4f(surface(i, false, i.clip.xy), 1.0);
}

@fragment
fn fs_dancer(i: VOut) -> @location(0) vec4f {
    if (gone(i.rest)) { discard; }
    let c = surface(i, true, i.clip.xy);
    // burning edge while she comes apart
    var e = 0.0;
    if (pose.look.z > 0.001) {
        let n = noise3(i.rest * 14.0) * 0.65 + noise3(i.rest * 47.0) * 0.35;
        e = smoothstep(0.05, 0.0, n - (pose.look.z * 1.15 - 0.05));
    }
    return vec4f(c + f.accent.rgb * e * 5.0, 1.0);
}

// reflections do not need refraction
@fragment
fn fs_mirror(i: VOut) -> @location(0) vec4f {
    if (gone(i.rest) || i.world.y > 0.02) { discard; }
    let m = material(i.slot);
    let v = normalize(f.eye.xyz - i.world);
    let n = normalize(i.nrm);
    let nv = clamp(abs(dot(n, v)), 0.0, 1.0);
    let r = reflect(-v, n);
    let fr = mix(0.05, 1.0, max(m.metal * 0.85, pow(1.0 - nv, 4.0)));
    var c = env(i.world, vec3f(r.x, -r.y, r.z), max(m.rough, 0.15)) * fr;
    c += mix(m.base * env(i.world, vec3f(n.x, -n.y, n.z), 1.0) * (1.0 - m.metal), env(i.world, -v, 0.4) * exp(-m.absorb), m.trans) * (1.0 - fr) * i.occ;
    return vec4f(min(c, vec3f(4.0)), exp(i.world.y * 0.55));
}

// echoes: only the contour, the way chronophotographs look
@fragment
fn fs_echo(i: VOut) -> @location(0) vec4f {
    let v = normalize(f.eye.xyz - i.world);
    let nv = abs(dot(normalize(i.nrm), v));
    let rim = pow(1.0 - nv, 2.6);
    let a = clamp(rim * pose.look.x, 0.0, 1.0);
    let ink = select(vec3f(1.0), vec3f(0.05), f.scene.x > 0.5 && f.scene.x < 1.5);
    let c = mix(ink, f.accent.rgb, pose.look.w);
    return vec4f(c * a, a);
}

// ---- dust: every vertex becomes a grain ------------------------------------------------------
struct DOut { @builtin(position) clip: vec4f, @location(0) q: vec2f, @location(1) c: vec4f };

@vertex
fn vs_dust(v: VIn, @builtin(vertex_index) k: u32, @builtin(instance_index) id: u32) -> DOut {
    let s = skin(v);
    let h = vec3f(hash3(s.rest * 917.0), hash3(s.rest.yzx * 733.0 + 3.0), hash3(s.rest.zxy * 811.0 + 9.0));
    let n = noise3(s.rest * 14.0) * 0.65 + noise3(s.rest * 47.0) * 0.35;
    let d = pose.look.z * 1.15 - 0.05;
    let age = clamp((d - n) * 2.4, 0.0, 1.6);
    let t = f.eye.w * 0.35;
    let flow = vec3f(noise3(s.rest * 3.1 + vec3f(0.0, t, 0.0)), noise3(s.rest * 3.1 + vec3f(5.0, t, 2.0)), noise3(s.rest * 3.1 + vec3f(9.0, t, 7.0))) - 0.5;
    var p = s.p + (s.n * (0.25 + 0.7 * h.x) + flow * 2.2 + vec3f(0.0, 0.55, 0.0)) * age * age * 0.9;
    p += s.n * (0.004 + 0.02 * h.y * f.hits.x);
    let size = (0.0011 + 0.0034 * h.z * h.z * h.z) * smoothstep(0.0, 0.03, age) * (1.0 - age / 1.6);
    let corner = vec2f(f32(k & 1u), f32(k >> 1u)) * 2.0 - 1.0;
    let right = normalize(cross(f.fwd.xyz, vec3f(0.0, 1.0, 0.0)));
    let up = cross(right, f.fwd.xyz);
    p += (right * corner.x + up * corner.y) * size;
    let m = material(s.slot);
    let l = env(p, s.n, 0.35) + 0.25;
    let c = mix(l * mix(vec3f(1.0), m.base, 0.5), f.accent.rgb * 3.0, step(0.93, h.y));
    return DOut(f.view_proj * vec4f(p, 1.0), corner, vec4f(min(c, vec3f(5.0)), 1.0));
}
@fragment
fn fs_dust(i: DOut) -> @location(0) vec4f {
    let a = smoothstep(1.0, 0.55, length(i.q));
    if (a <= 0.0) { discard; }
    return vec4f(i.c.rgb * a, a);
}

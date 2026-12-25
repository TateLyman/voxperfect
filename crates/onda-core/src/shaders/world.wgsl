// The room: studio lights, the DAW as a surface, water, shadow and caustics.

@group(1) @binding(0) var daw_tex: texture_2d<f32>;
@group(1) @binding(1) var water_tex: texture_2d<f32>;
@group(1) @binding(2) var shadow_tex: texture_2d<f32>;
@group(1) @binding(3) var contact_tex: texture_2d<f32>;
@group(1) @binding(4) var mirror_tex: texture_2d<f32>;
@group(1) @binding(5) var type_tex: texture_2d<f32>;

fn daw(uv: vec2f, lod: f32) -> vec3f {
    return textureSampleLevel(daw_tex, samp, uv, lod).rgb;
}

fn softbox(d: vec3f, i: u32, soft: f32) -> f32 {
    let a = f.lights[i * 4u];
    let b = f.lights[i * 4u + 1u];
    let c = f.lights[i * 4u + 2u];
    let k = dot(d, a.xyz);
    if (k <= 0.02) { return 0.0; }
    let p = vec2f(dot(d, b.xyz), dot(d, c.xyz)) / k;
    let e = abs(p) - vec2f(b.w, c.w);
    let m = smoothstep(soft, -soft, e.x) * smoothstep(soft, -soft, e.y);
    // brighter in the middle, like a diffused panel
    let q = p / vec2f(b.w, c.w);
    return m * (0.72 + 0.28 * exp(-dot(q, q) * 0.9));
}

fn lights_only(d: vec3f, rough: f32) -> vec3f {
    var c = vec3f(0.0);
    let soft = 0.018 + rough * rough * 1.7;
    for (var i = 0u; i < 4u; i++) {
        let l = f.lights[i * 4u];
        let h = vec2f(f.lights[i * 4u + 1u].w, f.lights[i * 4u + 2u].w);
        let spread = (h.x * h.y) / ((h.x + soft) * (h.y + soft));
        c += f.lights[i * 4u + 3u].rgb * l.w * softbox(d, i, soft) * mix(1.0, spread, 0.85);
    }
    return c;
}

// What she reflects. The DAW lights her from behind in cinema, and wraps around her on the desktop.
fn env(p: vec3f, d: vec3f, rough: f32) -> vec3f {
    var c = mix(f.amb_low.rgb, f.amb_top.rgb, smoothstep(-0.7, 0.8, d.y));
    // black flags either side of the camera and a dark horizon: contrast is what makes metal look like metal
    let ax = abs(d.x);
    let flag_ = smoothstep(0.30, 0.42, ax) * smoothstep(0.86, 0.72, ax) * smoothstep(0.86, 0.60, abs(d.y));
    let horizon = smoothstep(0.22, 0.02, abs(d.y + 0.16));
    c *= mix(1.0 - 0.90 * max(flag_, horizon * 0.85), 0.80, smoothstep(0.15, 0.75, rough));
    c += lights_only(d, rough);
    if (f.scene.z > 0.5) {
        let wrap = daw(vec2f(0.5 + d.x * 0.42, 0.5 - d.y * 0.42), 4.5 + rough * 3.0);
        c += wrap * f.amb_low.w * (0.55 + 0.45 * abs(d.z));
        if (f.scene.x > 1.5 && d.z < -0.04) {
            let h = p + d * ((f.wall.z - p.z) / d.z);
            let q = (h.xy - f.wall.xy) / vec2f(f.wall.w, f.wall2.x);
            let s = 0.04 + rough * 0.8;
            let m = smoothstep(1.0 + s, 1.0 - s, abs(q.x)) * smoothstep(1.0 + s, 1.0 - s, abs(q.y));
            c += daw(q * vec2f(0.5, -0.5) + 0.5, 1.0 + rough * 7.0) * m * f.wall2.y;
        }
    }
    return c;
}

// rgb: light focused through her, a: shade
fn throw_light(p: vec3f, softness: f32) -> vec4f {
    let c = f.light_vp * vec4f(p, 1.0);
    let uv = c.xy * vec2f(0.5, -0.5) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return vec4f(0.0); }
    let e = smoothstep(vec2f(0.0), vec2f(0.06), uv) * smoothstep(vec2f(1.0), vec2f(0.94), uv);
    let a = textureSampleLevel(shadow_tex, samp, uv, 1.6 + softness);
    let b = textureSampleLevel(shadow_tex, samp, uv, 3.4 + softness);
    let k = textureSampleLevel(shadow_tex, samp, uv, 0.8 + softness * 0.4);
    let shade = (a.a * 0.55 + b.a * 0.45);
    let focus = max(k.rgb - b.rgb * 0.75, vec3f(0.0)) * 2.4 + b.rgb * 0.22;
    return vec4f(focus, shade) * e.x * e.y;
}

fn touch(p: vec3f) -> f32 {
    let c = f.contact_vp * vec4f(p, 1.0);
    let uv = c.xy * vec2f(0.5, -0.5) + 0.5;
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return 0.0; }
    let a = textureSampleLevel(contact_tex, samp, uv, 1.0).r;
    let b = textureSampleLevel(contact_tex, samp, uv, 3.0).r;
    let c2 = textureSampleLevel(contact_tex, samp, uv, 4.6).r;
    return clamp(a * 0.45 + b * 0.45 + c2 * 0.5, 0.0, 1.0);
}

// height, and its slope across the surface
fn water_at(uv: vec2f) -> vec3f {
    if (any(uv < vec2f(0.0)) || any(uv > vec2f(1.0))) { return vec3f(0.0); }
    let s = vec2f(textureDimensions(water_tex));
    let e = 1.0 / s;
    let h = textureSampleLevel(water_tex, samp, uv, 0.0).r;
    let dx = textureSampleLevel(water_tex, samp, uv + vec2f(e.x, 0.0), 0.0).r - textureSampleLevel(water_tex, samp, uv - vec2f(e.x, 0.0), 0.0).r;
    let dy = textureSampleLevel(water_tex, samp, uv + vec2f(0.0, e.y), 0.0).r - textureSampleLevel(water_tex, samp, uv - vec2f(0.0, e.y), 0.0).r;
    let edge = smoothstep(vec2f(0.0), vec2f(0.02), uv) * smoothstep(vec2f(1.0), vec2f(0.98), uv);
    return vec3f(h, vec2f(dx, dy)) * edge.x * edge.y;
}

struct Ray { o: vec3f, d: vec3f };
fn ray_at(uv: vec2f) -> Ray {
    let ndc = uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let a = f.inv_view_proj * vec4f(ndc, 0.05, 1.0);
    let b = f.inv_view_proj * vec4f(ndc, 0.95, 1.0);
    let o = a.xyz / a.w;
    return Ray(o, normalize(b.xyz / b.w - o));
}

fn wall_type(p: vec3f) -> f32 {
    let q = (p.xy - f.wall.xy) / vec2f(f.wall.w, f.wall2.x);
    if (any(abs(q) > vec2f(1.0))) { return 0.0; }
    return textureSampleLevel(type_tex, samp, q * vec2f(0.5, -0.5) + 0.5, 0.0).r;
}

// ---- studio: a seamless paper sweep with type printed on it ----------------------------------
fn studio(o: vec3f, d: vec3f, uv: vec2f) -> vec3f {
    let r = 1.5;
    let wz = f.wall.z;
    var p = o;
    var n = vec3f(0.0, 0.0, 1.0);
    let c = vec2f(r, wz + r); // cove centre (y, z)
    let tf = select(1e6, -o.y / d.y, d.y < -1e-4);
    let pf = o + d * tf;
    if (pf.z > wz + r) {
        p = pf;
        n = vec3f(0.0, 1.0, 0.0);
    } else {
        let tw = (wz - o.z) / min(d.z, -1e-4);
        p = o + d * tw;
        if (p.y < r) {
            let a = vec2f(o.y - c.x, o.z - c.y);
            let b = vec2f(d.y, d.z);
            let A = dot(b, b);
            let B = dot(a, b);
            let C = dot(a, a) - r * r;
            let t = (-B + sqrt(max(B * B - A * C, 0.0))) / A;
            p = o + d * t;
            n = normalize(vec3f(0.0, c.x - p.y, c.y - p.z));
        }
    }
    let q = (p - vec3f(0.0, 1.25, wz)) / vec3f(4.6, 3.4, 5.2);
    var lit = 0.94 - 0.40 * dot(q.xy, q.xy) - 0.10 * n.y + 0.05 * p.x * 0.4;
    lit = lit * (0.985 + 0.03 * f.hits.x * exp(-dot(q.xy, q.xy) * 3.0));
    var paper = vec3f(0.735, 0.742, 0.752) * lit;
    let ink = wall_type(p) * step(n.y, 0.5) * f.water.w;
    paper = mix(paper, vec3f(0.018, 0.018, 0.020) + f.accent.rgb * f.accent.w * 0.0, ink * 0.965);
    let s = throw_light(p, 1.1);
    let k = select(0.0, touch(p), n.y > 0.6);
    paper *= 1.0 - s.a * 0.40;
    paper *= 1.0 - k * 0.62;
    paper += s.rgb * 0.30 * (1.0 - k);
    if (n.y > 0.6) {
        // polished paint: a faint double of her
        let m = textureSampleLevel(mirror_tex, samp, uv, 2.2 + clamp(length(p.xz) * 0.4, 0.0, 1.5));
        paper = mix(paper, m.rgb, m.a * 0.13);
    }
    return paper;
}

// ---- cinema: the DAW as a wall of light over black water -------------------------------------
fn screen_wall(p: vec3f, lod: f32) -> vec4f {
    let q = (p.xy - f.wall.xy) / vec2f(f.wall.w, f.wall2.x);
    let inside = smoothstep(1.002, 0.998, abs(q.x)) * smoothstep(1.003, 0.997, abs(q.y));
    let c = daw(q * vec2f(0.5, -0.5) + 0.5, lod);
    return vec4f(c * f.wall2.y, inside);
}

fn haze(o: vec3f, d: vec3f) -> vec3f {
    // light hanging in the air near the wall
    let t = (f.wall.z - o.z) / min(d.z, -0.05);
    let p = o + d * t;
    let q = (p.xy - f.wall.xy) / vec2f(f.wall.w, f.wall2.x);
    let over = max(abs(q) - 1.0, vec2f(0.0)) * vec2f(f.wall.w, f.wall2.x);
    let c = daw(clamp(q, vec2f(-1.0), vec2f(1.0)) * vec2f(0.5, -0.5) + 0.5, 6.0);
    return c * f.wall2.y * (0.16 + 0.10 * f.sound.y) * exp(-length(over) * 0.85);
}

fn cinema(o: vec3f, d: vec3f, uv: vec2f) -> vec3f {
    let air = haze(o, d);
    let tw = (f.wall.z - o.z) / min(d.z, -1e-4);
    let pw = o + d * tw;
    if (pw.y > 0.0 || d.y >= 0.0) {
        let w = screen_wall(pw, 0.0);
        // a seam of falloff at the edge so it reads as a physical screen
        return mix(air, w.rgb + air * 0.35, w.a);
    }
    let t = -o.y / d.y;
    let p = o + d * t;
    let wuv = (p.xz - f.water.xy) / (2.0 * f.wall2.zw) + 0.5;
    let w = water_at(wuv);
    let far = smoothstep(2.0, 14.0, t);
    let micro = (vec2f(noise3(vec3f(p.xz * 9.0, f.eye.w * 0.6)), noise3(vec3f(p.zx * 9.0 + 7.0, f.eye.w * 0.6))) - 0.5) * 0.020;
    let slope = w.yz * f.water.z * (1.0 - far * 0.5) + micro * (0.4 + f.sound.y);
    let n = normalize(vec3f(-slope.x, 1.0, -slope.y));
    let r = reflect(d, n);
    let fres = 0.16 + 0.84 * pow(1.0 - clamp(dot(n, -d), 0.0, 1.0), 4.0);
    var refl = vec3f(0.0);
    let up = vec3f(r.x, abs(r.y), r.z);
    if (up.z < -0.02) {
        let h = p + up * ((f.wall.z - p.z) / up.z);
        let gap = length(h - p);
        let s = screen_wall(h, clamp(1.0 + gap * 0.55, 0.0, 6.0));
        refl = s.rgb * s.a + haze(p, up) * 0.7;
    }
    refl += lights_only(up, 0.25) * 0.10;
    let shift = slope * vec2f(0.55, 0.35);
    let m = textureSampleLevel(mirror_tex, samp, uv + shift, 0.6);
    refl = mix(refl, m.rgb, m.a);
    let k = touch(p);
    let s = throw_light(p, 0.6);
    var c = refl * fres * (1.0 - 0.55 * k) + vec3f(0.0016, 0.0018, 0.0022);
    c += s.rgb * 0.10 * (1.0 - far);
    return c + air * 0.25;
}

// ---- on the DAW ------------------------------------------------------------------------------
struct Desk { colour: vec3f, own: vec4f };

fn desk(p: vec3f) -> Desk {
    let q = (p.xy - f.wall.xy) / vec2f(f.wall.w, f.wall2.x);
    let uv = q * vec2f(0.5, -0.5) + 0.5;
    let w = water_at(uv);
    let slope = w.yz * f.water.z;
    let bend = slope * vec2f(0.17, 0.17 * f.wall.w / f.wall2.x);
    var c = vec3f(0.0);
    if (f.scene.z > 0.5) {
        c = vec3f(daw(uv - bend * 0.90, 0.0).r, daw(uv - bend, 0.0).g, daw(uv - bend * 1.12, 0.0).b);
    }
    let n = normalize(vec3f(slope.x * 2.5, -slope.y * 2.5, 1.0));
    let glint = lights_only(reflect(vec3f(0.0, 0.0, -1.0), n), 0.10) * 0.16 * smoothstep(0.015, 0.16, length(slope));
    let s = throw_light(p, 1.5);
    let shade = s.a * 0.50;
    let light = s.rgb * 0.022 + glint;
    let moved = smoothstep(0.0025, 0.020, length(slope)) * f.scene.z;
    let lit = c * (1.0 - shade) + light;
    let la = clamp(max(shade, luma(light) * 1.3), 0.0, 1.0);
    return Desk(lit, vec4f(mix(light, lit, moved), mix(la, 1.0, moved)));
}

fn backdrop(uv: vec2f) -> vec3f {
    let r = ray_at(uv);
    if (f.scene.x < 0.5) { return desk(r.o + r.d * ((f.wall.z - r.o.z) / min(r.d.z, -1e-4))).colour; }
    if (f.scene.x < 1.5) { return studio(r.o, r.d, uv); }
    return cinema(r.o, r.d, uv);
}

@fragment
fn fs_backdrop(i: FullOut) -> @location(0) vec4f { return vec4f(backdrop(i.uv), 1.0); }

// what we actually own on screen: on the DAW only ripples, shade and light, never the whole window
@fragment
fn fs_own(i: FullOut) -> @location(0) vec4f {
    if (f.scene.x < 0.5) {
        let r = ray_at(i.uv);
        let k = desk(r.o + r.d * ((f.wall.z - r.o.z) / min(r.d.z, -1e-4)));
        if (f.water.w > 0.5) { return vec4f(k.colour, 1.0); }
        return k.own;   // the veil is laid over the finished picture, in window pixels
    }
    return vec4f(backdrop(i.uv), 1.0);
}

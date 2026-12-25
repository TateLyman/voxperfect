//! What the audience sees: wardrobe, light, camera, and how the track moves the room.
use crate::dance::{smooth, Beat, Dance, Direction};
use crate::ears::{Ears, Heard};
use crate::gpu::{Actor, Frame, Shot};
use bytemuck::Zeroable;
use glam::{Mat4, Vec2, Vec3, Vec4};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Set { Desk, Studio, Cinema }

pub const FITS: [&str; 5] = ["Clear", "Mercury", "Ink", "Jelly", "Pearl"];
pub const ACCENTS: [(&str, [f32; 3]); 6] = [
    ("Signal", [1.0, 0.115, 0.022]),
    ("Volt", [0.70, 0.95, 0.03]),
    ("Pool", [0.02, 0.36, 0.95]),
    ("Peony", [1.0, 0.10, 0.36]),
    ("Yolk", [1.0, 0.52, 0.02]),
    ("Bone", [0.82, 0.80, 0.74]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub fit: usize,
    pub accent: usize,
    /// How hard the low end hits the surface, 0..1.
    pub waves: f32,
    /// Chronophotograph trails, 0..1.
    pub echo: f32,
    /// 1, 3 or 5 dancers.
    pub crew: usize,
    /// Change clothes when the drop lands.
    pub switch_on_drop: bool,
    /// Break into dust when the drop lands.
    pub burst: bool,
}

impl Default for Look {
    fn default() -> Self { Look { fit: 0, accent: 0, waves: 0.6, echo: 0.0, crew: 1, switch_on_drop: false, burst: true } }
}

type M = [[f32; 4]; 4];
#[allow(clippy::too_many_arguments)]
const fn m(base: [f32; 3], trans: f32, absorb: [f32; 3], rough: f32, metal: f32, ior: f32, disp: f32, irid: f32, hollow: f32, coat: f32, sheen: f32, glow: f32) -> M {
    [[base[0], base[1], base[2], trans], [absorb[0], absorb[1], absorb[2], rough], [metal, ior, disp, irid], [hollow, coat, sheen, glow]]
}
const N: [f32; 3] = [0.0; 3];

/// skin, hair, jacket, pants, shoes, accent, visor
fn wardrobe(fit: usize, a: [f32; 3]) -> [M; 7] {
    let phones = m(a, 0.0, N, 0.28, 0.0, 1.5, 0.0, 0.0, 0.0, 0.9, 0.0, 0.10);
    let black = m([0.010, 0.010, 0.012], 0.0, N, 0.05, 0.0, 1.6, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    let g = |v: f32| [v, v, v * 1.02];
    let dye = |k: f32| [(1.02 - a[0]).max(0.02) * k, (1.02 - a[1]).max(0.02) * k, (1.02 - a[2]).max(0.02) * k];
    match fit {
        1 => [
            m(g(0.80), 0.0, N, 0.20, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            m(g(0.30), 0.0, N, 0.14, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            m([0.93, 0.935, 0.95], 0.0, N, 0.025, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            m(g(0.52), 0.0, N, 0.16, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            m(g(0.85), 0.0, N, 0.08, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            phones, black,
        ],
        2 => [
            m([0.80, 0.79, 0.78], 0.0, N, 0.36, 0.0, 1.5, 0.0, 0.0, 0.0, 0.35, 0.0, 0.0),
            m(g(0.012), 0.0, N, 0.22, 0.0, 1.6, 0.0, 0.0, 0.0, 0.7, 0.0, 0.0),
            m(g(0.010), 0.0, N, 0.10, 0.0, 1.62, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0),
            m(g(0.022), 0.0, N, 0.38, 0.0, 1.55, 0.0, 0.0, 0.0, 0.15, 3.0, 0.0),
            m(g(0.85), 0.0, N, 0.18, 0.0, 1.5, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0),
            phones,
            m(g(0.90), 0.0, N, 0.03, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        ],
        3 => [
            m([0.86, 0.85, 0.84], 0.35, [0.3, 0.3, 0.3], 0.30, 0.0, 1.45, 0.0, 0.0, 0.0, 0.6, 0.0, 0.0),
            m(a, 0.80, dye(2.6), 0.05, 0.0, 1.45, 0.03, 0.0, 0.0, 0.5, 0.0, 0.0),
            m(a, 0.94, dye(1.15), 0.0, 0.0, 1.42, 0.05, 0.0, 0.25, 0.3, 0.0, 0.0),
            m(a, 0.95, dye(1.35), 0.01, 0.0, 1.38, 0.05, 0.0, 0.25, 0.3, 0.0, 0.0),
            m(a, 0.86, dye(1.6), 0.02, 0.0, 1.45, 0.03, 0.0, 0.0, 0.5, 0.0, 0.0),
            m(g(0.86), 0.0, N, 0.22, 0.0, 1.5, 0.0, 0.0, 0.0, 0.9, 0.0, 0.0),
            black,
        ],
        4 => [
            m([0.86, 0.85, 0.84], 0.0, N, 0.32, 0.0, 1.5, 0.0, 0.25, 0.0, 0.5, 0.0, 0.0),
            m([0.84, 0.84, 0.86], 0.0, N, 0.20, 0.15, 1.6, 0.0, 0.8, 0.0, 0.6, 0.0, 0.0),
            m([0.82, 0.83, 0.86], 0.0, N, 0.12, 0.30, 1.9, 0.0, 1.0, 0.0, 0.8, 0.0, 0.0),
            m([0.80, 0.80, 0.82], 0.0, N, 0.26, 0.20, 1.8, 0.0, 0.85, 0.0, 0.4, 0.4, 0.0),
            m(g(0.88), 0.0, N, 0.15, 0.0, 1.6, 0.0, 0.6, 0.0, 0.8, 0.0, 0.0),
            phones, black,
        ],
        _ => [
            m([0.84, 0.84, 0.86], 0.45, [0.25, 0.18, 0.15], 0.32, 0.0, 1.45, 0.0, 0.0, 0.0, 0.7, 0.0, 0.0),
            m(g(0.46), 0.0, N, 0.12, 1.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            m(g(1.0), 1.0, [0.26, 0.11, 0.07], 0.0, 0.0, 1.42, 0.12, 0.0, 0.34, 0.0, 0.0, 0.0),
            m(g(1.0), 0.97, [0.86, 0.70, 0.60], 0.02, 0.0, 1.36, 0.09, 0.0, 0.40, 0.0, 0.0, 0.0),
            m(g(0.90), 0.25, [0.2, 0.15, 0.1], 0.12, 0.0, 1.5, 0.0, 0.0, 0.0, 0.8, 0.0, 0.0),
            phones, black,
        ],
    }
}

/// Where she stands on a screen of `w` x `h` pixels.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub w: f32,
    pub h: f32,
    /// Feet, in pixels from the top left.
    pub x: f32,
    pub y: f32,
    /// Her height in pixels.
    pub tall: f32,
}

pub const HEIGHT: f32 = 1.98;

pub struct Show {
    pub dance: Dance,
    pub ears: Ears,
    pub look: Look,
    pub direction: Direction,
    pub heard: Heard,
    pub beat: Beat,
    pub time: f32,
    mats: [M; 7],
    worn: usize,
    accent: Vec3,
    burst: f32,
    waves: f32,
    /// Hits on the surface this tick: where (world), radius (m), strength.
    landed: Vec<(Vec3, f32, f32)>,
    clock: f32,
    steps: u32,
    splash: bool,
    shot_at: (i64, f32),
    visor: [f32; 3],
}

/// The longest frame the water keeps up with, in seconds.
const LATEST: f32 = 0.08;

/// How hard a held bass note pushes the water during the last `dt` seconds. Summed over the frame,
/// so the push is the same however many frames there are.
fn hum(t: f32, dt: f32) -> f32 {
    const W: f32 = std::f32::consts::TAU * 6.5;
    4.5 * ((W * (t - dt)).cos() - (W * t).cos()) / W
}

impl Show {
    pub fn new(sample_rate: f32) -> Show {
        let dance = Dance::new();
        let rig = dance.rig();
        // find the visor from the mesh so the display sits on the lens
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        for v in rig.vertices.chunks_exact(24) {
            let u = |i: usize| u16::from_le_bytes([v[i], v[i + 1]]) as f32 / 65535.0;
            if i16::from_le_bytes([v[14], v[15]]) / 4096 == 6 {
                let p = rig.lo + Vec3::new(u(0), u(2), u(4)) * (rig.hi - rig.lo);
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let accent = ACCENTS[0].1;
        Show {
            dance, ears: Ears::new(sample_rate), look: Look::default(), direction: Direction::default(), heard: Heard::default(),
            beat: Beat { playing: false, ppq: 0.0, bpm: 120.0 }, time: 0.0, mats: wardrobe(0, accent), worn: 0, accent: accent.into(),
            burst: 0.0, waves: 0.0, landed: vec![], clock: 0.0, steps: 0, splash: false, shot_at: (i64::MIN, 0.0),
            visor: [(lo.y + hi.y) * 0.5, (hi.y - lo.y) * 0.5, hi.x],
        }
    }

    /// Moves the show forward. Call once per frame after feeding `ears`.
    pub fn tick(&mut self, dt: f32, beat: Beat) {
        self.time += dt;
        self.beat = beat;
        self.landed.clear();
        let h = self.ears.listen(dt);
        self.heard = h;
        self.dance.step(dt, beat, &h, &self.direction);
        if h.drop_hits > 0 {
            if self.look.switch_on_drop { self.worn += 1 }
            if self.look.burst { self.burst = 1.0 }
        }
        self.burst *= (-dt / 0.34).exp();
        let a: Vec3 = ACCENTS[self.look.accent % ACCENTS.len()].1.into();
        self.accent += (a - self.accent) * (1.0 - (-dt * 22.0).exp());
        let to = wardrobe((self.look.fit + self.worn) % FITS.len(), self.accent.into());
        let k = 1.0 - (-dt * 22.0).exp();
        for (m, t) in self.mats.iter_mut().flatten().flatten().zip(to.iter().flatten().flatten()) { *m += (t - *m) * k }

        // the low end lands where her feet are
        self.waves += (self.look.waves - self.waves) * k;
        let body = self.dance.past(0.0).expect("stepped");
        let low = if body.feet[0].y < body.feet[1].y { body.feet[0] } else { body.feet[1] };
        let hips = body.hips;
        if self.waves > 0.01 {
            if h.kick_hits > 0 { self.landed.push((low, 0.11, (0.55 + 0.75 * h.kick_force) * self.waves)) }
            if h.snare_hits > 0 { self.landed.push((if low == body.feet[0] { body.feet[1] } else { body.feet[0] }, 0.045, 0.30 * self.waves)) }
            if h.drop_hits > 0 { self.landed.push((hips, 0.42, 2.2 * self.waves)) }
            if h.bass > 0.25 { self.landed.push((low, 0.10, hum(self.time, dt) * h.bass * self.waves)) }
        }
        if std::mem::take(&mut self.splash) { self.landed.push((hips, 0.42, 2.6)) }
        // fixed-rate water, so ripples travel at the same speed at any frame rate; where that is too
        // much to catch up on, the hits get weaker in step, or they would pile up
        if dt > LATEST { for l in &mut self.landed { l.2 *= LATEST / dt } }
        self.clock = (self.clock + dt).min(LATEST);
        self.steps = (self.clock * 300.0) as u32;
        self.clock -= self.steps as f32 / 300.0;
    }

    #[cfg(test)]
    fn water(&self) -> (u32, f32) { (self.steps, self.landed.iter().map(|l| l.2.abs()).sum()) }

    /// Come apart now, whatever the music does.
    pub fn dust(&mut self) { self.burst = 1.0 }
    /// One big wave under her feet.
    pub fn splash(&mut self) { self.splash = true }

    /// Changing clothes by hand cancels whatever the drops did.
    pub fn wear(&mut self, fit: usize) {
        self.look.fit = fit;
        self.worn = 0;
    }
    pub fn wearing(&self) -> usize { (self.look.fit + self.worn) % FITS.len() }

    fn light(&self, dir: Vec3, power: f32, w: f32, h: f32, tilt: f32, col: [f32; 3]) -> [[f32; 4]; 4] {
        let d = dir.normalize();
        let r = d.cross(Vec3::Y).normalize();
        let u = r.cross(d);
        let (s, c) = tilt.sin_cos();
        let (r, u) = (r * c + u * s, u * c - r * s);
        [d.extend(power).into(), r.extend(w).into(), u.extend(h).into(), Vec4::new(col[0], col[1], col[2], 0.0).into()]
    }

    fn base(&self, set: Set, has_daw: bool) -> Frame {
        let mut f = Frame::zeroed();
        let h = &self.heard;
        f.sound = [h.level, h.bass, h.mid, h.air];
        f.hits = [h.kick, h.snare, h.hat, h.drop];
        f.accent = self.accent.extend(1.6).into();
        f.visor = [self.visor[0], self.visor[1], self.visor[2], 0.0];
        for (i, m) in self.mats.iter().enumerate() { f.mats[i * 4..i * 4 + 4].copy_from_slice(m) }
        for (i, v) in self.ears.wave.chunks(4).enumerate() { f.wave[i] = [v[0], v[1], v[2], v[3]] }
        let hit = 1.0 + 0.25 * h.snare;
        let (l, top, low, wrap): ([[[f32; 4]; 4]; 4], _, _, _) = match set {
            Set::Studio => ([
                self.light(Vec3::new(-0.62, 0.72, 0.62), 3.4, 0.55, 0.42, 0.10, [1.0, 0.99, 0.97]),
                self.light(Vec3::new(1.0, 0.18, 0.10), 2.4, 0.16, 0.95, 0.04, [0.96, 0.98, 1.0]),
                self.light(Vec3::new(-1.0, 0.10, -0.25), 2.0, 0.10, 0.85, -0.05, [1.0, 1.0, 1.0]),
                self.light(Vec3::new(0.15, 1.0, -0.10), 2.6, 0.75, 0.16, 0.0, [1.0, 1.0, 1.0]),
            ], [0.62, 0.63, 0.65], [0.26, 0.262, 0.27], 0.0),
            Set::Cinema => ([
                self.light(Vec3::new(-0.70, 0.62, 0.50), 6.0, 0.40, 0.26, 0.25, [1.0, 0.98, 0.95]),
                self.light(Vec3::new(1.0, 0.16, -0.12), 8.5 * hit, 0.055, 0.85, 0.05, [0.95, 0.98, 1.0]),
                self.light(Vec3::new(-1.0, 0.12, -0.20), 8.0 * hit, 0.05, 0.80, -0.05, [1.0, 0.98, 0.96]),
                self.light(Vec3::new(0.10, 1.0, 0.05), 5.0, 0.60, 0.07, 0.0, [1.0, 1.0, 1.0]),
            ], [0.018, 0.020, 0.024], [0.006, 0.006, 0.008], 0.65),
            Set::Desk => ([
                self.light(Vec3::new(-0.50, 0.62, 0.72), 5.6, 0.36, 0.26, 0.18, [1.0, 0.99, 0.97]),
                self.light(Vec3::new(1.0, 0.18, 0.08), 7.0 * hit, 0.075, 0.90, 0.05, [0.97, 0.99, 1.0]),
                self.light(Vec3::new(-1.0, 0.12, -0.05), 6.0 * hit, 0.06, 0.80, -0.05, [1.0, 1.0, 1.0]),
                self.light(Vec3::new(0.12, 1.0, 0.10), 5.0, 0.55, 0.10, 0.0, [1.0, 1.0, 1.0]),
            ], [0.10, 0.105, 0.115], [0.030, 0.031, 0.034], 0.60),
        };
        for (i, l) in l.iter().enumerate() { f.lights[i * 4..i * 4 + 4].copy_from_slice(l) }
        f.amb_top = [top[0], top[1], top[2], 0.0];
        f.amb_low = [low[0], low[1], low[2], wrap];
        f.scene = [set as u32 as f32, self.waves, has_daw as u32 as f32, 1.0];
        f
    }

    fn cast(&self, place: Vec3) -> Vec<Actor> {
        let b = self.burst;
        let dissolve = if b > 0.01 { 0.62 * smooth(1.0, 0.86, b).max(0.0) * smooth(0.0, 0.55, b) + 0.0 } else { 0.0 };
        let form: &[(f32, f32, f32, f32)] = &[(0.0, 0.0, 0.0, 0.0), (-1.02, -0.75, 0.020, 0.10), (1.02, -0.75, 0.035, -0.10), (-1.90, -1.45, 0.05, 0.16), (1.90, -1.45, 0.065, -0.16)];
        form.iter().take(self.look.crew.clamp(1, 5)).rev().map(|&(x, z, late, yaw)| Actor {
            body: self.dance.past(late).expect("stepped").clone(),
            place: place + Vec3::new(x, 0.0, z), yaw, alpha: 1.0, tint: 0.0, dissolve,
        }).collect()
    }

    fn echoes(&self, place: Vec3) -> Vec<Actor> {
        let e = self.look.echo;
        if e < 0.02 { return vec![] }
        let n = (3.0 + e * 5.0) as usize;
        (1..=n).rev().filter_map(|i| {
            let k = i as f32 / n as f32;
            Some(Actor {
                body: self.dance.past(i as f32 * (0.050 + 0.055 * e))?.clone(),
                place: place + Vec3::new(0.0, 0.0, -0.03 * i as f32), yaw: 0.0,
                alpha: (1.0 - k * 0.85) * (0.35 + 0.65 * e), tint: k * k, dissolve: 0.0,
            })
        }).collect()
    }

    fn shadows(f: &mut Frame, centre: Vec3, reach: f32) {
        let d = Vec3::from_slice(&f.lights[0][..3]);
        let c = centre + Vec3::Y * 0.95;
        let v = Mat4::look_at_rh(c + d * 8.0, c, Vec3::Y);
        f.light_vp = (Mat4::orthographic_rh(-reach, reach, -reach, reach, 0.1, 20.0) * v).to_cols_array_2d();
        let top = Mat4::from_cols(Vec4::new(1.0 / 1.6, 0.0, 0.0, 0.0), Vec4::new(0.0, 0.0, -0.1, 0.0), Vec4::new(0.0, -1.0 / 1.6, 0.0, 0.0), Vec4::new(-centre.x / 1.6, centre.z / 1.6, 0.5, 1.0));
        f.contact_vp = top.to_cols_array_2d();
    }

    fn lens(&self, f: &mut Frame, eye: Vec3, at: Vec3, fov: f32, roll: f32, w: f32, h: f32, focus: Vec3) {
        let fwd = (at - eye).normalize();
        let up = glam::Quat::from_axis_angle(fwd, roll) * Vec3::Y;
        let v = Mat4::look_at_rh(eye, at, up);
        let p = Mat4::perspective_rh(fov, w / h, 0.3, 60.0);
        self.view(f, p * v, eye, fwd, w, h, focus);
    }
    #[allow(clippy::too_many_arguments)]
    fn view(&self, f: &mut Frame, vp: Mat4, eye: Vec3, fwd: Vec3, w: f32, h: f32, focus: Vec3) {
        f.view_proj = vp.to_cols_array_2d();
        f.inv_view_proj = vp.inverse().to_cols_array_2d();
        f.eye = eye.extend(self.time).into();
        f.fwd = fwd.extend((focus - eye).dot(fwd)).into();
        f.screen = [w, h, 1.0 / w, 1.0 / h];
    }

    /// Paper sweep with lettering. `lift` moves her up when the interface covers the bottom.
    pub fn studio(&mut self, w: f32, h: f32, lift: f32) -> Shot {
        let mut f = self.base(Set::Studio, false);
        let asp = w / h;
        let fov = 0.40f32;
        let crew = (self.look.crew as f32 - 1.0) * 0.55;
        let need_h = 2.50 + crew * 0.25;
        let need_w = 1.75 + crew * 1.5;
        let dist = (need_h / (2.0 * (fov / 2.0).tan())).max(need_w / asp / (2.0 * (fov / 2.0).tan()));
        let t = self.time;
        let drift = Vec3::new((t * 0.13).sin() * 0.22, (t * 0.17).sin() * 0.05, 0.0);
        let seen = 2.0 * (dist) * (fov / 2.0).tan();
        let at = Vec3::new(0.0, 1.06 - lift * seen, 0.0);
        self.lens(&mut f, at + Vec3::new(0.0, 0.10, dist * (1.0 - 0.006 * self.heard.kick)) + drift, at, fov, 0.0, w, h, Vec3::new(0.0, 1.0, 0.0));
        // in tall pictures the title goes above her head, where she cannot hide it
        f.wall = [0.0, 1.62 - lift * 1.2 + (1.0 - asp).max(0.0) * 1.75, -1.9, 4.6];
        f.wall2 = [2.6, 1.0, 5.5, 3.5];
        f.water = [0.0, 0.0, 0.0, 1.0];
        Self::shadows(&mut f, Vec3::ZERO, 2.4);
        self.shot(f, Vec3::ZERO, 0.10, 0.012, 0.10)
    }

    /// The live DAW as a wall of light behind her, and a camera that cuts on the bar.
    pub fn cinema(&mut self, w: f32, h: f32, daw_aspect: f32) -> Shot {
        let mut f = self.base(Set::Cinema, true);
        let asp = w / h;
        let (hw, hh) = { let hw = if asp > 1.0 { 5.0 } else { 3.9 }; (hw, hw / daw_aspect) };
        f.wall = [0.0, hh + 0.16, -2.7, hw];
        f.wall2 = [hh, 1.05, 5.5, 3.4];
        let body = self.dance.past(0.0).expect("stepped").clone();
        let hips = body.hips;
        f.water = [0.0, 0.0, 3.4, 0.0];

        // azimuth, eye height, distance, lens, look height, drift direction, roll
        let shots: [[f32; 7]; 7] = [
            [0.00, 1.05, 6.4, 0.62, 1.10, 1.0, 0.00],
            [-0.24, 0.42, 4.3, 0.72, 1.18, 1.0, 0.00],
            [0.20, 1.35, 3.5, 0.52, 1.30, -1.0, 0.02],
            [0.30, 0.30, 5.0, 0.60, 1.00, -1.0, -0.03],
            [-0.18, 1.62, 2.7, 0.50, 1.62, 1.0, 0.00],
            [0.12, 0.22, 3.6, 0.86, 1.22, 1.0, 0.00],
            [-0.30, 1.10, 6.2, 0.50, 1.02, -1.0, 0.00],
        ];
        let bars = self.beat.ppq / 8.0;
        let n = if self.beat.playing { bars.floor() as i64 } else { 0 };
        if n != self.shot_at.0 { self.shot_at = (n, self.time) }
        let u = if self.beat.playing { bars.fract() as f32 } else { 0.5 + 0.4 * (self.time * 0.05).sin() };
        let order = [0usize, 2, 1, 4, 3, 5, 6, 4];
        let s = shots[order[n.rem_euclid(8) as usize]];
        let tall = if asp < 1.0 { 1.0 + (1.0 - asp) * 0.45 } else { 1.0 };
        let az = s[0] + s[5] * (u - 0.5) * 0.16;
        let punch = 1.0 - 0.020 * self.heard.kick - 0.05 * self.heard.drop;
        let dist = s[2] * tall * (1.06 - 0.12 * u) * punch;
        let shake = Vec3::new((self.time * 1.9).sin() + (self.time * 3.7).sin() * 0.5, (self.time * 2.3).cos() + (self.time * 4.1).sin() * 0.5, 0.0) * 0.007
            + Vec3::new((self.time * 47.0).sin(), (self.time * 53.0).cos(), 0.0) * 0.012 * self.heard.drop;
        let at = Vec3::new(hips.x * 0.75, s[4], hips.z * 0.4) + shake;
        let eye = Vec3::new(at.x + az.sin() * dist, s[1].max(0.16), az.cos() * dist) + shake * 1.5;
        self.lens(&mut f, eye, at, s[3] * if asp < 1.0 { 1.12 } else { 1.0 }, s[6], w, h, hips);
        Self::shadows(&mut f, Vec3::ZERO, 2.4);
        let uv = |p: Vec3| Vec2::new(p.x / 11.0 + 0.5, p.z / 6.8 + 0.5);
        let mut shot = self.shot(f, Vec3::ZERO, 0.34, 0.030, 0.55);
        self.pour(&mut shot, uv, 6.8);
        shot
    }

    /// Standing on the DAW itself. Returns the shot plus the pixel rectangle it covers, and the
    /// frame for the ripples over the whole window.
    pub fn desk(&mut self, spot: Spot, has_daw: bool) -> (Shot, [f32; 4], Frame) {
        let mut f = self.base(Set::Desk, has_daw);
        let ppm = spot.tall / HEIGHT;
        let (hw, hh) = (spot.w / 2.0 / ppm, spot.h / 2.0 / ppm);
        let z = -0.26;
        f.wall = [0.0, 0.0, z, hw];
        f.wall2 = [hh, 1.0, 1.0, 1.0];
        f.water = [0.0, 0.0, 1.0, 0.0];
        let place = Vec3::new((spot.x - spot.w / 2.0) / ppm, (spot.h / 2.0 - spot.y) / ppm, 0.0);
        let far = 13.0f32.max(hh * 5.0);
        let eye = Vec3::new(0.0, 0.0, far);
        let k = far - z;
        let near = 1.0;
        let p = Mat4::frustum_rh(-hw / k * near, hw / k * near, -hh / k * near, hh / k * near, near, far + 6.0);
        let vp = p * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let focus = place + Vec3::Y;
        self.view(&mut f, vp, eye, Vec3::NEG_Z, spot.w, spot.h, focus);
        Self::shadows(&mut f, place, 2.4);
        let whole = f;
        // crop to her, with room for hands, hair and shadow
        let body = self.dance.past(0.0).expect("stepped");
        let crew = [0.0, 0.0, 1.05, 1.05, 1.95, 1.95][self.look.crew.min(5)];
        let to_px = |v: Vec3| { let c = vp.project_point3(v); Vec2::new((c.x + 1.0) * 0.5 * spot.w, (1.0 - c.y) * 0.5 * spot.h) };
        let a = to_px(place + Vec3::new(body.hips.x - 1.25 - crew, 2.55, 0.0));
        let b = to_px(place + Vec3::new(body.hips.x + 1.25 + crew, -0.42, 0.0));
        let grid = 32.0;
        let x0 = ((a.x / grid).floor() * grid).clamp(0.0, spot.w);
        let y0 = ((a.y / grid).floor() * grid).clamp(0.0, spot.h);
        let size = ((b - a) / grid).ceil() * grid;
        let (cw, ch) = (size.x.min(spot.w - x0).max(16.0), size.y.min(spot.h - y0).max(16.0));
        let (sx, sy) = (spot.w / cw, spot.h / ch);
        let crop = Mat4::from_cols(Vec4::new(sx, 0.0, 0.0, 0.0), Vec4::new(0.0, sy, 0.0, 0.0), Vec4::Z,
            Vec4::new(sx - 1.0 - 2.0 * x0 / cw, -(sy - 1.0) + 2.0 * y0 / ch, 0.0, 1.0));
        self.view(&mut f, crop * vp, eye, Vec3::NEG_Z, cw, ch, focus);
        let uv = |p: Vec3| { let q = place + p; Vec2::new(q.x / hw * 0.5 + 0.5, 0.5 - q.y / hh * 0.5) };
        let mut s = self.shot(f, place, 0.20, 0.0, 0.0);
        self.pour(&mut s, uv, hh * 2.0);
        (s, [x0, y0, cw, ch], whole)
    }

    /// The same picture with the DAW included, for recording and preview. `crop` is the part of
    /// the window to show (x, y, w, h in window pixels) and fills a `w` x `h` target.
    pub fn desk_solid(&mut self, spot: Spot, crop: [f32; 4], w: f32, h: f32) -> Shot {
        let (mut s, _, whole) = self.desk(spot, true);
        let mut f = whole;
        let (sx, sy) = (spot.w / crop[2], spot.h / crop[3]);
        let m = Mat4::from_cols(Vec4::new(sx, 0.0, 0.0, 0.0), Vec4::new(0.0, sy, 0.0, 0.0), Vec4::Z,
            Vec4::new(sx - 1.0 - 2.0 * crop[0] / crop[2], -(sy - 1.0) + 2.0 * crop[1] / crop[3], 0.0, 1.0));
        let (eye, fwd) = (Vec3::from_slice(&f.eye[..3]), Vec3::from_slice(&f.fwd[..3]));
        let focus = eye + fwd * f.fwd[3];
        let vp = m * Mat4::from_cols_array_2d(&f.view_proj);
        self.view(&mut f, vp, eye, fwd, w, h, focus);
        f.water[3] = 1.0;
        s.frame = f;
        s
    }

    /// A small head-and-shoulders picture of her in one outfit, for the wardrobe buttons.
    pub fn portrait(&self, fit: usize, w: f32, h: f32) -> Shot {
        let mut f = self.base(Set::Studio, false);
        for (i, m) in wardrobe(fit, self.accent.into()).iter().enumerate() { f.mats[i * 4..i * 4 + 4].copy_from_slice(m) }
        let head = self.dance.past(0.0).expect("stepped").head;
        let at = Vec3::new(head.x, head.y - 0.24, head.z);
        let fov = 0.30f32;
        self.lens(&mut f, at + Vec3::new(0.0, 0.02, 0.98 / (2.0 * (fov / 2.0).tan())), at, fov, 0.0, w, h, head);
        f.wall = [0.0, 1.62, -1.9, 4.6];
        f.wall2 = [2.6, 1.0, 5.5, 3.5];
        Self::shadows(&mut f, Vec3::ZERO, 2.4);
        let mut s = self.shot(f, Vec3::ZERO, 0.0, 0.0, 0.0);
        s.cast.drain(..s.cast.len() - 1);
        s.echoes.clear();
        s.floor = false;
        s
    }

    fn shot(&self, frame: Frame, place: Vec3, bloom: f32, grain: f32, vignette: f32) -> Shot {
        Shot { frame, cast: self.cast(place), echoes: self.echoes(place), drops: [[0.0; 4]; 8], water_steps: 0, bloom, grain, vignette, floor: true }
    }

    fn pour(&self, s: &mut Shot, uv: impl Fn(Vec3) -> Vec2, tall: f32) {
        s.water_steps = self.steps.max(!self.landed.is_empty() as u32);
        for (d, &(p, r, k)) in s.drops.iter_mut().zip(&self.landed) {
            let u = uv(p);
            *d = [u.x, u.y, (r / tall).max(0.010), k];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_does_not_care_about_the_frame_rate() {
        // the same half swing of a bass note, cut into few or many frames
        let half = 0.5 / 6.5;
        let whole = |n: u32| (1..=n).map(|i| hum(half * i as f32 / n as f32, half / n as f32)).sum::<f32>();
        for n in [1, 2, 5, 11, 18] { assert!((whole(n) - whole(5)).abs() < 1e-4, "{n} frames: {} not {}", whole(n), whole(5)) }
        // a second of water is a second of water
        for fps in [13u32, 24, 60, 144, 240] {
            let mut s = Show::new(48000.0);
            let mut n = 0;
            for i in 0..fps { s.tick(1.0 / fps as f32, Beat { playing: true, ppq: i as f64 / fps as f64 * 2.0, bpm: 120.0 }); n += s.water().0 }
            assert!((298..=300).contains(&n), "{fps} fps: {n} steps");
        }
        // far too slow a machine: less water, and hits that shrink with it
        let mut s = Show::new(48000.0);
        s.splash(); s.tick(1.0 / 60.0, Beat { playing: false, ppq: 0.0, bpm: 120.0 });
        let full = s.water().1;
        s.splash(); s.tick(0.16, Beat { playing: false, ppq: 0.0, bpm: 120.0 });
        assert!((s.water().1 - full * 0.5).abs() < 0.01);
    }
}

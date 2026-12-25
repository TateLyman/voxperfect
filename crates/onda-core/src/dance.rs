//! Turns song position and what the ears heard into a body.
//!
//! Moves are stored in beats, so phase comes straight from the host's song position. The same
//! bar of the same song always gives the same step, which matters when you do a second take.
use crate::ears::Heard;
use crate::rig::{bone::*, slerp, Dancer, Moves, Pose, CLIP_BEATS, MAX_BONES, MOCAP};
use glam::{Mat3, Quat, Vec2, Vec3, Vec4};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug)]
pub struct Beat {
    pub playing: bool,
    /// Song position in quarter notes.
    pub ppq: f64,
    pub bpm: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Direction {
    /// Bit per genre; 0 means all of them.
    pub genres: u16,
    /// Changes the whole routine while keeping it repeatable.
    pub seed: u32,
    /// -1 lazy .. +1 hyped, added to what the track asks for.
    pub drive: f32,
    /// How big the moves are; 1 is as captured.
    pub size: f32,
    /// Forces one clip, used by the piano roll.
    pub cue: Option<usize>,
    /// Mouse velocity in metres/second while she is being carried.
    pub carried: Option<Vec2>,
}

impl Default for Direction {
    fn default() -> Self {
        Direction { genres: 0, seed: 7, drive: 0.0, size: 1.0, cue: None, carried: None }
    }
}

pub type Palette = [[Vec4; 3]; MAX_BONES];

#[derive(Clone)]
pub struct Body {
    pub now: Box<Palette>,
    /// The same skeleton on springs; loose cloth follows this one.
    pub loose: Box<Palette>,
    pub hips: Vec3,
    pub head: Vec3,
    pub feet: [Vec3; 2],
}

const SMPL_PARENT: [i32; MOCAP] = [-1, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 9, 9, 12, 13, 14, 16, 17, 18, 19, 20, 21];

struct Inertia { q: [Quat; MOCAP], root: Vec3, t: f32 }

pub struct Dance {
    rig: Dancer,
    moves: Moves,
    time: f32,
    clip: usize,
    phrase: i64,
    last_ppq: f64,
    last_phase: f32,
    last: Option<Pose>,
    ease: Inertia,
    grooving: f32,
    nod: f32,
    nod_v: f32,
    lift: f32,
    carry: f32,
    swing: Vec2,
    swing_v: Vec2,
    x: [Vec3; MAX_BONES],
    v: [Vec3; MAX_BONES],
    r: [Quat; MAX_BONES],
    w: [Vec3; MAX_BONES],
    tail: [Vec3; TAIL_LEN + 1],
    tail_prev: [Vec3; TAIL_LEN + 1],
    tail_rest: [Vec3; TAIL_LEN + 1],
    fresh: bool,
    ratio: f32,
    leg_ratio: f32,
    history: VecDeque<(f32, Body)>,
}

fn hash(a: u32, b: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn between(a: Vec3, b: Vec3) -> Quat { Quat::from_rotation_arc(a.normalize_or(Vec3::Y), b.normalize_or(Vec3::Y)) }

fn row(q: Quat, p: Vec3, rest: Vec3) -> [Vec4; 3] {
    let m = Mat3::from_quat(q);
    let t = p - m * rest;
    let r = m.transpose();
    [r.x_axis.extend(t.x), r.y_axis.extend(t.y), r.z_axis.extend(t.z)]
}

impl Dance {
    pub fn new() -> Dance {
        let rig = Dancer::load();
        let moves = Moves::load();
        let mut tail_rest = [Vec3::ZERO; TAIL_LEN + 1];
        for i in 0..TAIL_LEN { tail_rest[i] = rig.bones[TAIL + i].rest }
        tail_rest[TAIL_LEN] = tail_rest[TAIL_LEN - 1] * 2.0 - tail_rest[TAIL_LEN - 2];
        let leg_ratio = (rig.bones[HIPS].rest.y - rig.sole) / 0.945;
        Dance {
            rig, moves, time: 0.0, clip: 0, phrase: i64::MIN, last_ppq: 0.0, last_phase: 0.0, last: None,
            ease: Inertia { q: [Quat::IDENTITY; MOCAP], root: Vec3::ZERO, t: 9.0 },
            grooving: 0.0, nod: 0.0, nod_v: 0.0, lift: 0.0, carry: 0.0, swing: Vec2::ZERO, swing_v: Vec2::ZERO,
            x: [Vec3::ZERO; MAX_BONES], v: [Vec3::ZERO; MAX_BONES], r: [Quat::IDENTITY; MAX_BONES], w: [Vec3::ZERO; MAX_BONES],
            tail: tail_rest, tail_prev: tail_rest, tail_rest, fresh: true, ratio: 1.0, leg_ratio, history: VecDeque::new(),
        }
    }

    pub fn rig(&self) -> &Dancer { &self.rig }
    pub fn moves(&self) -> &Moves { &self.moves }
    pub fn current_clip(&self) -> usize { self.clip }

    /// The body as it was `ago` seconds in the past.
    pub fn past(&self, ago: f32) -> Option<&Body> {
        let t = self.time - ago;
        self.history.iter().rev().find(|h| h.0 <= t).or(self.history.front()).map(|h| &h.1)
    }

    /// Never looks at what was played before, only at the song position, so takes repeat.
    fn choose(&self, phrase: i64, want: f32, eff_bpm: f32, d: &Direction) -> usize {
        let before = self.audition(phrase - 1, want, eff_bpm, d, None);
        self.audition(phrase, want, eff_bpm, d, Some(before))
    }

    fn audition(&self, phrase: i64, want: f32, eff_bpm: f32, d: &Direction, avoid: Option<usize>) -> usize {
        let s = hash(d.seed, phrase as u32);
        let mut best = (f32::MAX, self.clip);
        for (i, c) in self.moves.clips.iter().enumerate() {
            if d.genres != 0 && d.genres >> c.genre & 1 == 0 { continue }
            let dice = hash(s, i as u32) as f32 / u32::MAX as f32;
            let stretch = (eff_bpm / c.bpm).ln().abs();
            let score = (c.energy - want).abs() * 0.9 + stretch * 1.1 + dice * 0.8 + if Some(i) == avoid { 0.6 } else { 0.0 };
            if score < best.0 { best = (score, i) }
        }
        best.1
    }

    fn idle(&self) -> Pose {
        let t = self.time;
        let mut q = [Quat::IDENTITY; MOCAP];
        let e = |x: f32, y: f32, z: f32| Quat::from_euler(glam::EulerRot::YXZ, y, x, z);
        let sway = (t * 0.9).sin();
        let br = (t * 1.7).sin();
        q[0] = e(0.0, -0.22 + 0.03 * (t * 0.37).sin(), 0.045 + 0.02 * sway);
        q[1] = e(-0.02, 0.10, 0.03 - 0.02 * sway);
        q[2] = e(-0.10, -0.22, -0.13 - 0.02 * sway);
        q[5] = e(0.20, 0.0, 0.0);
        q[8] = e(-0.09, 0.05, 0.05);
        q[3] = e(0.02, 0.03, -0.05 - 0.015 * sway);
        q[6] = e(-0.02 + 0.012 * br, 0.03, -0.03);
        q[9] = e(-0.02 + 0.012 * br, 0.02, 0.0);
        q[12] = e(0.05, 0.05, 0.02);
        q[15] = e(0.07 + 0.03 * (t * 0.61).sin(), 0.14 + 0.16 * (t * 0.23).sin(), 0.05 + 0.03 * sway);
        q[13] = e(0.0, 0.0, -0.06);
        q[14] = e(0.0, 0.0, 0.06);
        q[16] = e(0.10, -0.10, -1.16 + 0.015 * br);
        q[17] = e(0.10, 0.10, 1.16 - 0.015 * br);
        q[18] = e(0.0, -0.42, -0.10);
        q[19] = e(0.0, 0.42, 0.10);
        Pose { root: Vec3::new(0.02 * sway, 0.925, 0.0), q }
    }

    fn dangling(&self) -> Pose {
        let mut p = self.idle();
        let e = |x: f32, y: f32, z: f32| Quat::from_euler(glam::EulerRot::YXZ, y, x, z);
        let k = (self.time * 3.1).sin() * 0.06;
        p.q[0] = e(0.05, 0.0, 0.0);
        p.q[1] = e(-0.30 + k, 0.05, 0.10);
        p.q[2] = e(-0.10 - k, -0.05, -0.12);
        p.q[4] = e(0.65 - k, 0.0, 0.0);
        p.q[5] = e(0.45 + k, 0.0, 0.0);
        p.q[7] = e(0.45, 0.0, 0.0);
        p.q[8] = e(0.45, 0.0, 0.0);
        p.q[16] = e(0.0, -0.3, -0.75);
        p.q[17] = e(0.0, 0.3, 0.75);
        p.q[15] = e(0.32, 0.1, 0.0);
        p.root = Vec3::new(0.0, 1.02, 0.0);
        p
    }

    pub fn step(&mut self, dt: f32, beat: Beat, heard: &Heard, d: &Direction) -> &Body {
        let dt = dt.clamp(1e-4, 0.1);
        self.time += dt;
        // -- which step, and where in it
        let live = beat.playing || heard.level > 0.05;
        let mut eff = beat.bpm.clamp(20.0, 400.0) as f32;
        self.ratio = 1.0;
        while eff >= 138.0 { eff *= 0.5; self.ratio *= 0.5 }
        while eff < 69.0 { eff *= 2.0; self.ratio *= 2.0 }
        let pos = if beat.playing { beat.ppq } else { self.last_ppq + dt as f64 * beat.bpm / 60.0 };
        let phase = (pos * self.ratio as f64).rem_euclid(CLIP_BEATS as f64) as f32;
        let phrase = (pos * self.ratio as f64 / CLIP_BEATS as f64 * 2.0).floor() as i64; // eight-beat phrases
        let want = (0.10 + heard.energy * 0.85 + heard.drop * 0.5 + d.drive * 0.6).clamp(0.0, 1.0);
        let jumped = (pos - self.last_ppq).abs() > 0.5 + dt as f64 * beat.bpm / 20.0;
        let mut cut = false;
        if live {
            let pick = match d.cue {
                Some(c) => c.min(self.moves.clips.len() - 1),
                None if phrase != self.phrase || heard.drop_hits > 0 => self.choose(phrase, want, eff, d),
                None if d.genres != 0 && d.genres >> self.moves.clips[self.clip].genre & 1 == 0 => self.choose(phrase, want, eff, d),
                None => self.clip,
            };
            cut = pick != self.clip || jumped || phase < self.last_phase - 0.5;
            self.clip = pick;
            self.phrase = phrase;
        }
        self.last_phase = phase;
        self.last_ppq = pos;

        // -- pose, with a soft landing on every cut
        let step = self.moves.sample(self.clip, phase);
        let was = self.grooving;
        self.grooving += ((live as u32 as f32) - self.grooving) * (dt / if live { 0.16 } else { 0.55 }).min(1.0);
        if self.grooving < 0.002 { self.grooving = 0.0 }
        let idle = self.idle();
        let calm = (0.80 + 0.24 * heard.energy) * d.size;
        let mut pose = idle.blend(&step, self.grooving * calm);
        if was == 0.0 { cut = false }
        self.carry += ((d.carried.is_some() as u32 as f32) - self.carry) * (dt / 0.10).min(1.0);
        if self.carry > 0.001 { pose = pose.blend(&self.dangling(), self.carry) }
        if let (true, Some(last)) = (cut, &self.last) {
            for j in 0..MOCAP { self.ease.q[j] = (last.q[j] * pose.q[j].inverse()).normalize() }
            self.ease.root = last.root - pose.root;
            self.ease.t = 0.0;
        }
        self.ease.t += dt;
        let k = self.ease.t * 11.0;
        let fade = (1.0 + k) * (-k).exp();
        if fade > 1e-3 {
            for j in 0..MOCAP { pose.q[j] = (slerp(Quat::IDENTITY, self.ease.q[j], fade) * pose.q[j]).normalize() }
            pose.root += self.ease.root * fade;
        }
        self.last = Some(pose);

        // -- the kick pushes her head and chest, on a spring
        if heard.kick_hits > 0 { self.nod_v += 3.4 * heard.kick_force }
        spring(&mut self.nod, &mut self.nod_v, 190.0, 15.0, dt);
        let nod = self.nod * (0.35 + 0.65 * self.grooving);
        pose.q[15] = pose.q[15] * Quat::from_rotation_x(nod * 1.0);
        pose.q[12] = pose.q[12] * Quat::from_rotation_x(nod * 0.6);
        pose.q[9] = pose.q[9] * Quat::from_rotation_x(nod * 0.25);

        // -- forward kinematics on her own proportions
        let mut gs = [Quat::IDENTITY; MOCAP];
        for j in 0..MOCAP {
            let l = pose.q[j];
            gs[j] = if SMPL_PARENT[j] < 0 { l } else { gs[SMPL_PARENT[j] as usize] * l };
        }
        let vel = d.carried.unwrap_or(Vec2::ZERO);
        // about where the hand is pulling her
        let pull = vel * -0.30;
        let (mut x, mut y) = (self.swing.x - pull.x, self.swing.y - pull.y);
        spring(&mut x, &mut self.swing_v.x, 55.0, 5.0, dt);
        spring(&mut y, &mut self.swing_v.y, 55.0, 5.0, dt);
        self.swing = pull + Vec2::new(x, y);
        let hang = Quat::from_rotation_z((self.swing.x * self.carry).clamp(-0.9, 0.9));
        let bones = &self.rig.bones;
        let mut g = [Quat::IDENTITY; MAX_BONES];
        let mut p = [Vec3::ZERO; MAX_BONES];
        let curl = 0.30 + 0.30 * heard.mid + 0.22 * (self.time * 0.8).sin();
        let place = |i: usize, g: &mut [Quat; MAX_BONES], p: &mut [Vec3; MAX_BONES]| {
            let b = &bones[i];
            let par = b.parent as usize;
            p[i] = p[par] + g[par] * (b.rest - bones[par].rest);
        };
        for i in 0..MAX_BONES {
            let b = &bones[i];
            if b.parent < 0 {
                let r = pose.root * self.leg_ratio;
                p[i] = Vec3::new(r.x * 0.85, r.y + self.rig.sole, r.z * 0.85);
            } else {
                place(i, &mut g, &mut p);
            }
            g[i] = if b.mocap >= 0 {
                hang * gs[b.mocap as usize] * b.align
            } else if i < TAIL {
                let left = i < NECK;
                let k = i - if left { L_FINGERS } else { R_FINGERS };
                let (finger, joint) = (k / 3, k % 3);
                let s = if left { 1.0 } else { -1.0 };
                let amt = if finger == 4 { 0.10 } else { curl * [0.55, 0.85, 1.15, 1.0][finger] * [0.6, 1.0, 0.8][joint] };
                g[b.parent as usize] * Quat::from_axis_angle(Vec3::new(0.25, 0.0, -s).normalize(), amt)
            } else {
                g[b.parent as usize]
            };
        }
        // -- waiting for the track: one hand on the headphones
        let cup = smooth(0.4, 0.0, self.grooving) * (1.0 - self.carry) * smooth(0.0, 1.0, (self.time * 0.42).sin() * 3.0 + 0.8);
        if cup > 0.01 {
            let (a, f, h) = (R_HAND - 2, R_HAND - 1, R_HAND);
            let ear = p[HEAD] + g[HEAD] * Vec3::new(-0.165, 0.045, 0.045);
            let goal = p[h].lerp(ear, cup);
            let (la, lf) = ((bones[f].rest - bones[a].rest).length(), (bones[h].rest - bones[f].rest).length());
            let to = goal - p[a];
            let dist = to.length().clamp(0.05, (la + lf) * 0.998);
            let dir = to.normalize();
            let pole = (Vec3::new(-0.75, -0.55, 0.25) - dir * dir.dot(Vec3::new(-0.75, -0.55, 0.25))).normalize();
            let ca = ((la * la + dist * dist - lf * lf) / (2.0 * la * dist)).clamp(-1.0, 1.0);
            let elbow = p[a] + (dir * ca + pole * (1.0 - ca * ca).sqrt()) * la;
            let ga = between(p[f] - p[a], elbow - p[a]) * g[a];
            let wr = p[a] + dir * dist;
            let gf0 = ga * g[a].inverse() * g[f];
            let gf = between(gf0 * (bones[h].rest - bones[f].rest), wr - elbow) * gf0;
            let gh0 = gf * g[f].inverse() * g[h];
            let fing = gh0 * (bones[R_FINGERS + 3].rest - bones[h].rest);
            let gh = slerp(gh0, between(fing, g[HEAD] * Vec3::new(0.10, 0.95, -0.25)) * gh0, cup * 0.85);
            g[a] = ga;
            g[f] = gf;
            let rel = g[h].inverse();
            for i in R_FINGERS..R_FINGERS + 15 { g[i] = gh * rel * g[i] }
            g[h] = gh;
            for i in f..R_FINGERS + 15 { place(i, &mut g, &mut p) }
        }

        // -- keep the soles on the floor unless she really jumps
        let sole = self.rig.sole;
        let low = [(L_FOOT, -0.075), (L_TOE, 0.075), (R_FOOT, -0.075), (R_TOE, 0.075)].iter().map(|&(b, z)| {
            let r = bones[b].rest;
            (p[b] + g[b] * (Vec3::new(r.x, sole, r.z + z) - r)).y
        }).fold(f32::MAX, f32::min);
        let need = if low < 0.0 { -low } else { -low * (-(low / 0.10) * (low / 0.10)).exp() } * (1.0 - self.carry);
        if self.fresh { self.lift = need }
        self.lift += (need - self.lift) * (dt / if need > self.lift { 0.020 } else { 0.055 }).min(1.0);
        for q in p.iter_mut() { q.y += self.lift }

        // -- loose cloth: every joint again, on a spring
        if self.fresh { self.x = p; self.r = g }
        let n = (dt / 0.006).ceil().max(1.0);
        let h = dt / n;
        for i in 0..TAIL {
            let (f, z) = (21.0f32, 0.42f32);
            for _ in 0..n as i32 {
                let a = (p[i] - self.x[i]) * f * f - self.v[i] * 2.0 * z * f;
                self.v[i] += a * h;
                self.x[i] += self.v[i] * h;
                let mut e = (g[i] * self.r[i].inverse()).normalize();
                if e.w < 0.0 { e = -e }
                let a = e.to_scaled_axis() * f * f - self.w[i] * 2.0 * z * f;
                self.w[i] += a * h;
                self.r[i] = (Quat::from_scaled_axis(self.w[i] * h) * self.r[i]).normalize();
            }
            let off = self.x[i] - p[i];
            if off.length() > 0.11 { self.x[i] = p[i] + off.normalize() * 0.11; self.v[i] *= 0.7 }
        }

        self.hair(dt, &mut g, &mut p, heard);
        for i in TAIL..MAX_BONES { self.x[i] = p[i]; self.r[i] = g[i] }
        let bones = &self.rig.bones;

        let mut body = Body {
            now: Box::new([[Vec4::ZERO; 3]; MAX_BONES]), loose: Box::new([[Vec4::ZERO; 3]; MAX_BONES]),
            hips: p[HIPS], head: p[HEAD] + g[HEAD] * Vec3::new(0.0, 0.11, 0.02),
            feet: [L_TOE, R_TOE].map(|b| { let r = bones[b].rest; p[b] + g[b] * (Vec3::new(r.x, sole, r.z) - r) }),
        };
        for i in 0..MAX_BONES {
            body.now[i] = row(g[i], p[i], bones[i].rest);
            body.loose[i] = row(self.r[i], self.x[i], bones[i].rest);
        }
        self.fresh = false;
        self.history.push_back((self.time, body));
        while self.history.len() > 2 && self.time - self.history[1].0 > 2.2 { self.history.pop_front(); }
        &self.history.back().unwrap().1
    }

    /// Ponytail: a verlet chain that starts stiff and ends loose, kept out of the head and jacket.
    fn hair(&mut self, dt: f32, g: &mut [Quat; MAX_BONES], p: &mut [Vec3; MAX_BONES], heard: &Heard) {
        let (gh, ph, rh) = (g[HEAD], p[HEAD], self.rig.bones[HEAD].rest);
        let shape = |i: usize| ph + gh * (self.tail_rest[i] - rh);
        if self.fresh {
            for i in 0..=TAIL_LEN { self.tail[i] = shape(i); self.tail_prev[i] = shape(i) }
        }
        let head = ph + gh * Vec3::new(0.0, 0.10, 0.03);
        let (neck, chest) = (p[NECK], p[SPINE1]);
        let shoulders = [p[L_HAND - 2], p[R_HAND - 2]];
        let n = (dt / 0.004).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as i32 {
            for i in 1..=TAIL_LEN {
                let v = (self.tail[i] - self.tail_prev[i]) * (1.0 - 2.2 * h);
                self.tail_prev[i] = self.tail[i];
                let f = i as f32 / TAIL_LEN as f32;
                let stiff = 900.0 * (1.0 - f).powi(5);
                let push = (self.tail[i] - neck).with_y(0.0).normalize_or_zero() * heard.kick * 5.0 * f;
                let a = Vec3::Y * -9.0 + (shape(i) - self.tail[i]) * stiff + push;
                self.tail[i] += v + a * h * h;
            }
            self.tail[0] = shape(0);
            for _ in 0..3 {
                for i in 0..TAIL_LEN {
                    let len = (self.tail_rest[i + 1] - self.tail_rest[i]).length();
                    let dl = self.tail[i + 1] - self.tail[i];
                    let c = dl * (1.0 - len / dl.length().max(1e-5));
                    if i == 0 { self.tail[1] -= c } else { self.tail[i] += c * 0.5; self.tail[i + 1] -= c * 0.5 }
                }
                for i in 2..=TAIL_LEN {
                    let q = &mut self.tail[i];
                    push_out(q, head, 0.150);
                    let ax = chest - neck;
                    let t = ((*q - neck).dot(ax) / ax.length_squared()).clamp(0.0, 1.0);
                    push_out(q, neck + ax * t, 0.165 + 0.035 * t);
                    for s in shoulders { push_out(q, s, 0.115) }
                    q.y = q.y.max(0.03);
                }
            }
        }
        let mut parent = gh;
        for i in 0..TAIL_LEN {
            let rest = self.tail_rest[i + 1] - self.tail_rest[i];
            let q = (between(parent * rest, self.tail[i + 1] - self.tail[i]) * parent).normalize();
            g[TAIL + i] = q;
            p[TAIL + i] = self.tail[i];
            parent = q;
        }
    }
}

impl Default for Dance {
    fn default() -> Self { Self::new() }
}

/// Pulls `x` towards zero in steps small enough to stay stable however long the frame took.
fn spring(x: &mut f32, v: &mut f32, k: f32, c: f32, dt: f32) {
    let n = (dt / 0.008).ceil().max(1.0);
    let h = dt / n;
    for _ in 0..n as i32 {
        *v += (-k * *x - c * *v) * h;
        *x += *v * h;
    }
}

fn push_out(q: &mut Vec3, c: Vec3, r: f32) {
    let d = *q - c;
    let l = d.length();
    if l < r { *q = c + d / l.max(1e-4) * r }
}

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(d: &mut Dance, from: f64, beats: f64, bpm: f64, dir: &Direction) -> Vec<Body> {
        let dt = 1.0 / 60.0;
        let n = (beats * 60.0 / bpm * 60.0) as usize;
        let h = Heard { energy: 0.6, level: 0.6, ..Default::default() };
        (0..n).map(|i| d.step(dt, Beat { playing: true, ppq: from + i as f64 * dt as f64 * bpm / 60.0, bpm }, &h, dir).clone()).collect()
    }

    #[test]
    fn body_stays_sane_at_any_tempo() {
        for bpm in [60.0, 93.0, 128.0, 140.0, 174.0] {
            let mut d = Dance::new();
            for b in run(&mut d, 0.0, 70.0, bpm, &Direction::default()) {
                for m in b.now.iter().chain(b.loose.iter()) { for r in m { assert!(r.is_finite()) } }
                assert!(b.head.y > 0.9 && b.head.y < 2.6, "head at {} ({bpm} bpm)", b.head);
                assert!(b.hips.x.abs() < 1.6 && b.hips.z.abs() < 1.6, "wandered to {}", b.hips);
                assert!(b.feet[0].y.min(b.feet[1].y) > -0.06, "feet through the floor {:?}", b.feet);
            }
        }
    }

    /// A slow graphics card draws ten pictures a second; she must not fall apart there.
    #[test]
    fn body_holds_together_at_a_bad_frame_rate() {
        for dt in [0.012f32, 0.033, 0.05, 0.08, 0.1, 0.4] {
            let mut d = Dance::new();
            let (mut least, mut most) = (9.0f32, 0.0f32);
            for i in 0..(60.0 / dt) as usize {
                let t = i as f32 * dt;
                let kick = (t / 0.43) as u32 != ((t + dt) / 0.43) as u32;
                let h = Heard { energy: 0.8, level: 0.7, kick_hits: kick as u32, kick_force: 1.0, kick: kick as u32 as f32, ..Default::default() };
                let playing = t % 20.0 < 13.0;
                let carried = (t % 10.0 > 7.0).then(|| Vec2::new((t * 9.0).sin() * 9.0, (t * 7.0).cos() * 5.0));
                let b = d.step(dt, Beat { playing, ppq: t as f64 * 140.0 / 60.0, bpm: 140.0 }, &h, &Direction { carried, ..Default::default() }).clone();
                for m in b.now.iter().chain(b.loose.iter()) { for r in m { assert!(r.is_finite(), "broken at {t} s, dt {dt}") } }
                let up = (b.head - b.hips).length();
                (least, most) = (least.min(up), most.max(up));
                assert!(d.nod.abs() < 0.6 && d.swing.length() < 6.0, "nod {} swing {} at {t} s, dt {dt}", d.nod, d.swing);
            }
            println!("dt {dt}: head {least:.3}..{most:.3} m from the hips");
            assert!(least > 0.28 && most < 0.80);
        }
    }

    #[test]
    fn same_bar_same_step() {
        let dir = Direction::default();
        let (mut a, mut b) = (Dance::new(), Dance::new());
        run(&mut b, 200.0, 24.0, 140.0, &dir); // b played something else first
        let (x, y) = (run(&mut a, 64.0, 12.0, 140.0, &dir), run(&mut b, 64.0, 12.0, 140.0, &dir));
        assert_eq!(a.current_clip(), b.current_clip());
        assert!((x.last().unwrap().head - y.last().unwrap().head).length() < 0.03);
    }

    #[test]
    fn genre_filter_is_respected() {
        let dir = Direction { genres: 1 << 6, ..Default::default() };
        let mut d = Dance::new();
        for b in 0..12 {
            run(&mut d, b as f64 * 8.0, 8.0, 124.0, &dir);
            assert_eq!(d.moves().clips[d.current_clip()].genre, 6);
        }
    }

    #[test]
    fn cuts_do_not_pop() {
        let mut d = Dance::new();
        let mut last: Option<Vec3> = None;
        let mut worst = 0.0f32;
        for b in run(&mut d, 0.0, 128.0, 128.0, &Direction::default()) {
            if let Some(l) = last { worst = worst.max((b.head - l).length()) }
            last = Some(b.head);
        }
        assert!(worst < 0.085, "head jumped {worst} m in one frame");
    }
}

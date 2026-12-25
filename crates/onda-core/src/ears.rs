//! Listens to the track. Everything here runs on the render thread from a copy of the audio,
//! so the audio thread never waits on it.

#[derive(Clone, Copy, Default, Debug)]
pub struct Heard {
    pub level: f32,
    pub bass: f32,
    pub mid: f32,
    pub air: f32,
    /// 1 on the hit, decays to 0.
    pub kick: f32,
    pub snare: f32,
    pub hat: f32,
    /// Slow energy, roughly a two-bar memory.
    pub energy: f32,
    /// 1 when a drop lands, decays over a couple of seconds.
    pub drop: f32,
    /// Events that landed since the previous frame.
    pub kick_hits: u32,
    pub snare_hits: u32,
    pub drop_hits: u32,
    /// Strength of the latest kick, 0..1.
    pub kick_force: f32,
}

#[derive(Clone, Copy, Default)]
struct Biquad { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, z1: f32, z2: f32 }
impl Biquad {
    fn new(kind: char, f: f32, q: f32, sr: f32) -> Biquad {
        let w = std::f32::consts::TAU * (f / sr).min(0.49);
        let (s, c) = w.sin_cos();
        let al = s / (2.0 * q);
        let (b0, b1, b2) = match kind {
            'l' => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0),
            'h' => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0),
            _ => (al, 0.0, -al),
        };
        let a0 = 1.0 + al;
        Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: -2.0 * c / a0, a2: (1.0 - al) / a0, z1: 0.0, z2: 0.0 }
    }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Fast envelope against a slow one; a hit is the fast one breaking away.
#[derive(Clone, Copy, Default)]
struct Onset { fast: f32, slow: f32, peak: f32, prev: f32, hold: f32, pend: f32, top: f32 }
impl Onset {
    /// Returns the hit strength (0 = no hit). `dt` is one sample.
    #[inline]
    fn run(&mut self, x: f32, dt: f32, rel: f32, ratio: f32, gap: f32) -> f32 {
        let x = x.abs();
        self.fast += (x - self.fast) * if x > self.fast { dt / 0.0015 } else { dt / rel };
        self.slow += (self.fast - self.slow) * (dt / 0.11);
        self.peak = (self.peak * (1.0 - dt / 7.0)).max(self.fast).max(1e-3);
        self.hold -= dt;
        let rise = self.fast - self.prev;
        self.prev = self.fast;
        if self.hold <= 0.0 && rise > 0.0 && self.fast > self.slow * ratio && self.fast > self.peak * 0.30 {
            self.hold = gap;
            self.pend = 0.006; // wait for the crest so the strength is real
            self.top = 0.0;
        }
        if self.pend > 0.0 {
            self.top = self.top.max(self.fast);
            self.pend -= dt;
            if self.pend <= 0.0 { return (self.top / self.peak).min(1.0) }
        }
        0.0
    }
}

pub const SCOPE: usize = 64;

pub struct Ears {
    sr: f32,
    lp: [Biquad; 2],
    sn: [Biquad; 2],
    hp: [Biquad; 2],
    md: Biquad,
    kick: Onset,
    snare: Onset,
    hat: Onset,
    env: [f32; 4],
    peak: [f32; 4],
    slow_bass: f32,
    quiet: f32,
    heard: Heard,
    scope: Vec<f32>,
    scope_acc: (f32, u32),
    /// Rolling waveform for the visor.
    pub wave: [f32; SCOPE],
}

impl Ears {
    pub fn new(sr: f32) -> Ears {
        let b = |k, f, q| Biquad::new(k, f, q, sr);
        Ears {
            sr,
            lp: [b('l', 105.0, 0.7), b('l', 105.0, 0.7)],
            sn: [b('b', 2300.0, 0.6), b('h', 900.0, 0.7)],
            hp: [b('h', 7500.0, 0.7), b('h', 7500.0, 0.7)],
            md: b('b', 700.0, 0.5),
            kick: Onset::default(),
            snare: Onset::default(),
            hat: Onset::default(),
            env: [0.0; 4],
            peak: [0.02; 4],
            slow_bass: 0.0,
            quiet: 0.0,
            heard: Heard::default(),
            scope: Vec::new(),
            scope_acc: (0.0, 0),
            wave: [0.0; SCOPE],
        }
    }

    pub fn sample_rate(&self) -> f32 { self.sr }

    pub fn feed(&mut self, left: &[f32], right: &[f32]) {
        let dt = 1.0 / self.sr;
        let step = (self.sr / 2400.0) as u32;
        for (&l, &r) in left.iter().zip(right) {
            let x = (l + r) * 0.5;
            let x = if x.is_finite() { x.clamp(-4.0, 4.0) } else { 0.0 };
            let lo = self.lp[0].run(x);
            let lo = self.lp[1].run(lo);
            let sn = self.sn[0].run(x);
            let sn = self.sn[1].run(sn);
            let hi = self.hp[0].run(x);
            let hi = self.hp[1].run(hi);
            let md = self.md.run(x);
            let k = self.kick.run(lo, dt, 0.030, 1.55, 0.11);
            if k > 0.0 {
                self.heard.kick = 1.0;
                self.heard.kick_force = k;
                self.heard.kick_hits += 1;
                if self.quiet > 1.1 && k > 0.45 {
                    self.heard.drop = 1.0;
                    self.heard.drop_hits += 1;
                }
                self.quiet = 0.0;
            }
            if self.snare.run(sn, dt, 0.018, 2.1, 0.13) > 0.35 {
                self.heard.snare = 1.0;
                self.heard.snare_hits += 1;
            }
            if self.hat.run(hi, dt, 0.008, 1.8, 0.05) > 0.0 {
                self.heard.hat = 1.0;
            }
            for (i, v) in [x, lo, md, hi].into_iter().enumerate() {
                let v = v.abs();
                let e = &mut self.env[i];
                *e += (v - *e) * if v > *e { dt / 0.004 } else { dt / [0.12, 0.10, 0.09, 0.05][i] };
                self.peak[i] = (self.peak[i] * (1.0 - dt / 9.0)).max(*e).max(4e-3);
            }
            let bass = self.env[1] / self.peak[1].max(self.peak[0] * 0.12);
            self.slow_bass += (bass - self.slow_bass) * (dt / 0.35);
            // time spent without low end while something else is playing: the breath before a drop
            if self.slow_bass < 0.30 && self.env[0] > self.peak[0] * 0.02 { self.quiet += dt } else { self.quiet = (self.quiet - dt * 3.0).max(0.0) }
            self.scope_acc.0 = if x.abs() > self.scope_acc.0.abs() { x } else { self.scope_acc.0 };
            self.scope_acc.1 += 1;
            if self.scope_acc.1 >= step.max(1) {
                self.scope.push(self.scope_acc.0);
                self.scope_acc = (0.0, 0);
            }
        }
        if self.scope.len() > 4 * SCOPE {
            let cut = self.scope.len() - 2 * SCOPE;
            self.scope.drain(..cut);
        }
    }

    /// Reads the current state and advances the visual decays by `dt` seconds.
    pub fn listen(&mut self, dt: f32) -> Heard {
        let pk = self.peak;
        let n = |i: usize| (self.env[i] / pk[i].max(pk[0] * 0.08)).min(1.0);
        let gate = (self.env[0] * 400.0).min(1.0);
        self.heard.level = n(0) * gate;
        self.heard.bass = n(1) * gate;
        self.heard.mid = n(2) * gate;
        self.heard.air = n(3) * gate;
        let e = (self.heard.level * 0.45 + self.heard.bass * 0.4 + self.heard.air * 0.15).min(1.0);
        self.heard.energy += (e - self.heard.energy) * (dt / if e > self.heard.energy { 0.7 } else { 1.8 }).min(1.0);
        let out = self.heard;
        let h = &mut self.heard;
        (h.kick_hits, h.snare_hits, h.drop_hits) = (0, 0, 0);
        h.kick *= (-dt / 0.13).exp();
        h.snare *= (-dt / 0.12).exp();
        h.hat *= (-dt / 0.05).exp();
        h.drop *= (-dt / 0.9).exp();
        let m = self.scope.len();
        for i in 0..SCOPE {
            let v = if m >= SCOPE { self.scope[m - SCOPE + i] } else { 0.0 };
            let v = v / pk[0].max(0.02) * 0.6;
            self.wave[i] += (v.clamp(-1.0, 1.0) - self.wave[i]) * (dt * 45.0).min(1.0);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kick(out: &mut [f32], at: usize, sr: f32) {
        for i in 0..(0.30 * sr) as usize {
            if at + i >= out.len() { break }
            let t = i as f32 / sr;
            out[at + i] += 0.8 * (-t * 11.0).exp() * (std::f32::consts::TAU * (48.0 * t + 3.2 * (1.0 - (-t * 38.0).exp()))).sin();
        }
    }

    #[test]
    fn counts_kicks_and_finds_the_drop() {
        let sr = 48000.0;
        let beat = (sr * 60.0 / 140.0) as usize;
        let mut x = vec![0.0f32; beat * 32];
        for b in 0..8 { kick(&mut x, b * beat, sr) }
        for (i, s) in x.iter_mut().enumerate().take(16 * beat).skip(8 * beat) { *s += 0.12 * (i as f32 * 0.09).sin() }
        for b in 16..32 { kick(&mut x, b * beat, sr) }
        let mut e = Ears::new(sr);
        let (mut kicks, mut drops, mut first) = (0, 0, None);
        for (i, c) in x.chunks(800).enumerate() {
            e.feed(c, c);
            let h = e.listen(800.0 / sr);
            kicks += h.kick_hits;
            drops += h.drop_hits;
            if h.drop_hits > 0 { first = Some(i * 800) }
        }
        assert!((22..=26).contains(&kicks), "kicks {kicks}");
        assert_eq!(drops, 1);
        let late = first.unwrap() as i64 - (16 * beat) as i64;
        assert!((-800..=1600).contains(&late), "drop found {late} samples late");
    }

    #[test]
    fn silence_is_silent() {
        let mut e = Ears::new(44100.0);
        for _ in 0..200 {
            e.feed(&[0.0; 512], &[0.0; 512]);
            let h = e.listen(0.0116);
            assert!(h.level == 0.0 && h.kick == 0.0 && h.drop == 0.0);
        }
    }
}

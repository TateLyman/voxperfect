//! What passes between the audio thread, the host's window thread and the render thread.
//! The audio thread only ever writes atomics: it never waits, allocates or takes a lock.
use onda_core::console::{Act, Input, Settings, PARAMS};
use onda_core::dance::Beat;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

pub const RING: usize = 1 << 17;

/// Locks that keep working after a panic elsewhere; everything behind them is plain data.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

pub fn now() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Stereo history of what the host sent. One writer, any number of readers that keep their own place.
pub struct Ring { cells: Box<[AtomicU64]>, head: AtomicUsize }

impl Default for Ring {
    fn default() -> Ring { Ring { cells: (0..RING).map(|_| AtomicU64::new(0)).collect(), head: AtomicUsize::new(0) } }
}
impl Ring {
    #[inline]
    pub fn write(&self, n: usize, mut f: impl FnMut(usize) -> (f32, f32)) {
        let h = self.head.load(Relaxed);
        for i in 0..n {
            let (l, r) = f(i);
            self.cells[(h.wrapping_add(i)) & (RING - 1)].store((l.to_bits() as u64) << 32 | r.to_bits() as u64, Relaxed);
        }
        self.head.store(h.wrapping_add(n), Release);
    }
    pub fn head(&self) -> usize { self.head.load(Acquire) }
    /// Appends everything since `at`; a reader that fell far behind skips to what is still there.
    pub fn read(&self, at: &mut usize, l: &mut Vec<f32>, r: &mut Vec<f32>) {
        let h = self.head();
        if h.wrapping_sub(*at) > RING / 2 { *at = h.wrapping_sub(RING / 2) }
        while *at != h {
            let c = self.cells[*at & (RING - 1)].load(Relaxed);
            l.push(f32::from_bits((c >> 32) as u32));
            r.push(f32::from_bits(c as u32));
            *at = at.wrapping_add(1);
        }
    }
}

/// Song position, published with a sequence lock.
#[derive(Default)]
pub struct Transport { seq: AtomicU32, ppq: AtomicU64, bpm: AtomicU64, playing: AtomicBool, at: AtomicU64 }

impl Transport {
    pub fn publish(&self, ppq: f64, bpm: f64, playing: bool) {
        let s = self.seq.load(Relaxed);
        self.seq.store(s.wrapping_add(1), Release);
        std::sync::atomic::fence(SeqCst);
        self.ppq.store(ppq.to_bits(), Relaxed);
        self.bpm.store(bpm.to_bits(), Relaxed);
        self.playing.store(playing, Relaxed);
        self.at.store(now(), Relaxed);
        self.seq.store(s.wrapping_add(2), Release);
    }
    /// Position now, carried forward from the last block. Not playing when the host went quiet.
    pub fn read(&self) -> Beat {
        for _ in 0..64 {
            let s = self.seq.load(Acquire);
            if s & 1 == 1 { std::hint::spin_loop(); continue }
            let (ppq, bpm) = (f64::from_bits(self.ppq.load(Relaxed)), f64::from_bits(self.bpm.load(Relaxed)));
            let (playing, at) = (self.playing.load(Relaxed), self.at.load(Relaxed));
            std::sync::atomic::fence(SeqCst);
            if self.seq.load(Acquire) != s { continue }
            let bpm = if bpm.is_finite() && bpm > 1.0 { bpm } else { 120.0 };
            let ago = now().saturating_sub(at) as f64 / 1e9;
            let playing = playing && at > 0 && ago < 0.30;
            return Beat { playing, ppq: if playing { ppq + ago * bpm / 60.0 } else { ppq }, bpm };
        }
        Beat { playing: false, ppq: 0.0, bpm: 120.0 }
    }
}

/// Follows the host's clock without inheriting the jitter of its audio blocks.
#[derive(Default)]
pub struct Follow { pos: f64, rolling: bool }
impl Follow {
    pub fn step(&mut self, host: Beat, dt: f64) -> Beat {
        if !host.playing { self.rolling = false; self.pos = host.ppq; return host }
        self.pos += dt * host.bpm / 60.0;
        let err = host.ppq - self.pos;
        if !self.rolling || err.abs() > 0.30 { self.pos = host.ppq } else { self.pos += err * (dt * 5.0).min(0.5) }
        self.rolling = true;
        Beat { ppq: self.pos, ..host }
    }
}

/// A window the render thread may be drawing into. The window's own thread opens and closes it.
#[derive(Default)]
pub struct Slot { state: Mutex<(Option<isize>, Option<isize>)> }
impl Slot {
    pub fn wanted(&self) -> Option<isize> { lock(&self.state).0 }
    pub fn open(&self, w: isize) { lock(&self.state).0 = Some(w) }
    /// The window is going away. Never waits: the host must not feel how long a frame takes.
    pub fn close(&self) { lock(&self.state).0 = None }
    /// The drawing thread takes the window, unless it has been closed in the meantime.
    pub fn claim(&self, w: isize) -> bool {
        let mut s = lock(&self.state);
        if s.0 == Some(w) { s.1 = Some(w); true } else { false }
    }
    /// Whether something may still be drawing into `w`.
    pub fn busy(&self, w: isize) -> bool { lock(&self.state).1 == Some(w) }
    pub fn attached(&self, w: Option<isize>) { lock(&self.state).1 = w }
}

pub struct Bus {
    pub ring: Ring,
    pub transport: Transport,
    pub rate: AtomicU32,
    knobs: [AtomicU64; PARAMS.len()],
    touched: AtomicU32,
    pub settings: Mutex<Settings>,
    /// Mouse and keys from the editor window, oldest first.
    pub inputs: Mutex<Vec<Input>>,
    /// Edits the window thread still has to report to the host.
    pub acts: Mutex<Vec<(Act, f64)>>,
    pub editor: Slot,
    pub desk: Slot,
    /// The DAW's main window and the project name in its caption.
    pub daw: AtomicIsize,
    pub project: Mutex<String>,
    pub pump: AtomicIsize,
    /// Editor size in pixels, packed w << 32 | h, and its scale.
    pub size: AtomicU64,
    pub scale: AtomicU32,
    pub pointing: AtomicBool,
    pub typing: AtomicBool,
    /// She is being carried across the DAW.
    pub carried: AtomicBool,
    /// A film is being recorded or saved.
    pub filming: AtomicBool,
    pub can_stand: AtomicBool,
    /// The graphics card cannot draw into transparent windows; pictures are copied instead.
    pub by_hand: AtomicBool,
}

impl Bus {
    pub fn new(s: Settings) -> Bus {
        Bus {
            ring: Ring::default(), transport: Transport::default(), rate: AtomicU32::new(48000),
            knobs: std::array::from_fn(|_| AtomicU64::new(0)), touched: AtomicU32::new(0), settings: Mutex::new(s),
            inputs: Mutex::new(vec![]), acts: Mutex::new(vec![]), editor: Slot::default(), desk: Slot::default(),
            daw: AtomicIsize::new(0), project: Mutex::new(String::new()), pump: AtomicIsize::new(0), size: AtomicU64::new(0), scale: AtomicU32::new(1f32.to_bits()),
            pointing: AtomicBool::new(false), typing: AtomicBool::new(false), carried: AtomicBool::new(false), filming: AtomicBool::new(false), can_stand: AtomicBool::new(true), by_hand: AtomicBool::new(false),
        }
    }
    /// Automation arriving on the audio thread.
    pub fn automate(&self, i: usize, v: f64) {
        if i < PARAMS.len() && v.is_finite() {
            self.knobs[i].store(v.to_bits(), Relaxed);
            self.touched.fetch_or(1 << i, Release);
        }
    }
    pub fn take_automation(&self, s: &mut Settings) {
        let t = self.touched.swap(0, Acquire);
        for i in (0..PARAMS.len()).filter(|i| t >> i & 1 == 1) { s.set(i, f64::from_bits(self.knobs[i].load(Relaxed))) }
    }
}

/// Notes from ONDA Keys reach every ONDA in the project through here.
pub struct Cues { pub step: AtomicI32, pub outfit: AtomicI32, pub dust: AtomicU32, pub splash: AtomicU32 }
pub static CUES: Cues = Cues { step: AtomicI32::new(-1), outfit: AtomicI32::new(-1), dust: AtomicU32::new(0), splash: AtomicU32::new(0) };
/// First note that plays a step. FL Studio calls it C3.
pub const FIRST_STEP: i32 = 36;

impl Cues {
    pub fn note_on(&self, pitch: i32, steps: i32) {
        match pitch {
            24..=28 => self.outfit.store(pitch - 24, Release),
            29 => { self.dust.fetch_add(1, Release); }
            30 => { self.splash.fetch_add(1, Release); }
            p if p >= FIRST_STEP && p - FIRST_STEP < steps => self.step.store(p - FIRST_STEP, Release),
            _ => {}
        }
    }
    pub fn note_off(&self, pitch: i32) {
        let _ = self.step.compare_exchange(pitch - FIRST_STEP, -1, AcqRel, Relaxed);
    }
}

/// "Midnight v7.flp - FL Studio 2026" and its older variants, down to "Midnight v7".
pub fn project_name(caption: &str) -> String {
    let name = caption.split(" - ").map(str::trim).filter(|p| !p.contains("FL Studio") && !p.is_empty()).collect::<Vec<_>>().join(" - ");
    let name = name.trim_end_matches(['*', ' ']).trim();
    let name = name.strip_suffix(".flp").or(name.strip_suffix(".FLP")).unwrap_or(name).trim();
    if name.eq_ignore_ascii_case("untitled") || name.starts_with("FL Studio") { String::new() } else { name.chars().take(60).collect() }
}

/// Trades sharpness for speed when a machine is too slow, and takes it back when there is room.
pub struct Pace { q: f32, late: f32, early: f32, patience: f32 }
impl Default for Pace { fn default() -> Self { Pace { q: 1.0, late: 0.0, early: 0.0, patience: 6.0 } } }
impl Pace {
    /// `work` is the time a frame needed, `spent` includes waiting for the display. Returns a new quality.
    pub fn step(&mut self, work: f32, spent: f32, period: f32, software: bool) -> Option<f32> {
        let least = if software { 0.3 } else { 0.5 };
        if spent > period * 1.4 { self.late += spent; self.early = 0.0 } else { self.late = (self.late - spent * 0.5).max(0.0) }
        self.early = if work < period * 0.5 { self.early + spent } else { 0.0 };
        if self.late > 1.0 && self.q > least {
            self.q = (self.q * (period / spent).sqrt().clamp(0.55, 0.88)).max(least);
            self.late = 0.0;
            self.patience = (self.patience * 2.0).min(120.0);
            return Some(self.q);
        }
        if self.early > self.patience && self.q < 1.0 {
            self.q = (self.q * 1.2).min(1.0);
            self.early = 0.0;
            return Some(self.q);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_gives_way_quickly_and_comes_back() {
        let hz = 1.0 / 60.0;
        let mut p = Pace::default();
        // a machine where the cost follows the number of pixels, twice too slow at full size
        let mut q = 1.0f32;
        let mut t = 0.0;
        while t < 6.0 { let w = hz * 2.0 * q * q; let s = w.max(hz); t += s; q = p.step(w, s, hz, false).unwrap_or(q); }
        assert!((0.5..0.86).contains(&q), "{q}");
        // the load goes away
        while t < 90.0 { let w = hz * 0.3; t += hz; q = p.step(w, hz, hz, false).unwrap_or(q); }
        assert_eq!(q, 1.0);
        // one long hiccup is not a slow machine
        assert!(p.step(0.3, 0.3, hz, false).is_none());
        // a software renderer gets there within a few pictures
        let (mut p, mut q, mut n) = (Pace::default(), 1.0f32, 0);
        while q > 0.31 { n += 1; q = p.step(1.2, 1.2, hz, true).unwrap_or(q); assert!(n < 5) }
    }

    #[test]
    fn ring_keeps_order_and_survives_a_slow_reader() {
        let r = Ring::default();
        let (mut at, mut a, mut b) = (0, vec![], vec![]);
        r.write(300, |i| (i as f32, -(i as f32)));
        r.read(&mut at, &mut a, &mut b);
        assert_eq!((a.len(), a[299], b[299]), (300, 299.0, -299.0));
        for _ in 0..1000 { r.write(512, |i| (i as f32, 0.0)) }
        a.clear();
        r.read(&mut at, &mut a, &mut b);
        assert_eq!(a.len(), RING / 2);
        assert_eq!(*a.last().unwrap(), 511.0);
    }

    #[test]
    fn follow_is_smooth_and_jumps_when_told() {
        let mut f = Follow::default();
        let dt = 1.0 / 60.0;
        let mut last = f.step(Beat { playing: true, ppq: 0.0, bpm: 140.0 }, dt).ppq;
        for i in 1..600 {
            // blocks of 1024 samples: the host's clock moves in steps
            let t = i as f64 * dt;
            let host = (t * 48000.0 / 1024.0).floor() * 1024.0 / 48000.0 * 140.0 / 60.0;
            let p = f.step(Beat { playing: true, ppq: host, bpm: 140.0 }, dt).ppq;
            let step = (p - last) / (dt * 140.0 / 60.0);
            assert!((0.80..1.20).contains(&step), "uneven step {step} at {i}");
            last = p;
        }
        assert_eq!(f.step(Beat { playing: true, ppq: 64.0, bpm: 140.0 }, dt).ppq, 64.0);
    }

    #[test]
    fn captions() {
        for (c, n) in [("Midnight v7.flp - FL Studio 2026", "Midnight v7"), ("FL Studio 21 - Dawn - final", "Dawn - final"), ("untitled - FL Studio 12", ""), ("FL Studio 2026", ""), ("beat* - FL Studio 20", "beat")] {
            assert_eq!(project_name(c), n, "{c}");
        }
    }
}

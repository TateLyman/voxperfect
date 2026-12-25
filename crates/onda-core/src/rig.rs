//! Skeleton, mesh and move library, decoded from the packed assets.
use glam::{Quat, Vec3};

pub const MAX_BONES: usize = 61;
pub const MOCAP: usize = 24;

static DANCER: &[u8] = include_bytes!("../../../assets/dancer.bin");
static MOVES: &[u8] = include_bytes!("../../../assets/moves.bin");

pub struct Bone {
    pub parent: i32,
    /// Index into the mocap skeleton, or -1 for fingers and hair.
    pub mocap: i32,
    pub rest: Vec3,
    /// Rotation from this rig's rest direction to the mocap rest direction.
    pub align: Quat,
}

#[derive(Clone, Copy)]
pub struct Part {
    pub slot: u32,
    pub first: u32,
    pub count: u32,
}

pub struct Dancer {
    pub bones: Vec<Bone>,
    pub full: Vec<Part>,
    pub light: Vec<Part>,
    pub lo: Vec3,
    pub hi: Vec3,
    /// Height of the shoe sole in the rest pose.
    pub sole: f32,
    pub vertex_count: u32,
    pub vertices: &'static [u8],
    pub indices: &'static [u8],
}

struct Rd(&'static [u8], usize);
impl Rd {
    fn take(&mut self, n: usize) -> &'static [u8] {
        let s = &self.0[self.1..self.1 + n];
        self.1 += n;
        s
    }
    fn u32(&mut self) -> u32 { u32::from_le_bytes(self.take(4).try_into().unwrap()) }
    fn f32(&mut self) -> f32 { f32::from_bits(self.u32()) }
    fn v3(&mut self) -> Vec3 { Vec3::new(self.f32(), self.f32(), self.f32()) }
}

pub mod bone {
    pub const HIPS: usize = 0;
    pub const L_FOOT: usize = 3;
    pub const L_TOE: usize = 4;
    pub const R_FOOT: usize = 7;
    pub const R_TOE: usize = 8;
    pub const SPINE1: usize = 10;
    pub const SPINE2: usize = 11;
    pub const L_HAND: usize = 15;
    pub const L_FINGERS: usize = 16;
    pub const NECK: usize = 31;
    pub const HEAD: usize = 32;
    pub const R_HAND: usize = 36;
    pub const R_FINGERS: usize = 37;
    pub const TAIL: usize = 52;
    pub const TAIL_LEN: usize = 9;
}

impl Dancer {
    pub fn load() -> Dancer {
        let mut r = Rd(DANCER, 0);
        assert_eq!(r.take(4), b"ONDA");
        let _version = r.u32();
        let (nb, np, nv, ni) = (r.u32() as usize, r.u32() as usize, r.u32(), r.u32() as usize);
        let (lo, hi, sole) = (r.v3(), r.v3(), r.f32());
        assert_eq!(nb, MAX_BONES);
        let bones = (0..nb)
            .map(|_| Bone {
                parent: r.u32() as i32,
                mocap: r.u32() as i32,
                rest: r.v3(),
                align: Quat::from_xyzw(r.f32(), r.f32(), r.f32(), r.f32()),
            })
            .collect();
        let parts: Vec<Part> = (0..np).map(|_| Part { slot: r.u32(), first: r.u32(), count: r.u32() }).collect();
        let vertices = r.take(nv as usize * 24);
        let indices = r.take(ni * 4);
        let (full, light) = parts.split_at(np / 2);
        Dancer { bones, full: full.to_vec(), light: light.to_vec(), lo, hi, sole, vertex_count: nv, vertices, indices }
    }
}

#[derive(Clone, Copy)]
pub struct Pose {
    pub root: Vec3,
    pub q: [Quat; MOCAP],
}

impl Pose {
    pub fn blend(&self, o: &Pose, t: f32) -> Pose {
        let mut p = *self;
        p.root = self.root.lerp(o.root, t);
        for i in 0..MOCAP {
            p.q[i] = slerp(self.q[i], o.q[i], t);
        }
        p
    }
}

/// Shortest-path slerp that tolerates t slightly outside 0..1 (used to exaggerate moves).
pub fn slerp(a: Quat, b: Quat, t: f32) -> Quat {
    let b = if a.dot(b) < 0.0 { -b } else { b };
    let d = (a.inverse() * b).normalize();
    let v = d.to_scaled_axis();
    (a * Quat::from_scaled_axis(v * t)).normalize()
}

pub const GENRES: [&str; 10] = ["Break", "Pop", "Lock", "Waack", "Hip-hop", "LA", "House", "Krump", "Jazz", "Ballet"];

pub struct Clip {
    pub genre: u8,
    /// 0..1 across the library.
    pub energy: f32,
    pub bpm: f32,
    frames: Vec<Pose>,
}

pub struct Moves {
    pub clips: Vec<Clip>,
    fpb: f32,
}

pub const CLIP_BEATS: f32 = 16.0;

impl Moves {
    pub fn load() -> Moves {
        let mut r = Rd(MOVES, 0);
        assert_eq!(r.take(4), b"ONMV");
        let _version = r.u32();
        let n = r.u32();
        let fpb = r.u32() as f32;
        let i16s = |b: &[u8]| -> Vec<f32> { b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32).collect() };
        let clips = (0..n)
            .map(|_| {
                let h = r.take(4);
                let count = r.u32() as usize;
                let stride = 3 + MOCAP * 4;
                let raw = i16s(r.take(count * stride * 2));
                let frames = raw
                    .chunks_exact(stride)
                    .map(|f| {
                        let mut q = [Quat::IDENTITY; MOCAP];
                        for (j, q) in q.iter_mut().enumerate() {
                            let k = 3 + j * 4;
                            *q = Quat::from_xyzw(f[k], f[k + 1], f[k + 2], f[k + 3]).normalize();
                        }
                        Pose { root: Vec3::new(f[0], f[1], f[2]) / 8192.0, q }
                    })
                    .collect();
                Clip { genre: h[0], energy: h[1] as f32 / 255.0, bpm: u16::from_le_bytes([h[2], h[3]]) as f32, frames }
            })
            .collect();
        Moves { clips, fpb }
    }

    /// Samples a clip at a position in beats. Positions wrap every 16 beats.
    pub fn sample(&self, clip: usize, beat: f32) -> Pose {
        let c = &self.clips[clip];
        let n = c.frames.len();
        let x = beat.rem_euclid(CLIP_BEATS) * self.fpb;
        let i = x as usize;
        let t = x - i as f32;
        let at = |k: isize| &c.frames[(i as isize + k).clamp(0, n as isize - 1) as usize];
        let (a, b, d, e) = (at(-1), at(0), at(1), at(2));
        let (t2, t3) = (t * t, t * t * t);
        let w = [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2];
        let mut p = Pose { root: a.root * w[0] + b.root * w[1] + d.root * w[2] + e.root * w[3], q: [Quat::IDENTITY; MOCAP] };
        for j in 0..MOCAP {
            let s = |q: Quat| if q.dot(b.q[j]) < 0.0 { -q } else { q };
            p.q[j] = (s(a.q[j]) * w[0] + b.q[j] * w[1] + s(d.q[j]) * w[2] + s(e.q[j]) * w[3]).normalize();
        }
        p
    }
}

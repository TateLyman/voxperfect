//! Records what the stage shows, at film size, with the project's sound.
use crate::bus::{lock, Bus};
use crate::record::{Recorder, FPS};
use onda_core::booth::Booth;
use onda_core::console::{Settings, Tape};
use onda_core::dance::Beat;
use onda_core::gpu::Picture;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering::*};
use std::sync::Arc;
use std::time::Instant;
use wgpu::*;

struct Shuttle { buf: Buffer, state: Arc<AtomicU8>, at: u64 } // 0 free, 1 in flight, 2 ready

struct Take { rec: Recorder, pic: Picture, nv: Picture, shuttles: Vec<Shuttle>, s: Settings, w: u32, h: u32, from: Instant, next: u64, heard: usize, rolled: bool, quiet: f32 }

enum State { Idle, Armed, Rolling(Box<Take>), Saving(Recorder) }

pub struct Film { state: State, pub note: String, pub done: Option<PathBuf> }

impl Default for Film { fn default() -> Self { Film { state: State::Idle, note: String::new(), done: None } } }

impl Film {
    pub fn tape(&self) -> Tape {
        match &self.state {
            State::Idle => Tape::Idle,
            State::Armed => Tape::Armed,
            State::Rolling(t) => Tape::Rolling(t.from.elapsed().as_secs_f32()),
            State::Saving(_) => Tape::Saving,
        }
    }
    pub fn busy(&self) -> bool { !matches!(self.state, State::Idle) }

    /// The record button. Before playback it arms, so the film starts with the song.
    pub fn press(&mut self) {
        self.state = match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => { self.note.clear(); self.done = None; State::Armed }
            State::Rolling(t) => Self::finish(t),
            State::Saving(r) => State::Saving(r),
            State::Armed => State::Idle,
        };
    }
    fn finish(mut t: Box<Take>) -> State { t.rec.stop(); State::Saving(t.rec) }

    pub fn step(&mut self, b: &mut Booth, bus: &Bus, s: &Settings, project: &str, beat: Beat, dt: f32) {
        self.state = match std::mem::replace(&mut self.state, State::Idle) {
            State::Armed if beat.playing => match Take::start(b, bus, s, project) {
                Ok(t) => State::Rolling(t),
                Err(e) => { crate::log(&format!("record: {e}")); self.note = "Windows could not start its video encoder".into(); State::Idle }
            },
            State::Rolling(mut t) => {
                t.quiet = if beat.playing { 0.0 } else { t.quiet + dt };
                t.step(b, bus, project, dt);
                // it ends with the song, after the last hit has rung out
                if t.quiet > 1.6 { t.collect(b, true); Self::finish(t) } else { State::Rolling(t) }
            }
            State::Saving(mut r) => match r.result() {
                None => State::Saving(r),
                Some(Ok(p)) => {
                    crate::log(&format!("record: saved {} ({} frames missed)", p.display(), r.dropped));
                    self.note = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    self.done = Some(p);
                    State::Idle
                }
                Some(Err(e)) => { crate::log(&format!("record: {e}")); self.note = "The film could not be saved".into(); State::Idle }
            },
            other => other,
        };
    }
    /// The host is closing: write what we have.
    pub fn close(&mut self) {
        if let State::Rolling(t) = std::mem::replace(&mut self.state, State::Idle) { self.state = Self::finish(t) }
        let t = Instant::now();
        while let State::Saving(r) = &mut self.state {
            if r.result().is_some() || t.elapsed().as_secs() > 8 { break }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

impl Take {
    fn start(b: &mut Booth, bus: &Bus, s: &Settings, project: &str) -> Result<Box<Take>, String> {
        let (w, h) = b.film_size(s);
        let name = if !s.title.trim().is_empty() { s.title.trim() } else if !project.is_empty() { project } else { "Onda" };
        let path = crate::win::film_path(name)?;
        let rec = Recorder::start(path, w, h, bus.rate.load(Relaxed))?;
        let pitch = w.next_multiple_of(256);
        let shuttles = (0..5).map(|_| Shuttle {
            buf: b.eng.device.create_buffer(&BufferDescriptor { label: Some("film"), size: pitch as u64 * (h * 3 / 2) as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false }),
            state: Arc::new(AtomicU8::new(0)), at: 0,
        }).collect();
        Ok(Box::new(Take { rec, pic: b.eng.picture(w, h), nv: b.eng.picture(w / 4, h * 3 / 2), shuttles, s: s.clone(), w, h, from: Instant::now(), next: 0, heard: bus.ring.head(), rolled: false, quiet: 0.0 }))
    }

    fn step(&mut self, b: &mut Booth, bus: &Bus, project: &str, dt: f32) {
        let (mut l, mut r) = (vec![], vec![]);
        bus.ring.read(&mut self.heard, &mut l, &mut r);
        if !l.is_empty() { self.rec.sound(l.iter().zip(&r).flat_map(|(a, b)| [*a, *b]).collect()) }
        let now = (self.from.elapsed().as_secs_f64() * FPS as f64) as u64;
        self.collect(b, false);
        if now < self.next && self.rolled { return }
        self.rolled = true;
        let live = lock(&bus.settings).clone();
        // the shape of a film cannot change halfway through it; everything else can
        self.s = Settings { format: self.s.format, stage: self.s.stage, ..live };
        let Some(i) = self.shuttles.iter().position(|s| s.state.load(Acquire) == 0) else { return };
        let mut e = b.eng.device.create_command_encoder(&Default::default());
        let f = b.draw_film(&mut e, &self.s, project, &self.pic.view, self.w, self.h, dt);
        b.eng.pack_nv12(&mut e, &f, &self.pic.view, &self.nv.view, self.w, self.h);
        let c = &mut self.shuttles[i];
        e.copy_texture_to_buffer(self.nv.tex.as_image_copy(), TexelCopyBufferInfo { buffer: &c.buf, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(self.w.next_multiple_of(256)), rows_per_image: None } },
            Extent3d { width: self.w / 4, height: self.h * 3 / 2, depth_or_array_layers: 1 });
        b.eng.queue.submit([e.finish()]);
        c.state.store(1, Release);
        c.at = now;
        let flag = c.state.clone();
        c.buf.slice(..).map_async(MapMode::Read, move |r| flag.store(if r.is_ok() { 2 } else { 0 }, Release));
        self.next = now + 1;
    }

    fn collect(&mut self, b: &Booth, all: bool) {
        let _ = b.eng.device.poll(if all { PollType::wait_indefinitely() } else { PollType::Poll });
        let (w, pitch) = (self.w as usize, self.w.next_multiple_of(256) as usize);
        let mut ready: Vec<&Shuttle> = self.shuttles.iter().filter(|s| s.state.load(Acquire) == 2).collect();
        ready.sort_by_key(|s| s.at);
        for s in ready {
            let mut out = Vec::with_capacity(w * self.h as usize * 3 / 2);
            if let Ok(m) = s.buf.slice(..).get_mapped_range() { for r in m.chunks_exact(pitch) { out.extend_from_slice(&r[..w]) } }
            s.buf.unmap();
            s.state.store(0, Release);
            if out.len() == w * self.h as usize * 3 / 2 { self.rec.picture(s.at, out) }
        }
    }
}

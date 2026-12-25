//! The demo reel, cut to beat.wav. Everything on screen comes out of the plugin's own engine;
//! only the DAW behind it is a stand-in. Beats are song beats; the reel starts at beat 8.
//!
//! onda-film --reel 1 --wav beat.wav --from 8 --to 62 --size 1920x1080 > frames.rgba
//! onda-film --reel 1 --wav beat.wav --at 17.5 --still out.png
use crate::{grab, save, Wav};
use onda_core::{booth::Booth, console::*, dance::Beat, gpu::*, lettering::Type, show::*, standin::StandIn};
use std::io::Write;
use wgpu::*;

const BPM: f64 = 140.0;
const FPS: f64 = 60.0;
const DW: usize = 2880;
const DH: usize = 1620;
const K: f32 = 1.5; // the DAW is drawn this much larger, for close shots

fn ease(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * t * (t * (t * 6.0 - 15.0) + 10.0) }
fn out(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(4) }

/// One camera with its own water, wall and render targets.
struct View { world: World, stage: Stage, pic: Picture, title: String }
impl View {
    fn new(b: &Booth, w: u32, h: u32) -> View { View { world: b.eng.world(), stage: b.eng.stage(w, h), pic: b.eng.picture(w, h), title: String::new() } }
    fn wall(&mut self, b: &Booth, ty: &Type, title: &str, left: &str, right: &str) {
        if self.title == title { return }
        self.title = title.into();
        let asp = self.pic.w as f32 / self.pic.h as f32;
        let (bits, _) = ty.wall(2048, 1158, title, left, right, (0.335 * asp).clamp(0.16, 0.72), if asp > 1.2 { 0.24 } else { 0.46 });
        b.eng.set_wall_type(&mut self.world, 2048, 1158, &bits);
    }
    fn draw(&mut self, b: &mut Booth, e: &mut CommandEncoder, shot: &Shot, fresh: bool, shown: bool) {
        b.eng.prepare(e, &mut self.world, shot, fresh);
        if shown { b.eng.draw(e, &self.stage, &self.world, shot, &self.pic.view, TextureFormat::Rgba8Unorm, None) }
    }
}

/// An arrow like the one Windows draws.
fn cursor(px: &mut [u8], x: f32, y: f32, k: f32) {
    let p = [(0.0, 0.0), (0.0, 16.5), (3.8, 12.9), (6.3, 18.6), (8.6, 17.6), (6.2, 12.0), (11.6, 12.0)];
    let dist = |q: (f32, f32)| {
        let (mut d, mut s) = (f32::MAX, 1.0);
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (ex, ey, wx, wy) = (b.0 - a.0, b.1 - a.1, q.0 - a.0, q.1 - a.1);
            let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
            d = d.min((wx - ex * t).hypot(wy - ey * t));
            if ((a.1 > q.1) != (b.1 > q.1)) && q.0 < ex * (q.1 - a.1) / ey + a.0 { s = -s }
        }
        d * s
    };
    for iy in -2..(21.0 * k) as i32 { for ix in -2..(14.0 * k) as i32 {
        let (cx, cy) = (x as i32 + ix, y as i32 + iy);
        if cx < 0 || cy < 0 || cx >= DW as i32 || cy >= DH as i32 { continue }
        let d = dist((ix as f32 / k, iy as f32 / k)) * k;
        let (fill, edge) = ((0.5 - d).clamp(0.0, 1.0), (0.5 - (d - k)).clamp(0.0, 1.0));
        let o = (cy as usize * DW + cx as usize) * 4;
        for c in 0..3 { let v = px[o + c] as f32 * (1.0 - edge); px[o + c] = (v + 250.0 * fill) as u8 }
    } }
}

fn paste(dst: &mut [u8], dw: usize, dh: usize, src: &[u8], sw: usize, sh: usize, x: i32, y: i32, a: f32) {
    for r in 0..sh as i32 {
        let yy = y + r;
        if yy < 0 || yy >= dh as i32 { continue }
        for c in 0..sw as i32 {
            let xx = x + c;
            if xx < 0 || xx >= dw as i32 { continue }
            let (d, s) = ((yy as usize * dw + xx as usize) * 4, (r as usize * sw + c as usize) * 4);
            for i in 0..3 { dst[d + i] = (dst[d + i] as f32 * (1.0 - a) + src[s + i] as f32 * a) as u8 }
            dst[d + 3] = 255;
        }
    }
}
fn shade(px: &mut [u8], x: f32, y: f32, w: f32, h: f32, r: f32, a: f32) {
    let (cx, cy, hx, hy) = (x + w * 0.5, y + h * 0.5 + r * 0.35, w * 0.5, h * 0.5);
    for yy in (y - r).max(0.0) as usize..((y + h + r * 1.4) as usize).min(DH) { for xx in (x - r).max(0.0) as usize..((x + w + r) as usize).min(DW) {
        let d = ((xx as f32 - cx).abs() - hx).max(0.0).hypot(((yy as f32 - cy).abs() - hy).max(0.0)) / r;
        let k = 1.0 - a * (1.0 - d).clamp(0.0, 1.0).powi(2);
        let o = (yy * DW + xx) * 4;
        for i in 0..3 { px[o + i] = (px[o + i] as f32 * k) as u8 }
    } }
}

pub fn run(eng: Engine, show: Show, audio: Wav, w: u32, h: u32, from: f64, to: f64, still: Option<String>) {
    let mut b = Booth::new(eng, show, Type::new());
    let ty = Type::new();
    let mut daw = StandIn::new(DW, DH);
    let (ew, eh) = ((SIZE.0 * K) as u32, (SIZE.1 * K) as u32);
    let (ex, ey) = (170.0 * K, 128.0 * K); // the plugin window on the DAW
    let plugin = b.eng.picture(ew, eh);
    let mut main = View::new(&b, w, h);
    let (pw, ph) = (w * 9 / 32 / 4 * 4, w * 9 / 32 * 16 / 9 / 4 * 4); // three phones
    let mut phones: Vec<View> = (0..3).map(|_| View::new(&b, pw, ph)).collect();
    let mut s = Settings::default();
    let (wf, hf) = (w as f32, h as f32);

    let frame = |beat: f64| (beat * 60.0 / BPM * FPS).round() as i64;
    let (first, last) = (frame(from), if still.is_some() { frame(from) } else { frame(to) - 1 });
    let mut fed = 0;
    let mut stdout = std::io::stdout().lock();
    let t0 = std::time::Instant::now();
    let mut dusted = -1.0f32;
    for i in 0..=last {
        let t = i as f64 / FPS;
        let q = (t * BPM / 60.0) as f32; // song beat
        let e = ((t * audio.rate as f64) as usize).min(audio.l.len());
        b.show.ears.feed(&audio.l[fed..e], &audio.r[fed..e]);
        fed = e;

        // -- who, wearing what
        let beat = q.floor() as i32;
        s.look.echo = 0.0;
        s.look.crew = 1;
        s.look.burst = false;
        s.look.waves = if beat < 24 { 1.0 } else { 0.7 };
        s.look.accent = 0;
        s.look.fit = 0;
        match beat {
            ..=23 => {}
            24..=31 => s.look.fit = 1,
            32..=39 => { s.look.fit = 1; s.look.crew = 3 }
            40..=47 => {
                s.look.fit = [2, 3, 4, 1, 3, 0, 3, 4][(beat - 40) as usize];
                s.look.accent = [1, 0, 2, 0, 2, 3, 0, 2][(beat - 40) as usize];
                s.look.crew = if beat >= 44 { 5 } else { 1 };
            }
            48..=55 => { s.look.fit = 4; s.look.accent = 0 }
            _ => { s.look.fit = 1; s.look.crew = 3; s.look.echo = 0.35 }
        }
        b.apply(&s);
        for at in [14.35f32, 40.0, 56.0] { if q >= at && dusted < at { dusted = at; b.show.dust() } }
        b.show.tick(1.0 / FPS as f32, Beat { playing: true, ppq: t * BPM / 60.0, bpm: BPM });
        if i < first - if still.is_some() { 50 } else { 90 } { continue }
        let shown = i >= first && (still.is_none() || i == last);

        // -- the DAW, with the plugin open on it at first
        let mut enc = b.eng.device.create_command_encoder(&Default::default());
        let needs_daw = q < 40.0 || (48.0..56.0).contains(&q);
        if needs_daw && shown {
            daw.update(t * BPM / 60.0, &b.show.heard, &b.show.ears.wave);
            let open = 1.0 - ease(14.45, 15.1, q);
            if open > 0.0 {
                // the mouse finds the button
                let go = ease(10.6, 13.3, q);
                let (bx, by) = (1138.0f32, 678.0f32);
                let (mx, my) = (640.0 + (bx - 640.0) * go, 905.0 + (by - 905.0) * go - 60.0 * (go * std::f32::consts::PI).sin());
                let mut st = s.clone();
                st.stage = 1;
                st.on_daw = q > 14.05;
                b.console.scale = K;
                b.console.input(Input::Move(mx * K, my * K), &mut st, None);
                let clips = &b.show.dance.moves().clips;
                let c = b.show.dance.current_clip();
                let step = Some((clips[c].genre as usize, clips[..=c].iter().filter(|k| k.genre == clips[c].genre).count()));
                let status = Status { tape: Tape::Idle, project: "Midnight v7", step, daw_seen: true, note: "", note_opens: false, time: t as f32, can_stand: true, can_record: true };
                b.draw_editor(&mut enc, &st, &status, &plugin.view, TextureFormat::Rgba8Unorm, ew, eh, 1.0 / FPS as f32);
                b.eng.queue.submit([enc.finish()]);
                enc = b.eng.device.create_command_encoder(&Default::default());
                let px = grab(&b.eng, &plugin);
                let drop = (1.0 - open) * 26.0 * K;
                shade(&mut daw.px, ex, ey + drop, ew as f32, eh as f32, 60.0 * K, 0.55 * open);
                paste(&mut daw.px, DW, DH, &px, ew as usize, eh as usize, ex as i32, (ey + drop) as i32, open);
                let press = if (13.95..14.15).contains(&q) { 0.9 } else { 1.0 };
                if q < 15.0 { cursor(&mut daw.px, ex + mx * K, ey + my * K, K * 1.25 * press) }
            }
            b.eng.upload_daw(DW as u32, DH as u32, false, &daw.px);
        }

        // -- the camera
        let (dw, dh) = (DW as f32, DH as f32);
        let spot = |x: f32, y: f32, tall: f32| Spot { w: dw, h: dh, x: x * dw, y: y * dh, tall: tall * dh };
        let look = |cx: f32, cy: f32, z: f32, asp: f32| -> [f32; 4] {
            let ch = dh * z;
            let cw = ch * asp;
            [(cx * dw - cw * 0.5).clamp(0.0, (dw - cw).max(0.0)), (cy * dh - ch * 0.5).clamp(0.0, dh - ch), cw, ch]
        };
        let kick = b.show.heard.kick;
        let mut sheet: Option<Vec<u8>> = None;
        if q < 24.0 {
            let mut sp = spot(0.64, 0.935, 0.74);
            // full window, a push towards the button, back out for the drop, then right up to her
            let c = if q < 16.0 {
                let push = ease(9.0, 14.0, q) * (1.0 - ease(14.6, 15.9, q));
                look(0.5 + 0.12 * push, 0.5 + 0.07 * push, 1.0 - 0.24 * push, 16.0 / 9.0)
            } else if q < 20.0 {
                look(0.5 + 0.02 * (q - 16.0), 0.5, 1.0 - 0.012 * (q - 16.0) - 0.006 * kick, 16.0 / 9.0)
            } else if q < 22.0 {
                look(0.64, 0.48, 0.52 - 0.012 * (q - 20.0) - 0.006 * kick, 16.0 / 9.0)
            } else {
                look(0.66, 0.84, 0.46 + 0.02 * (q - 22.0) - 0.006 * kick, 16.0 / 9.0)
            };
            if q < 14.35 { sp.y = dh * 3.0 } // still inside the plugin
            let shot = b.show.desk_solid(sp, c, wf, hf);
            main.draw(&mut b, &mut enc, &shot, shown, shown);
        } else if q < 40.0 {
            let shot = b.show.cinema(wf, hf, 16.0 / 9.0);
            main.draw(&mut b, &mut enc, &shot, shown, shown);
        } else if (48.0..56.0).contains(&q) {
            let asp = pw as f32 / ph as f32;
            let sp = spot(0.60, 0.93, 0.66);
            for (n, v) in phones.iter_mut().enumerate() {
                let shot = match n {
                    0 => b.show.desk_solid(sp, look(0.60, 0.5, 1.0, asp), pw as f32, ph as f32),
                    1 => { v.wall(&b, &ty, "Midnight v7", "Your name", "140 BPM"); b.show.studio(pw as f32, ph as f32, 0.0) }
                    _ => b.show.cinema(pw as f32, ph as f32, 16.0 / 9.0),
                };
                v.draw(&mut b, &mut enc, &shot, shown && n == 0, shown);
            }
            if shown {
                b.eng.queue.submit([enc.finish()]);
                enc = b.eng.device.create_command_encoder(&Default::default());
                let mut o = [13u8, 13, 15, 255].repeat((w * h) as usize);
                let gap = (w - 3 * pw) as f32 / 4.0;
                for (n, v) in phones.iter().enumerate() {
                    let a = out(48.0 + n as f32 * 0.5, 49.6 + n as f32 * 0.5, q);
                    let y = (hf - ph as f32) * 0.5 + (1.0 - a) * hf * 0.16;
                    paste(&mut o, w as usize, h as usize, &grab(&b.eng, &v.pic), pw as usize, ph as usize, (gap + n as f32 * (pw as f32 + gap)) as i32, y as i32, a);
                }
                sheet = Some(o);
            }
        } else {
            if q < 48.0 { main.wall(&b, &ty, "Midnight v7", "Your name", "140 BPM") } else { main.wall(&b, &ty, "ONDA", "VST3 for Windows", "140 BPM") }
            let shot = b.show.studio(wf, hf, 0.0);
            main.draw(&mut b, &mut enc, &shot, false, shown);
        }
        b.eng.queue.submit([enc.finish()]);
        if !shown { b.eng.device.poll(PollType::wait_indefinitely()).unwrap(); continue }
        let mut px = sheet.unwrap_or_else(|| grab(&b.eng, &main.pic));
        let black = (1.0 - ease(8.0, 8.8, q)).max(ease(60.6, 62.0, q));
        if black > 0.0 { px.chunks_exact_mut(4).for_each(|p| for c in &mut p[..3] { *c = (*c as f32 * (1.0 - black)) as u8 }) }
        match &still { Some(p) => save(p, w, h, &px), None => stdout.write_all(&px).unwrap() }
        if (i - first) % 60 == 59 { eprintln!("beat {q:.1}  {:.2} s a frame", t0.elapsed().as_secs_f32() / (i - first + 1) as f32) }
    }
}

//! Renders the show offline: stills for checking, raw frames for film.
//!
//! onda-film --wav beat.wav --bpm 140 --set cinema --size 1920x1080 --at 9.5 --still out.png
//! onda-film --wav beat.wav --bpm 140 --set desk --from 6 --to 20 --fps 60 > frames.rgba
mod reel;
use onda_core::{dance::Beat, gpu::*, lettering::Type, show::*, standin::StandIn};
use std::io::Write;
use wgpu::*;

pub struct Wav { rate: f32, l: Vec<f32>, r: Vec<f32> }
fn wav(p: &str) -> Wav {
    let b = std::fs::read(p).expect("wav");
    let rate = u32::from_le_bytes(b[24..28].try_into().unwrap()) as f32;
    let (l, r) = b[44..].chunks_exact(4).map(|c| (i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0, i16::from_le_bytes([c[2], c[3]]) as f32 / 32768.0)).unzip();
    Wav { rate, l, r }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opt = |k: &str| args.iter().position(|a| a == k).map(|i| args[i + 1].clone());
    let num = |k: &str, d: f32| opt(k).map_or(d, |v| v.parse().expect("number"));
    let (w, h) = opt("--size").map_or((1280, 720), |s| { let (a, b) = s.split_once('x').unwrap(); (a.parse::<u32>().unwrap(), b.parse::<u32>().unwrap()) });
    let set = match opt("--set").as_deref() { Some("desk") => Set::Desk, Some("cinema") => Set::Cinema, _ => Set::Studio };
    let fps = num("--fps", 60.0);
    let bpm = num("--bpm", 140.0) as f64;
    let still = opt("--still");
    let at = num("--at", 0.0);
    let (from, to) = if still.is_some() { (at, at) } else { (num("--from", 0.0), num("--to", 1.0)) };
    let audio = opt("--wav").map(|p| wav(&p));
    let rate = audio.as_ref().map_or(48000.0, |a| a.rate);

    let mut id = InstanceDescriptor::new_without_display_handle();
    id.backends = Backends::VULKAN | Backends::DX12 | Backends::METAL;
    let inst = Instance::new(id);
    let ad = pollster::block_on(inst.request_adapter(&Default::default())).expect("adapter");
    eprintln!("{}", ad.get_info().name);
    let (device, queue) = pollster::block_on(ad.request_device(&DeviceDescriptor { required_limits: Limits::downlevel_webgl2_defaults().using_resolution(ad.limits()), ..Default::default() })).expect("device");
    let mut show = Show::new(rate);
    let mut eng = Engine::new(device.clone(), queue.clone(), show.dance.rig());
    if opt("--ui").is_some() { return editor(eng, show, audio, w, h, at, bpm, &opt, &num) }
    if opt("--reel").is_some() {
        let (a, b) = if still.is_some() { (at, at) } else { (from, to) };
        return reel::run(eng, show, audio.expect("--wav"), w, h, a as f64, b as f64, still);
    }
    show.wear(num("--fit", 0.0) as usize);
    show.look.accent = num("--accent", 0.0) as usize;
    show.look.crew = num("--crew", 1.0) as usize;
    show.look.echo = num("--echo", 0.0);
    show.look.waves = num("--waves", 0.6);
    show.look.burst = num("--burst", 1.0) > 0.5;
    show.look.switch_on_drop = num("--switch", 0.0) > 0.5;
    show.direction.seed = num("--seed", 7.0) as u32;

    let mut world = eng.world();
    let (tw, th) = (2048usize, 1158usize);
    let ty = Type::new();
    let safe = num("--safe", (0.335 * w as f32 / h as f32).clamp(0.2, 0.72));
    let (bits, _) = ty.wall(tw, th, &opt("--title").unwrap_or("Onda".into()), &opt("--left").unwrap_or("Midnight v7".into()), &opt("--right").unwrap_or("140 BPM".into()), safe, if w > h { 0.24 } else { 0.46 });
    eng.set_wall_type(&mut world, tw as u32, th as u32, &bits);
    let mut daw = (set != Set::Studio).then(|| StandIn::new(if set == Set::Desk { w as usize } else { 1920 }, if set == Set::Desk { h as usize } else { 1080 }));

    let fmt = TextureFormat::Rgba8Unorm;
    let target = device.create_texture(&TextureDescriptor { label: None, size: Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2, format: fmt, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[], texture_binding_view_dimension: None });
    let tv = target.create_view(&Default::default());
    let pitch = (w * 4).next_multiple_of(256);
    let read = device.create_buffer(&BufferDescriptor { label: None, size: (pitch * h) as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut stage: Option<(u32, u32, Stage)> = None;

    let dt = 1.0 / fps;
    let (first, last) = ((from * fps).round() as i64, (to * fps).round() as i64);
    let preroll = if still.is_some() { 45 } else { 30 };
    let mut fed = 0usize;
    let mut out = std::io::stdout().lock();
    let t0 = std::time::Instant::now();
    let mut n = 0;
    let play = num("--play", 1.0) > 0.5;
    for i in 0..=last {
        let t = i as f32 * dt;
        if let Some(a) = &audio {
            let e = ((t * rate) as usize).min(a.l.len());
            if play { show.ears.feed(&a.l[fed..e], &a.r[fed..e]) }
            fed = e;
        }
        let beat = Beat { playing: play && audio.is_some(), ppq: t as f64 * bpm / 60.0, bpm };
        show.tick(dt, beat);
        if i < first - preroll { continue }
        let shown = i >= first && (still.is_none() || i == last);
        let mut e = device.create_command_encoder(&Default::default());
        if let Some(d) = daw.as_mut() {
            if shown { d.update(beat.ppq, &show.heard, &show.ears.wave); eng.upload_daw(d.w as u32, d.h as u32, false, &d.px) }
        }
        let (shot, port, whole) = match set {
            Set::Studio => (show.studio(w as f32, h as f32, 0.0), None, None),
            Set::Cinema => (show.cinema(w as f32, h as f32, 16.0 / 9.0), None, None),
            Set::Desk => {
                let s = Spot { w: w as f32, h: h as f32, x: num("--x", 0.70) * w as f32, y: num("--y", 0.93) * h as f32, tall: num("--tall", 0.62) * h as f32 };
                let (a, b, c) = show.desk(s, true);
                (a, Some(b), Some(c))
            }
        };
        eng.prepare(&mut e, &mut world, &shot, shown);
        if shown {
            let (sw, sh) = port.map_or((w, h), |p| (p[2] as u32, p[3] as u32));
            if !matches!(&stage, Some((a, b, _)) if *a == sw && *b == sh) { stage = Some((sw, sh, eng.stage(sw, sh))) }
            if let Some(f) = &whole { eng.draw_desk(&mut e, &world, f, &tv, fmt) }
            eng.draw(&mut e, &stage.as_ref().unwrap().2, &world, &shot, &tv, fmt, port);
            e.copy_texture_to_buffer(TexelCopyTextureInfo { texture: &target, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All }, TexelCopyBufferInfo { buffer: &read, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch), rows_per_image: Some(h) } }, Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        }
        queue.submit([e.finish()]);
        if !shown { device.poll(PollType::wait_indefinitely()).unwrap(); continue }
        read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        { let m = read.slice(..).get_mapped_range().unwrap(); for r in 0..h { let o = (r * pitch) as usize; px.extend_from_slice(&m[o..o + (w * 4) as usize]) } }
        read.unmap();
        if let (Some(d), Set::Desk) = (&daw, set) {
            // what the Windows compositor does: premultiplied over
            for (p, b) in px.chunks_exact_mut(4).zip(d.px.chunks_exact(4)) {
                let a = 255 - p[3] as u32;
                for k in 0..3 { p[k] = (p[k] as u32 + (b[k] as u32 * a + 127) / 255).min(255) as u8 }
                p[3] = 255;
            }
        }
        n += 1;
        if let Some(p) = &still {
            let f = std::io::BufWriter::new(std::fs::File::create(p).unwrap());
            let mut enc = png::Encoder::new(f, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&px).unwrap();
        } else {
            out.write_all(&px).unwrap();
        }
    }
    eprintln!("{n} frames, {:.2} s each", t0.elapsed().as_secs_f32() / n.max(1) as f32);
}

/// The plugin window, rendered offline: --ui 1 --size 1180x776 --at 8 --still ui.png
#[allow(clippy::too_many_arguments)]
fn editor(eng: Engine, show: Show, audio: Option<Wav>, w: u32, h: u32, at: f32, bpm: f64, opt: &dyn Fn(&str) -> Option<String>, num: &dyn Fn(&str, f32) -> f32) {
    use onda_core::{booth::Booth, console::*};
    let mut b = Booth::new(eng, show, Type::new());
    let mut s = Settings { title: opt("--title").unwrap_or_default(), by: opt("--left").unwrap_or_default(), ..Default::default() };
    s.stage = num("--stage", 1.0) as usize;
    s.format = num("--format", 0.0) as usize;
    s.panel = num("--panel", 1.0) > 0.5;
    s.on_daw = num("--stand", 0.0) > 0.5;
    s.look.fit = num("--fit", 0.0) as usize;
    s.look.accent = num("--accent", 0.0) as usize;
    s.look.crew = num("--crew", 1.0) as usize;
    b.console.scale = num("--scale", 1.0);
    let mut daw = StandIn::new(1920, 1080);
    let target = b.eng.picture(w, h);
    let fps = 60.0;
    let last = (at * fps) as i64;
    let mut fed = 0;
    for i in 0..=last {
        let t = i as f32 / fps;
        if let Some(a) = &audio {
            let e = ((t * a.rate) as usize).min(a.l.len());
            b.show.ears.feed(&a.l[fed..e], &a.r[fed..e]);
            fed = e;
        }
        b.apply(&s);
        b.show.tick(1.0 / fps, Beat { playing: audio.is_some(), ppq: t as f64 * bpm / 60.0, bpm });
        if i < last - 12 { continue }
        daw.update(t as f64 * bpm / 60.0, &b.show.heard, &b.show.ears.wave);
        b.eng.upload_daw(1920, 1080, false, &daw.px);
        b.daw_changed();
        b.console.input(Input::Move(num("--mx", -1.0), num("--my", -1.0)), &mut s, None);
        let note = opt("--note").unwrap_or_default();
        let st = Status { tape: match num("--tape", 0.0) as i32 { 1 => Tape::Armed, 2 => Tape::Rolling(12.4), _ => Tape::Idle }, project: "Midnight v7", step: Some((6, 3)), daw_seen: true, note: &note, note_opens: true, time: t, can_stand: true, can_record: true };
        if num("--type", 0.0) > 0.5 && i == last - 1 {
            // click whatever is under the mouse and type into it
            b.console.input(Input::Down(num("--mx", 0.0), num("--my", 0.0)), &mut s, None);
            for c in "Neve".chars() { b.console.input(Input::Char(c), &mut s, None); }
        }
        let mut e = b.eng.device.create_command_encoder(&Default::default());
        b.draw_editor(&mut e, &s, &st, &target.view, TextureFormat::Rgba8Unorm, w, h, 1.0 / fps);
        b.eng.queue.submit([e.finish()]);
        b.eng.device.poll(PollType::wait_indefinitely()).unwrap();
    }
    let px = grab(&b.eng, &target);
    save(&opt("--still").expect("--still"), w, h, &px);
}

fn grab(eng: &Engine, t: &Picture) -> Vec<u8> {
    let pitch = (t.w * 4).next_multiple_of(256);
    let buf = eng.device.create_buffer(&BufferDescriptor { label: None, size: (pitch * t.h) as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut e = eng.device.create_command_encoder(&Default::default());
    e.copy_texture_to_buffer(TexelCopyTextureInfo { texture: &t.tex, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All }, TexelCopyBufferInfo { buffer: &buf, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch), rows_per_image: Some(t.h) } }, Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 });
    eng.queue.submit([e.finish()]);
    buf.slice(..).map_async(MapMode::Read, |r| r.unwrap());
    eng.device.poll(PollType::wait_indefinitely()).unwrap();
    let m = buf.slice(..).get_mapped_range().unwrap();
    (0..t.h).flat_map(|r| m[(r * pitch) as usize..][..(t.w * 4) as usize].to_vec()).collect()
}

fn save(p: &str, w: u32, h: u32, px: &[u8]) {
    let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(p).unwrap()), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(px).unwrap();
}

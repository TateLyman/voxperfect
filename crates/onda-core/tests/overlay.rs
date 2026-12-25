//! What the glass over the DAW must never do: cover the plugin's own window while somebody works in it.
use onda_core::{booth::Booth, console::Settings, dance::Beat, gpu::Engine, lettering::Type, show::Show, standin::StandIn};
use wgpu::*;

const W: u32 = 960;
const H: u32 = 540;

fn booth() -> Option<Booth> {
    let mut id = InstanceDescriptor::new_without_display_handle();
    id.backends = Backends::VULKAN | Backends::DX12 | Backends::METAL;
    let ad = pollster::block_on(Instance::new(id).request_adapter(&Default::default())).ok()?;
    let limits = Limits::downlevel_webgl2_defaults().using_resolution(ad.limits());
    let (d, q) = pollster::block_on(ad.request_device(&DeviceDescriptor { required_limits: limits, ..Default::default() })).ok()?;
    let show = Show::new(48000.0);
    let eng = Engine::new(d, q, show.dance.rig());
    Some(Booth::new(eng, show, Type::new()))
}

/// The alpha of the glass after a big wave under her feet.
fn glass(b: &mut Booth, s: &Settings) -> Vec<u8> {
    let (d, q) = (b.eng.device.clone(), b.eng.queue.clone());
    let to = b.eng.picture(W, H);
    b.show.splash();
    for _ in 0..14 {
        b.apply(s);
        b.show.tick(1.0 / 30.0, Beat { playing: false, ppq: 0.0, bpm: 120.0 });
        let mut e = d.create_command_encoder(&Default::default());
        b.draw_desk(&mut e, s, &to.view, TextureFormat::Rgba8Unorm, W, H);
        q.submit([e.finish()]);
    }
    let buf = d.create_buffer(&BufferDescriptor { label: None, size: (W * H * 4) as u64, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut e = d.create_command_encoder(&Default::default());
    let all = Extent3d { width: W, height: H, depth_or_array_layers: 1 };
    e.copy_texture_to_buffer(to.tex.as_image_copy(), TexelCopyBufferInfo { buffer: &buf, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(W * 4), rows_per_image: Some(H) } }, all);
    q.submit([e.finish()]);
    buf.slice(..).map_async(MapMode::Read, |r| r.unwrap());
    d.poll(PollType::wait_indefinitely()).unwrap();
    let m = buf.slice(..).get_mapped_range().unwrap();
    m.chunks_exact(4).map(|p| p[3]).collect()
}

fn mean(a: &[u8], x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> f32 {
    let n = (x.len() * y.len()) as f32;
    y.flat_map(|y| x.clone().map(move |x| a[(y * W + x) as usize] as f32)).sum::<f32>() / n
}

#[test]
fn the_glass_leaves_the_plugin_window_alone() {
    let Some(mut b) = booth() else { return eprintln!("no graphics here, nothing checked") };
    let daw = StandIn::new(W as usize, H as usize);
    b.eng.upload_daw(W, H, false, &daw.px);
    b.daw_changed();
    let mut s = Settings { on_daw: true, x: 0.45, y: 0.94, tall: 0.62, ..Default::default() };
    s.look.waves = 1.0;
    // wider than the part she is drawn in, and ending above her feet
    let (r, below) = ([60u32, 60, 860, 400], 440..530);
    let near = 330..530;
    for quality in [1.0, 0.45] {
        b.quality = quality;
        b.veil = ([0.0; 4], 0.0);
        let open = glass(&mut b, &s);
        b.veil = (r.map(|v| v as f32), 1.0);
        let shut = glass(&mut b, &s);
        assert!(mean(&open, 640..856, 300..396) > 20.0, "the wave should reach the window's edge for this to mean anything");
        let left: u32 = (r[1] + 4..r[3] - 4).map(|y| (r[0] + 4..r[2] - 4).filter(|x| shut[(y * W + x) as usize] > 1).count() as u32).sum();
        assert_eq!(left, 0, "quality {quality}: {left} pixels of glass over the plugin's window");
        let (a, c) = (mean(&open, near.clone(), below.clone()), mean(&shut, near.clone(), below.clone()));
        assert!(a > 20.0 && c > a * 0.7, "quality {quality}: the water below the window went from {a} to {c}");
    }
}

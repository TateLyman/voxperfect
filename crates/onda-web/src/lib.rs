//! The plugin window in a browser: the same engine and the same controls, on WebGL 2.
#![cfg(target_arch = "wasm32")]
use onda_core::{booth::Booth, console::*, dance::Beat, ears::Ears, gpu::Engine, lettering::Type, show::Show, standin::StandIn};
use wasm_bindgen::prelude::*;
use wgpu::*;

#[wasm_bindgen]
pub struct Onda { surface: Surface<'static>, cfg: SurfaceConfiguration, booth: Booth, s: Settings, daw: StandIn, title: String, beat: Beat }

fn say(e: impl std::fmt::Display) -> JsValue { JsValue::from_str(&e.to_string()) }

#[wasm_bindgen]
pub async fn start(canvas: web_sys::HtmlCanvasElement, rate: f32) -> Result<Onda, JsValue> {
    console_error_panic_hook::set_once();
    let mut d = InstanceDescriptor::new_without_display_handle();
    d.backends = Backends::GL;
    let inst = Instance::new(d);
    let (w, h) = (canvas.width().max(1), canvas.height().max(1));
    let surface = inst.create_surface(SurfaceTarget::Canvas(canvas)).map_err(say)?;
    let ad = inst.request_adapter(&RequestAdapterOptions { compatible_surface: Some(&surface), power_preference: PowerPreference::HighPerformance, ..Default::default() }).await.map_err(say)?;
    let (device, queue) = ad.request_device(&DeviceDescriptor { required_limits: Limits::downlevel_webgl2_defaults().using_resolution(ad.limits()), ..Default::default() }).await.map_err(say)?;
    let caps = surface.get_capabilities(&ad);
    let format = [TextureFormat::Rgba8Unorm, TextureFormat::Bgra8Unorm].into_iter().find(|f| caps.formats.contains(f)).unwrap_or(caps.formats[0]);
    let mut cfg = surface.get_default_config(&ad, w, h).ok_or_else(|| say("no surface"))?;
    cfg.format = format;
    surface.configure(&device, &cfg);
    let show = Show::new(rate);
    let eng = Engine::new(device, queue, show.dance.rig());
    let mut booth = Booth::new(eng, show, Type::new());
    let daw = StandIn::new(1440, 810);
    booth.eng.upload_daw(1440, 810, false, &daw.px);
    booth.daw_changed();
    Ok(Onda { surface, cfg, booth, s: Settings { title: String::new(), ..Default::default() }, daw, title: "Midnight v7".into(), beat: Beat { playing: false, ppq: 0.0, bpm: 140.0 } })
}

#[wasm_bindgen]
impl Onda {
    /// New music: the ears start over at its sample rate.
    pub fn track(&mut self, rate: f32, title: &str) { self.booth.show.ears = Ears::new(rate); self.title = title.into() }
    pub fn feed(&mut self, l: &[f32], r: &[f32]) { self.booth.show.ears.feed(l, r) }
    pub fn clock(&mut self, playing: bool, ppq: f64, bpm: f64) { self.beat = Beat { playing, ppq, bpm } }

    pub fn get(&self, i: usize) -> f64 { self.s.get(i) }
    pub fn set(&mut self, i: usize, v: f64) { self.s.set(i, v) }
    pub fn panel(&mut self, on: bool) { self.s.panel = on }
    pub fn quality(&mut self, q: f32) { self.booth.quality = q }
    pub fn dust(&mut self) { self.booth.show.dust() }
    pub fn splash(&mut self) { self.booth.show.splash() }
    pub fn pointing(&self) -> bool { self.booth.console.pointing() }
    pub fn typing(&self) -> bool { self.booth.console.typing_title().is_some() }

    /// kind: 0 move, 1 down, 2 up, 3 leave, 4 wheel (y), 5 back, 6 enter, 7 escape
    pub fn input(&mut self, kind: u32, x: f32, y: f32) {
        let i = match kind { 0 => Input::Move(x, y), 1 => Input::Down(x, y), 2 => Input::Up, 3 => Input::Leave, 4 => Input::Wheel(y), 5 => Input::Back, 6 => Input::Enter, _ => Input::Escape };
        let was = self.s.on_daw;
        let span = self.booth.preview_span(&self.s);
        self.booth.console.input(i, &mut self.s, Some(span));
        // there is no DAW to stand on here, so the button shows that set instead
        if self.s.on_daw != was { self.s.stage = if self.s.on_daw { 0 } else { 1 }; if self.s.on_daw { self.booth.show.dust() } }
    }
    pub fn text(&mut self, t: &str) { for c in t.chars() { self.booth.console.input(Input::Char(c), &mut self.s, None); } }

    pub fn frame(&mut self, dt: f32, w: u32, h: u32, scale: f32) {
        let max = self.booth.eng.device.limits().max_texture_dimension_2d;
        let (w, h) = (w.clamp(16, max), h.clamp(16, max));
        if (self.cfg.width, self.cfg.height) != (w, h) {
            (self.cfg.width, self.cfg.height) = (w, h);
            self.surface.configure(&self.booth.eng.device, &self.cfg);
        }
        let b = &mut self.booth;
        b.console.scale = scale;
        b.apply(&self.s);
        b.show.tick(dt, self.beat);
        if self.s.stage != 1 {
            self.daw.update(self.beat.ppq, &b.show.heard, &b.show.ears.wave);
            b.eng.upload_daw(1440, 810, false, &self.daw.px);
            b.daw_changed();
        }
        let t = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(t) | CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => { self.cfg.width = 0; return }
        };
        let clips = &b.show.dance.moves().clips;
        let i = b.show.dance.current_clip();
        let step = self.beat.playing.then(|| (clips[i].genre as usize, clips[..=i].iter().filter(|c| c.genre == clips[i].genre).count()));
        let st = Status { tape: Tape::Idle, project: &self.title, step, daw_seen: true, note: "", note_opens: false, time: b.show.time, can_stand: true, can_record: false };
        let view = t.texture.create_view(&Default::default());
        let mut e = b.eng.device.create_command_encoder(&Default::default());
        b.draw_editor(&mut e, &self.s, &st, &view, self.cfg.format, w, h, dt);
        b.eng.queue.submit([e.finish()]);
        b.eng.queue.present(t);
    }
}

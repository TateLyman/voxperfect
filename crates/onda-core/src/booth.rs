//! Puts the show on its three outputs: the editor window, the DAW itself, and the film.
use crate::console::{Console, Settings, Status, PICTURE};
use crate::gpu::*;
use crate::lettering::Type;
use crate::show::{Show, Spot, FITS};
use wgpu::{CommandEncoder, TextureFormat, TextureView};

const WALL: (usize, usize) = (2048, 1158);

/// One place she is drawn to, with its own water and its own wall lettering.
struct Room { world: World, stage: Option<(u32, u32, Stage)>, letters: (String, String, String, f32), spots: [[f32; 4]; 2], age: f32 }

impl Room {
    fn new(e: &Engine) -> Room { Room { world: e.world(), stage: None, letters: Default::default(), spots: [[0.0; 4]; 2], age: 9.0 } }
    fn fit(&mut self, e: &Engine, w: u32, h: u32) {
        if !matches!(&self.stage, Some((a, b, _)) if *a == w && *b == h) { self.stage = Some((w, h, e.stage(w, h))) }
    }
}

pub struct Booth {
    pub eng: Engine,
    pub show: Show,
    pub console: Console,
    pub types: Type,
    editor: Room,
    desk: Room,
    film: Room,
    still: World,
    small: Stage,
    pictures: Picture,
    turn: usize,
    daw_fresh: bool,
    /// Below 1 she is drawn smaller and scaled up, for slow graphics cards.
    pub quality: f32,
    /// Where the plugin's own window is on the DAW, and how far she fades there so it can be used.
    pub veil: ([f32; 4], f32),
}

/// The part of the DAW window that a film of shape `asp` shows; it follows her sideways.
pub fn crop(daw: (f32, f32), asp: f32, x: f32) -> [f32; 4] {
    let (w, h) = daw;
    if asp < w / h {
        let cw = h * asp;
        [(x * w - cw * 0.5).clamp(0.0, w - cw), 0.0, cw, h]
    } else {
        let ch = w / asp;
        [0.0, (h - ch).max(0.0), w, ch.min(h)]
    }
}

impl Booth {
    pub fn new(eng: Engine, show: Show, types: Type) -> Booth {
        let (editor, desk, film) = (Room::new(&eng), Room::new(&eng), Room::new(&eng));
        Booth {
            still: eng.world(), small: eng.stage(PICTURE.0, PICTURE.1), pictures: eng.picture(PICTURE.0 * FITS.len() as u32, PICTURE.1),
            console: Console::new(), turn: 0, daw_fresh: false, quality: 1.0, veil: ([0.0; 4], 0.0), editor, desk, film, types, eng, show,
        }
    }

    /// Settings reach the show here, once per frame, before `Show::tick`.
    pub fn apply(&mut self, s: &Settings) {
        if self.show.look.fit != s.look.fit { self.show.wear(s.look.fit) }
        self.show.look = s.look.clone();
        let d = &mut self.show.direction;
        d.genres = s.genres;
        d.seed = s.seed;
        d.drive = s.drive;
        d.size = s.reach;
    }

    /// Call when a new picture of the DAW has been uploaded.
    pub fn daw_changed(&mut self) { self.daw_fresh = true }

    pub fn spot(&self, s: &Settings, w: f32, h: f32) -> Spot { Spot { w, h, x: s.x * w, y: s.y * h, tall: (s.tall * h).max(40.0) } }

    fn letter(eng: &Engine, types: &Type, room: &mut Room, show: &Show, s: &Settings, project: &str, typing: Option<bool>, asp: f32, dt: f32) {
        let blink = if show.time.fract() < 0.55 { "|" } else { " " };
        let own = if project.is_empty() { "Onda" } else { project };
        let title = match typing { Some(true) => format!("{}{blink}", s.title), _ => if s.title.trim().is_empty() { own.to_string() } else { s.title.clone() } };
        let by = if typing == Some(false) { format!("{}{blink}", s.by) } else { s.by.clone() };
        let want = (title, by, format!("{:.0} BPM", show.beat.bpm), (0.335 * asp).clamp(0.16, 0.72));
        room.age += dt;
        // a sweeping tempo must not redraw the wall on every frame
        if room.letters != want && (room.age > 0.12 || typing.is_some()) {
            let (bits, spots) = types.wall(WALL.0, WALL.1, &want.0, &want.1, &want.2, want.3, if asp > 1.2 { 0.24 } else { 0.46 });
            eng.set_wall_type(&mut room.world, WALL.0 as u32, WALL.1 as u32, &bits);
            room.letters = want;
            room.spots = spots;
            room.age = 0.0;
        }
    }

    fn scene(show: &mut Show, s: &Settings, daw: Option<(u32, u32)>, spot: Option<Spot>, w: f32, h: f32) -> Shot {
        let (dw, dh) = daw.map_or((1920.0, 1080.0), |d| (d.0 as f32, d.1 as f32));
        match s.stage {
            0 => {
                let spot = spot.unwrap();
                show.desk_solid(spot, crop((dw, dh), w / h, s.x), w, h)
            }
            1 => show.studio(w, h, 0.0),
            _ => show.cinema(w, h, dw / dh),
        }
    }

    fn mips(&mut self) -> bool { std::mem::take(&mut self.daw_fresh) }

    /// The plugin window: the stage, the live wardrobe and the controls.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_editor(&mut self, e: &mut CommandEncoder, s: &Settings, st: &Status, to: &TextureView, format: TextureFormat, w: u32, h: u32, dt: f32) {
        let (wf, hf) = (w as f32, h as f32);
        self.console.place(wf, hf, s);
        let r = self.console.stage;
        let (sw, sh) = (r[2].max(8.0), r[3].max(8.0));
        let daw = self.eng.daw_size();
        let (dw, dh) = daw.map_or((1920.0, 1080.0), |d| (d.0 as f32, d.1 as f32));
        let spot = self.spot(s, dw, dh);
        let typing = self.console.typing_title();
        Self::letter(&self.eng, &self.types, &mut self.editor, &self.show, s, st.project, typing, sw / sh, dt);
        let shot = Self::scene(&mut self.show, s, daw, Some(spot), sw, sh);
        let fresh = self.mips();
        self.editor.fit(&self.eng, (sw * self.quality) as u32, (sh * self.quality) as u32);
        self.eng.prepare(e, &mut self.editor.world, &shot, fresh);
        self.eng.draw(e, &self.editor.stage.as_ref().unwrap().2, &self.editor.world, &shot, to, format, Some([r[0], r[1], sw, sh]));

        if s.panel {
            // one outfit per frame, so five live portraits cost about as much as one
            let i = self.turn % FITS.len();
            self.turn += 1;
            let p = self.show.portrait(i, PICTURE.0 as f32, PICTURE.1 as f32);
            let at = [(i as u32 * PICTURE.0) as f32, 0.0, PICTURE.0 as f32, PICTURE.1 as f32];
            self.eng.draw(e, &self.small, &self.still, &p, &self.pictures.view, TextureFormat::Rgba8Unorm, Some(at));
        }
        self.console.wall((s.stage == 1).then_some((&shot.frame, self.editor.spots)));
        let c = crop((dw, dh), sw / sh, s.x);
        let k = sw / c[2];
        let her = (s.stage == 0).then(|| {
            let (x, y) = (r[0] + (spot.x - c[0]) * k, r[1] + (spot.y - c[1]) * k);
            let t = spot.tall * k;
            let (x0, y0) = ((x - t * 0.24).max(r[0]), (y - t * 1.02).max(r[1]));
            [x0, y0, (x + t * 0.24).min(r[0] + r[2]) - x0, (y + t * 0.03).min(r[1] + r[3]) - y0]
        });
        self.console.draw(&self.types, s, st, dt, wf, hf, her);
        if self.console.atlas.dirty {
            let a = &mut self.console.atlas;
            a.dirty = false;
            self.eng.set_glyphs(a.size as u32, a.size as u32, &a.bits);
        }
        self.eng.draw_ui(e, &shot.frame, &self.console.quads, Some(&self.pictures.view), to, format, w, h);
    }

    /// How many screen pixels of mouse travel cover the whole DAW window in the editor preview.
    pub fn preview_span(&self, s: &Settings) -> [f32; 4] {
        let r = self.console.stage;
        let (dw, dh) = self.eng.daw_size().map_or((1920.0, 1080.0), |d| (d.0 as f32, d.1 as f32));
        let k = r[2] / crop((dw, dh), r[2] / r[3], s.x)[2];
        [r[0], r[1], dw * k, dh * k]
    }

    /// Straight onto a transparent window lying over the DAW.
    pub fn draw_desk(&mut self, e: &mut CommandEncoder, s: &Settings, to: &TextureView, format: TextureFormat, w: u32, h: u32) {
        let spot = self.spot(s, w as f32, h as f32);
        let (mut shot, port, mut whole) = self.show.desk(spot, self.eng.has_daw());
        for f in [&mut shot.frame, &mut whole] { f.veil = self.veil.0; f.visor[3] = self.veil.1 }
        let fresh = self.mips();
        self.eng.prepare(e, &mut self.desk.world, &shot, fresh);
        self.desk.fit(&self.eng, (port[2] * self.quality) as u32, (port[3] * self.quality) as u32);
        self.eng.draw_desk(e, &self.desk.world, &whole, to, format);
        self.eng.draw(e, &self.desk.stage.as_ref().unwrap().2, &self.desk.world, &shot, to, format, Some(port));
    }

    /// Film size for the chosen shape. On FL Studio a wide film keeps the window's own shape.
    pub fn film_size(&self, s: &Settings) -> (u32, u32) {
        match (s.format, s.stage, self.eng.daw_size()) {
            (0, 0, Some((w, h))) => {
                let asp = (w as f32 / h as f32).clamp(1.0, 2.6);
                (1920, (1920.0 / asp / 4.0).round() as u32 * 4)
            }
            (0, ..) => (1920, 1080),
            (1, ..) => (1080, 1920),
            _ => (1080, 1080),
        }
    }
    pub fn draw_film(&mut self, e: &mut CommandEncoder, s: &Settings, project: &str, to: &TextureView, w: u32, h: u32, dt: f32) -> Frame {
        let asp = w as f32 / h as f32;
        let daw = self.eng.daw_size();
        let (dw, dh) = daw.map_or((1920.0, 1080.0), |d| (d.0 as f32, d.1 as f32));
        let spot = self.spot(s, dw, dh);
        Self::letter(&self.eng, &self.types, &mut self.film, &self.show, s, project, None, asp, dt);
        let shot = Self::scene(&mut self.show, s, daw, Some(spot), w as f32, h as f32);
        let fresh = self.mips();
        self.film.fit(&self.eng, w, h);
        self.eng.prepare(e, &mut self.film.world, &shot, fresh);
        self.eng.draw(e, &self.film.stage.as_ref().unwrap().2, &self.film.world, &shot, to, TextureFormat::Rgba8Unorm, None);
        shot.frame
    }

    /// Frees what an output needed once it is gone.
    pub fn close_editor(&mut self) { self.editor.stage = None }
    pub fn close_desk(&mut self) { self.desk.stage = None }
    pub fn close_film(&mut self) { self.film.stage = None }
}



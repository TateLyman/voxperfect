//! The controls: what can be set, how it is laid out, and what the mouse does to it.
//! Knows nothing about windows or hosts, so the plugin and the web page share it.
use crate::gpu::{Frame, UiQuad};
use crate::lettering::{Atlas, Face, Type};
use crate::rig::GENRES;
use crate::show::{Look, Set, ACCENTS, FITS};
use glam::{Mat4, Vec3};

pub const SIZE: (f32, f32) = (1240.0, 800.0);
pub const MIN_SIZE: (f32, f32) = (1172.0, 520.0);
const HEAD: f32 = 42.0;
const FOOT: f32 = 166.0;
/// Pixels of one wardrobe picture.
pub const PICTURE: (u32, u32) = (136, 184);

pub const STAGES: [&str; 3] = ["FL Studio", "Studio", "Cinema"];
pub const FORMATS: [(&str, f32); 3] = [("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0), ("1:1", 1.0)];
const CREWS: [usize; 3] = [1, 3, 5];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 0 on FL Studio, 1 paper studio, 2 cinema.
    pub stage: usize,
    pub look: Look,
    pub genres: u16,
    pub seed: u32,
    /// -1 lazy .. 1 hyped
    pub drive: f32,
    pub reach: f32,
    pub on_daw: bool,
    /// Feet and height as fractions of the DAW window.
    pub x: f32,
    pub y: f32,
    pub tall: f32,
    pub format: usize,
    pub panel: bool,
    /// Empty means the project's own name.
    pub title: String,
    pub by: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { stage: 1, look: Look::default(), genres: 0, seed: 7, drive: 0.0, reach: 1.0, on_daw: false, x: 0.72, y: 0.94, tall: 0.62, format: 0, panel: true, title: String::new(), by: String::new() }
    }
}

pub struct Param { pub name: &'static str, pub steps: i32 }
const fn p(name: &'static str, steps: i32) -> Param { Param { name, steps } }

/// Everything the host can automate. The order is part of saved projects: only ever append.
pub const PARAMS: [Param; 25] = [
    p("Outfit", 4), p("Colour", 5), p("Waves", 0), p("Echo", 0), p("Crew", 2), p("Energy", 0), p("Reach", 0), p("Routine", 127),
    p("Stage", 2), p("On FL Studio", 1), p("Position X", 0), p("Position Y", 0), p("Height", 0), p("Outfit change on drop", 1), p("Dust on drop", 1),
    p("Break", 1), p("Pop", 1), p("Lock", 1), p("Waack", 1), p("Hip-hop", 1), p("LA", 1), p("House", 1), p("Krump", 1), p("Jazz", 1), p("Ballet", 1),
];
pub mod id {
    pub const FIT: usize = 0;
    pub const ACCENT: usize = 1;
    pub const WAVES: usize = 2;
    pub const ECHO: usize = 3;
    pub const CREW: usize = 4;
    pub const ENERGY: usize = 5;
    pub const REACH: usize = 6;
    pub const ROUTINE: usize = 7;
    pub const STAGE: usize = 8;
    pub const ON_DAW: usize = 9;
    pub const X: usize = 10;
    pub const Y: usize = 11;
    pub const TALL: usize = 12;
    pub const SWITCH: usize = 13;
    pub const DUST: usize = 14;
    pub const STYLES: usize = 15;
}

const TALL: (f32, f32) = (0.15, 1.10);

impl Settings {
    /// 0..1, the way hosts want it.
    pub fn get(&self, i: usize) -> f64 {
        let b = |x: bool| x as u8 as f64;
        let step = |v: usize| v as f64 / PARAMS[i].steps as f64;
        match i {
            id::FIT => step(self.look.fit),
            id::ACCENT => step(self.look.accent),
            id::WAVES => self.look.waves as f64,
            id::ECHO => self.look.echo as f64,
            id::CREW => step(CREWS.iter().position(|c| *c == self.look.crew).unwrap_or(0)),
            id::ENERGY => (self.drive * 0.5 + 0.5) as f64,
            id::REACH => ((self.reach - 0.6) / 0.8) as f64,
            id::ROUTINE => step(self.seed as usize),
            id::STAGE => step(self.stage),
            id::ON_DAW => b(self.on_daw),
            id::X => self.x as f64,
            id::Y => self.y as f64,
            id::TALL => ((self.tall - TALL.0) / (TALL.1 - TALL.0)) as f64,
            id::SWITCH => b(self.look.switch_on_drop),
            id::DUST => b(self.look.burst),
            _ => b(self.styles() >> (i - id::STYLES) & 1 == 1),
        }
    }
    pub fn set(&mut self, i: usize, v: f64) {
        let v = v.clamp(0.0, 1.0);
        let on = v >= 0.5;
        let step = |i: usize| ((v * PARAMS[i].steps as f64).round() as usize).min(PARAMS[i].steps as usize);
        match i {
            id::FIT => self.look.fit = step(i),
            id::ACCENT => self.look.accent = step(i),
            id::WAVES => self.look.waves = v as f32,
            id::ECHO => self.look.echo = v as f32,
            id::CREW => self.look.crew = CREWS[step(i)],
            id::ENERGY => self.drive = (v * 2.0 - 1.0) as f32,
            id::REACH => self.reach = 0.6 + 0.8 * v as f32,
            id::ROUTINE => self.seed = step(i) as u32,
            id::STAGE => self.stage = step(i),
            id::ON_DAW => self.on_daw = on,
            id::X => self.x = v as f32,
            id::Y => self.y = v as f32,
            id::TALL => self.tall = TALL.0 + (TALL.1 - TALL.0) * v as f32,
            id::SWITCH => self.look.switch_on_drop = on,
            id::DUST => self.look.burst = on,
            _ if i < PARAMS.len() => {
                let bit = 1u16 << (i - id::STYLES);
                let s = self.styles();
                self.genres = if on { s | bit } else { s & !bit };
                if self.genres == ALL { self.genres = 0 }
            }
            _ => {}
        }
    }
    /// Which styles are in play; none chosen means all of them.
    pub fn styles(&self) -> u16 { if self.genres & ALL == 0 { ALL } else { self.genres } }

    pub fn show_value(&self, i: usize) -> String {
        let pct = |v: f32| format!("{:.0}", v * 100.0);
        match i {
            id::FIT => FITS[self.look.fit].into(),
            id::ACCENT => ACCENTS[self.look.accent].0.into(),
            id::CREW => self.look.crew.to_string(),
            id::ENERGY => format!("{:+.0}", self.drive * 100.0),
            id::REACH => pct(self.reach),
            id::ROUTINE => self.seed.to_string(),
            id::STAGE => STAGES[self.stage].into(),
            _ if PARAMS[i].steps == 1 => (if self.get(i) > 0.5 { "On" } else { "Off" }).into(),
            _ => pct(self.get(i) as f32),
        }
    }

    pub fn save(&self) -> String {
        let l = &self.look;
        let clean = |s: &str| s.replace(['\n', '\r'], " ");
        format!("onda 1\nstage={}\nfit={}\naccent={}\nwaves={}\necho={}\ncrew={}\nswitch={}\nburst={}\ngenres={}\nseed={}\ndrive={}\nreach={}\non_daw={}\nx={}\ny={}\ntall={}\nformat={}\npanel={}\ntitle={}\nby={}\n",
            self.stage, l.fit, l.accent, l.waves, l.echo, l.crew, l.switch_on_drop, l.burst, self.genres, self.seed, self.drive, self.reach, self.on_daw, self.x, self.y, self.tall, self.format, self.panel, clean(&self.title), clean(&self.by))
    }
    /// Unknown or damaged lines are skipped, so old and new versions can read each other.
    pub fn load(text: &str) -> Option<Settings> {
        let mut lines = text.lines();
        if !lines.next()?.starts_with("onda ") { return None }
        let mut s = Settings::default();
        fn put<T: std::str::FromStr>(to: &mut T, v: &str) { if let Ok(v) = v.parse() { *to = v } }
        for (k, v) in lines.filter_map(|l| l.split_once('=')) {
            match k {
                "stage" => put(&mut s.stage, v),
                "fit" => put(&mut s.look.fit, v),
                "accent" => put(&mut s.look.accent, v),
                "waves" => put(&mut s.look.waves, v),
                "echo" => put(&mut s.look.echo, v),
                "crew" => put(&mut s.look.crew, v),
                "switch" => put(&mut s.look.switch_on_drop, v),
                "burst" => put(&mut s.look.burst, v),
                "genres" => put(&mut s.genres, v),
                "seed" => put(&mut s.seed, v),
                "drive" => put(&mut s.drive, v),
                "reach" => put(&mut s.reach, v),
                "on_daw" => put(&mut s.on_daw, v),
                "x" => put(&mut s.x, v),
                "y" => put(&mut s.y, v),
                "tall" => put(&mut s.tall, v),
                "format" => put(&mut s.format, v),
                "panel" => put(&mut s.panel, v),
                "title" => s.title = v.chars().take(80).collect(),
                "by" => s.by = v.chars().take(60).collect(),
                _ => {}
            }
        }
        let fin = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        s.stage = s.stage.min(2);
        s.format = s.format.min(2);
        s.look.fit = s.look.fit.min(FITS.len() - 1);
        s.look.accent = s.look.accent.min(ACCENTS.len() - 1);
        if !CREWS.contains(&s.look.crew) { s.look.crew = 1 }
        s.look.waves = fin(s.look.waves, 0.0, 1.0, 0.6);
        s.look.echo = fin(s.look.echo, 0.0, 1.0, 0.0);
        s.drive = fin(s.drive, -1.0, 1.0, 0.0);
        s.reach = fin(s.reach, 0.6, 1.4, 1.0);
        s.x = fin(s.x, 0.0, 1.0, 0.72);
        s.y = fin(s.y, 0.0, 1.0, 0.94);
        s.tall = fin(s.tall, TALL.0, TALL.1, 0.62);
        s.genres &= ALL;
        Some(s)
    }
    pub fn set_kind(&self) -> Set { [Set::Desk, Set::Studio, Set::Cinema][self.stage] }
}
const ALL: u16 = (1 << GENRES.len()) - 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tape { Idle, Armed, Rolling(f32), Saving }

/// What the outside world tells the console each frame.
pub struct Status<'a> {
    pub tape: Tape,
    pub project: &'a str,
    /// The step she is dancing, e.g. (6, 3) for the third House move.
    pub step: Option<(usize, usize)>,
    pub daw_seen: bool,
    pub note: &'a str,
    /// Set when `note` is a finished film that can be shown in its folder.
    pub note_opens: bool,
    pub time: f32,
    pub can_stand: bool,
    pub can_record: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Input { Move(f32, f32), Down(f32, f32), Up, Leave, Wheel(f32), Char(char), Back, Enter, Escape }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// Automation gesture on a parameter.
    Grab(usize),
    Set(usize),
    Release(usize),
    /// Something that is saved but not automatable.
    Edited,
    Record,
    OpenFilm,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hot { Fit(usize), Accent(usize), Slide(usize), Crew(usize), Style(usize), Routine, Drop(usize), Stand, Record, Format(usize), Stage(usize), Title, By, Panel, Note, Her }

type Rect = [f32; 4]; // x, y, w, h
type Col = [f32; 4];

const PAPER: Col = [0.832, 0.838, 0.848, 1.0];
const INK: Col = [0.075, 0.075, 0.085, 1.0];
fn a(c: Col, a: f32) -> Col { [c[0], c[1], c[2], c[3] * a] }

pub struct Console {
    pub atlas: Atlas,
    pub scale: f32,
    pub quads: Vec<UiQuad>,
    /// Where the picture goes, in pixels.
    pub stage: Rect,
    hot: Vec<(Rect, Hot)>,
    mouse: (f32, f32),
    held: Option<(Hot, (f32, f32), f64, f64)>,
    typing: Option<Hot>,
    awake: f32,
    title_at: Option<[Rect; 2]>,
}

impl Default for Console { fn default() -> Self { Self::new() } }

impl Console {
    pub fn new() -> Console {
        Console { atlas: Atlas::new(), scale: 1.0, quads: vec![], stage: [0.0; 4], hot: vec![], mouse: (-1.0, -1.0), held: None, typing: None, awake: 0.0, title_at: None }
    }

    /// Splits a `w` x `h` window. The stage keeps the shape of the film except in wide.
    pub fn place(&mut self, w: f32, h: f32, s: &Settings) {
        let k = self.scale;
        let (x, y, aw, ah) = if s.panel { (0.0, HEAD * k, w, (h - (HEAD + FOOT) * k).max(16.0)) } else { (0.0, 0.0, w, h) };
        let asp = FORMATS[s.format].1;
        self.stage = if s.format == 0 { [x, y, aw, ah] } else {
            let sw = (ah * asp).min(aw).floor();
            let sh = (sw / asp).min(ah).floor();
            [(x + (aw - sw) * 0.5).floor(), (y + (ah - sh) * 0.5).floor(), sw, sh]
        };
    }

    /// Tells the console where the wall lettering ended up, so it can be clicked.
    pub fn wall(&mut self, f: Option<(&Frame, [[f32; 4]; 2])>) {
        let st = self.stage;
        self.title_at = f.map(|(f, spots)| spots.map(|s| {
            let m = Mat4::from_cols_array_2d(&f.view_proj);
            let at = |u: f32, v: f32| {
                let p = m.project_point3(Vec3::new(f.wall[0] + (u * 2.0 - 1.0) * f.wall[3], f.wall[1] - (v * 2.0 - 1.0) * f.wall2[0], f.wall[2]));
                (st[0] + (p.x * 0.5 + 0.5) * st[2], st[1] + (0.5 - p.y * 0.5) * st[3])
            };
            let (p, q) = (at(s[0], s[1]), at(s[2], s[3]));
            [p.0, p.1, q.0 - p.0, q.1 - p.1]
        }));
    }

    pub fn carrying(&self) -> bool { matches!(self.held, Some((Hot::Her, ..))) }
    pub fn typing_title(&self) -> Option<bool> { self.typing.map(|t| t == Hot::Title) }

    fn over(&self, x: f32, y: f32) -> Option<Hot> {
        self.hot.iter().rev().find(|(r, _)| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]).map(|h| h.1)
    }
    pub fn pointing(&self) -> bool { self.over(self.mouse.0, self.mouse.1).is_some() }

    pub fn input(&mut self, e: Input, s: &mut Settings, spot: Option<Rect>) -> Vec<Act> {
        let mut out = vec![];
        let mut tap = |i: usize, v: f64, s: &mut Settings| {
            s.set(i, v);
            out.extend([Act::Grab(i), Act::Set(i), Act::Release(i)]);
        };
        match e {
            Input::Move(x, y) => {
                self.mouse = (x, y);
                self.awake = 2.0;
                if let Some((h, from, v0, v1)) = self.held {
                    match h {
                        Hot::Slide(i) => {
                            s.set(i, v0 + ((x - from.0) / (SLIDE * self.scale)) as f64);
                            out.push(Act::Set(i));
                        }
                        Hot::Her => if let Some(w) = spot {
                            s.set(id::X, v0 + ((x - from.0) / w[2]) as f64);
                            s.set(id::Y, v1 + ((y - from.1) / w[3]) as f64);
                            out.extend([Act::Set(id::X), Act::Set(id::Y)]);
                        },
                        _ => {}
                    }
                }
            }
            Input::Leave => self.mouse = (-1.0, -1.0),
            Input::Down(x, y) => {
                self.mouse = (x, y);
                let h = self.over(x, y);
                if h.is_none_or(|h| Some(h) != self.typing) { self.typing = None }
                match h {
                    Some(Hot::Fit(i)) => tap(id::FIT, i as f64 / (FITS.len() - 1) as f64, s),
                    Some(Hot::Accent(i)) => tap(id::ACCENT, i as f64 / (ACCENTS.len() - 1) as f64, s),
                    Some(Hot::Crew(i)) => tap(id::CREW, i as f64 / 2.0, s),
                    Some(Hot::Stage(i)) => tap(id::STAGE, i as f64 / 2.0, s),
                    Some(Hot::Routine) => tap(id::ROUTINE, ((s.seed * 53 + 31) % 128) as f64 / 127.0, s),
                    Some(Hot::Drop(i)) => tap(id::SWITCH + i, 1.0 - s.get(id::SWITCH + i), s),
                    Some(Hot::Stand) => tap(id::ON_DAW, 1.0 - s.get(id::ON_DAW), s),
                    Some(Hot::Style(g)) => {
                        // from "everything", the first click picks one; after that they add up
                        let was = s.styles();
                        let want = if was == ALL { 1 << g } else { was ^ 1 << g };
                        s.genres = if want == ALL { 0 } else { want };
                        let now = s.styles();
                        for i in (0..GENRES.len()).filter(|i| (was ^ now) >> i & 1 == 1) {
                            out.extend([Act::Grab(id::STYLES + i), Act::Set(id::STYLES + i), Act::Release(id::STYLES + i)]);
                        }
                    }
                    Some(h @ Hot::Slide(i)) => {
                        // clicking the bars jumps there, then drags
                        let r = self.hot.iter().rev().find(|k| k.1 == h).unwrap().0;
                        let u = (x - r[0] - BARS_AT * self.scale) / (SLIDE * self.scale);
                        out.push(Act::Grab(i));
                        if (-0.02..=1.04).contains(&u) { s.set(i, u as f64); out.push(Act::Set(i)) }
                        self.held = Some((h, (x, y), s.get(i), 0.0));
                    }
                    Some(Hot::Her) => {
                        out.extend([Act::Grab(id::X), Act::Grab(id::Y)]);
                        self.held = Some((Hot::Her, (x, y), s.get(id::X), s.get(id::Y)));
                    }
                    Some(Hot::Format(i)) => { s.format = i; out.push(Act::Edited) }
                    Some(Hot::Panel) => { s.panel = !s.panel; out.push(Act::Edited) }
                    Some(h @ (Hot::Title | Hot::By)) => self.typing = Some(h),
                    Some(Hot::Record) => out.push(Act::Record),
                    Some(Hot::Note) => out.push(Act::OpenFilm),
                    None => {}
                }
            }
            Input::Up => if let Some((h, ..)) = self.held.take() {
                match h {
                    Hot::Slide(i) => out.push(Act::Release(i)),
                    _ => out.extend([Act::Release(id::X), Act::Release(id::Y)]),
                }
            },
            Input::Wheel(n) => match self.over(self.mouse.0, self.mouse.1) {
                Some(Hot::Slide(i)) => tap(i, s.get(i) + n as f64 * 0.04, s),
                Some(Hot::Her) => tap(id::TALL, s.get(id::TALL) + n as f64 * 0.03, s),
                _ => {}
            },
            Input::Char(c) => if let Some(t) = self.typing {
                let (to, max) = if t == Hot::Title { (&mut s.title, 40) } else { (&mut s.by, 40) };
                if !c.is_control() && to.chars().count() < max { to.push(c); out.push(Act::Edited) }
            },
            Input::Back => if let Some(t) = self.typing {
                (if t == Hot::Title { &mut s.title } else { &mut s.by }).pop();
                out.push(Act::Edited);
            },
            Input::Enter | Input::Escape => self.typing = None,
        }
        out
    }

    fn rect(&mut self, r: Rect, c: Col, round: f32, stroke: f32) {
        self.quads.push(UiQuad { rect: r, uv: [0.0; 4], col: c, shape: [0.0, round, stroke, 0.0] });
    }
    #[allow(clippy::too_many_arguments)]
    fn say(&mut self, t: &Type, f: Face, px: f32, x: f32, y: f32, c: Col, s: &str) -> f32 {
        let k = self.scale;
        self.atlas.text(t, &mut self.quads, f, px * k, 0.0, x, y, c, s)
    }
    /// A word that can be clicked; returns where the next one starts.
    #[allow(clippy::too_many_arguments)]
    fn word(&mut self, t: &Type, px: f32, x: f32, y: f32, s: &str, on: bool, h: Hot, ink: Col) -> f32 {
        let k = self.scale;
        let hover = self.over(self.mouse.0, self.mouse.1) == Some(h);
        let w = self.say(t, Face::Text, px, x, y, a(ink, if on { 1.0 } else if hover { 0.72 } else { 0.40 }), s);
        self.hot.push(([x - 5.0 * k, y - px * k * 1.25, w + 10.0 * k, px * k * 1.8], h));
        x + w
    }

    /// Lays everything out for a `w` x `h` window. Call `place` first.
    pub fn draw(&mut self, t: &Type, s: &Settings, st: &Status, dt: f32, w: f32, h: f32, her: Option<Rect>) {
        let k = self.scale;
        self.awake -= dt;
        self.quads.clear();
        let old = std::mem::take(&mut self.hot);
        self.hot = old; // hover is judged against last frame's layout
        let hover = self.over(self.mouse.0, self.mouse.1);
        let mut hot = std::mem::take(&mut self.hot);
        hot.clear();
        let accent = ACCENTS[s.look.accent].1.map(encode);
        let accent = [accent[0], accent[1], accent[2], 1.0];

        // what can be done on the picture itself
        if s.stage == 0 { if let Some(r) = her { hot.push((r, Hot::Her)) } }
        let mut hint = "";
        if let (1, Some(spots)) = (s.stage, self.title_at) {
            for (r, h, text) in [(spots[0], Hot::Title, "Click to change the title"), (spots[1], Hot::By, "Click to add your name")] {
                hot.push((r, h));
                if self.typing == Some(h) || (hover == Some(h) && self.typing.is_none()) {
                    let pad = 7.0 * k;
                    self.rect([r[0] - pad, r[1] - pad, r[2] + pad * 2.0, r[3] + pad * 2.0], a(INK, if self.typing.is_some() { 0.9 } else { 0.35 }), 2.0 * k, 1.5 * k);
                    if self.typing.is_none() { hint = text } else { hint = "Type, then press Enter" }
                }
            }
        }
        if s.stage == 0 && hover == Some(Hot::Her) { hint = "Drag to move her, scroll to resize" }
        let stage = self.stage;
        if s.stage != 1 && !st.daw_seen {
            let m = "Waiting for a picture of the FL Studio window";
            let tw = t.width(Face::Text, 14.0 * k, 0.0, m);
            self.say(t, Face::Text, 14.0, stage[0] + (stage[2] - tw) * 0.5, stage[1] + stage[3] * 0.5, [0.9, 0.9, 0.92, 0.8], m);
        }

        let (y0, y1) = if s.panel { (HEAD * k, h - FOOT * k) } else { (0.0, h) };
        self.hot = hot;
        if stage[2] < w - 1.0 || stage[3] < y1 - y0 - 1.0 {
            self.rect([0.0, y0, stage[0], y1 - y0], PAPER, 0.0, 0.0);
            self.rect([stage[0] + stage[2], y0, w - stage[0] - stage[2], y1 - y0], PAPER, 0.0, 0.0);
            self.rect([stage[0], y0, stage[2], stage[1] - y0], PAPER, 0.0, 0.0);
            self.rect([stage[0], stage[1] + stage[3], stage[2], y1 - stage[1] - stage[3]], PAPER, 0.0, 0.0);
        }
        if !s.panel {
            if self.awake > 0.0 {
                let fade = (self.awake * 2.0).min(1.0);
                let m = "Controls";
                let tw = t.width(Face::Text, 13.0 * k, 0.0, m);
                let r = [w - tw - 40.0 * k, 14.0 * k, tw + 26.0 * k, 30.0 * k];
                self.rect(r, a(PAPER, 0.94 * fade), 3.0 * k, 0.0);
                self.say(t, Face::Text, 13.0, r[0] + 13.0 * k, r[1] + 20.0 * k, a(INK, fade), m);
                self.hot.push((r, Hot::Panel));
            }
            return;
        }

        self.rect([0.0, 0.0, w, HEAD * k], PAPER, 0.0, 0.0);
        let top = h - FOOT * k;
        self.rect([0.0, top, w, FOOT * k], PAPER, 0.0, 0.0);

        // header
        let base = 26.5 * k;
        let mut x = 22.0 * k;
        x += self.say(t, Face::Wall, 17.0, x, base + 0.8 * k, INK, "ONDA") + 34.0 * k;
        for (i, n) in STAGES.iter().enumerate() { x = self.word(t, 14.0, x, base, n, s.stage == i, Hot::Stage(i), INK) + 20.0 * k }
        if !hint.is_empty() { self.say(t, Face::Label, 12.5, x + 14.0 * k, base, a(INK, 0.62), hint); }
        else if let Some((g, n)) = st.step { self.say(t, Face::Label, 12.5, x + 14.0 * k, base, a(INK, 0.45), &format!("{} {}", GENRES[g], n)); }
        let mut x = w - 22.0 * k - t.width(Face::Text, 13.0 * k, 0.0, "Hide controls");
        self.word(t, 13.0, x, base, "Hide controls", false, Hot::Panel, INK);
        x -= 26.0 * k;
        for (i, f) in FORMATS.iter().enumerate().rev() {
            x -= t.width(Face::Text, 13.0 * k, 0.0, f.0);
            self.word(t, 13.0, x, base, f.0, s.format == i, Hot::Format(i), INK);
            x -= 16.0 * k;
        }

        // columns share whatever width is left over
        let spare = ((w / k - MIN_SIZE.0) / 4.0).clamp(0.0, 46.0) * k;
        let y = top + 20.0 * k;
        let foot = top + 148.0 * k;
        let mut x = 22.0 * k;

        // wardrobe: she is live in every outfit
        let (pw, ph, gap) = (68.0 * k, 92.0 * k, 6.0 * k);
        for (i, n) in FITS.iter().enumerate() {
            let px = (x + i as f32 * (pw + gap)).round();
            let r = [px, y.round(), pw.round(), ph.round()];
            let on = s.look.fit == i;
            let u = i as f32 / FITS.len() as f32;
            self.quads.push(UiQuad { rect: r, uv: [u, 0.0, u + 1.0 / FITS.len() as f32, 1.0], col: [1.0; 4], shape: [3.0, 3.0 * k, 0.0, 0.0] });
            if on || hover == Some(Hot::Fit(i)) {
                let o = 3.0 * k;
                self.rect([r[0] - o, r[1] - o, r[2] + o * 2.0, r[3] + o * 2.0], a(INK, if on { 1.0 } else { 0.35 }), 5.0 * k, 1.6 * k);
            }
            self.say(t, Face::Label, 12.5, px, foot - 14.0 * k, a(INK, if on { 1.0 } else { 0.55 }), n);
            self.hot.push(([r[0], r[1], r[2] + gap, ph + 24.0 * k], Hot::Fit(i)));
        }
        x += 5.0 * (pw + gap) + 16.0 * k + spare;

        // colour
        for (i, (n, c)) in ACCENTS.iter().enumerate() {
            let (cx, cy) = (x + (i % 2) as f32 * 30.0 * k, y + (i / 2) as f32 * 35.0 * k);
            let e = c.map(encode);
            self.rect([cx, cy, 21.0 * k, 21.0 * k], [e[0], e[1], e[2], 1.0], 10.5 * k, 0.0);
            let on = s.look.accent == i;
            if on || hover == Some(Hot::Accent(i)) { self.rect([cx - 4.0 * k, cy - 4.0 * k, 29.0 * k, 29.0 * k], a(INK, if on { 1.0 } else { 0.35 }), 14.5 * k, 1.6 * k) }
            if on { self.say(t, Face::Label, 12.5, x, foot - 14.0 * k, INK, n); }
            self.hot.push(([cx - 5.0 * k, cy - 6.0 * k, 31.0 * k, 34.0 * k], Hot::Accent(i)));
        }
        x += 78.0 * k + spare;

        // each slider draws the thing it changes
        for (row, (i, n)) in [(id::WAVES, "Waves"), (id::ECHO, "Echo"), (id::ENERGY, "Energy"), (id::REACH, "Reach")].into_iter().enumerate() {
            let cy = y + (13.0 + row as f32 * 30.0) * k;
            let hv = matches!(self.held, Some((Hot::Slide(j), ..)) if j == i) || (self.held.is_none() && hover == Some(Hot::Slide(i)));
            self.say(t, Face::Label, 13.0, x, cy + 4.5 * k, a(INK, if hv { 1.0 } else { 0.80 }), n);
            let v = s.get(i) as f32;
            let n = (SLIDE / 3.0) as usize;
            for b in 0..n {
                let u = b as f32 / (n - 1) as f32;
                let tall = match i {
                    id::WAVES => 3.0 + 15.0 * v.max(0.12) * (b as f32 * 0.46 - st.time * 5.0).sin().abs() * (0.35 + 0.65 * u),
                    id::ECHO => 3.0 + 15.0 * (-((b % 10) as f32) * (0.55 - 0.42 * v)).exp(),
                    id::ENERGY => 3.0 + 14.0 * u * u,
                    _ => 3.0 + 13.0 * (0.25 + 0.75 * v) * (1.0 - (u * 2.0 - 1.0).powi(2)),
                };
                let c = if u <= v + 1e-3 { if hv { accent } else { INK } } else { a(INK, 0.20) };
                self.rect([(x + (BARS_AT + b as f32 * 3.0) * k).round(), cy - tall * k * 0.5, (1.8 * k).max(1.0), tall * k], c, 0.0, 0.0);
            }
            self.say(t, Face::Label, 12.5, x + (BARS_AT + SLIDE + 10.0) * k, cy + 4.5 * k, a(INK, if hv { 1.0 } else { 0.55 }), &s.show_value(i));
            self.hot.push(([x, cy - 15.0 * k, (BARS_AT + SLIDE + 38.0) * k, 30.0 * k], Hot::Slide(i)));
        }
        x += (BARS_AT + SLIDE + 60.0) * k + spare;

        // what she dances
        let styles = s.styles();
        for row in 0..2 {
            let mut sx = x;
            for g in row * 5..row * 5 + 5 { sx = self.word(t, 13.0, sx, y + (17.5 + row as f32 * 30.0) * k, GENRES[g], styles >> g & 1 == 1, Hot::Style(g), INK) + 13.0 * k }
        }
        let ry = y + 77.5 * k;
        let mut sx = x + self.say(t, Face::Label, 13.0, x, ry, a(INK, 0.80), "Crew") + 12.0 * k;
        for (i, c) in CREWS.iter().enumerate() { sx = self.word(t, 13.0, sx, ry, &c.to_string(), s.look.crew == *c, Hot::Crew(i), INK) + 13.0 * k }
        self.word(t, 13.0, sx + 11.0 * k, ry, "New routine", hover == Some(Hot::Routine), Hot::Routine, a(INK, 1.0));
        let ry = y + 107.5 * k;
        let mut sx = x + self.say(t, Face::Label, 13.0, x, ry, a(INK, 0.80), "On the drop") + 12.0 * k;
        sx = self.word(t, 13.0, sx, ry, "New outfit", s.look.switch_on_drop, Hot::Drop(0), INK) + 13.0 * k;
        self.word(t, 13.0, sx, ry, "Dust", s.look.burst, Hot::Drop(1), INK);

        // the two things this is for
        let bw = 172.0 * k;
        let x = w - 22.0 * k - bw;
        let (bh, r2) = (42.0 * k, 3.0 * k);
        let label = |c: &mut Console, r: Rect, col: Col, m: &str, lead: f32| {
            let tw = t.width(Face::Text, 14.0 * k, 0.0, m) + lead;
            c.say(t, Face::Text, 14.0, r[0] + (r[2] - tw) * 0.5 + lead, r[1] + bh * 0.5 + 4.9 * k, col, m);
            r[0] + (r[2] - tw) * 0.5
        };
        let r = [x, y, bw, bh];
        let hv = hover == Some(Hot::Stand);
        let dim = if st.can_stand { 1.0 } else { 0.35 };
        if s.on_daw {
            self.rect(r, accent, r2, 0.0);
            let light = accent[0] * 0.3 + accent[1] * 0.6 + accent[2] * 0.1 > 0.62;
            label(self, r, if light { INK } else { [1.0; 4] }, if hv { "Bring her back" } else { "She is on FL Studio" }, 0.0);
        } else {
            self.rect(r, a(INK, dim * if hv { 0.86 } else { 1.0 }), r2, 0.0);
            label(self, r, PAPER, "Stand on FL Studio", 0.0);
        }
        if st.can_stand { self.hot.push((r, Hot::Stand)) }
        let r = [x, y + bh + 8.0 * k, bw, bh];
        let hv = hover == Some(Hot::Record);
        let red = [0.86, 0.09, 0.07, 1.0];
        let (m, lead) = match st.tape {
            Tape::Idle => ("Record".to_string(), 18.0 * k),
            Tape::Armed => ("Press play to start".to_string(), 0.0),
            Tape::Rolling(t) => (format!("Stop  {}:{:02}", t as u32 / 60, t as u32 % 60), 18.0 * k),
            Tape::Saving => ("Saving".to_string(), 0.0),
        };
        let dim = if st.can_record { 1.0 } else { 0.35 };
        let on = matches!(st.tape, Tape::Rolling(_));
        if on { self.rect(r, INK, r2, 0.0) } else { self.rect(r, a(INK, dim * if hv { 1.0 } else { 0.55 }), r2, 1.5 * k) }
        let lx = label(self, r, a(if on { PAPER } else { INK }, dim), &m, lead);
        if lead > 0.0 {
            let d = 10.0 * k;
            let round = if on { 1.5 * k } else { d * 0.5 };
            self.rect([lx, r[1] + (bh - d) * 0.5, d, d], a(red, dim), round, 0.0);
        }
        if st.can_record { self.hot.push((r, Hot::Record)) }
        if !st.note.is_empty() {
            let mut m = st.note.to_string();
            while t.width(Face::Label, 12.5 * k, 0.0, &m) > bw && m.chars().count() > 4 { m = m.chars().take(m.trim_end_matches('…').chars().count() - 1).collect::<String>() + "…" }
            let hv = hover == Some(Hot::Note);
            let tw = self.say(t, Face::Label, 12.5, x, foot - 14.0 * k, a(INK, if hv { 1.0 } else { 0.62 }), &m);
            if st.note_opens {
                self.rect([x, foot - 10.0 * k, tw, 1.0], a(INK, if hv { 1.0 } else { 0.4 }), 0.0, 0.0);
                self.hot.push(([x, foot - 28.0 * k, tw, 24.0 * k], Hot::Note));
            }
        }
    }
}

const SLIDE: f32 = 114.0;
const BARS_AT: f32 = 64.0;

fn encode(c: f32) -> f32 { if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let mut s = Settings { title: "Dawn = 2 ñ".into(), by: "K. Mori".into(), seed: 99, stage: 2, genres: 0b101, on_daw: true, ..Default::default() };
        s.look.crew = 3;
        assert_eq!(Settings::load(&s.save()), Some(s));
        assert_eq!(Settings::load("garbage"), None);
        let odd = Settings::load("onda 9\nfit=200\nwaves=NaN\ncrew=4\nnew=1\nx=abc\n").unwrap();
        assert_eq!((odd.look.fit, odd.look.waves, odd.look.crew, odd.x), (4, 0.6, 1, 0.72));
    }

    #[test]
    fn every_parameter_round_trips() {
        for i in 0..PARAMS.len() {
            for v in [0.0, 1.0] {
                let mut s = Settings::default();
                s.set(i, v);
                if i < id::STYLES { assert!((s.get(i) - v).abs() < 1e-5, "{} {v} -> {}", PARAMS[i].name, s.get(i)) }
            }
        }
    }

    #[test]
    fn clicking_does_what_it_says() {
        let (mut c, t, mut s) = (Console::new(), Type::new(), Settings::default());
        let st = Status { tape: Tape::Idle, project: "", step: None, daw_seen: true, note: "", note_opens: false, time: 0.0, can_stand: true, can_record: true };
        let (w, h) = SIZE;
        let find = |c: &Console, want: Hot| { let r = c.hot.iter().find(|x| x.1 == want).unwrap_or_else(|| panic!("{want:?} missing")).0; (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5) };
        macro_rules! click { ($h:expr) => {{
            c.place(w, h, &s);
            c.draw(&t, &s, &st, 0.016, w, h, None);
            let (x, y) = find(&c, $h);
            let a = c.input(Input::Down(x, y), &mut s, None);
            c.input(Input::Up, &mut s, None);
            a
        }} }
        click!(Hot::Fit(3));
        assert_eq!(s.look.fit, 3);
        click!(Hot::Style(6));
        assert_eq!(s.genres, 1 << 6);
        click!(Hot::Style(1));
        assert_eq!(s.genres, 1 << 6 | 1 << 1);
        click!(Hot::Style(1));
        click!(Hot::Style(6));
        assert_eq!(s.genres, 0, "none left means all");
        assert_eq!(click!(Hot::Stand), [Act::Grab(id::ON_DAW), Act::Set(id::ON_DAW), Act::Release(id::ON_DAW)]);
        assert!(s.on_daw);
        assert_eq!(click!(Hot::Record), [Act::Record]);
        click!(Hot::Panel);
        assert!(!s.panel);
        // nothing overlaps or leaves the window at the smallest size
        s.panel = true;
        let (w, h) = MIN_SIZE;
        c.place(w, h, &s);
        c.draw(&t, &s, &st, 0.016, w, h, None);
        for (i, (r, a)) in c.hot.iter().enumerate() {
            assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= w && r[1] + r[3] <= h, "{a:?} leaves the window: {r:?}");
            for (q, b) in &c.hot[i + 1..] {
                let (ox, oy) = ((r[0] + r[2]).min(q[0] + q[2]) - r[0].max(q[0]), (r[1] + r[3]).min(q[1] + q[3]) - r[1].max(q[1]));
                assert!(ox <= 4.5 || oy <= 4.5, "{a:?} and {b:?} overlap by {ox} x {oy}");
            }
        }
    }
}

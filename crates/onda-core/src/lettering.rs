//! Type: the wall lettering and the interface glyph atlas.
use fontdue::{Font, FontSettings};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face { Wall, Text, Label }

/// Finds a system font for characters Archivo does not have (Cyrillic, Japanese, ...).
pub type Finder = fn(char) -> Option<(Vec<u8>, u32)>;

pub struct Type { faces: [Font; 3], extra: Mutex<Vec<&'static Font>>, missing: Mutex<HashSet<char>>, finder: Option<Finder> }

impl Default for Type { fn default() -> Self { Self::new() } }

impl Type {
    pub fn new() -> Type {
        let f = |b: &[u8]| Font::from_bytes(b, FontSettings { scale: 60.0, ..Default::default() }).expect("bundled font");
        Type { faces: [
            f(include_bytes!("../../../assets/archivo-wall.ttf")),
            f(include_bytes!("../../../assets/archivo-text.ttf")),
            f(include_bytes!("../../../assets/archivo-label.ttf")),
        ], extra: Mutex::new(vec![]), missing: Mutex::new(HashSet::new()), finder: None }
    }
    pub fn with_finder(finder: Finder) -> Type { Type { finder: Some(finder), ..Type::new() } }

    /// Archivo when it has the character, otherwise a system font that does.
    pub fn face(&self, f: Face, c: char) -> &Font {
        let own = &self.faces[f as usize];
        if c <= ' ' || own.lookup_glyph_index(c) != 0 { return own }
        let mut extra = self.extra.lock().unwrap();
        if let Some(e) = extra.iter().find(|e| e.lookup_glyph_index(c) != 0) { return e }
        let Some(find) = self.finder else { return own };
        if !self.missing.lock().unwrap().insert(c) { return own }
        let Some((data, index)) = find(c) else { return own };
        match Font::from_bytes(data, FontSettings { scale: 60.0, collection_index: index, ..Default::default() }) {
            // kept for the life of the process: at most a handful of fonts, on demand
            Ok(font) => { let font: &'static Font = Box::leak(Box::new(font)); extra.push(font); font }
            Err(_) => own,
        }
    }

    pub fn width(&self, f: Face, px: f32, track: f32, s: &str) -> f32 {
        let mut w = 0.0;
        let mut last = None;
        for c in s.chars() {
            let font = self.face(f, c);
            if let Some(l) = last { w += font.horizontal_kern(l, c, px).unwrap_or(0.0) }
            w += font.metrics(c, px).advance_width + track * px;
            last = Some(c);
        }
        w - track * px
    }

    /// Draws into an 8-bit coverage bitmap. `y` is the baseline.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, out: &mut [u8], w: usize, h: usize, f: Face, px: f32, track: f32, x: f32, y: f32, s: &str) {
        let mut pen = x;
        let mut last = None;
        for c in s.chars() {
            let font = self.face(f, c);
            if let Some(l) = last { pen += font.horizontal_kern(l, c, px).unwrap_or(0.0) }
            last = Some(c);
            let (m, bits) = font.rasterize(c, px);
            let (gx, gy) = ((pen + m.xmin as f32).round() as i64, (y - m.height as f32 - m.ymin as f32).round() as i64);
            for r in 0..m.height as i64 {
                let yy = gy + r;
                if yy < 0 || yy >= h as i64 { continue }
                for q in 0..m.width as i64 {
                    let xx = gx + q;
                    if xx < 0 || xx >= w as i64 { continue }
                    let d = &mut out[yy as usize * w + xx as usize];
                    *d = (*d).max(bits[r as usize * m.width + q as usize]);
                }
            }
            pen += m.advance_width + track * px;
        }
    }

    /// The studio wall: a title as large as the paper allows, with a caption line set under it.
    /// `safe` is the fraction of the wall's width that the camera can see, `room_h` the fraction of
    /// its height the title may take.
    /// Also returns where the title and the left caption sit, as x0, y0, x1, y1 fractions of the wall.
    pub fn wall(&self, w: usize, h: usize, title: &str, left: &str, right: &str, safe: f32, room_h: f32) -> (Vec<u8>, [[f32; 4]; 2]) {
        let mut out = vec![0u8; w * h];
        let title = title.trim().to_uppercase();
        let room = w as f32 * safe;
        let x0 = (w as f32 - room) * 0.5;
        let words: Vec<&str> = title.split_whitespace().collect();
        // break into up to three lines, picking the split that gives the largest type
        let mut best: (f32, Vec<String>) = (0.0, vec![]);
        let n = words.len();
        for mask in 0u32..(1 << n.saturating_sub(1).min(8)) {
            let mut lines = vec![String::new()];
            for (i, wd) in words.iter().enumerate() {
                let l = lines.last_mut().unwrap();
                if !l.is_empty() { l.push(' ') }
                l.push_str(wd);
                if i + 1 < n && mask >> i & 1 == 1 { lines.push(String::new()) }
            }
            if lines.len() > 3 { continue }
            let widest = lines.iter().map(|l| self.width(Face::Wall, 100.0, -0.045, l)).fold(1.0, f32::max);
            let px = (room / widest * 100.0).min(h as f32 * room_h / (lines.len() as f32 * 0.80));
            if px > best.0 { best = (px, lines) }
        }
        let (px, lines) = best;
        let lead = px * 0.80;
        let block = lead * lines.len() as f32;
        let cap = room * 0.0215;
        let mut y = h as f32 * 0.50 - block * 0.5 + px * 0.70;
        for l in &lines {
            self.draw(&mut out, w, h, Face::Wall, px, -0.045, x0, y, l);
            y += lead;
        }
        let y = h as f32 * 0.50 - block * 0.5 - cap * 1.1;
        self.draw(&mut out, w, h, Face::Label, cap, 0.0, x0 + px * 0.045, y, left);
        let rw = self.width(Face::Label, cap, 0.0, right);
        self.draw(&mut out, w, h, Face::Label, cap, 0.0, x0 + room - rw - px * 0.03, y, right);
        let (fw, fh) = (w as f32, h as f32);
        let top = h as f32 * 0.50 - block * 0.5;
        let spots = [[x0 / fw, top / fh, (x0 + room) / fw, (top + block) / fh], [x0 / fw, (y - cap * 1.6) / fh, (x0 + room * 0.45) / fw, (y + cap * 0.9) / fh]];
        (out, spots)
    }
}

#[derive(Clone, Copy)]
struct Glyph { uv: [f32; 4], w: f32, h: f32, x: f32, y: f32, adv: f32 }

/// Glyphs for the interface, rasterised at the exact pixel size on first use.
pub struct Atlas {
    pub size: usize,
    pub bits: Vec<u8>,
    pub dirty: bool,
    map: HashMap<(Face, u32, char), Glyph>,
    at: (usize, usize, usize),
}

impl Default for Atlas { fn default() -> Self { Self::new() } }

impl Atlas {
    pub fn new() -> Atlas { Atlas { size: 1024, bits: vec![0; 1024 * 1024], dirty: true, map: HashMap::new(), at: (1, 1, 0) } }

    fn glyph(&mut self, t: &Type, f: Face, px: u32, c: char) -> Glyph {
        if let Some(g) = self.map.get(&(f, px, c)) { return *g }
        let (m, bits) = t.face(f, c).rasterize(c, px as f32);
        if self.at.0 + m.width + 1 >= self.size { self.at = (1, self.at.1 + self.at.2 + 1, 0) }
        if self.at.1 + m.height + 1 >= self.size {
            self.bits.fill(0);
            self.map.clear();
            self.at = (1, 1, 0);
        }
        let (x, y) = (self.at.0, self.at.1);
        for r in 0..m.height {
            let d = (y + r) * self.size + x;
            self.bits[d..d + m.width].copy_from_slice(&bits[r * m.width..(r + 1) * m.width]);
        }
        self.at = (x + m.width + 1, y, self.at.2.max(m.height));
        self.dirty = true;
        let s = self.size as f32;
        let g = Glyph {
            uv: [x as f32 / s, y as f32 / s, (x + m.width) as f32 / s, (y + m.height) as f32 / s],
            w: m.width as f32, h: m.height as f32, x: m.xmin as f32, y: -(m.height as f32) - m.ymin as f32, adv: m.advance_width,
        };
        self.map.insert((f, px, c), g);
        g
    }

    /// Appends quads for a run of text with its baseline at `y`; returns the advance.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, t: &Type, out: &mut Vec<crate::gpu::UiQuad>, f: Face, px: f32, track: f32, x: f32, y: f32, col: [f32; 4], s: &str) -> f32 {
        let size = px.round().max(6.0) as u32;
        let mut pen = x;
        let mut last = None;
        for c in s.chars() {
            if let Some(l) = last { pen += t.face(f, c).horizontal_kern(l, c, px).unwrap_or(0.0) }
            last = Some(c);
            let g = self.glyph(t, f, size, c);
            if g.w > 0.0 {
                out.push(crate::gpu::UiQuad { rect: [(pen + g.x).round(), (y + g.y).round(), g.w, g.h], uv: g.uv, col, shape: [1.0, 0.0, 0.0, 0.0] });
            }
            pen += g.adv + track * px;
        }
        pen - x
    }
}

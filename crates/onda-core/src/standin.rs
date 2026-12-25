//! A stand-in DAW screen for tests, film and the web page, where no real DAW is running.
//! Its layout is generic on purpose; the plugin itself always uses the real window.
use crate::lettering::{Face, Type};

pub struct StandIn {
    pub w: usize,
    pub h: usize,
    base: Vec<u8>,
    pub px: Vec<u8>,
    k: f32,
    peaks: Vec<f32>,
    ty: Type,
    letters: Vec<u8>,
}

type C = [u8; 3];
const BG: C = [38, 41, 45];
const PANEL: C = [49, 53, 58];
const DARK: C = [27, 29, 32];
const LINE: C = [58, 62, 68];
const TEXT: C = [186, 191, 197];
const DIM: C = [120, 126, 133];
const PAL: [C; 8] = [[226, 138, 92], [120, 176, 128], [98, 150, 190], [206, 178, 96], [186, 110, 128], [136, 128, 190], [92, 172, 172], [170, 172, 176]];

const LANES: [(&str, usize); 11] = [("Bells", 3), ("Pad", 5), ("808", 0), ("Kick", 4), ("Clap", 6), ("Hats", 1), ("Riser", 7), ("Vox chop", 2), ("Pluck", 3), ("Texture", 5), ("Master FX", 7)];

impl StandIn {
    pub fn new(w: usize, h: usize) -> StandIn {
        let mut s = StandIn { w, h, base: vec![255; w * h * 4], px: vec![], k: w as f32 / 1920.0, peaks: vec![0.0; 24], ty: Type::new(), letters: vec![0; w * h] };
        s.paint();
        s.px = s.base.clone();
        s
    }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: C, a: f32) { Self::fill(&mut self.base, self.w, self.h, x * self.k, y * self.k, w * self.k, h * self.k, c, a) }
    #[allow(clippy::too_many_arguments)]
    fn fill(px: &mut [u8], pw: usize, ph: usize, x: f32, y: f32, w: f32, h: f32, c: C, a: f32) {
        let (x0, x1) = (x.round().max(0.0) as usize, ((x + w).round().max(0.0) as usize).min(pw));
        let (y0, y1) = (y.round().max(0.0) as usize, ((y + h).round().max(0.0) as usize).min(ph));
        let a = (a * 256.0) as u32;
        for yy in y0..y1 {
            for p in px[(yy * pw + x0.min(x1)) * 4..(yy * pw + x1) * 4].chunks_exact_mut(4) {
                for i in 0..3 { p[i] = ((p[i] as u32 * (256 - a) + c[i] as u32 * a) >> 8) as u8 }
            }
        }
    }
    fn text(&mut self, x: f32, y: f32, px: f32, c: C, s: &str) {
        self.letters.fill(0);
        let k = self.k;
        self.ty.draw(&mut self.letters, self.w, self.h, Face::Text, px * k, 0.0, x * k, y * k, s);
        let (y0, y1) = ((((y - px * 1.2) * k).max(0.0)) as usize, (((y + px * 0.5) * k) as usize).min(self.h));
        for i in y0 * self.w..y1 * self.w {
            let a = self.letters[i] as u32;
            if a > 0 { for j in 0..3 { let p = &mut self.base[i * 4 + j]; *p = ((*p as u32 * (255 - a) + c[j] as u32 * a) / 255) as u8 } }
        }
    }
    fn paint(&mut self) {
        let mix = |c: C, d: C, t: f32| -> C { [0, 1, 2].map(|i| (c[i] as f32 * (1.0 - t) + d[i] as f32 * t) as u8) };
        self.rect(0.0, 0.0, 1920.0, 1080.0, BG, 1.0);
        self.rect(0.0, 0.0, 1920.0, 74.0, PANEL, 1.0);
        self.rect(0.0, 74.0, 1920.0, 2.0, DARK, 1.0);
        for (i, m) in ["File", "Edit", "Add", "Patterns", "View", "Options", "Tools", "Help"].iter().enumerate() { self.text(18.0 + i as f32 * 74.0, 25.0, 14.0, TEXT, m) }
        self.text(18.0, 57.0, 13.0, DIM, "midnight_v7");
        for i in 0..5 { self.rect(690.0 + i as f32 * 48.0, 16.0, 42.0, 42.0, DARK, 0.8) }
        self.rect(700.0, 28.0, 7.0, 18.0, [232, 148, 84], 1.0); self.rect(711.0, 28.0, 7.0, 18.0, [232, 148, 84], 1.0);
        self.rect(752.0, 30.0, 16.0, 16.0, TEXT, 1.0); self.rect(800.0, 30.0, 16.0, 16.0, [196, 70, 62], 1.0);
        self.rect(950.0, 14.0, 128.0, 46.0, DARK, 1.0); self.text(966.0, 47.0, 27.0, [236, 188, 120], "140.000");
        self.rect(1092.0, 14.0, 190.0, 46.0, DARK, 1.0);
        self.rect(1300.0, 14.0, 260.0, 46.0, DARK, 1.0);
        for i in 0..7 { self.rect(1590.0 + i as f32 * 44.0, 18.0, 36.0, 38.0, mix(PANEL, TEXT, 0.12), 1.0) }
        // browser
        self.rect(0.0, 76.0, 208.0, 1004.0, [44, 47, 52], 1.0);
        for (i, t) in ["Current project", "Drums", "  Kicks", "  Claps", "  Hats", "  Percs", "808s", "Loops", "  Bells", "  Keys", "Vocals", "Samples", "Presets", "Recorded", "Rendered", "Stems", "Impulses", "Templates", "Scores"].iter().enumerate() {
            let y = 108.0 + i as f32 * 27.0;
            if i == 6 { self.rect(0.0, y - 18.0, 208.0, 26.0, [70, 76, 84], 1.0) }
            self.rect(14.0, y - 9.0, 8.0, 8.0, PAL[i % 8], 0.8);
            self.text(32.0, y, 14.0, if t.starts_with(' ') { DIM } else { TEXT }, t.trim());
        }
        // playlist
        let (px, py, lh) = (330.0, 118.0, 57.0);
        self.rect(212.0, 80.0, 1704.0, 640.0, [42, 46, 50], 1.0);
        self.rect(212.0, 80.0, 1704.0, 36.0, PANEL, 1.0);
        self.text(226.0, 104.0, 14.0, TEXT, "Playlist  -  Arrangement");
        for (l, (name, c)) in LANES.iter().enumerate() {
            let y = py + l as f32 * lh;
            if y + lh > 722.0 { break }
            self.rect(px, y, 1586.0, lh - 1.0, if l % 2 == 0 { [47, 51, 56] } else { [44, 48, 52] }, 1.0);
            self.rect(212.0, y, 116.0, lh - 1.0, mix(PANEL, PAL[*c], 0.10), 1.0);
            self.rect(212.0, y, 5.0, lh - 1.0, PAL[*c], 1.0);
            self.text(226.0, y + 24.0, 13.0, TEXT, name);
            self.rect(312.0, y + 12.0, 8.0, 8.0, [124, 200, 120], 1.0);
        }
        for b in 0..=80 {
            let x = px + b as f32 * 1586.0 / 80.0;
            self.rect(x, py, 1.0, 602.0, if b % 4 == 0 { [30, 32, 35] } else { [40, 43, 47] }, 1.0);
            if b % 4 == 0 && b < 80 { self.text(x + 3.0, 112.0, 10.0, DIM, &format!("{}", b / 4 + 1)) }
        }
        let bar = 1586.0 / 20.0;
        let clips: &[(usize, &[(f32, f32)])] = &[
            (0, &[(0.0, 4.0), (4.0, 4.0), (8.0, 4.0), (12.0, 4.0), (16.0, 4.0)]), (1, &[(0.0, 8.0), (8.0, 8.0), (16.0, 4.0)]),
            (2, &[(4.0, 4.0), (8.0, 4.0), (14.0, 4.0), (18.0, 2.0)]), (3, &[(4.0, 2.0), (6.0, 2.0), (8.0, 2.0), (10.0, 2.0), (14.0, 2.0), (16.0, 2.0), (18.0, 2.0)]),
            (4, &[(3.0, 1.0), (4.0, 4.0), (8.0, 4.0), (13.0, 1.0), (14.0, 4.0), (18.0, 2.0)]), (5, &[(2.0, 2.0), (4.0, 4.0), (8.0, 4.0), (13.0, 1.0), (14.0, 6.0)]),
            (6, &[(2.0, 2.0), (12.0, 2.0)]), (7, &[(8.0, 4.0), (16.0, 4.0)]), (8, &[(4.0, 4.0), (14.0, 4.0)]), (9, &[(0.0, 4.0), (12.0, 2.0)]), (10, &[(3.5, 0.5), (13.5, 0.5)]),
        ];
        for (l, list) in clips {
            let c = PAL[LANES[*l].1];
            let y = py + *l as f32 * lh + 2.0;
            for (k, (s, n)) in list.iter().enumerate() {
                let (x, w) = (px + s * bar + 1.0, n * bar - 2.0);
                self.rect(x, y, w, lh - 5.0, mix(BG, c, 0.42), 1.0);
                self.rect(x, y, w, 13.0, mix(BG, c, 0.78), 1.0);
                self.text(x + 4.0, y + 10.5, 10.0, [24, 25, 27], LANES[*l].0);
                let light = mix(c, [255, 255, 255], 0.35);
                if [2usize, 3, 4, 6, 7, 9].contains(l) {
                    let m = (w / 2.0) as usize;
                    for i in 0..m {
                        let t = i as f32 / m as f32 * n * 4.0;
                        let hit = match l { 2 => (-(t % 1.5) * 1.1).exp(), 3 => (-(t % 1.25) * 5.0).exp(), 4 => (-((t + 2.0) % 4.0) * 3.0).exp(), 6 => i as f32 / m as f32, _ => 0.4 + 0.3 * (t * 1.7).sin() };
                        let r = 0.55 + 0.45 * ((i * 7919 + k * 31) % 97) as f32 / 97.0;
                        let a = (hit * r * 17.0).max(0.6);
                        self.rect(x + i as f32 * 2.0, y + 32.0 - a, 1.4, a * 2.0, light, 0.9);
                    }
                } else {
                    for i in 0..(n * 4.0) as usize {
                        let p = [3, 6, 2, 7, 5, 1, 4, 6, 3, 8, 2, 5][(i * 5 + l) % 12] as f32;
                        self.rect(x + i as f32 * bar / 4.0 + 2.0, y + 16.0 + p * 3.6, bar / 4.0 * if l == &1 { 0.98 } else { 0.62 }, 2.6, light, 0.95);
                    }
                }
            }
        }
        // step sequencer
        self.rect(212.0, 726.0, 780.0, 350.0, DARK, 1.0);
        self.rect(214.0, 728.0, 776.0, 346.0, [52, 56, 61], 1.0);
        self.text(228.0, 750.0, 14.0, TEXT, "Channel rack");
        for (r, (name, pat)) in [("Kick", 0x0821u32), ("808", 0x0841), ("Clap", 0x0100), ("Hat", 0xffff), ("Open hat", 0x4000), ("Bells", 0x5249), ("Pluck", 0x2492), ("Perc", 0x1108)].iter().enumerate() {
            let y = 768.0 + r as f32 * 37.0;
            self.rect(228.0, y + 9.0, 8.0, 8.0, [124, 200, 120], 1.0);
            self.rect(250.0, y, 118.0, 27.0, [70, 75, 82], 1.0);
            self.text(260.0, y + 18.0, 13.0, TEXT, name);
            for s in 0..16 {
                let on = pat >> s & 1 == 1;
                let c = if on { [222, 226, 230] } else if s / 4 % 2 == 0 { [92, 97, 104] } else { [112, 84, 82] };
                self.rect(384.0 + s as f32 * 37.0, y, 30.0, 27.0, c, 1.0);
            }
        }
        // mixer
        self.rect(998.0, 726.0, 918.0, 350.0, DARK, 1.0);
        self.rect(1000.0, 728.0, 914.0, 346.0, [46, 50, 55], 1.0);
        for i in 0..18 {
            let x = 1008.0 + i as f32 * 50.0;
            self.rect(x, 736.0, 46.0, 330.0, if i == 0 { [66, 72, 79] } else { [55, 59, 65] }, 1.0);
            self.rect(x, 736.0, 46.0, 4.0, PAL[i % 8], 1.0);
            let n = if i == 0 { "Mst".into() } else { format!("{i}") };
            self.text(x + 8.0, 758.0, 12.0, TEXT, &n);
            self.rect(x + 9.0, 790.0, 10.0, 210.0, [30, 32, 35], 1.0);
            self.rect(x + 32.0, 800.0, 2.0, 190.0, [32, 34, 37], 1.0);
            self.rect(x + 25.0, 840.0 + (i * 37 % 60) as f32, 16.0, 26.0, [150, 156, 163], 1.0);
            self.rect(x + 25.0, 852.0 + (i * 37 % 60) as f32, 16.0, 2.0, [40, 42, 45], 1.0);
        }
        let _ = LINE;
    }

    /// Redraws the moving parts for a song position.
    pub fn update(&mut self, ppq: f64, h: &crate::ears::Heard, wave: &[f32]) {
        let (pw, ph, k) = (self.w, self.h, self.k);
        let mut px = std::mem::take(&mut self.px);
        px.copy_from_slice(&self.base);
        let mut r = |x: f32, y: f32, w: f32, hh: f32, c: C, a: f32| Self::fill(&mut px, pw, ph, x * k, y * k, w * k, hh * k, c, a);
        let bar = (ppq / 4.0) as f32;
        let x = 330.0 + (bar % 20.0) * 1586.0 / 20.0;
        r(x - 24.0, 118.0, 24.0, 602.0, [255, 200, 140], 0.045);
        r(x, 116.0, 2.0, 604.0, [255, 190, 120], 1.0);
        let step = (ppq * 4.0).floor().rem_euclid(16.0) as f32;
        r(384.0 + step * 37.0, 764.0, 30.0, 300.0, [255, 255, 255], 0.13);
        let lv = [h.level, h.bass, h.kick, h.snare, h.hat, h.mid, h.mid * 0.8, h.air, h.level * 0.7, h.mid * 0.6];
        for i in 0..18 {
            let t = (lv[i % 10] * (0.9 - 0.02 * i as f32)).clamp(0.0, 1.0);
            let p = &mut self.peaks[i];
            *p = if t > *p { t } else { *p - 0.028 }.max(0.0);
            let x = 1017.0 + i as f32 * 50.0;
            let a = *p * 208.0;
            r(x, 999.0 - a, 10.0, a, [120, 196, 118], 1.0);
            if a > 160.0 { r(x, 999.0 - a, 10.0, a - 160.0, [226, 176, 88], 1.0) }
        }
        for (i, v) in wave.iter().enumerate() { let a = (v.abs() * 34.0).clamp(0.8, 20.0); r(1306.0 + i as f32 * 3.9, 37.0 - a, 2.6, a * 2.0, [150, 206, 146], 1.0) }
        let beat = ppq.max(0.0);
        for (i, d) in [(beat / 4.0) as u32 + 1, (beat % 4.0) as u32 + 1, (beat.fract() * 4.0) as u32 + 1].iter().enumerate() {
            for j in 0..*d % 20 { r(1104.0 + i as f32 * 62.0 + (j % 10) as f32 * 5.0, 24.0 + (j / 10) as f32 * 14.0, 3.0, 10.0, [236, 188, 120], 1.0) }
        }
        self.px = px;
    }
}

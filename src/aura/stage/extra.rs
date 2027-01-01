//! Çizimli sahneler: punk kolaj, manga, defter; ve ışıklı sahnelerin dekorları.
//! Malzemeler `araclar/cizimler.py` ile üretildi.
use super::*;
use std::sync::Mutex;

macro_rules! art {
    ($($n:literal),*) => {
        fn bytes(n: &str) -> &'static [u8] {
            match n { $($n => include_bytes!(concat!("../../../ui/sahne/", $n, ".png")),)* _ => &[] }
        }
    };
}
art!("simsek", "yildiz", "patla", "carpi", "halka", "ok", "alev", "igne", "dalga", "hedef", "goz", "poyraz", "hiz", "cizgi", "bina0", "bina1", "pencere0", "pencere1", "tabela0", "tabela1", "agac0", "agac1", "agac2", "k_yildiz", "k_kalp", "k_spiral", "k_marti", "k_nota", "k_ok", "k_dalga");

const PUNK: [&[u8]; 3] = [include_bytes!("../../../ui/sahne/punk1.jpg"), include_bytes!("../../../ui/sahne/punk2.jpg"), include_bytes!("../../../ui/sahne/punk3.jpg")];
const RED: Rgb = [0.90, 0.10, 0.14];
const PINK: Rgb = [1.0, 0.16, 0.55];
const LIME: Rgb = [0.70, 0.95, 0.14];
const BLACK: Rgb = [0.055, 0.05, 0.05];
const BONE: Rgb = [0.955, 0.92, 0.85];
const PAD: usize = 24;

type Backs = Arc<Mutex<[Option<Arc<Back>>; 3]>>;

#[derive(Default)]
pub(super) struct Props {
    art: HashMap<&'static str, Shaped>,
    /// Kesme harflerin altındaki kâğıt parçaları
    chips: Vec<Shaped>,
    slab: Option<Shaped>,
    balloon: Option<Shaped>,
    backs: Option<Backs>,
    size: (usize, usize),
}

fn from_png(b: &[u8]) -> Shaped {
    let Ok(i) = image::load_from_memory(b) else { return Shaped::default() };
    let i = i.to_luma8();
    let (w, h) = (i.width() as usize, i.height() as usize);
    shape_of(w, h, |x, y| i.get_pixel(x as u32, y as u32).0[0] as f32 / 255.0)
}

/// Kolajı ekrana ölçekler ve iki boş rengini doldurur.
fn paste_up(jpg: &[u8], w: usize, h: usize, a: Rgb, b: Rgb) -> Option<Back> {
    let img = image::load_from_memory(jpg).ok()?;
    let (w, h) = (w + 2 * PAD, h + 2 * PAD);
    let img = img.resize_to_fill(w as u32, h as u32, image::imageops::FilterType::Triangle).to_rgb8();
    let mut rgb = img.into_raw();
    for p in rgb.chunks_exact_mut(3) {
        let (g, ka, kb) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let lit = (0.55 + g * 0.75).min(1.1);
        for i in 0..3 {
            let v = g * BONE[i] * (1.0 - ka).max(0.0) * (1.0 - kb).max(0.0) + (a[i] * ka + b[i] * kb) * lit;
            p[i] = (v.clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    Some(Back { w, h, pad: PAD, rgb })
}

fn flat(c: Rgb, a: f32) -> Ink {
    Ink { c, a, glow: 0.0, split: 0.0 }
}

/// Eni ve boyu ayrı ölçeklenen, istenirse gölgeli parça.
fn cutout(out: &mut Vec<Draw>, s: &Shaped, x: Xf, (sx, sy): (f32, f32), k: Ink, shadow: f32) {
    let mut lay = |off: f32, k: Ink| {
        let from = out.len();
        put(out, s, Xf { x: x.x + off, y: x.y + off, ..x }, k);
        for d in &mut out[from..] {
            d.m = [d.m[0] * sx, d.m[1] * sy, d.m[2] * sx, d.m[3] * sy];
        }
    };
    if shadow > 0.0 {
        lay(shadow, flat([0.0; 3], k.a * 0.45));
    }
    lay(0.0, k);
}

impl Props {
    fn get(&mut self, n: &'static str) -> Shaped {
        self.art.entry(n).or_insert_with(|| from_png(bytes(n))).clone()
    }

    fn chips(&mut self) -> &[Shaped] {
        if self.chips.is_empty() {
            self.chips = (0..7u32)
                .map(|n| {
                    let r = |k: u32| rnd(n * 37 + k);
                    // Eğri kesilmiş dörtgen; iki kenarı makas, iki kenarı yırtık
                    let e: Vec<f32> = (0..8).map(|k| r(k) * 15.0).collect();
                    shape_of(140, 160, move |x, y| {
                        let (u, v) = (x / 140.0, y / 160.0);
                        let tear = |t: f32, k: u32| {
                            let i = (t * 0.22).floor();
                            let f = (t * 0.22).fract();
                            let (a, b) = (rnd(i as u32 + k * 131), rnd(i as u32 + 1 + k * 131));
                            (a + (b - a) * f) * 6.0
                        };
                        let top = e[0] + (e[1] - e[0]) * u;
                        let bottom = 160.0 - e[2] - (e[3] - e[2]) * u - if n % 2 == 0 { tear(x, n + 3) } else { 0.0 };
                        let left = e[4] + (e[5] - e[4]) * v + if n % 3 == 0 { tear(y, n + 7) } else { 0.0 };
                        let right = 140.0 - e[6] - (e[7] - e[6]) * v;
                        (y - top).min(bottom - y).min(x - left).min(right - x)
                    })
                })
                .collect();
        }
        &self.chips
    }

    /// Düz dolu dikdörtgen: 800x400
    fn slab(&mut self) -> Shaped {
        self.slab.get_or_insert_with(|| shape_of(800, 400, |_, _| 1.0)).clone()
    }

    fn balloon(&mut self) -> Shaped {
        self.balloon
            .get_or_insert_with(|| {
                shape_of(800, 400, |x, y| {
                    let (u, v) = ((x - 400.0) / 392.0, (y - 175.0) / 168.0);
                    let oval = (1.0 - (u.powi(4) + v.powi(4)).powf(0.25)) * 168.0;
                    // Konuşma balonunun ucu
                    let tail = (y - 300.0).min((x - 190.0 - (y - 300.0) * 0.35).min(262.0 - x - (y - 300.0) * 0.36));
                    oval.max(tail)
                })
            })
            .clone()
    }
}

impl Director {
    /// Kolajları arka planda hazırlar; hazır olana kadar sahne koyu zeminle akar.
    fn back(&mut self, n: usize, pal: [Rgb; 3]) -> Option<Arc<Back>> {
        let size = (self.w as usize, self.h as usize);
        if self.props.backs.is_none() || self.props.size != size {
            let cell: Backs = Arc::default();
            self.props.size = size;
            self.props.backs = Some(cell.clone());
            std::thread::spawn(move || {
                // Önce o an gereken kolaj hazırlanır
                for i in [n, (n + 1) % 3, (n + 2) % 3] {
                    let (a, b) = [(RED, RED), (PINK, LIME), (pal[1], pal[2])][i];
                    let b = paste_up(PUNK[i], size.0, size.1, a, b).map(Arc::new);
                    if Arc::strong_count(&cell) < 2 {
                        return;
                    }
                    cell.lock().unwrap()[i] = b;
                }
            });
        }
        let g = self.props.backs.as_ref()?.lock().unwrap();
        g[n].clone().or_else(|| g.iter().flatten().next().cloned())
    }

    /// Kelimeleri fidye mektubu gibi tek tek harflere böler; her harf başka yazı tipinden.
    pub(super) fn ransom(&mut self, words: Vec<Piece>, seed: u32) -> Vec<Piece> {
        let mut out = Vec::new();
        for (wi, w) in words.into_iter().enumerate() {
            let text: Vec<char> = self.ransom_text.get(wi).map(|t| t.chars().collect()).unwrap_or_default();
            let mut ls: Vec<Shaped> = Vec::new();
            for (i, c) in text.iter().enumerate() {
                let r = rnd(seed * 101 + wi as u32 * 17 + i as u32);
                let (face, k) = [(Face::Tall, 1.08), (Face::Dirt, 0.98), (Face::Slab, 1.0), (Face::Tall, 1.16), (Face::Wide, 0.94)][(r * 4.99) as usize];
                ls.push(self.ty.shape(&c.to_string(), face, w.s.px * k * (0.94 + 0.16 * rnd(seed + i as u32 * 7))));
            }
            let gap = w.s.px * 0.15;
            let total: f32 = ls.iter().map(|l| l.w + gap).sum::<f32>() - gap;
            let mut x = w.x - total / 2.0;
            let n = ls.len().max(1) as f32;
            for (i, l) in ls.into_iter().enumerate() {
                let at = w.at + (w.end - w.at).min(420.0) * i as f32 / n * 0.8;
                out.push(Piece { x: x + l.w / 2.0, y: w.y + (rnd(seed + i as u32 * 3 + 1) - 0.5) * w.s.px * 0.10, at, end: w.end, row: w.row, s: l.clone() });
                x += l.w + gap;
            }
        }
        out
    }

    /// Punk kolaj. Saniyede 12 duruş; harfler vurula vurula yapışır.
    pub(super) fn punk(&mut self, inp: &Input, cur: Option<usize>, over: &dyn Fn(usize) -> f32, look: &mut Look, pulse: f32, out: &mut Vec<Draw>) {
        let (w, h, k) = (self.w, self.h, self.h / 1080.0);
        let step = (inp.time * 12.0).floor();
        let jit = |n: u32| rnd(step as u32 * 13 + n) - 0.5;
        // Zemin nakaratta her satırda, sakin yerde üç satırda bir değişir
        let ly = self.lyrics.clone();
        let hot = cur.is_some_and(|i| ly.lines[i].hot);
        let v = cur.map_or(0, |i| (0..=i).filter(|n| ly.lines[*n].hot).count() + i / 3) % 3;
        look.back = self.back(v, inp.pal);
        let kick = (pulse * 14.0 * k) as i32;
        look.jog = ((jit(1) * 5.0 * k) as i32 + if hot { (jit(2) * kick as f32) as i32 } else { 0 }, (jit(3) * 5.0 * k) as i32 + if hot { (jit(4) * kick as f32) as i32 } else { 0 });
        let (a, b) = [(RED, BONE), (PINK, LIME), (inp.pal[1], inp.pal[2])][v];
        let Some(i) = cur else {
            let s = self.props.get("poyraz");
            cutout(out, &s, Xf { rot: jit(9) * 0.05, ..Xf::at(w * 0.5, h * 0.76) }, (1.0 * k, 1.0 * k), flat(a, 0.95), 8.0 * k);
            return;
        };
        // Kenarlara satırla birlikte yapışan çıkartmalar
        let age = inp.pos - ly.lines[i].start as f32 + 130.0;
        const SET: [&str; 9] = ["simsek", "yildiz", "alev", "poyraz", "patla", "goz", "hedef", "carpi", "poyraz"];
        for n in 0..if hot { 5u32 } else { 2 } {
            let r = |q: u32| rnd(i as u32 * 53 + n * 11 + q);
            let e = back((age - n as f32 * 70.0) / 200.0);
            if age < n as f32 * 70.0 || inp.pos > over(i) {
                continue;
            }
            let ang = (n as f32 + r(1) * 0.6) * std::f32::consts::TAU / if hot { 5.0 } else { 2.0 } + i as f32 * 1.7;
            let s = self.props.get(SET[(r(2) * 8.99) as usize]);
            let size = (0.75 + 0.55 * r(3)) * k * (1.0 + 0.18 * pulse) * (1.9 - 0.9 * e);
            let x = Xf { rot: (r(4) - 0.5) * 0.8 + jit(20 + n) * 0.09, ..Xf::at(w * (0.5 + 0.43 * ang.cos()), h * (0.5 + 0.40 * ang.sin())) };
            cutout(out, &s, x, (size, size), flat(if n % 2 == 0 { a } else { b }, 1.0), 9.0 * k);
        }
        let chips = self.props.chips().to_vec();
        let (pin, ring, wave) = (self.props.get("igne"), self.props.get("halka"), self.props.get("dalga"));
        for n in i.saturating_sub(1)..=i {
            let end = over(n);
            if inp.pos > end + 320.0 {
                continue;
            }
            self.plan(n);
            let line = &ly.lines[n];
            let gone = clamp01((inp.pos - end) / 320.0);
            let ps = &self.plans[&n].pieces;
            // Sprey: nakaratta satırın çevresine halka, sakin satırın altına dalga
            if let (Some(f), Some(l)) = (ps.first(), ps.last()) {
                let (x0, x1) = ps.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
                let e = smooth((inp.pos - line.start as f32) / 180.0) * (1.0 - gone);
                let (sx, sy) = ((x1 - x0 + f.s.px * 2.0) / 236.0, (l.y - f.y + f.s.px * 1.9) / 200.0);
                if line.hot {
                    cutout(out, &ring, Xf { rot: jit(31) * 0.03, ..Xf::at(w * 0.5, h * 0.5) }, (sx * 1.06, sy * 1.08), flat(a, 0.92 * e), 0.0);
                } else {
                    cutout(out, &wave, Xf::at(w * 0.5, h * 0.5 + l.y + l.s.px * 0.92), (sx * 0.8, 0.42 * k * 1.6), flat(a, 0.9 * e), 0.0);
                }
            }
            for (j, p) in ps.iter().enumerate() {
                let since = inp.pos + 60.0 - p.at;
                if since < 0.0 {
                    continue;
                }
                let r = |q: u32| rnd(n as u32 * 199 + j as u32 * 23 + q);
                let e = clamp01((since / 110.0 * 3.0).floor() / 3.0);
                let hit = (-since / 170.0).exp();
                let s = 1.0 + 0.75 * (1.0 - e) + 0.10 * pulse * if line.hot { 1.0 } else { 0.35 };
                let rot = (r(1) - 0.5) * 0.26 + jit(40 + j as u32) * 0.035 + gone * (r(2) - 0.5) * 3.0;
                let fall = gone * gone * h * (0.5 + 0.6 * r(3));
                let x = Xf { x: w * 0.5 + p.x + (r(4) - 0.5) * gone * w * 0.3 + jit(60 + j as u32) * 3.0 * k, y: h * 0.5 + p.y + fall, s, rot, skew: 0.0 };
                let (paper, ink) = match (r(5) * 6.99) as u32 {
                    0..=2 => (BONE, BLACK),
                    3 | 4 => (BLACK, BONE),
                    5 => (a, BLACK),
                    _ => (if v == 1 { b } else { [0.80, 0.77, 0.70] }, BLACK),
                };
                let gh = p.s.glyphs.iter().map(|g| g.sprite.h as f32).fold(p.s.px * 0.62, f32::max);
                let (cw, ch) = ((p.s.w * 1.18 + p.s.px * 0.16) / 128.0, (gh * 1.22) / 146.0);
                let chip = &chips[(r(6) * 6.99) as usize];
                // Koyu parçanın çevresinde beyaz yırtık payı kalır
                if paper == BLACK {
                    cutout(out, chip, x, (cw * 1.09, ch * 1.07), flat(BONE, 1.0), 8.0 * k);
                    cutout(out, chip, x, (cw, ch), flat(paper, 1.0), 0.0);
                } else {
                    cutout(out, chip, x, (cw * 1.02, ch * 1.02), flat(paper, 1.0), 8.0 * k);
                }
                put(out, &p.s, x, Ink { split: 0.0, ..flat(mix(ink, if ink == BLACK { a } else { WHITE }, hit * 0.8), 1.0) });
                if j % 9 == 4 && e >= 1.0 {
                    cutout(out, &pin, Xf { rot: rot + 0.4, ..Xf::at(x.x + p.s.w * 0.45, x.y - p.s.px * 0.42) }, (0.42 * k * 1.5, 0.42 * k * 1.5), flat([0.78, 0.78, 0.80], 1.0 - gone), 5.0 * k);
                }
            }
        }
        self.gull(inp, [Some(BLACK), Some(BONE), Some([0.62, 0.60, 0.58]), Some(BONE), Some(a)], 17.0, out);
    }

    /// Poyraz'ı geçirir; her katmanın rengi sahneye göre verilir.
    fn gull(&mut self, inp: &Input, ink: [Option<Rgb>; 5], round: f32, out: &mut Vec<Draw>) {
        let cut = self.cut.take().unwrap_or_else(Cut::new);
        let f = (inp.time % round) / 3.4;
        if f < 1.0 {
            let n = (inp.time / round) as u32;
            let dir = if n % 2 == 0 { 1.0 } else { -1.0 };
            let q = (f * 40.8).floor() / 40.8;
            let path = |q: f32| self.h * (0.17 + 0.07 * (q * 7.0 + n as f32).sin());
            let s = self.h / 1080.0 * 1.2;
            for (l, (layer, c)) in cut.bird[[0, 1, 2, 1][(q * 26.0) as usize % 4]].iter().enumerate() {
                let from = out.len();
                put(out, layer, Xf { s, ..Xf::at(self.w * 0.5 + dir * self.w * (q * 1.5 - 0.75), path(q)) }, flat(ink[l].unwrap_or(*c), 1.0));
                for d in &mut out[from..] {
                    d.m[0] *= dir;
                    d.m[2] *= dir;
                }
            }
        }
        self.cut = Some(cut);
    }

    /// Manga sayfası: kareler, hız çizgileri, konuşma balonları.
    pub(super) fn manga(&mut self, inp: &Input, cur: Option<usize>, over: &dyn Fn(usize) -> f32, pulse: f32, out: &mut Vec<Draw>) {
        let (w, h, k) = (self.w, self.h, self.h / 1080.0);
        let step = (inp.time * 12.0).floor();
        let jit = |n: u32| rnd(step as u32 * 13 + n) - 0.5;
        let ly = self.lyrics.clone();
        let (slab, balloon) = (self.props.slab(), self.props.balloon());
        let bar = |out: &mut Vec<Draw>, x: f32, y: f32, bw: f32, bh: f32, rot: f32, c: Rgb| cutout(out, &slab, Xf { rot, ..Xf::at(x, y) }, (bw / 800.0, bh / 400.0), flat(c, 1.0), 0.0);
        let i = cur.unwrap_or(0);
        let hot = cur.is_some_and(|i| ly.lines[i].hot && inp.pos < over(i) + 200.0);
        if hot {
            let s = self.props.get("hiz");
            let z = (w / 1100.0) * (1.42 + 0.10 * pulse + jit(1) * 0.05);
            cutout(out, &s, Xf { rot: jit(2) * 0.25, ..Xf::at(w * 0.5 + jit(3) * 12.0 * k, h * 0.5) }, (z, z * 0.86), flat(BLACK, 1.0), 0.0);
        } else {
            let s = self.props.get("cizgi");
            let z = w / 1600.0 * 1.3;
            let run = (step * 90.0 * k) % (w * 0.3);
            let down = i % 2 == 0;
            cutout(out, &s, Xf::at(w * 0.5 - run + w * 0.15, h * if down { 0.86 } else { 0.13 }), (z, 0.55 * k), flat(BLACK, 0.85), 0.0);
        }
        // Dev, soluk ses efekti: son söylenen kelime
        if let Some(word) = cur.and_then(|i| ly.lines[i].words.iter().rev().find(|x| x.at as f32 <= inp.pos)) {
            let age = inp.pos - word.at as f32;
            let t = self.upper(&word.text);
            let px = (h * 0.62).min(w * 1.5 / t.chars().count().max(1) as f32);
            let s = self.ty.shape(&t, Face::Tall, px);
            put(out, &s, Xf { rot: -0.10, s: 1.0 + 0.25 * (-age / 90.0).exp(), ..Xf::at(w * 0.52, h * 0.5) }, flat([0.45; 3], if hot { 0.30 } else { 0.16 }));
        }
        let mut hits = Vec::new();
        if let Some(i) = cur {
            for n in i.saturating_sub(1)..=i {
                let end = over(n);
                if inp.pos > end + 200.0 {
                    continue;
                }
                self.plan(n);
                let line = &ly.lines[n];
                let gone = smooth((inp.pos - end) / 200.0);
                let age = inp.pos - line.start as f32 + 130.0;
                let e = back(age / 240.0);
                let ps = &self.plans[&n].pieces;
                let (x0, x1, y0, y1) = ps.iter().fold((f32::MAX, f32::MIN, f32::MAX, f32::MIN), |a, p| (a.0.min(p.x - p.s.w / 2.0), a.1.max(p.x + p.s.w / 2.0), a.2.min(p.y - p.s.px * 0.5), a.3.max(p.y + p.s.px * 0.5)));
                let (cx, cy) = (w * (0.5 + if line.hot { 0.0 } else { 0.05 * if n % 2 == 0 { 1.0 } else { -1.0 } }) - gone * w * 1.1, h * 0.49);
                if !line.hot {
                    let (bw, bh) = ((x1 - x0 + 210.0 * k) / 760.0 * e, (y1 - y0 + 190.0 * k) / 330.0 * e);
                    let side = if n % 2 == 0 { 1.0 } else { -1.0 };
                    let at = Xf::at(cx, cy + 34.0 * k);
                    cutout(out, &balloon, at, (bw * side + 0.028 * side * k, bh + 0.05 * k), flat(BLACK, 1.0), 0.0);
                    cutout(out, &balloon, at, (bw * side, bh), flat([1.0; 3], 1.0), 0.0);
                }
                for p in ps {
                    let ago = inp.pos + 40.0 - p.at;
                    let sung = clamp01(ago / 90.0);
                    if line.hot && ago < 0.0 {
                        continue;
                    }
                    let z = if line.hot { 1.0 + 1.3 * (-ago / 60.0).exp() + 0.05 * pulse } else { e.min(1.05) * (1.0 + 0.14 * (-ago.max(0.0) / 110.0).exp() * sung) };
                    let x = Xf { s: z, rot: if line.hot { (rnd(p.at as u32) - 0.5) * 0.09 + jit(7) * 0.01 } else { 0.0 }, ..Xf::at(cx + p.x, cy + p.y) };
                    if line.hot {
                        for q in 0..10 {
                            let a = q as f32 * std::f32::consts::TAU / 10.0;
                            put(out, &p.s, Xf { x: x.x + a.cos() * 11.0 * k, y: x.y + a.sin() * 11.0 * k, ..x }, flat([1.0; 3], 1.0));
                        }
                        hits.push(ago);
                    }
                    put(out, &p.s, x, flat(BLACK, if line.hot { 1.0 } else { 0.22 + 0.78 * sung }));
                }
            }
        }
        // Kare çerçevesi ve satır değişince yer değiştiren çapraz oluk
        let m = 26.0 * k;
        for (x, y, bw, bh) in [(w * 0.5, m * 0.5, w, m), (w * 0.5, h - m * 0.5, w, m), (m * 0.5, h * 0.5, m, h), (w - m * 0.5, h * 0.5, m, h)] {
            bar(out, x, y, bw + 4.0, bh + 2.0, 0.0, [1.0; 3]);
        }
        for (x, y, bw, bh) in [(w * 0.5, m, w - m * 2.0, 7.0 * k), (w * 0.5, h - m, w - m * 2.0, 7.0 * k), (m, h * 0.5, 7.0 * k, h - m * 2.0), (w - m, h * 0.5, 7.0 * k, h - m * 2.0)] {
            bar(out, x, y, bw, bh, 0.0, BLACK);
        }
        if !hot && cur.is_some() {
            let left = i % 2 == 0;
            let (x, rot) = if left { (w * 0.13, 0.13) } else { (w * 0.87, -0.13) };
            for (bw, c) in [(34.0, BLACK), (20.0, [1.0; 3])] {
                bar(out, x, h * 0.5, bw * k, h * 1.2, rot, c);
            }
        }
        self.gull(inp, [Some(BLACK), Some([1.0; 3]), Some([0.72; 3]), Some([0.88; 3]), Some([0.35; 3])], 15.0, out);
    }

    /// Çizgili defter: sözler elle yazılır, kenarlara karalamalar çıkar.
    pub(super) fn notebook(&mut self, inp: &Input, cur: Option<usize>, over: &dyn Fn(usize) -> f32, pulse: f32, out: &mut Vec<Draw>) {
        let (w, h, k) = (self.w, self.h, self.h / 1080.0);
        let step = (inp.time * 7.0).floor() as u32;
        let jit = |n: u32| rnd(step * 13 + n) - 0.5;
        const PENS: [Rgb; 4] = [[0.10, 0.20, 0.62], [0.82, 0.16, 0.22], [0.08, 0.48, 0.36], [0.45, 0.20, 0.62]];
        let ly = self.lyrics.clone();
        const D: [&str; 7] = ["k_yildiz", "k_kalp", "k_spiral", "k_marti", "k_nota", "k_ok", "k_dalga"];
        let i = cur.unwrap_or(0);
        let hot = cur.is_some_and(|i| ly.lines[i].hot);
        let begun = cur.map_or(1e5, |i| inp.pos - ly.lines[i].start as f32);
        for n in 0..if hot { 11u32 } else { 7 } {
            // Karalamalar üç satırda bir yer değiştirir, nakaratta her satırda
            let page = if hot { i as u32 + 100 } else { i as u32 / 3 };
            let r = |q: u32| rnd(page * 71 + n * 19 + q);
            let e = if hot { back((begun - n as f32 * 45.0) / 220.0) } else { 1.0 };
            if hot && begun < n as f32 * 45.0 {
                continue;
            }
            let a = (n as f32 + r(1) * 0.7) / if hot { 11.0 } else { 7.0 } * std::f32::consts::TAU;
            let s = self.props.get(D[(r(2) * 6.99) as usize]);
            let z = (0.55 + 0.6 * r(3)) * k * e * (1.0 + 0.16 * pulse);
            cutout(out, &s, Xf { rot: (r(4) - 0.5) * 0.7 + jit(n) * 0.07, ..Xf::at(w * (0.52 + 0.42 * a.cos()), h * (0.5 + 0.39 * a.sin())) }, (z, z), flat(PENS[n as usize % 4], 0.85), 0.0);
        }
        let Some(i) = cur else { return };
        let (strip, wave) = (self.cut.get_or_insert_with(Cut::new).strip.clone(), self.props.get("k_dalga"));
        for n in i.saturating_sub(1)..=i {
            let end = over(n);
            if inp.pos > end + 260.0 {
                continue;
            }
            self.plan(n);
            let line = &ly.lines[n];
            let stay = 1.0 - smooth((inp.pos - end) / 260.0);
            let pen = PENS[if line.hot { 1 } else { n % 3 * 2 % 4 }];
            for (j, p) in self.plans[&n].pieces.iter().enumerate() {
                let sung = clamp01((inp.pos - p.at) / (p.end - p.at).clamp(120.0, 420.0));
                let x = Xf { rot: (rnd(n as u32 * 7 + j as u32) - 0.5) * 0.05 + jit(j as u32 + 30) * 0.012, ..Xf::at(w * 0.52 + p.x + jit(j as u32 + 50) * 2.5 * k, h * 0.5 + p.y) };
                if sung > 0.0 {
                    // Fosforlu kalem, söylenen yere kadar uzar
                    let c = if line.hot { [1.0, 0.62, 0.78] } else { [1.0, 0.93, 0.30] };
                    let full = p.s.w + p.s.px * 0.28;
                    cutout(out, &strip, Xf { x: x.x - full * (1.0 - sung) / 2.0, y: x.y + p.s.px * 0.05, ..x }, (full * sung / 870.0, p.s.px * 0.80 / 186.0), flat(c, 0.62 * stay), 0.0);
                }
                put(out, &p.s, x, flat([0.45, 0.45, 0.48], 0.34 * stay));
                // Harfler kalem ilerledikçe belirir
                let m = p.s.glyphs.len().max(1) as f32;
                for g in 0..p.s.glyphs.len() {
                    let a = clamp01(sung * m * 1.15 - g as f32);
                    let y = x.y + jit(g as u32 * 3 + j as u32) * 2.0 * k;
                    if a > 0.0 {
                        for o in [0.0, 1.6 * k] {
                            put_glyph(out, &p.s, g, Xf { x: x.x + o, y: y + o * 0.5, ..x }, flat(pen, a * stay));
                        }
                    }
                }
                if line.hot && sung >= 1.0 {
                    cutout(out, &wave, Xf::at(x.x, x.y + p.s.px * 0.62), (p.s.w / 200.0, 0.34 * k), flat(pen, 0.9 * stay), 0.0);
                }
            }
        }
    }

    /// Neon şehrin binaları ve orman ağaçları: yazının arkasında kayan katmanlar.
    pub(super) fn scenery(&mut self, inp: &Input, look: &Look, out: &mut Vec<Draw>) {
        let (w, h, k) = (self.w, self.h, self.h / 1080.0);
        let t = inp.time;
        let layer = |out: &mut Vec<Draw>, s: &Shaped, speed: f32, foot: f32, z: f32, ink: Ink| {
            let (sw, sh) = (s.w * z, s.px * z);
            let shift = (t * speed * k).rem_euclid(sw);
            let mut x = -shift + sw / 2.0;
            while x - sw / 2.0 < w {
                put(out, s, Xf { s: z, ..Xf::at(x, foot - sh / 2.0) }, ink);
                x += sw - 2.0 * z;
            }
        };
        if inp.scene == Scene::Neon {
            for (n, (body, windows, sign, speed, z, c)) in [("bina1", "pencere1", "tabela1", 9.0, 1.15, [0.085, 0.06, 0.17]), ("bina0", "pencere0", "tabela0", 26.0, 1.45, [0.035, 0.024, 0.075])].into_iter().enumerate() {
                let z = z * k;
                let foot = h * 1.01;
                let (b, p, s) = (self.props.get(body), self.props.get(windows), self.props.get(sign));
                layer(out, &b, speed, foot, z, flat(c, 1.0));
                layer(out, &p, speed, foot, z, Ink { c: if n == 0 { [0.85, 0.62, 0.42] } else { [1.0, 0.80, 0.52] }, a: 0.38 + 0.25 * n as f32, glow: 0.35, split: 0.0 });
                let blink = if (t * 9.0) as u32 % 23 == 0 { 0.35 } else { 1.0 };
                layer(out, &s, speed, foot, z, Ink { c: look.pal[1 + n], a: blink, glow: 1.3 + 1.2 * look.pulse, split: 0.0 });
            }
        } else {
            for (s, speed, z, c, foot) in [("agac0", 5.0, 1.25, [0.055, 0.105, 0.115], 0.93), ("agac1", 12.0, 1.35, [0.030, 0.062, 0.070], 0.99), ("agac2", 24.0, 1.55, [0.012, 0.022, 0.026], 1.06)] {
                let s = self.props.get(s);
                layer(out, &s, speed, h * foot, z * k, flat(mix(c, look.pal[0], 0.06), 1.0));
            }
        }
    }

    /// Neon tabela: sönük cam borular durur, söylenen kelimelerin gazı yanar.
    pub(super) fn signs(&self, look: &Look, out: &mut [Draw], from: usize) {
        for (n, d) in out[from..].iter_mut().enumerate() {
            if d.glow <= 0.0 {
                continue;
            }
            let bad = rnd((look.time * 14.0) as u32 * 7 + n as u32 / 5) < 0.03;
            d.color = mix(d.color, look.pal[1], 0.30).map(|v| (v * 1.08).min(1.0));
            d.glow = d.glow * 1.7 + 0.25;
            d.y -= self.h * 0.06;
            if bad {
                d.alpha *= 0.45;
                d.glow *= 0.2;
            }
        }
    }
}

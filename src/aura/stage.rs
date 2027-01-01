//! Sahne yönetmeni: hangi satırın hangi hareketle geleceğine karar verir.
//! Her şey yalnızca şarkının o anki zamanına bağlı; ileri geri sarınca bozulmaz.
mod extra;

use super::{
    beat::Reading,
    paint::{Back, Draw, Look, Rgb, Scene, HORIZON},
    text::{Face, Glyph, Shaped, Sprite, Type},
};
use crate::lyrics::{Line, Lyrics};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
    /// Sakin satır, söylendikçe ışıklanır
    Flow,
    /// Harfler dalganın üstünde yüzer
    Wave,
    /// Harfler dağınık yerlerden toplanır, sonunda savrulur
    Gather,
    /// Kelimeler ekrana tek tek çarpar
    Slam,
    /// Poster gibi üst üste dizilen satırlar
    Stack,
    /// Satırın yankıları yukarı aşağı açılır
    Echo,
}
use Move::*;

pub struct Input {
    pub lyrics: Arc<Lyrics>,
    pub title: String,
    pub artist: String,
    pub pal: [Rgb; 3],
    /// Şarkıdaki yer, ms
    pub pos: f32,
    /// Sahne açıldığından beri geçen saniye
    pub time: f32,
    pub heard: Reading,
    /// Parlamalar azaltılsın mı
    pub gentle: bool,
    pub scene: Scene,
}

struct Piece {
    s: Shaped,
    x: f32,
    y: f32,
    at: f32,
    end: f32,
    row: usize,
}

struct Plan {
    kind: Move,
    pieces: Vec<Piece>,
    /// Slam için: her çarpmada görünen parçalar [ilk, son)
    hits: Vec<(usize, usize, f32)>,
}

pub struct Director {
    ty: Type,
    w: f32,
    h: f32,
    lyrics: Arc<Lyrics>,
    moves: Vec<Move>,
    plans: HashMap<usize, Plan>,
    card: Option<(String, Vec<Piece>)>,
    turkish: bool,
    scene: Scene,
    cut: Option<Cut>,
    osd: Option<(String, Shaped)>,
    props: extra::Props,
    ransom_text: Vec<String>,
}

/// Çizimli sahnelerin ortak parçaları: yırtık şerit ve Poyraz
struct Cut {
    strip: Shaped,
    /// Üç kanat duruşu; her biri renk katmanlarından oluşur
    bird: [Vec<(Shaped, Rgb)>; 3],
}

const INK: Rgb = [0.13, 0.10, 0.24];

/// Fonksiyonla çizilen maske; ortası sıfır noktası olur.
fn shape_of(w: usize, h: usize, f: impl Fn(f32, f32) -> f32) -> Shaped {
    let mut mask = vec![0u8; (w + 2) * (h + 2)];
    for y in 0..h {
        for x in 0..w {
            mask[(y + 1) * (w + 2) + x + 1] = (f(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    let sprite = Arc::new(Sprite { w: w + 2, h: h + 2, mask });
    Shaped { glyphs: vec![Glyph { sprite, x: -(w as f32) / 2.0 - 1.0, y: -(h as f32) / 2.0 - 1.0 }], w: w as f32, px: h as f32 }
}

impl Cut {
    fn new() -> Self {
        // Yırtık kenar: birkaç frekansta gürültü
        let rough = |x: f32, k: u32| {
            let n = |f: f32| {
                let (i, t) = ((x * f).floor(), (x * f).fract());
                let (a, b) = (rnd(i as u32 + k * 991), rnd(i as u32 + 1 + k * 991));
                a + (b - a) * t
            };
            n(0.05) * 9.0 + n(0.21) * 4.0 + n(0.7) * 1.6
        };
        let strip = shape_of(900, 200, |x, y| {
            let (t, b) = (rough(x, 1), 200.0 - rough(x, 2));
            let (l, r) = (rough(y, 3) * 1.4, 900.0 - rough(y, 4) * 1.4);
            (y - t).min(b - y).min(x - l).min(r - x)
        });
        let bird = [
            include_bytes!("../../ui/poyraz/a.png").as_slice(),
            include_bytes!("../../ui/poyraz/b.png").as_slice(),
            include_bytes!("../../ui/poyraz/c.png").as_slice(),
        ]
        .map(bird_layers);
        Self { strip, bird }
    }
}

/// Poyraz'ın resmini tek renkli katmanlara ayırır; çizim motoru maskelerle çalışıyor.
fn bird_layers(png: &[u8]) -> Vec<(Shaped, Rgb)> {
    let Ok(img) = image::load_from_memory(png) else { return Vec::new() };
    let img = img.to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let inks: [[f32; 3]; 5] = [[30.0, 24.0, 52.0], [250.0, 244.0, 230.0], [150.0, 170.0, 190.0], [255.0, 170.0, 60.0], [20.0, 184.0, 166.0]];
    let near = |p: &image::Rgba<u8>| {
        let d = |c: &[f32; 3]| (0..3).map(|i| (p.0[i] as f32 - c[i]).powi(2)).sum::<f32>();
        (0..5).min_by(|a, b| d(&inks[*a]).total_cmp(&d(&inks[*b]))).unwrap_or(0)
    };
    (0..5)
        .map(|k| {
            let s = shape_of(w, h, |x, y| {
                let p = img.get_pixel(x as u32, y as u32);
                // En alttaki çizgi katmanı bütün gövdeyi kaplar ki aralarda boşluk kalmasın
                if k == 0 || near(p) == k { p.0[3] as f32 / 255.0 } else { 0.0 }
            });
            (s, inks[k].map(|v| v / 255.0))
        })
        .collect()
}

fn rnd(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x51ED_270B;
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 13)).wrapping_mul(0x297A_2D39);
    (x ^ (x >> 16)) as f32 / u32::MAX as f32
}
fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}
fn smooth(x: f32) -> f32 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}
fn expo(x: f32) -> f32 {
    // Son değer tam 1: yoksa harfler yerine birkaç piksel uzak kalır
    (1.0 - (-7.0 * clamp01(x)).exp2()) / (1.0 - (-7.0f32).exp2())
}
/// Hedefi biraz aşıp geri oturan hareket
fn back(x: f32) -> f32 {
    let t = clamp01(x) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
const WHITE: Rgb = [1.0, 0.98, 0.95];

/// Dönüşüm: yer, ölçek, açı, yana yatma
#[derive(Clone, Copy)]
struct Xf {
    x: f32,
    y: f32,
    s: f32,
    rot: f32,
    skew: f32,
}
impl Xf {
    fn at(x: f32, y: f32) -> Self {
        Xf { x, y, s: 1.0, rot: 0.0, skew: 0.0 }
    }
    fn m(&self) -> [f32; 4] {
        let (s, c) = self.rot.sin_cos();
        [self.s * c, self.s * (c * self.skew - s), self.s * s, self.s * (s * self.skew + c)]
    }
}

#[derive(Clone, Copy)]
struct Ink {
    c: Rgb,
    a: f32,
    glow: f32,
    split: f32,
}

fn put(out: &mut Vec<Draw>, s: &Shaped, x: Xf, k: Ink) {
    if k.a < 0.004 {
        return;
    }
    let m = x.m();
    out.extend(s.glyphs.iter().map(|g| Draw {
        sprite: g.sprite.clone(),
        ox: g.x,
        oy: g.y,
        x: x.x,
        y: x.y,
        m,
        color: k.c,
        alpha: k.a,
        glow: k.glow,
        split: k.split,
    }));
}

/// Harfi kendi ortasında döndürerek koyar; harf hareketleri bunu kullanır.
fn put_glyph(out: &mut Vec<Draw>, s: &Shaped, i: usize, x: Xf, k: Ink) {
    let g = &s.glyphs[i];
    let (hw, hh) = (g.sprite.w as f32 / 2.0, g.sprite.h as f32 / 2.0);
    out.push(Draw {
        sprite: g.sprite.clone(),
        ox: -hw,
        oy: -hh,
        x: x.x + (g.x + hw) * x.s,
        y: x.y + (g.y + hh) * x.s,
        m: x.m(),
        color: k.c,
        alpha: k.a,
        glow: k.glow,
        split: k.split,
    });
}

fn pick(lines: &[Line], scene: Scene) -> Vec<Move> {
    let mut out: Vec<Move> = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        let r = rnd(i as u32 * 31 + l.text.len() as u32);
        let n = l.words.len();
        if scene == Scene::Derin || scene.flat() {
            // Bu sahnelerin kendi kamerası ve kâğıt düzeni var
            out.push(Flow);
            continue;
        }
        let set: &[Move] = match (l.hot, n) {
            _ if scene == Scene::SuAlti => if l.hot { &[Gather, Wave, Echo] } else { &[Wave, Flow, Wave, Gather] },
            _ if scene == Scene::Orman => if l.hot { &[Echo, Gather, Wave] } else { &[Flow, Gather, Wave] },
            _ if scene == Scene::Neon => if l.hot { &[Slam, Stack, Slam] } else { &[Flow, Stack] },
            _ if scene == Scene::Yol => if l.hot { &[Slam, Stack] } else { &[Flow, Stack] },
            (true, 0..=2) => &[Slam, Echo, Gather],
            (true, 3..=8) => &[Slam, Stack, Echo, Slam],
            (true, _) => &[Slam, Stack],
            (false, 0..=9) => &[Flow, Wave, Gather, Flow, Stack],
            (false, _) => &[Flow, Wave],
        };
        let mut k = (r * set.len() as f32) as usize % set.len();
        // Aynı hareket üst üste gelmesin
        for _ in 0..set.len() {
            if out.last() != Some(&set[k]) {
                break;
            }
            k = (k + 1) % set.len();
        }
        out.push(set[k]);
    }
    out
}

impl Director {
    pub fn new(w: usize, h: usize) -> Self {
        Self {
            ty: Type::new(),
            w: w as f32,
            h: h as f32,
            lyrics: Arc::default(),
            moves: Vec::new(),
            plans: HashMap::new(),
            card: None,
            turkish: false,
            scene: Scene::Deniz,
            cut: None,
            osd: None,
            props: extra::Props::default(),
            ransom_text: Vec::new(),
        }
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        (self.w, self.h) = (w as f32, h as f32);
        self.plans.clear();
        self.card = None;
    }

    fn upper(&self, s: &str) -> String {
        if self.turkish {
            s.replace('i', "İ").to_uppercase()
        } else {
            s.to_uppercase()
        }
    }

    /// Kelimeleri verilen genişliğe ve satır sayısına sığan en büyük boyda dizer.
    fn fit(&mut self, words: &[(String, f32, f32)], face: Face, px: f32, max_w: f32, max_rows: usize) -> Vec<Piece> {
        let mut px = px;
        loop {
            let space = px * if face == Face::Tall { 0.20 } else { 0.28 };
            let shaped: Vec<Shaped> = words.iter().map(|w| self.ty.shape(&w.0, face, px)).collect();
            let mut rows: Vec<(Vec<usize>, f32)> = vec![(Vec::new(), 0.0)];
            for (i, s) in shaped.iter().enumerate() {
                let last = rows.last_mut().unwrap();
                let add = if last.0.is_empty() { s.w } else { s.w + space };
                if last.0.is_empty() || last.1 + add <= max_w {
                    last.0.push(i);
                    last.1 += add;
                } else {
                    rows.push((vec![i], s.w));
                }
            }
            let fits = rows.len() <= max_rows && rows.iter().all(|r| r.1 <= max_w);
            if !fits && px > 14.0 {
                px *= 0.9;
                continue;
            }
            let lead = px * if face == Face::Tall { 1.12 } else { 1.14 };
            let top = -(rows.len() as f32 - 1.0) / 2.0 * lead;
            let mut shaped: Vec<Option<Shaped>> = shaped.into_iter().map(Some).collect();
            let mut out = Vec::with_capacity(words.len());
            for (r, (ids, width)) in rows.into_iter().enumerate() {
                let mut x = -width / 2.0;
                for i in ids {
                    let s = shaped[i].take().unwrap();
                    out.push(Piece { x: x + s.w / 2.0, y: top + r as f32 * lead, at: words[i].1, end: words[i].2, row: r, s });
                    x += out.last().unwrap().s.w + space;
                }
            }
            return out;
        }
    }

    fn plan(&mut self, i: usize) {
        if self.plans.contains_key(&i) {
            return;
        }
        let kind = self.moves[i];
        let words: Vec<(String, f32, f32)> = self.lyrics.lines[i]
            .words
            .iter()
            .map(|w| (if matches!(kind, Slam | Stack | Echo) { self.upper(&w.text) } else { w.text.clone() }, w.at as f32, w.end as f32))
            .collect();
        let (w, h) = (self.w, self.h);
        let mut hits = Vec::new();
        let pieces = match kind {
            Flow if self.scene == Scene::Derin => self.fit(&words, Face::Wide, h * 0.150, w * 0.72, 3),
            Flow if self.scene == Scene::Punk => {
                let hot = self.lyrics.lines[i].hot;
                let up: Vec<_> = words.iter().map(|x| (self.upper(&x.0), x.1, x.2)).collect();
                // Araya boşluk payı: her harf kendi kâğıdında duracak
                let v = self.fit(&up, Face::Wide, h * if hot { 0.180 } else { 0.138 }, w * 0.54, 3);
                self.ransom_text = up.into_iter().map(|x| x.0).collect();
                let v = v.into_iter().map(|p| Piece { x: p.x * 1.18, y: p.y * 1.22, ..p }).collect();
                self.ransom(v, i as u32 + 1)
            }
            Flow if self.scene == Scene::Manga => {
                let hot = self.lyrics.lines[i].hot;
                let words: Vec<_> = if hot { words.iter().map(|x| (self.upper(&x.0), x.1, x.2)).collect() } else { words.clone() };
                self.fit(&words, if hot { Face::Tall } else { Face::Wide }, h * if hot { 0.30 } else { 0.092 }, w * if hot { 0.80 } else { 0.50 }, 3)
            }
            Flow if self.scene == Scene::Defter => {
                let hot = self.lyrics.lines[i].hot;
                self.fit(&words, Face::Hand, h * if hot { 0.215 } else { 0.165 }, w * 0.68, 3)
            }
            Flow if self.scene == Scene::Yol => self.fit(&words, Face::Wide, h * 0.150, w * 0.80, 2),
            Flow => self.fit(&words, Face::Wide, h * 0.135, w * 0.80, 3),
            Wave => self.fit(&words, Face::Wide, h * 0.130, w * 0.80, 3),
            Gather => self.fit(&words, Face::Wide, h * 0.155, w * 0.82, 3),
            Echo => self.fit(&words, Face::Tall, h * 0.27, w * 0.86, 2),
            Slam => {
                let mut all = Vec::new();
                let mut k = 0;
                while k < words.len() {
                    // Çok hızlı kelimeler birlikte çarpar, yoksa göz yetişemez
                    let mut e = k + 1;
                    while e < words.len() && words[e].1 - words[k].1 < 260.0 {
                        e += 1;
                    }
                    let part = self.fit(&words[k..e], Face::Tall, h * 0.52, w * 0.84, if e - k > 2 { 2 } else { 1 });
                    hits.push((all.len(), all.len() + part.len(), words[k].1));
                    all.extend(part);
                    k = e;
                }
                all
            }
            Stack => {
                // Kelimeleri 2-4 satıra böl, her satırı aynı genişliğe büyüt
                let n = words.len();
                let rows = n.div_ceil(3).clamp(1, 4).max(n.min(2));
                let per = n.div_ceil(rows);
                let mut lines: Vec<Vec<Piece>> = Vec::new();
                for part in words.chunks(per) {
                    lines.push(self.fit(part, Face::Tall, h * 0.40, w * 0.62, 1));
                }
                let total: f32 = lines.iter().map(|l| l[0].s.px * 0.98).sum();
                let k = (h * 0.80 / total).min(1.0);
                if k < 1.0 {
                    lines = words.chunks(per).zip(&lines).map(|(p, l)| (p, l[0].s.px * k)).collect::<Vec<_>>().into_iter().map(|(p, px)| self.fit(p, Face::Tall, px, w * 0.9, 1)).collect();
                }
                let total: f32 = lines.iter().map(|l| l[0].s.px * 0.98).sum();
                let mut y = -total / 2.0;
                let mut all = Vec::new();
                for (r, mut l) in lines.into_iter().enumerate() {
                    let step = l[0].s.px * 0.98;
                    for p in &mut l {
                        (p.y, p.row) = (y + step / 2.0, r);
                    }
                    y += step;
                    all.extend(l);
                }
                all
            }
        };
        if self.plans.len() > 6 {
            self.plans.retain(|k, _| k.abs_diff(i) <= 2);
            self.ty.trim();
        }
        self.plans.insert(i, Plan { kind, pieces, hits });
    }

    /// O anın çizim listesini ve ışık ayarlarını üretir.
    pub fn frame(&mut self, inp: &Input) -> (Vec<Draw>, Look) {
        if !Arc::ptr_eq(&inp.lyrics, &self.lyrics) || inp.scene != self.scene {
            self.lyrics = inp.lyrics.clone();
            self.scene = inp.scene;
            self.plans.clear();
            self.moves = pick(&self.lyrics.lines, inp.scene);
            let all: String = self.lyrics.lines.iter().map(|l| l.text.as_str()).collect();
            self.turkish = all.contains(['ı', 'ğ', 'ş', 'İ']);
            self.ty.prepare(&all);
        }
        let ly = self.lyrics.clone();
        let t = inp.pos;
        let mut out = Vec::new();
        // Satırlar tam zamanında oturmuş olsun diye giriş biraz erken başlar.
        const LEAD: f32 = 130.0;
        const OUT: f32 = 320.0;
        const HOLD: f32 = 1500.0;
        let cur = if ly.synced { ly.at((t + LEAD).max(0.0) as u64) } else { None };
        let over = |i: usize| {
            let l = &ly.lines[i];
            let next = ly.lines.get(i + 1).map_or(f32::MAX, |n| n.start as f32 - LEAD * 0.6);
            (l.end as f32 + HOLD).min(next)
        };

        // Son kelimenin üstünden geçen süre: gerçek ses yoksa vuruş yerine geçer
        let word_age = cur
            .and_then(|i| ly.lines[i].words.iter().rev().find(|w| w.at as f32 <= t))
            .map_or(9.0, |w| (t - w.at as f32) / 1000.0);
        let beat_age = if inp.heard.live { inp.heard.beat_age } else { word_age };
        let soft = if inp.gentle { 0.35 } else { 1.0 };
        let pulse = (-beat_age * 6.5).exp() * soft;
        let level = if inp.heard.live { inp.heard.level } else { 0.45 + 0.25 * (inp.time * 1.7).sin() * (inp.time * 0.6).cos() };
        let bass = if inp.heard.live { inp.heard.bass } else { (-word_age * 5.0).exp() };

        let singing = cur.is_some_and(|i| t < over(i) + OUT);
        let hot_of = |i: Option<usize>| i.map_or(0.0, |i| if ly.lines[i].hot { 1.0 } else { 0.35 });
        let mut look = Look { scene: inp.scene, time: inp.time, pal: inp.pal, level, bass: bass * soft, pulse, ring_age: 9.0, ..Default::default() };
        let mut shake = (0.0f32, 0.0f32);
        let base_heat = hot_of(cur);
        if let Some(i) = cur {
            let l = &ly.lines[i];
            let age = t - l.start as f32;
            let prev = if i > 0 { hot_of(Some(i - 1)) } else { 0.1 };
            let quiet = smooth((t - over(i)) / 900.0);
            look.heat = (prev + (base_heat - prev) * smooth((age + LEAD) / 350.0)) * (1.0 - quiet) + 0.15 * quiet;
            // Renkler her satırda yer değiştirir; sahne hiç aynı kalmaz.
            let turn = |k: usize| -> [Rgb; 3] { std::array::from_fn(|j| inp.pal[(j + k) % 3]) };
            let (a, b) = (turn(i.saturating_sub(1)), turn(i));
            let k = smooth((age + LEAD) / 420.0);
            look.pal = std::array::from_fn(|j| mix(a[j], b[j], k));
            let long_enough = i == 0 || l.start.saturating_sub(ly.lines[i - 1].start) > 900;
            if l.hot && long_enough && age >= 0.0 && !inp.gentle {
                look.flash = 0.20 * (-age / 150.0).exp();
            }
            if l.hot && age >= 0.0 {
                look.ring_age = age / 1000.0;
            }
            look.bars = if !matches!(inp.scene, Scene::Deniz | Scene::Derin | Scene::Yol) { 0.0 } else { 1.0 } * (1.0 - smooth((look.heat - 0.35) / 0.4)) * smooth((t - ly.lines[0].start as f32 + 600.0) / 600.0) * (1.0 - quiet);
        } else {
            look.heat = 0.15;
        }
        look.zoom = 1.0 + 0.035 * pulse * (0.4 + look.heat) + 0.03 * (inp.time * 0.21).sin();

        let mut plan_from = cur.map_or(0, |i| i.saturating_sub(1));
        match inp.scene {
            Scene::Punk => self.punk(inp, cur, &over, &mut look, pulse, &mut out),
            Scene::Manga => self.manga(inp, cur, &over, pulse, &mut out),
            Scene::Defter => self.notebook(inp, cur, &over, pulse, &mut out),
            Scene::Neon | Scene::Orman => self.scenery(inp, &look, &mut out),
            Scene::Tv => {
                // Her satırda kısa karıncalanma; nakaratta kanal değişir gibi güçlü
                let age = cur.map_or(9e9, |i| t - ly.lines[i].start as f32 + LEAD);
                look.burst = (-age / 130.0).exp() * if look.heat > 0.6 { 1.0 } else { 0.4 } * soft;
            }
            _ => {}
        }
        let decor = out.len();
        let own = inp.scene == Scene::Derin || inp.scene.flat();
        if inp.scene == Scene::Derin {
            shake = self.corridor(inp, cur, &mut look, soft, &mut out);
        }
        while let Some(end) = cur.filter(|_| ly.synced && !own) {
            if plan_from > end {
                break;
            }
            if t < over(plan_from) + OUT {
                self.plan(plan_from);
                let leave = clamp01((t - over(plan_from)) / OUT);
                let s = Shot { w: self.w, h: self.h, t, line: &ly.lines[plan_from], no: plan_from, leave, lead: LEAD, pal: look.pal, pulse, bass: bass * soft, soft, time: inp.time };
                let hit = s.play(&self.plans[&plan_from], &mut out);
                if plan_from == end {
                    shake = hit;
                }
            }
            plan_from += 1;
        }
        // Bir sonraki satır önceden hazırlansın ki gelirken takılmasın.
        if let Some(n) = cur.map(|i| i + 1).or(Some(0)).filter(|n| ly.synced && *n < ly.lines.len()) {
            if ly.lines[n].start as f32 - t < 1500.0 {
                self.plan(n);
            }
        }

        if inp.scene == Scene::Yol {
            self.street(&look, &mut out);
        }
        if inp.scene == Scene::Neon {
            self.signs(&look, &mut out, decor);
        }

        // Söz yokken: güneş ve şarkının adı
        let first = ly.lines.first().map_or(f32::MAX, |l| l.start as f32);
        let next_start = match cur {
            Some(i) => ly.lines.get(i + 1).map_or(f32::MAX, |l| l.start as f32),
            None if ly.synced => first,
            None => f32::MAX,
        };
        let since = cur.map_or(1e6, |i| t - over(i) - OUT);
        let room = next_start - cur.map_or(0.0, over) > 5000.0;
        if !singing && room {
            let a = smooth(since / 700.0) * smooth((next_start - t - LEAD) / 500.0);
            look.sun = if matches!(inp.scene, Scene::Deniz | Scene::Derin | Scene::Kaset | Scene::Tv) { a } else { 0.0 };
            self.title(inp, a, pulse, level, &mut out);
        }

        if matches!(inp.scene, Scene::Kaset | Scene::Tv) {
            self.recorder(inp, &mut out);
        }
        let m = self.h * 0.5;
        look.shift = (shake.0 / m * soft, shake.1 / m * soft);
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        // Kâğıtta kamera yoktur; oradaki hareket sahnenin kendisinde
        if inp.scene.flat() {
            return (out, look);
        }
        for d in &mut out {
            // Kamera: hep birlikte yakınlaşır ve sarsılır
            d.x = cx + (d.x - cx) * look.zoom + shake.0 * soft;
            d.y = cy + (d.y - cy) * look.zoom + shake.1 * soft;
            d.m = d.m.map(|v| v * look.zoom);
        }
        (out, look)
    }

    /// Kamera, boşlukta asılı satırların arasından geçer; her satır kendi yerinde ve açısında durur.
    fn corridor(&mut self, inp: &Input, cur: Option<usize>, look: &mut Look, soft: f32, out: &mut Vec<Draw>) -> (f32, f32) {
        let ly = self.lyrics.clone();
        if !ly.synced {
            look.travel = inp.time * 0.12;
            return (0.0, 0.0);
        }
        const GAP: f32 = 2.7;
        // Satırın yeri: x, y, derinlik, dönüş, yatış. Birim ekran yüksekliği.
        let place = |i: usize| {
            let r = |k: u32| rnd(i as u32 * 7 + k) * 2.0 - 1.0;
            (r(1) * 0.85, r(2) * 0.42, i as f32 * GAP, r(3) * 0.42, r(4) * 0.07)
        };
        let t = inp.pos;
        let (i, k) = match cur {
            Some(i) => (i, (t - ly.lines[i].start as f32 + 130.0) / 780.0),
            None => (0, -1.0),
        };
        let (a, b) = (place(i.saturating_sub(1)), place(i));
        let k = clamp01(k);
        // Yavaş kalkıp yumuşak duran geçiş
        let e = if k < 0.5 { 4.0 * k * k * k } else { 1.0 - (2.0 - 2.0 * k).powi(3) / 2.0 };
        let l = |x: f32, y: f32| x + (y - x) * e;
        let since = cur.map_or(0.0, |i| (t - ly.lines[i].start as f32).max(0.0) / 1000.0);
        let start = if cur.is_none() || i == 0 { (1.0 - e) * 1.6 } else { 0.0 };
        let s = inp.time;
        let yaw = -l(a.3, b.3) * 0.55 + 0.05 * (s * 0.31).sin();
        // Kamera baktığı satırın tam karşısında, biraz gerisinde durur
        let back_off = 1.22 + start - (since * 0.030).min(0.22) + 0.35 * (e * std::f32::consts::PI).sin();
        let cam = [
            l(a.0, b.0) - back_off * yaw.sin() + 0.05 * (s * 0.43).sin(),
            l(a.1, b.1) + 0.035 * (s * 0.57).cos() - 0.10 * (e * std::f32::consts::PI).sin(),
            l(a.2, b.2) - back_off * yaw.cos(),
        ];
        let roll = l(a.4, b.4) * 0.7 + 0.05 * (e * std::f32::consts::PI).sin();
        look.travel = cam[2];
        look.zoom = 1.0;
        let (h, cx, cy) = (self.h, self.w / 2.0, self.h / 2.0);
        let (sy, cyaw) = yaw.sin_cos();
        let (sr, cr) = roll.sin_cos();
        let project = |p: [f32; 3]| {
            let q = [p[0] - cam[0], p[1] - cam[1], p[2] - cam[2]];
            let (x, z) = (q[0] * cyaw - q[2] * sy, q[0] * sy + q[2] * cyaw);
            let f = 1.25 / z.max(0.05);
            let (x, y) = (x * f, q[1] * f);
            ((cx + (x * cr - y * sr) * h, cy + (x * sr + y * cr) * h), z)
        };
        let mut shake = 0.0f32;
        let last = (i + 3).min(ly.lines.len());
        for n in (i.saturating_sub(1)..last).rev() {
            self.plan(n);
            let (px, py, pz, pyaw, proll) = place(n);
            let (ys, yc) = pyaw.sin_cos();
            let (rs, rc) = proll.sin_cos();
            let line = &ly.lines[n];
            let active = cur == Some(n);
            for p in &self.plans[&n].pieces {
                let sung = if active || cur.is_some_and(|c| n < c) { clamp01((t - p.at) / (p.end - p.at).clamp(90.0, 500.0)) } else { 0.0 };
                let ago = (t - p.at) / 1000.0;
                let hit = if active && ago >= 0.0 { (-ago * 5.5).exp() } else { 0.0 };
                if line.hot && active {
                    shake = shake.max(0.6 * (-ago.max(0.0) * 9.0).exp() * if ago >= 0.0 { 1.0 } else { 0.0 });
                }
                let pop = 1.0 + 0.13 * hit;
                for g in &p.s.glyphs {
                    let (hw, hh) = (g.sprite.w as f32 / 2.0, g.sprite.h as f32 / 2.0);
                    let (gx, gy) = ((p.x + (g.x + hw) * pop) / h, (p.y + (g.y + hh) * pop) / h);
                    let world = |dx: f32, dy: f32, dz: f32| {
                        let (x, y) = ((gx + dx) * rc - (gy + dy) * rs, (gx + dx) * rs + (gy + dy) * rc);
                        [px + x * yc - dz * ys, py + y, pz + x * ys + dz * yc - 0.10 * hit]
                    };
                    let ((x, y), z) = project(world(0.0, 0.0, 0.0));
                    if z < 0.16 {
                        continue;
                    }
                    let near = clamp01((z - 0.16) * 2.4);
                    let far = clamp01(1.25 - (z - 1.25) * 0.17);
                    let a = near * far * if active { 0.55 + 0.45 * sung } else { 0.26 };
                    const D: f32 = 0.02;
                    let ((x1, y1), _) = project(world(D, 0.0, 0.0));
                    let ((x2, y2), _) = project(world(0.0, D, 0.0));
                    let q = pop / (D * h);
                    let m = [(x1 - x) * q, (x2 - x) * q, (y1 - y) * q, (y2 - y) * q];
                    let c = mix(mix(WHITE, look.pal[2], 0.45), mix(WHITE, look.pal[1], 0.15 + 0.6 * hit), sung);
                    let base = Draw { sprite: g.sprite.clone(), ox: -hw, oy: -hh, x, y, m, color: c, alpha: a, glow: 0.0, split: 0.0 };
                    if active {
                        // Harfin kalınlığı: arkaya doğru koyulaşan katmanlar
                        for s in (1..=6).rev() {
                            let ((ex, ey), _) = project(world(0.0, 0.0, s as f32 * 0.0075));
                            let dark = mix(look.pal[1], INK, 0.35 + s as f32 * 0.09);
                            out.push(Draw { sprite: g.sprite.clone(), x: ex, y: ey, color: dark, alpha: near * sung * sung, ..base });
                        }
                    }
                    out.push(Draw { glow: if active { 0.25 + sung * 0.35 + 1.1 * hit } else { 0.18 }, split: self.w * 0.005 * hit * soft * if line.hot { 1.0 } else { 0.0 }, ..base });
                }
            }
        }
        let q = s * 61.0;
        (self.h * 0.012 * shake * q.sin(), self.h * 0.012 * shake * (q * 1.31).sin())
    }

    /// Yazıyı ufkun üstüne kaldırır, kalınlık verir ve asfalta yansıtır.
    fn street(&self, look: &Look, out: &mut Vec<Draw>) {
        let (h, cy) = (self.h, self.h / 2.0);
        let ground = cy + HORIZON * h * 0.5 + h * 0.055;
        let lift = h * 0.115;
        let sway = 0.018 * (look.time * 0.33).sin();
        let front = std::mem::take(out);
        for d in &front {
            let y = d.y - lift;
            // Yansıma: dikeyde ters, biraz basık ve soluk
            let ry = ground + (ground - y) * 0.86;
            let fade = clamp01(1.0 - (ry - ground) / (h * 0.62));
            if d.glow > 0.0 && ry < h * 1.3 {
                out.push(Draw { sprite: d.sprite.clone(), y: ry, m: [d.m[0], -d.m[1] * 0.86, d.m[2], -d.m[3] * 0.86], color: mix(d.color, look.pal[2], 0.35), alpha: d.alpha * 0.20 * fade, glow: 0.0, split: 0.0, ..*d });
            }
        }
        for d in front {
            let y = d.y - lift;
            let m = [d.m[0], d.m[1] + sway * d.m[0], d.m[2], d.m[3]];
            if d.glow > 0.0 && d.alpha > 0.7 {
                for s in (1..=5).rev() {
                    let k = s as f32 * h * 0.0021;
                    out.push(Draw { sprite: d.sprite.clone(), x: d.x + k * (0.5 + sway * 20.0), y: y + k, m, color: mix(look.pal[0], INK, 0.45 + s as f32 * 0.07), alpha: d.alpha, glow: 0.0, split: 0.0, ..d });
                }
            }
            out.push(Draw { y, m, ..d });
        }
    }

    /// Kaset sahnesindeki kayıt yazısı.
    fn recorder(&mut self, inp: &Input, out: &mut Vec<Draw>) {
        let s = (inp.pos.max(0.0) / 1000.0) as u32;
        let text = if inp.scene == Scene::Tv {
            let line = self.lyrics.at(inp.pos.max(0.0) as u64).unwrap_or(0);
            format!("KANAL {:02}", 1 + self.lyrics.lines.iter().take(line + 1).filter(|l| l.hot).count() % 12)
        } else {
            format!("OYNAT  {:02}:{:02}", s / 60, s % 60)
        };
        if self.osd.as_ref().is_none_or(|o| o.0 != text) {
            let v = self.ty.shape(&text, Face::Wide, self.h * 0.036);
            self.osd = Some((text, v));
        }
        let v = &self.osd.as_ref().unwrap().1;
        put(out, v, Xf::at(self.h * if inp.scene == Scene::Tv { 0.16 } else { 0.07 } + v.w / 2.0, self.h * if inp.scene == Scene::Tv { 0.15 } else { 0.085 }), Ink { c: WHITE, a: 0.9, glow: 0.2, split: 0.0 });
    }

    fn title(&mut self, inp: &Input, a: f32, pulse: f32, level: f32, out: &mut Vec<Draw>) {
        let key = format!("{}\n{}", inp.title, inp.artist);
        if self.card.as_ref().is_none_or(|c| c.0 != key) {
            self.ty.prepare(&key);
            let words = |s: &str| s.split_whitespace().map(|w| (w.to_string(), 0.0, 0.0)).collect::<Vec<_>>();
            let (w, h) = (self.w, self.h);
            let mut v = self.fit(&words(&inp.title), Face::Wide, h * 0.115, w * 0.72, 3);
            let low = v.last().map_or(0.0, |p| p.y + p.s.px * 0.85);
            let artist = self.fit(&words(&inp.artist), Face::Wide, h * 0.042, w * 0.6, 1);
            v.extend(artist.into_iter().map(|p| Piece { y: low + h * 0.03, row: 99, ..p }));
            self.card = Some((key, v));
        }
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        for (i, p) in self.card.as_ref().unwrap().1.iter().enumerate() {
            let small = p.row == 99;
            let y = cy - self.h * 0.02 + p.y + (1.0 - a) * self.h * 0.04 + (inp.time * 0.9 + i as f32 * 0.5).sin() * self.h * 0.004;
            let paper = matches!(inp.scene, Scene::Manga | Scene::Defter);
            let ink = Ink { c: if paper { INK } else if small { mix(WHITE, inp.pal[1], 0.45) } else { WHITE }, a: a * if small { 0.85 } else { 1.0 }, glow: if small { 0.3 } else { 0.55 + 0.7 * pulse + 0.3 * level }, split: 0.0 };
            put(out, &p.s, Xf { s: 1.0 + 0.02 * pulse, ..Xf::at(cx + p.x, y) }, ink);
        }
    }
}

/// Tek satırın o andaki hâli.
struct Shot<'a> {
    w: f32,
    h: f32,
    t: f32,
    line: &'a Line,
    no: usize,
    leave: f32,
    lead: f32,
    pal: [Rgb; 3],
    pulse: f32,
    bass: f32,
    soft: f32,
    time: f32,
}

impl Shot<'_> {
    /// Satırı çizer, kameranın sarsıntısını döndürür.
    fn play(&self, plan: &Plan, out: &mut Vec<Draw>) -> (f32, f32) {
        let (cx, cy) = (self.w / 2.0, self.h / 2.0);
        // Satırın başından beri geçen süre; giriş payı dâhil, hep >= 0
        let age = (self.t - self.line.start as f32 + self.lead).max(0.0);
        let gone = self.leave;
        let stay = 1.0 - smooth(gone);
        let accent = mix(self.pal[1], WHITE, 0.18);
        let sung = |p: &Piece| clamp01((self.t - p.at) / (p.end - p.at).clamp(90.0, 500.0));
        let since = |p: &Piece| (self.t - p.at) / 1000.0;
        let mut kick = 0.0f32;
        match plan.kind {
            Flow => {
                for (i, p) in plan.pieces.iter().enumerate() {
                    let a = smooth((age - i as f32 * 34.0) / 280.0);
                    let k = sung(p);
                    let hit = if since(p) >= 0.0 { (-since(p) * 6.0).exp() } else { 0.0 };
                    let y = cy + p.y + (1.0 - expo((age - i as f32 * 34.0) / 520.0)) * p.s.px * 0.7 - gone * gone * p.s.px * 0.9;
                    let c = mix(mix(WHITE, self.pal[2], 0.25), mix(WHITE, accent, 0.25 + 0.6 * hit), k);
                    let ink = Ink { c, a: a * stay * (0.34 + 0.66 * k), glow: k * (0.45 + 1.5 * hit + 0.35 * self.pulse), split: 0.0 };
                    let s = 1.0 + 0.09 * hit + age * 0.000012;
                    put(out, &p.s, Xf { s, ..Xf::at(cx + p.x, y - hit * p.s.px * 0.05) }, ink);
                }
            }
            Wave => {
                let mut n = 0;
                for p in &plan.pieces {
                    let k = sung(p);
                    let hit = if since(p) >= 0.0 { (-since(p) * 4.5).exp() } else { 0.0 };
                    for g in 0..p.s.glyphs.len() {
                        let gx = p.x + p.s.glyphs[g].x;
                        let ph = gx / self.h * 5.2 - self.time * 2.6;
                        let amp = p.s.px * (0.10 + 0.13 * self.bass + 0.16 * hit);
                        let a = smooth((age - n as f32 * 13.0) / 260.0);
                        let rise = (1.0 - back((age - n as f32 * 13.0) / 460.0)) * p.s.px * 1.1;
                        let fall = gone * gone * self.h * (0.10 + 0.25 * rnd(n));
                        let tint = 0.5 + 0.5 * (ph * 0.5).sin();
                        let c = mix(mix(self.pal[1], self.pal[2], tint), WHITE, 0.35 + 0.5 * k);
                        let x = Xf { x: cx + p.x, y: cy + p.y + ph.sin() * amp + rise + fall, rot: ph.cos() * 0.09, ..Xf::at(0.0, 0.0) };
                        put_glyph(out, &p.s, g, x, Ink { c, a: a * stay * (0.42 + 0.58 * k), glow: 0.25 + k * (0.45 + 1.1 * hit), split: 0.0 });
                        n += 1;
                    }
                }
            }
            Gather => {
                let mut n = 0;
                for p in &plan.pieces {
                    let k = sung(p);
                    let hit = if since(p) >= 0.0 { (-since(p) * 6.0).exp() } else { 0.0 };
                    for g in 0..p.s.glyphs.len() {
                        let seed = self.no as u32 * 977 + n * 5;
                        let e = expo((age - n as f32 * 9.0) / 620.0);
                        let ang = rnd(seed) * std::f32::consts::TAU;
                        let far = (1.0 - e) * self.w * (0.25 + 0.45 * rnd(seed + 1)) + gone * gone * self.w * (0.18 + 0.5 * rnd(seed + 2));
                        let x = Xf {
                            x: cx + p.x + ang.cos() * far,
                            y: cy + p.y + ang.sin() * far * 0.62,
                            s: 1.0 + (1.0 - e) * 1.4 + gone * 0.7 + 0.07 * hit,
                            rot: ((1.0 - e) * 3.2 + gone * 1.8) * (rnd(seed + 3) - 0.5) * 2.0,
                            skew: 0.0,
                        };
                        let c = mix(WHITE, accent, 0.75 * hit + (1.0 - e) * 0.8);
                        put_glyph(out, &p.s, g, x, Ink { c, a: smooth(e * 1.3) * stay * (0.5 + 0.5 * k), glow: 0.3 + (1.0 - e) * 1.2 + k * (0.3 + 1.3 * hit), split: 0.0 });
                        n += 1;
                    }
                }
            }
            Slam => {
                let now = plan.hits.iter().rposition(|h| self.t + 40.0 >= h.2);
                for (j, &(a, b, at)) in plan.hits.iter().enumerate() {
                    let Some(now) = now else { break };
                    if j > now || j + 2 < now {
                        continue;
                    }
                    let side = if (j + self.no) % 2 == 0 { 1.0 } else { -1.0 };
                    let old = self.t + 40.0 - at;
                    let c = match (j + self.no) % 3 {
                        0 => WHITE,
                        1 => accent,
                        _ => mix(self.pal[2], WHITE, 0.3),
                    };
                    if j < now {
                        // Önceki kelime büyüyüp saydamlaşarak kameranın içinden geçer
                        let ex = self.t + 40.0 - plan.hits[j + 1].2;
                        let al = 0.42 * (-ex / 95.0).exp() * stay;
                        for p in &plan.pieces[a..b] {
                            let s = 1.0 + ex * 0.0052;
                            put(out, &p.s, Xf { s, ..Xf::at(cx + p.x * s, cy + p.y * s) }, Ink { c, a: al, glow: al, split: 0.0 });
                        }
                        continue;
                    }
                    let e = expo(old / 230.0);
                    let hit = (-old / 120.0).exp();
                    kick = kick.max(hit);
                    let rot = side * (0.05 * (1.0 - e) + 0.022);
                    let s = (1.0 + 1.7 * (1.0 - e)) * (1.0 + old * 0.00005 + 0.03 * self.pulse) * (1.0 + gone * gone * 1.6);
                    let split = (self.w * 0.013 * hit + self.w * 0.004 * self.pulse) * self.soft;
                    // İki soluk kopya hareket bulanıklığı verir
                    for (q, al) in [(0.16, 0.16), (0.08, 0.26), (0.0, 1.0)] {
                        let s = s * (1.0 + q * (1.0 - e) * 3.0 + q * gone * 2.0);
                        if al < 1.0 && e > 0.97 && gone == 0.0 {
                            continue;
                        }
                        let (sn, cs) = rot.sin_cos();
                        for p in &plan.pieces[a..b] {
                            let x = Xf { x: cx + (p.x * cs - p.y * sn) * s, y: cy + (p.x * sn + p.y * cs) * s, s, rot, skew: 0.0 };
                            put(out, &p.s, x, Ink { c, a: smooth((e - 0.25) / 0.5) * al * stay, glow: if al == 1.0 { 0.32 + 0.9 * hit * e * e + 0.35 * self.pulse } else { 0.0 }, split: if al == 1.0 { split } else { 0.0 } });
                        }
                    }
                }
            }
            Stack => {
                let rows = plan.pieces.last().map_or(1, |p| p.row + 1);
                for p in &plan.pieces {
                    let side = if (p.row + self.no) % 2 == 0 { 1.0 } else { -1.0 };
                    let first = plan.pieces.iter().find(|q| q.row == p.row).map_or(p.at, |q| q.at);
                    let ra = (self.t + 90.0 - first).max(0.0);
                    let e = expo(ra / 420.0);
                    let hit = if since(p) >= 0.0 { (-since(p) * 7.0).exp() } else { 0.0 };
                    if p.row > 0 && self.t >= first {
                        kick = kick.max(0.5 * (-(self.t - first) / 110.0).exp());
                    }
                    let c = if (p.row + self.no) % 2 == 0 { WHITE } else { accent };
                    let k = sung(p);
                    let away = side * self.w * 0.9 * (1.0 - e);
                    let s = 1.0 + gone * gone * 1.8 + 0.035 * hit;
                    let drift = side * (age * 0.004).min(14.0) * self.h / 1080.0;
                    for (q, al) in [(0.10, 0.18), (0.05, 0.28), (0.0, 1.0)] {
                        if al < 1.0 && e > 0.985 {
                            continue;
                        }
                        let x = Xf { x: cx + p.x * s + away * (1.0 + q * 2.0) + drift, y: cy + p.y * s, s, rot: 0.0, skew: -side * 0.22 * (1.0 - e) };
                        put(out, &p.s, x, Ink { c, a: al * stay * clamp01(ra / 60.0) * (0.55 + 0.45 * k), glow: if al == 1.0 { 0.12 + 1.0 * hit + 0.25 * self.pulse / rows as f32 } else { 0.0 }, split: if al == 1.0 { self.w * 0.007 * hit * self.soft } else { 0.0 } });
                    }
                }
            }
            Echo => {
                let e = expo(age / 500.0);
                let open = back(age / 700.0) * (1.0 + 0.10 * self.pulse);
                let rows = plan.pieces.last().map_or(1, |p| p.row + 1) as f32;
                let px = plan.pieces.first().map_or(1.0, |p| p.s.px);
                kick = if self.t >= self.line.start as f32 { 0.7 * (-(self.t - self.line.start as f32) / 120.0).exp() } else { 0.0 };
                for ring in (0..=3).rev() {
                    for dir in [-1.0f32, 1.0] {
                        if ring == 0 && dir < 0.0 {
                            continue;
                        }
                        let off = dir * ring as f32 * px * 1.02 * rows * open * (1.0 + gone * 0.8);
                        let slide = dir * ring as f32 * (self.time * 0.8 + ring as f32).sin() * self.w * 0.012;
                        for p in &plan.pieces {
                            let k = sung(p);
                            let hit = if since(p) >= 0.0 { (-since(p) * 6.0).exp() } else { 0.0 };
                            let ink = if ring == 0 {
                                Ink { c: mix(WHITE, accent, 0.7 * hit), a: e * stay * (0.45 + 0.55 * k), glow: 0.15 + k * (0.35 + 1.2 * hit), split: self.w * 0.006 * hit * self.soft }
                            } else {
                                let c = if ring % 2 == 1 { self.pal[1] } else { self.pal[2] };
                                Ink { c, a: e * stay * (0.40 / ring as f32) * (0.45 + 0.55 * k + 0.5 * self.pulse), glow: 0.10, split: 0.0 }
                            };
                            let s = 1.0 + 0.05 * hit + gone * gone * 0.5;
                            put(out, &p.s, Xf { s, ..Xf::at(cx + p.x * (1.0 + gone * 0.5) + slide, cy + p.y + off) }, ink);
                        }
                    }
                }
            }
        }
        let q = self.time * 61.0;
        let m = self.h * 0.016 * kick * (1.0 - gone);
        (m * q.sin(), m * (q * 1.31 + 1.0).sin())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_do_not_repeat_and_choruses_are_strong() {
        let src: String = (0..30).map(|i| format!("[00:{:02}.00]{}\n", i * 2, if i % 5 == 4 { "bu satır hep döner" } else { ["bir deneme", "uzun bir deneme satırı daha", "kısa"][i % 3] }.to_string() + if i % 5 == 4 { "" } else { ["a", "b", "c", "d", "e", "f", "g"][i % 7] })).collect();
        let l = Lyrics::parse_lrc(&src, 70_000);
        let m = pick(&l.lines, Scene::Deniz);
        assert!(m.windows(2).all(|w| w[0] != w[1]), "{m:?}");
        for (l, m) in l.lines.iter().zip(&m).filter(|(l, _)| l.text == "bu satır hep döner") {
            assert!(l.hot && matches!(m, Slam | Stack | Echo));
        }
    }

    #[test]
    fn every_moment_can_be_drawn() {
        let l = Arc::new(Lyrics::parse_lrc("[00:02.00]ilk satır geldi\n[00:02.10]hızlı\n[00:05.00]nakarat gibi satır\n[00:09.00]\n[00:20.00]nakarat gibi satır\n[00:22.00]日本語のテスト ок 👋 مرحبا\n[00:24.00]çokuzunbirkelimebuekranasığmazsanırsambakalımneolacakşimdi", 30_000));
        for (gentle, scene) in std::iter::once((true, Scene::Deniz)).chain(Scene::ALL.map(|s| (false, s))) {
            let mut d = Director::new(640, 360);
            for ms in (0..32_000).step_by(37) {
                let (draws, look) = d.frame(&Input { lyrics: l.clone(), title: "Deneme".into(), artist: "Test".into(), pal: [[0.4; 3]; 3], pos: ms as f32, time: ms as f32 / 1000.0, heard: Reading::default(), gentle, scene });
                assert!(look.zoom.is_finite() && look.heat.is_finite());
                assert!(draws.iter().all(|d| d.x.is_finite() && d.y.is_finite() && d.m.iter().all(|v| v.is_finite()) && d.alpha <= 1.001));
                assert!(!gentle || look.flash == 0.0);
            }
        }
    }
}

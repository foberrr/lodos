//! İşlemciyle çalışan küçük bir ışık motoru. Yumuşak olan her şey (gökyüzü, parıltı,
//! ışık huzmesi) küçük bir resimde hesaplanıp büyütülür, yazı tam çözünürlükte
//! üstüne konur. Ekran kartı belleği kullanmadan parlak bir görüntü böyle çıkıyor.
use super::text::Sprite;
use std::sync::Arc;

pub type Rgb = [f32; 3];
/// Geniş hâlenin, küçük resme göre ayrıca küçültülme oranı
const R: usize = 4;

pub struct Draw {
    pub sprite: Arc<Sprite>,
    /// Harfin sol üst köşesinin dönme merkezine uzaklığı
    pub ox: f32,
    pub oy: f32,
    /// Dönme merkezinin ekrandaki yeri
    pub x: f32,
    pub y: f32,
    /// 2x2 dönüşüm: [a b; c d]
    pub m: [f32; 4],
    pub color: Rgb,
    pub alpha: f32,
    pub glow: f32,
    /// Kırmızı ve maviyi yana kaydırma, piksel
    pub split: f32,
}

/// Bir karenin ışık ayarları.
#[derive(Clone, Default)]
pub struct Look {
    pub back: Option<std::sync::Arc<Back>>,
    /// Zeminin kayması, piksel
    pub jog: (i32, i32),
    /// Televizyonda kanal değişme karıncalanması
    pub burst: f32,
    pub time: f32,
    pub pal: [Rgb; 3],
    pub heat: f32,
    pub level: f32,
    pub bass: f32,
    pub pulse: f32,
    pub flash: f32,
    pub ring_age: f32,
    pub sun: f32,
    pub bars: f32,
    pub zoom: f32,
    pub shift: (f32, f32),
    pub scene: Scene,
    /// Derinlikte ilerleme; yıldızlar buna göre akar
    pub travel: f32,
}

/// Aura'nın sahneleri
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Scene {
    #[default]
    Deniz,
    /// Kamera, uzayda asılı satırların arasından süzülür
    Derin,
    /// Islak gece yolu; yazı ve ışıklar asfalta yansır
    Yol,
    /// Eski kaset görüntüsü
    Kaset,
    /// Punk kolaj: buruşuk kâğıt, kesme harfler, sprey
    Punk,
    Manga,
    Defter,
    SuAlti,
    Neon,
    /// Tüplü televizyon
    Tv,
    /// Sisli, karanlık orman
    Orman,
}

impl Scene {
    pub const ALL: [Scene; 11] = [Scene::Deniz, Scene::Derin, Scene::Yol, Scene::Kaset, Scene::Punk, Scene::Manga, Scene::Defter, Scene::SuAlti, Scene::Neon, Scene::Tv, Scene::Orman];

    /// Işık motoru yerine düz kâğıt üstüne çizilenler
    pub fn flat(self) -> bool {
        matches!(self, Scene::Punk | Scene::Manga | Scene::Defter)
    }
}

/// Hazır zemin resmi; kenarında sallanma payı vardır.
pub struct Back {
    pub w: usize,
    pub h: usize,
    pub pad: usize,
    pub rgb: Vec<u8>,
}

/// Yol sahnesinde ufkun yüksekliği (ekranın ortası sıfır, altı artı)
pub const HORIZON: f32 = 0.30;

pub struct Painter {
    w: usize,
    h: usize,
    /// Işık resminin küçültme oranı; ışık hep yaklaşık 190 satırda hesaplanır
    q: usize,
    sw: usize,
    sh: usize,
    soft: Vec<Rgb>,
    glow: Vec<Rgb>,
    tmp: Vec<Rgb>,
    small: Vec<Rgb>,
    streak: Vec<Rgb>,
    small_tmp: Vec<Rgb>,
    threads: usize,
    grain: Vec<i8>,
}

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    (x ^ (x >> 15)) as f32 / u32::MAX as f32
}

/// Hızlı sinüs: görsel için yeterli doğrulukta (hata < 0,002).
#[inline]
fn sin(x: f32) -> f32 {
    let t = x * (1.0 / std::f32::consts::TAU);
    let t = t - (t + 0.5).floor();
    let y = 8.0 * t - 16.0 * t * t.abs();
    y * (0.775 + 0.225 * y.abs())
}

/// Satırları iş parçacıklarına böler.
fn rows<T: Send>(buf: &mut [T], width: usize, threads: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let h = buf.len() / width;
    let per = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let mut parts = buf.chunks_mut(per * width).enumerate();
        let first = parts.next();
        for (i, part) in parts {
            let f = &f;
            s.spawn(move || {
                for (y, row) in part.chunks_mut(width).enumerate() {
                    f(i * per + y, row);
                }
            });
        }
        if let Some((_, part)) = first {
            for (y, row) in part.chunks_mut(width).enumerate() {
                f(y, row);
            }
        }
    });
}

/// Yatay kutu bulanıklığı; dikeyi için tampon çevrilir.
fn blur_rows(src: &[Rgb], dst: &mut [Rgb], w: usize, r: usize) {
    let k = 1.0 / (2 * r + 1) as f32;
    for (s, d) in src.chunks_exact(w).zip(dst.chunks_exact_mut(w)) {
        let mut a = [0f32; 3];
        for p in s.iter().take(r.min(w)) {
            (0..3).for_each(|c| a[c] += p[c]);
        }
        for x in 0..w {
            if let Some(p) = s.get(x + r) {
                (0..3).for_each(|c| a[c] += p[c]);
            }
            if x > r {
                let p = s[x - r - 1];
                (0..3).for_each(|c| a[c] -= p[c]);
            }
            d[x] = a.map(|v| v * k);
        }
    }
}

fn blur_cols(src: &[Rgb], dst: &mut [Rgb], w: usize, r: usize) {
    let h = src.len() / w;
    let k = 1.0 / (2 * r + 1) as f32;
    let mut a = vec![[0f32; 3]; w];
    let add = |a: &mut [Rgb], y: usize, sign: f32| {
        for (a, p) in a.iter_mut().zip(&src[y * w..(y + 1) * w]) {
            (0..3).for_each(|c| a[c] += p[c] * sign);
        }
    };
    (0..r.min(h)).for_each(|y| add(&mut a, y, 1.0));
    for y in 0..h {
        if y + r < h {
            add(&mut a, y + r, 1.0);
        }
        if y > r {
            add(&mut a, y - r - 1, -1.0);
        }
        for (d, a) in dst[y * w..(y + 1) * w].iter_mut().zip(&a) {
            *d = a.map(|v| v * k);
        }
    }
}

fn sample(b: &[Rgb], w: usize, h: usize, x: f32, y: f32) -> Rgb {
    let (x, y) = (x.clamp(0.0, w as f32 - 1.001), y.clamp(0.0, h as f32 - 1.001));
    let (xi, yi) = (x as usize, y as usize);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (x1, y1) = ((xi + 1).min(w - 1), (yi + 1).min(h - 1));
    let (a, b2, c, d) = (b[yi * w + xi], b[yi * w + x1], b[y1 * w + xi], b[y1 * w + x1]);
    std::array::from_fn(|i| {
        let top = a[i] + (b2[i] - a[i]) * fx;
        let bot = c[i] + (d[i] - c[i]) * fx;
        top + (bot - top) * fy
    })
}

/// 16.16 sabit noktalı koordinatla harf resminden yumuşak okur; sonuç 0-255.
#[inline(always)]
fn mask(s: &Sprite, u: i32, v: i32) -> u32 {
    let (x, y) = ((u >> 16) as usize, (v >> 16) as usize);
    // Eksi değerler çok büyük sayıya döner, tek karşılaştırma ikisini de eler
    if x >= s.w - 1 || y >= s.h - 1 {
        return 0;
    }
    let (fx, fy) = (((u >> 8) & 255) as u32, ((v >> 8) & 255) as u32);
    let i = y * s.w + x;
    let (a, b) = (&s.mask[i..i + 2], &s.mask[i + s.w..i + s.w + 2]);
    let top = a[0] as u32 * (256 - fx) + a[1] as u32 * fx;
    let bot = b[0] as u32 * (256 - fx) + b[1] as u32 * fx;
    (top * (256 - fy) + bot * fy) >> 16
}

/// Çizimin ekrandaki sınırları ve ters dönüşümü, `k` ile ölçeklenmiş.
struct Placed<'a> {
    d: &'a Draw,
    x: f32,
    y: f32,
    inv: [f32; 4],
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
}

fn place(d: &Draw, k: f32, w: usize, h: usize, pad: f32) -> Option<Placed<'_>> {
    let m = d.m.map(|v| v * k);
    let det = m[0] * m[3] - m[1] * m[2];
    if d.alpha < 0.004 || det.abs() < 1e-5 {
        return None;
    }
    let (x, y) = (d.x * k, d.y * k);
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (lx, ly) = (d.ox + u * d.sprite.w as f32, d.oy + v * d.sprite.h as f32);
        let (px, py) = (x + m[0] * lx + m[1] * ly, y + m[2] * lx + m[3] * ly);
        lo = (lo.0.min(px), lo.1.min(py));
        hi = (hi.0.max(px), hi.1.max(py));
    }
    let p = Placed {
        d,
        x,
        y,
        inv: [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det],
        x0: (lo.0 - pad - 1.0).max(0.0) as i32,
        x1: (hi.0 + pad + 2.0).min(w as f32) as i32,
        y0: (lo.1 - 1.0).max(0.0) as i32,
        y1: (hi.1 + 2.0).min(h as f32) as i32,
    };
    (p.x0 < p.x1 && p.y0 < p.y1).then_some(p)
}

impl Placed<'_> {
    /// Satırın ilk pikselinin harf içindeki yeri; sonrakiler `step` eklenerek bulunur.
    fn uv(&self, y: i32) -> (i32, i32) {
        let (dx, dy) = (self.x0 as f32 + 0.5 - self.x, y as f32 + 0.5 - self.y);
        let u = self.inv[0] * dx + self.inv[1] * dy - self.d.ox - 0.5;
        let v = self.inv[2] * dx + self.inv[3] * dy - self.d.oy - 0.5;
        ((u * 65536.0) as i32, (v * 65536.0) as i32)
    }

    fn step(&self) -> (i32, i32) {
        ((self.inv[0] * 65536.0) as i32, (self.inv[2] * 65536.0) as i32)
    }
}

impl Painter {
    pub fn new(w: usize, h: usize) -> Self {
        let q = ((h as f32 / 190.0).round() as usize).clamp(2, 12);
        let (sw, sh) = (w.div_ceil(q) + 1, h.div_ceil(q) + 1);
        let n = sw * sh;
        let m = (sw.div_ceil(R) + 1) * (sh.div_ceil(R) + 1);
        Self {
            w,
            h,
            q,
            sw,
            sh,
            soft: vec![[0.0; 3]; n],
            glow: vec![[0.0; 3]; n],
            tmp: vec![[0.0; 3]; n],
            small: vec![[0.0; 3]; m],
            streak: vec![[0.0; 3]; m],
            small_tmp: vec![[0.0; 3]; m],
            threads: std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 8),
            grain: (0..8192u32).map(|i| (hash(i) * 7.0 - 3.5) as i8).collect(),
        }
    }

    #[cfg(feature = "testapi")]
    pub fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }

    pub fn paint(&mut self, out: &mut [u8], draws: &[Draw], l: &Look) {
        if l.scene.flat() {
            self.paper(out, l);
            self.letters(out, draws, l);
            return;
        }
        self.light(draws);
        self.sky(l);
        self.upscale(out, l);
        self.letters(out, draws, l);
        match l.scene {
            Scene::Kaset => self.tape(out, l),
            Scene::Tv => self.tube(out, l),
            Scene::SuAlti => self.ripple(out, l),
            _ => {}
        }
    }

    /// Yazının saçtığı ışığı hazırlar: yakın parıltı, geniş hâle, yatay mercek çizgisi.
    fn light(&mut self, draws: &[Draw]) {
        self.glow.fill([0.0; 3]);
        let (sw, sh) = (self.sw, self.sh);
        for p in draws.iter().filter(|d| d.glow > 0.0).filter_map(|d| place(d, 1.0 / self.q as f32, sw, sh, 0.0)) {
            let c = p.d.color.map(|v| v * p.d.alpha * p.d.glow);
            for y in p.y0..p.y1 {
                let row = &mut self.glow[y as usize * sw..][..sw];
                let ((mut u, mut v), (du, dv)) = (p.uv(y), p.step());
                for g in &mut row[p.x0 as usize..p.x1 as usize] {
                    let a = mask(&p.d.sprite, u, v);
                    if a > 0 {
                        let a = a as f32 / 255.0;
                        (0..3).for_each(|i| g[i] += c[i] * a);
                    }
                    (u, v) = (u.wrapping_add(du), v.wrapping_add(dv));
                }
            }
        }
        let (mw, mh) = (sw.div_ceil(R) + 1, sh.div_ceil(R) + 1);
        for y in 0..mh {
            for x in 0..mw {
                let mut a = [0f32; 3];
                for j in 0..R {
                    for i in 0..R {
                        let p = self.glow[(y * R + j).min(sh - 1) * sw + (x * R + i).min(sw - 1)];
                        (0..3).for_each(|c| a[c] += p[c]);
                    }
                }
                self.small[y * mw + x] = a.map(|v| v / (R * R) as f32);
            }
        }
        blur_rows(&self.small, &mut self.small_tmp, mw, mw / 7);
        blur_rows(&self.small_tmp, &mut self.streak, mw, mw / 11);
        for r in [mh / 14, mh / 9] {
            blur_rows(&self.small, &mut self.small_tmp, mw, r.max(1));
            blur_cols(&self.small_tmp, &mut self.small, mw, r.max(1));
        }
        for _ in 0..2 {
            blur_rows(&self.glow, &mut self.tmp, sw, 2);
            blur_cols(&self.tmp, &mut self.glow, sw, 2);
        }
    }

    fn sky(&mut self, l: &Look) {
        let (sw, sh) = (self.sw, self.sh);
        let (mw, mh) = (sw.div_ceil(R) + 1, sh.div_ceil(R) + 1);
        let asp = sw as f32 / sh as f32;
        let (glow, small, streak) = (&self.glow, &self.small, &self.streak);
        let t = l.time;
        let [c0, c1, c2] = l.pal;
        let gain = 0.40 + 0.72 * l.heat * l.heat + 0.34 * l.bass * (0.3 + l.heat);
        let hot = ((l.heat - 0.4) / 0.6).clamp(0.0, 1.0);
        rows(&mut self.soft, sw, self.threads, |yi, row| {
            for (xi, px) in row.iter_mut().enumerate() {
                // Ortası sıfır, yüksekliği 2 birim olan düzlem; kamera yakınlaşması dâhil
                let x = ((xi as f32 / sw as f32 * 2.0 - 1.0) * asp - l.shift.0) / l.zoom;
                let y = ((yi as f32 / sh as f32) * 2.0 - 1.0 - l.shift.1) / l.zoom;
                let r2 = x * x + y * y;
                let r = r2.sqrt();

                // Birbirini büken yavaş renk bulutları
                let qx = x + 0.42 * sin(1.6 * y + 0.23 * t) + 0.18 * sin(3.1 * y - 0.31 * t);
                let qy = y + 0.42 * sin(1.3 * x - 0.19 * t) + 0.18 * sin(2.7 * x + 0.27 * t);
                let n1 = 0.5 + 0.5 * sin(1.5 * qx + 0.21 * t) * sin(1.8 * qy - 0.17 * t + 1.5);
                let n2 = 0.5 + 0.5 * sin(1.2 * (qx + qy) + 0.33 * t);
                let n3 = 0.5 + 0.5 * sin(2.2 * (qx - qy) - 0.26 * t + 2.0);
                let (a, b, c) = (n1 * n1 * 0.62, n2 * n2 * n2 * 0.50, n3 * n3 * n3 * n3 * 0.46);
                let dim = match l.scene {
                    Scene::Derin => 0.55,
                    Scene::Yol => 0.42,
                    Scene::SuAlti | Scene::Orman => 0.16,
                    Scene::Neon => 0.34,
                    _ => 1.0,
                };
                let mut p: Rgb = std::array::from_fn(|i| (0.022 + c0[i] * a + c1[i] * b + c2[i] * c) * gain * dim);

                // Ortadan yayılan ışık huzmeleri ve vuruş parlaması
                let ang = y.atan2(x);
                let ray = (0.5 + 0.5 * sin(ang * 7.0 + 0.5 * t)) * (0.5 + 0.5 * sin(ang * 11.0 - 0.8 * t + 1.0)) * (0.6 + 0.4 * sin(ang * 23.0 + 1.1 * t));
                let near = 1.0 / (1.0 + 2.6 * r2);
                let burst = near * near * (0.10 * l.heat + 0.62 * l.pulse);
                let rays = ray.max(0.0) * near * (0.12 * l.heat + 0.5 * l.pulse * l.heat + 0.18 * l.level * l.heat);
                // Nakaratta sahneyi çapraz tarayan ışık şeritleri
                let beam = if hot > 0.0 {
                    let f = x * 0.55 + y * 0.32 - t * 0.42 + 0.15 * sin(t * 0.7);
                    let d = (f - f.floor() - 0.5).abs() * 2.0;
                    let e = (1.0 - d * 2.6).max(0.0);
                    hot * e * e * (0.22 + 0.45 * l.bass)
                } else {
                    0.0
                };
                // Şok halkası
                let ring = {
                    let d = (r - l.ring_age * 2.6).abs();
                    let a = (1.0 - l.ring_age * 1.9).max(0.0);
                    a * a * 0.55 / (1.0 + 900.0 * d * d)
                };
                // Ses yokken görünen güneş
                let sun = if l.sun > 0.0 {
                    let rad = 0.52 + 0.07 * l.bass + 0.03 * l.pulse;
                    let edge = (r - rad).abs();
                    let line = 0.016 / (edge + 0.012);
                    let halo = (1.0 - r / (rad * 2.6)).max(0.0);
                    l.sun * (line * (0.55 + 0.45 * sin(ang * 3.0 + t)) * 0.75 + halo * halo * 0.55)
                } else {
                    0.0
                };
                for i in 0..3 {
                    p[i] += c1[i] * (burst + sun) + (c1[i] * 0.6 + c2[i] * 0.4) * rays + (c2[i] * 0.75 + 0.1) * beam + (0.5 + 0.5 * c1[i]) * ring;
                }

                // Lodos'un dalgaları: alt tarafta sesle kabaran ışık çizgileri
                let amp = 0.05 + 0.17 * l.level * (0.5 + 0.5 * l.heat);
                for k in 0..if matches!(l.scene, Scene::Deniz | Scene::Kaset | Scene::Tv) { 4 } else { 0 } {
                    let f = k as f32;
                    let base = 0.60 + 0.085 * f;
                    let wy = base + amp * (sin(x * (1.7 + 0.35 * f) + t * (0.9 + 0.17 * f) + f * 1.9) * 0.65 + sin(x * (3.4 - 0.3 * f) - t * 1.25 + f) * 0.35);
                    let d = (y - wy).abs();
                    let g = 0.0032 / (d * d * 6.0 + 0.0045) * (0.30 + 0.55 * l.level) + if y > wy { 0.035 } else { 0.0 };
                    let mix = f / 3.0;
                    (0..3).for_each(|i| p[i] += g * (c1[i] * (1.0 - mix) + c2[i] * mix));
                }

                match l.scene {
                    Scene::SuAlti => {
                        let up = (0.5 - y * 0.5).clamp(0.0, 1.0);
                        let sea: Rgb = [0.004 + 0.03 * up * up, 0.035 + 0.30 * up * up, 0.09 + 0.36 * up * up];
                        // Yüzeyden inen ışık huzmeleri
                        let a = x / (y + 2.7);
                        let s = (0.5 + 0.5 * sin(a * 21.0 + t * 0.35)) * (0.5 + 0.5 * sin(a * 34.0 - t * 0.27 + 1.0)) * (0.6 + 0.4 * sin(a * 9.0 + t * 0.2));
                        let shaft = s * up * up * (0.55 + 0.5 * l.level + 0.6 * l.pulse);
                        let net = (1.0 - (sin(x * 7.0 + 2.0 * sin(y * 5.0 + t)) + sin(y * 9.0 - 2.0 * sin(x * 4.0 - t * 0.8))).abs()).max(0.0);
                        let foam = net * net * net * (-(y + 1.0) * 3.4).exp() * 0.6;
                        (0..3).for_each(|i| p[i] += sea[i] * (0.75 + 0.35 * l.heat) + (shaft + foam) * (0.35 * [0.45, 0.95, 1.0][i] + 0.25 * c2[i]));
                    }
                    Scene::Orman => {
                        let (mx, my) = (x - 0.62 * asp, y + 0.48);
                        let m = (mx * mx + my * my).sqrt();
                        let moon = ((0.155 - m) * 40.0).clamp(0.0, 1.0) * (0.86 + 0.14 * sin(mx * 31.0 + 2.0) * sin(my * 27.0));
                        let halo = 0.030 / (m * m + 0.045) * (0.65 + 0.5 * l.pulse);
                        let mist = (0.5 + 0.5 * sin(x * 1.3 + 0.8 * sin(y * 3.0) - t * 0.11)) * (0.5 + 0.5 * sin(x * 2.9 + t * 0.07 + y * 2.0));
                        let low = (0.35 + 0.65 * (y + 0.3).clamp(0.0, 1.0)) * mist * (0.13 + 0.14 * l.level);
                        let night: Rgb = [0.010, 0.026, 0.034];
                        (0..3).for_each(|i| p[i] += night[i] + moon * [0.92, 0.96, 0.88][i] * 1.1 + halo * (0.16 * [0.7, 0.95, 1.0][i] + 0.10 * c2[i]) + low * [0.42, 0.66, 0.68][i]);
                    }
                    Scene::Neon => {
                        let glow = 0.05 / ((y - 0.42) * (y - 0.42) * 4.0 + 0.22);
                        (0..3).for_each(|i| p[i] += [0.022, 0.010, 0.062][i] + glow * (0.62 * c1[i] + 0.38 * c2[i]) * (0.75 + 0.7 * l.bass));
                    }
                    _ => {}
                }
                let mut mirror = [0.0f32; 3];
                if l.scene == Scene::Yol {
                    let below = y - HORIZON;
                    // Ufukta şehrin ışığı
                    let band = 0.010 / (below * below * 5.0 + 0.012);
                    (0..3).for_each(|i| p[i] += band * (c1[i] * 0.5 + c2[i] * 0.25) * (0.7 + 0.5 * l.bass));
                    // İki yandan akıp geçen sokak lambaları ve asfalttaki izleri
                    for k in 0..5 {
                        let z = ((k as f32 / 5.0 - t * 0.075).rem_euclid(1.0)) * 2.6 + 0.16;
                        let fade = (1.0 - (z - 0.16) / 2.6) * ((z - 0.16) * 5.0).min(1.0);
                        for side in [-1.0f32, 1.0] {
                            let lx = side * 0.62 / z;
                            let ly = HORIZON - 0.30 / z;
                            let size = 0.0022 / (z * z);
                            let col = if (k % 2 == 0) == (side > 0.0) { c1 } else { c2 };
                            let dx = x - lx;
                            let up = dx * dx + (y - ly) * (y - ly);
                            let mut g = size / (up + size * 0.8) * 0.75;
                            if below > 0.0 {
                                let ry = HORIZON + 0.30 / z;
                                // Islak zeminde ışık dikey uzar ve titrer
                                let wob = 0.05 * sin(y * 46.0 + t * 3.0) * below;
                                let d = (dx + wob) * (dx + wob) + (y - ry) * (y - ry) * 0.10;
                                g += size / (d + size) * 0.42;
                            }
                            (0..3).for_each(|i| p[i] += g * fade * (0.25 + 0.75 * col[i]));
                        }
                    }
                    if below > 0.004 {
                        let depth = 0.30 / below;
                        let (u, v) = (x * depth, depth * 1.6 + t * 1.5);
                        let rough = 0.5 + 0.5 * sin(u * 37.0 + 5.0 * sin(v * 9.0)) * sin(v * 31.0);
                        (0..3).for_each(|i| p[i] *= 0.50 + 0.16 * rough);
                        // Yol çizgileri: ortada kesik, kenarlarda düz
                        let near = (1.0 - depth * 0.16).max(0.0);
                        let dash = if (v * 0.55).fract() < 0.5 { (1.0 - (u.abs() - 0.012).max(0.0) * 34.0).max(0.0) } else { 0.0 };
                        let edge = (1.0 - ((u.abs() - 0.62).abs() - 0.010).max(0.0) * 36.0).max(0.0);
                        let line = (dash * 0.75 + edge * 0.45) * near;
                        (0..3).for_each(|i| p[i] += line * (0.55 + 0.45 * c1[i]) * (0.35 + 0.35 * l.level));
                        // Yazının ışığı asfalta yansır
                        let wob = sin(y * 60.0 + t * 4.0) * 5.0 * below * l.zoom;
                        let my = ((2.0 * HORIZON - y) * l.zoom + l.shift.1 + 1.0) * 0.5 * sh as f32;
                        if my > 0.0 {
                            let m = sample(glow, sw, sh, xi as f32 + wob, my);
                            mirror = m.map(|v| v * 0.62 * (1.0 - below * 0.9).max(0.15));
                        }
                    }
                }

                // Kenarlar kararır, sonra yazının ışığı eklenir
                let vig = 1.0 - 0.42 * (r2 / (asp * asp + 1.0)).min(1.0) * 1.6;
                let g = glow[yi * sw + xi];
                let (mx, my) = ((xi as f32 - 1.5) / R as f32, (yi as f32 - 1.5) / R as f32);
                let (wide, st) = (sample(small, mw, mh, mx, my), sample(streak, mw, mh, mx, my));
                for i in 0..3 {
                    let v = p[i] * vig.max(0.0) + mirror[i] + g[i] * 0.50 + wide[i] * 1.5 + st[i] * 0.55 + l.flash * (0.45 + 0.55 * c1[i]);
                    // Yumuşak doyum: parlak yerler beyaza patlamadan yanar
                    px[i] = (1.0 - (-1.55 * v.max(0.0)).exp()) * 255.0;
                }
            }
        });
        self.dust(l);
    }

    /// Havada süzülen ışık zerreleri.
    fn dust(&mut self, l: &Look) {
        let (sw, sh) = (self.sw as i32, self.sh as i32);
        if l.scene == Scene::Derin {
            self.stars(l);
            return;
        }
        if l.scene == Scene::SuAlti {
            self.bubbles(l);
            return;
        }
        if matches!(l.scene, Scene::Yol | Scene::Neon) {
            self.rain(l);
            return;
        }
        let count = 60 + (60.0 * l.heat) as u32;
        for n in 0..count {
            let (a, b, c) = (hash(n * 3), hash(n * 3 + 1), hash(n * 3 + 2));
            let depth = 0.35 + c;
            let x = (a + 0.05 * sin(l.time * (0.3 + b * 0.5) + a * 20.0) + l.shift.0 * depth).rem_euclid(1.0);
            let y = (b - l.time * (0.012 + 0.03 * c)).rem_euclid(1.0);
            let tw = 0.5 + 0.5 * sin(l.time * (1.0 + 2.0 * a) + b * 30.0);
            let v = tw * (0.25 + 0.55 * l.level + 0.5 * l.pulse) * (0.4 + 0.6 * c) * 120.0;
            let rad = 0.7 + 1.9 * depth * (sh as f32 / 270.0);
            let (fx, fy) = (((x - 0.5) * l.zoom.powf(depth * 2.0) + 0.5) * sw as f32, y * sh as f32);
            let col = l.pal[1 + (n % 2) as usize];
            let ri = (rad * 2.0) as i32 + 1;
            for yy in (fy as i32 - ri).max(0)..(fy as i32 + ri + 1).min(sh) {
                for xx in (fx as i32 - ri).max(0)..(fx as i32 + ri + 1).min(sw) {
                    let d2 = ((xx as f32 - fx).powi(2) + (yy as f32 - fy).powi(2)) / (rad * rad);
                    let g = v / (1.0 + d2 * d2 * 3.0) * (1.0 - d2 / 5.0).max(0.0);
                    let p = &mut self.soft[(yy * sw + xx) as usize];
                    (0..3).for_each(|i| p[i] = (p[i] + g * (0.35 + 0.65 * col[i])).min(255.0));
                }
            }
        }
    }

    fn dot(&mut self, x: f32, y: f32, v: f32, col: Rgb) {
        let (sw, sh) = (self.sw as i32, self.sh as i32);
        let (xi, yi) = ((x - 0.5).floor(), (y - 0.5).floor());
        let (fx, fy) = (x - 0.5 - xi, y - 0.5 - yi);
        for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let (px, py) = (xi as i32 + dx, yi as i32 + dy);
            if px >= 0 && py >= 0 && px < sw && py < sh {
                let p = &mut self.soft[(py * sw + px) as usize];
                (0..3).for_each(|i| p[i] = (p[i] + v * k * (0.4 + 0.6 * col[i])).min(255.0));
            }
        }
    }

    /// Kameraya doğru akan yıldızlar; kamera hızlanınca çizgiye dönüşür.
    fn stars(&mut self, l: &Look) {
        let (w, h) = (self.sw as f32, self.sh as f32);
        for n in 0..230u32 {
            let (a, b, c) = (hash(n * 3 + 7), hash(n * 3 + 8), hash(n * 3 + 9));
            let z = (c - l.travel * 0.16 - l.time * 0.012).rem_euclid(1.0) + 0.05;
            let (x, y) = ((a - 0.5) * 1.5 / z - l.shift.0, (b - 0.5) * 1.1 / z - l.shift.1);
            let fade = ((1.05 - z) * 2.2).min(1.0) * ((z - 0.05) * 9.0).min(1.0);
            let tw = 0.75 + 0.25 * sin(l.time * 3.0 + a * 40.0);
            let v = fade * tw * (70.0 + 90.0 * l.level) / (z * 2.2).max(0.5);
            let col = l.pal[(n % 3) as usize];
            let len = 1 + (l.pulse * 5.0 * l.heat / z.max(0.2)) as i32;
            for s in 0..len.min(9) {
                let k = 1.0 + s as f32 * 0.010;
                self.dot((x * k * h * 0.5) + w * 0.5, (y * k + 1.0) * h * 0.5, v / (1.0 + s as f32 * 0.5), col);
            }
        }
    }

    fn rain(&mut self, l: &Look) {
        let (w, h) = (self.sw as f32, self.sh as f32);
        for n in 0..120u32 {
            let (a, b, c) = (hash(n * 3 + 1), hash(n * 3 + 2), hash(n * 3 + 3));
            let y = (b + l.time * (1.3 + c)).rem_euclid(1.0) * 1.1 - 0.05;
            let x = (a + 0.03 * y).rem_euclid(1.0);
            for s in 0..(3.0 + 4.0 * c) as i32 {
                self.dot(x * w + s as f32 * 0.12, y * h - s as f32, 17.0 * (0.4 + c) * (1.0 + 0.5 * l.pulse), l.pal[2]);
            }
        }
    }

    /// Yükselen baloncuklar: parlak kenarlı küçük halkalar.
    fn bubbles(&mut self, l: &Look) {
        let (w, h) = (self.sw as f32, self.sh as f32);
        for n in 0..46u32 {
            let (a, b, c) = (hash(n * 3 + 1), hash(n * 3 + 2), hash(n * 3 + 3));
            let y = (b - l.time * (0.05 + 0.10 * c)).rem_euclid(1.0) * 1.15 - 0.07;
            let x = a + 0.018 * sin(l.time * (1.0 + b) + a * 30.0 + y * 9.0);
            let r = (1.0 + 4.2 * c * c) * h / 190.0 * (1.0 + 0.25 * l.pulse);
            for s in 0..14 {
                let q = s as f32 / 14.0 * std::f32::consts::TAU;
                self.dot(x * w + r * sin(q + 1.57), y * h + r * sin(q), 15.0 + 26.0 * (0.5 - 0.5 * sin(q - 0.7)), [0.7, 1.0, 1.0]);
            }
        }
    }

    /// Çizimli sahnelerin zemini: punk kolaj, manga kâğıdı ya da çizgili defter.
    fn paper(&self, out: &mut [u8], l: &Look) {
        let (w, h) = (self.w, self.h);
        let t = l.time;
        if l.scene == Scene::Punk {
            let Some(b) = l.back.as_ref().filter(|b| b.w == w + 2 * b.pad && b.h == h + 2 * b.pad) else {
                out.fill(18);
                return;
            };
            let p = b.pad as i32;
            let (ox, oy) = ((p + l.jog.0.clamp(-p, p)) as usize, (p + l.jog.1.clamp(-p, p)) as usize);
            rows(out, w * 3, self.threads, |y, row| row.copy_from_slice(&b.rgb[((y + oy) * b.w + ox) * 3..][..w * 3]));
            return;
        }
        let k = h as f32 / 1080.0;
        let cell = (h as f32 / 74.0).max(5.0);
        let r2 = std::f32::consts::FRAC_1_SQRT_2 / cell;
        rows(out, w * 3, self.threads, |y, row| {
            let fy = y as f32;
            let ny = fy / h as f32;
            let grain = (hash((y * 7919) as u32) * 8191.0) as usize;
            if l.scene == Scene::Defter {
                let gap = 66.0 * k;
                let d = (fy - 118.0 * k).rem_euclid(gap);
                let rule = if fy > 100.0 * k { (1.6 * k - (d - gap * 0.5).abs()).clamp(0.0, 1.0) } else { 0.0 };
                let margin = 0.098 * w as f32;
                for (x, p) in row.chunks_exact_mut(3).enumerate() {
                    let g = self.grain[(grain + x) & 8191] as f32 * 0.8;
                    let red = (2.0 * k - (x as f32 - margin).abs()).clamp(0.0, 1.0) * 0.75;
                    let hole = [0.12, 0.5, 0.88].iter().map(|c| 17.0 * k - ((x as f32 - margin * 0.42).powi(2) + (fy - c * h as f32).powi(2)).sqrt()).fold(f32::MIN, f32::max).clamp(0.0, 1.0);
                    let c = [[252.0, 249.0, 238.0], [150.0, 184.0, 224.0], [232.0, 104.0, 112.0], [196.0, 190.0, 180.0]];
                    for i in 0..3 {
                        let v = c[0][i] + (c[1][i] - c[0][i]) * rule * 0.8;
                        let v = v + (c[2][i] - v) * red;
                        p[i] = (v + (c[3][i] - v) * hole + g) as u8;
                    }
                }
                return;
            }
            // Manga: iki köşeden gelen gri baskı noktaları
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let nx = x as f32 / w as f32;
                let (u, v) = ((x as f32 + fy) * r2, (x as f32 - fy) * r2);
                let (du, dv) = (u - u.floor() - 0.5, v - v.floor() - 0.5);
                let f = (nx * 0.8 + ny * 0.7 - 0.86 + 0.06 * sin(t * 0.5)).max(0.34 - nx * 0.7 - ny * 0.6) + 0.10 * l.pulse;
                let a = (((f.max(0.0) * 0.30).min(0.17) - du * du - dv * dv) * 30.0 + 0.5).clamp(0.0, 1.0) * if f > 0.01 { 1.0 } else { 0.0 };
                let g = self.grain[(grain + x) & 8191] as f32 * 0.5;
                let v = (250.0 - 205.0 * a + g) as u8;
                p.copy_from_slice(&[v, v, v]);
            }
        });
    }

    /// Suyun kırması: bütün görüntü hafifçe dalgalanır.
    fn ripple(&self, out: &mut [u8], l: &Look) {
        let (w, h) = (self.w, self.h);
        let k = h as f32 / 1080.0;
        rows(out, w * 3, self.threads, |y, row| {
            let f = y as f32 / k;
            let s = (4.2 * k * (sin(f * 0.021 + l.time * 1.9) + 0.6 * sin(f * 0.047 - l.time * 1.3)) * (1.0 + 0.8 * l.pulse)) as i32;
            let n = (s.unsigned_abs() as usize).min(w - 1) * 3;
            let len = row.len();
            if s > 0 {
                row.copy_within(..len - n, n);
            } else if s < 0 {
                row.copy_within(n.., 0);
            }
        });
    }

    /// Tüplü televizyon: bombeli cam, fosfor çizgileri, karıncalanma ve plastik kasa.
    fn tube(&self, out: &mut [u8], l: &Look) {
        let (w, h) = (self.w, self.h);
        let src = out.to_vec();
        let k = h as f32 / 1080.0;
        let tick = (l.time * 30.0) as u32;
        let roll = (l.time * 0.21).fract() * 2.6 - 1.3;
        rows(out, w * 3, self.threads, |y, row| {
            let v = (y as f32 / h as f32 * 2.0 - 1.0) * 1.12;
            let noise = (hash((y as u32).wrapping_mul(7919).wrapping_add(tick * 131)) * 8191.0) as usize;
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let u = (x as f32 / w as f32 * 2.0 - 1.0) * 1.075;
                let (sx, sy) = (u * (1.0 + 0.055 * v * v), v * (1.0 + 0.075 * u * u));
                // Yuvarlak köşeli cam
                let e = (sx.abs().powi(9) + sy.abs().powi(9)).powf(1.0 / 9.0);
                if e >= 1.0 {
                    let lip = ((1.035 - e) * 40.0).clamp(0.0, 1.0);
                    let lit = 16.0 + 20.0 * (1.0 - v) * 0.5 + self.grain[(noise + x) & 8191] as f32 * 0.5;
                    // Ekranın ışığı kasaya vurur
                    let q = ((sy.clamp(-0.97, 0.97) * 0.5 + 0.5) * h as f32) as usize * w + ((sx.clamp(-0.97, 0.97) * 0.5 + 0.5) * w as f32) as usize;
                    for i in 0..3 {
                        let s = src[q.min(w * h - 1) * 3 + i] as f32;
                        p[i] = ((lit + s * 0.20 * (1.12 - e).max(0.0) * 6.0) * (1.0 - lip * 0.75)) as u8;
                    }
                    continue;
                }
                let (fx, fy) = ((sx * 0.5 + 0.5) * w as f32, (sy * 0.5 + 0.5) * h as f32);
                let (xi, yi) = ((fx as usize).min(w - 1), (fy as usize).min(h - 1));
                let shift = (2.2 * k + 2.0) as usize;
                let at = |x: usize, c: usize| src[(yi * w + x.min(w - 1)) * 3 + c] as f32;
                let line = 0.80 + 0.20 * sin(fy * 2.1 / k.max(0.45));
                let band = (1.0 - ((sy - roll).abs() * 5.0)).max(0.0) * 0.12;
                let vig = 1.0 - 0.42 * e.powi(6);
                let snow = self.grain[(noise + xi / 2) & 8191] as f32 * (3.0 + 34.0 * l.burst);
                let rgb = [at(xi + shift, 0), at(xi, 1), at(xi.saturating_sub(shift), 2)];
                let shine = (1.0 - ((sx + 0.55).powi(2) * 5.0 + (sy + 0.72).powi(2) * 14.0)).max(0.0) * 13.0;
                for i in 0..3 {
                    let phos = if (xi / (1.0 + k) as usize + 2 - i) % 3 == 0 { 1.16 } else { 0.95 };
                    p[i] = ((rgb[i] * (1.12 + band) * phos * line + snow + 5.0) * vig + shine) as u8;
                }
            }
        });
    }

    /// Kaset: satır kayması, renk akması, tarama çizgileri ve gezinen parazit bandı.
    fn tape(&self, out: &mut [u8], l: &Look) {
        let (w, h) = (self.w, self.h);
        let k = (h as f32 / 1080.0).max(0.4);
        let t = l.time;
        let band = (t * 0.17).rem_euclid(1.3) * h as f32;
        let tick = (t * 24.0) as u32;
        rows(out, w * 3, self.threads, |y, row| {
            let fy = y as f32;
            let near = (1.0 - ((fy - band) / (46.0 * k)).abs()).max(0.0);
            let foot = ((fy / h as f32 - 0.955) * 22.0).max(0.0);
            let jit = hash((y as u32 / 2).wrapping_mul(31).wrapping_add(tick * 977)) - 0.5;
            let s = 1.4 * k * sin(fy * 0.021 / k + t * 2.3) + (near * 26.0 + foot * 60.0) * jit * k + 5.0 * k * l.pulse * jit;
            let old = row.to_vec();
            let line = if (y as f32 / (2.0 * k).max(1.0)) as u32 % 2 == 0 { 1.0 } else { 0.86 };
            let bleed = (4.0 * k).max(1.0) as i32;
            let noise = (hash((y as u32).wrapping_mul(7919).wrapping_add(tick)) * 8191.0) as usize;
            for x in 0..w {
                let at = |d: i32, c: usize| old[((x as i32 + s as i32 + d).clamp(0, w as i32 - 1) as usize) * 3 + c] as f32;
                let snow = if near > 0.0 { (self.grain[(noise + x / 3) & 8191] as f32).max(0.0) * near * 34.0 } else { 0.0 };
                let g = self.grain[(noise + x) & 8191] as f32 * 2.2;
                let (r, gr, b) = (at(-bleed, 0) * 0.6 + at(-bleed * 2, 0) * 0.4, at(0, 1), at(bleed, 2) * 0.6 + at(bleed * 2, 2) * 0.4);
                row[x * 3] = ((r * 0.95 + 10.0) * line + g + snow) as u8;
                row[x * 3 + 1] = ((gr * 0.93 + 8.0) * line + g + snow) as u8;
                row[x * 3 + 2] = ((b * 0.95 + 16.0) * line + g + snow) as u8;
            }
        });
    }

    fn upscale(&self, out: &mut [u8], l: &Look) {
        let (w, h, sw) = (self.w, self.h, self.sw);
        let (soft, q) = (&self.soft, self.q);
        let bar = (l.bars * h as f32 * 0.085) as usize;
        let seed = (l.time * 60.0) as usize;
        rows(out, w * 3, self.threads, |y, row| {
            if y < bar || y >= h - bar {
                row.fill(0);
                return;
            }
            let yi = y / q;
            let fy = (y % q) as f32 / q as f32;
            let (a, b) = (&soft[yi * sw..][..sw], &soft[(yi + 1) * sw..][..sw]);
            let mix = |x: usize| -> Rgb { std::array::from_fn(|i| a[x][i] + (b[x][i] - a[x][i]) * fy) };
            let mut left = mix(0);
            let noise = (hash((y * 7919 + seed) as u32) * 8191.0) as usize;
            for (xi, cell) in row.chunks_mut(3 * q).enumerate() {
                let right = mix(xi + 1);
                for (j, p) in cell.chunks_exact_mut(3).enumerate() {
                    let f = j as f32 / q as f32;
                    // İnce gren hem film havası verir hem renk basamaklarını gizler
                    let g = self.grain[(noise + xi * q + j) & 8191] as f32;
                    for i in 0..3 {
                        p[i] = (left[i] + (right[i] - left[i]) * f + g) as u8;
                    }
                }
                left = right;
            }
        });
    }

    fn letters(&self, out: &mut [u8], draws: &[Draw], l: &Look) {
        let (w, h) = (self.w, self.h);
        let bar = (l.bars * h as f32 * 0.085) as i32;
        let placed: Vec<_> = draws.iter().filter_map(|d| place(d, 1.0, w, h, d.split.abs())).collect();
        rows(out, w * 3, self.threads, |y, row| {
            let yi = y as i32;
            if yi < bar || yi >= h as i32 - bar {
                return;
            }
            for p in placed.iter().filter(|p| yi >= p.y0 && yi < p.y1) {
                let c = p.d.color.map(|v| (v.clamp(0.0, 1.0) * 255.0) as i32);
                let alpha = (p.d.alpha.clamp(0.0, 1.0) * 257.0) as i32;
                let ((mut u, mut v), (du, dv)) = (p.uv(yi), p.step());
                let split = p.d.split;
                let (su, sv) = ((p.inv[0] * split * 65536.0) as i32, (p.inv[2] * split * 65536.0) as i32);
                let s = &*p.d.sprite;
                for px in row[p.x0 as usize * 3..p.x1 as usize * 3].chunks_exact_mut(3) {
                    let m = mask(s, u, v) as i32;
                    let a = if split.abs() > 0.6 {
                        [mask(s, u.wrapping_add(su), v.wrapping_add(sv)) as i32, m, mask(s, u.wrapping_sub(su), v.wrapping_sub(sv)) as i32]
                    } else {
                        [m; 3]
                    };
                    if a[0] | a[1] | a[2] != 0 {
                        for i in 0..3 {
                            let d = px[i] as i32;
                            px[i] = (d + (((c[i] - d) * a[i] * alpha) >> 16)) as u8;
                        }
                    }
                    (u, v) = (u.wrapping_add(du), v.wrapping_add(dv));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_sin_is_close() {
        for i in -2000..2000 {
            let x = i as f32 * 0.01;
            assert!((sin(x) - x.sin()).abs() < 0.002, "{x}");
        }
    }

    #[test]
    fn blur_keeps_brightness() {
        let mut a = vec![[0.0; 3]; 40 * 40];
        a[20 * 40 + 20] = [1.0; 3];
        let mut b = a.clone();
        blur_rows(&a, &mut b, 40, 5);
        blur_cols(&b, &mut a, 40, 5);
        let s: f32 = a.iter().map(|p| p[0]).sum();
        assert!((s - 1.0).abs() < 1e-3, "{s}");
    }
}

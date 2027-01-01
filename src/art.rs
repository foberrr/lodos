//! Kapak görselleri ve dalga çizimi. Her görsel ekrandaki gerçek boyutuna
//! küçültülüp öyle saklanır; belleği düşük tutan asıl şey bu.
use slint::{Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

/// Görseli çözer, `size` piksele indirir, köşelerini yuvarlar ve baskın rengini bulur.
pub fn cover(bytes: &[u8], size: u32, radius: f32) -> Option<(Pixels, [u8; 3], [[f32; 3]; 3])> {
    let mut rd = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(4000);
    lim.max_image_height = Some(4000);
    rd.limits(lim);
    let img = rd.decode().ok()?;
    let side = img.width().min(img.height());
    let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let small = if side > size {
        img.resize_exact(size, size, image::imageops::FilterType::Triangle)
    } else {
        img.resize_exact(size, size, image::imageops::FilterType::CatmullRom)
    };
    drop(img);
    let mut px = small.to_rgba8();
    let (tone, pal) = (tone(&px), palette(&px));
    for (x, y, p) in px.enumerate_pixels_mut() {
        p.0[3] = (p.0[3] as f32 * corner(x, y, size, radius)) as u8;
    }
    Some((Pixels::clone_from_slice(px.as_raw(), size, size), tone, pal))
}

fn corner(x: u32, y: u32, size: u32, r: f32) -> f32 {
    let (fx, fy, s) = (x as f32 + 0.5, y as f32 + 0.5, size as f32);
    let dx = (r - fx).max(fx - (s - r)).max(0.0);
    let dy = (r - fy).max(fy - (s - r)).max(0.0);
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// Canlı piksellere ağırlık veren ortalama; sonra beyaz yazının okunacağı koyuluğa çekilir.
fn tone(px: &image::RgbaImage) -> [u8; 3] {
    let (mut sum, mut w) = ([0f32; 3], 0f32);
    for p in px.pixels().step_by(7) {
        let c = [p.0[0] as f32, p.0[1] as f32, p.0[2] as f32];
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let k = 4.0 + (hi - lo);
        for i in 0..3 {
            sum[i] += c[i] * k;
        }
        w += k;
    }
    let mut c = sum.map(|s| s / w.max(1.0));
    let lum = |c: &[f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let l = lum(&c);
    // Rengi biraz doyur, sonra parlaklığı 58'de sabitle.
    c = c.map(|v| (l + (v - l) * 1.35).clamp(0.0, 255.0));
    let k = (58.0 / lum(&c).max(1.0)).min(1.4);
    c.map(|v| (v * k).clamp(0.0, 150.0) as u8)
}

/// Siyah beyaz kapaklar için: gümüş, sıcak ışık ve gece mavisi
const GREY: [[f32; 3]; 3] = [[0.30, 0.32, 0.46], [1.0, 0.80, 0.62], [0.62, 0.70, 0.92]];

/// Arayüzün vurgu rengi: kapağın ana tonu, koyu zeminde okunacak açıklıkta.
pub fn accent(pal: &[[f32; 3]; 3]) -> [u8; 3] {
    let c = if *pal == GREY { [0.96, 0.87, 0.76] } else { glow(hue(pal[0]), 0.46, 1.0) };
    c.map(|v| (v * 255.0) as u8)
}

/// Kapağın küçük ve bulanık hâli; pencere boyu değişince arka plan bundan yeniden çıkar.
pub type Soft = image::RgbImage;

pub fn soften(bytes: &[u8]) -> Option<Soft> {
    let img = image::load_from_memory(bytes).ok()?;
    let small = img.resize_exact(128, 128, image::imageops::FilterType::Triangle).to_rgb8();
    Some(image::imageops::fast_blur(&small, 6.5))
}

/// Bulanık kapağı pencereyi dolduracak şekilde büyütüp üstünde yazı okunacak kadar karartır.
pub fn backdrop(soft: &Soft, w: u32, h: u32) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(w, h);
    let (sw, sh) = (soft.width() as f32, soft.height() as f32);
    let k = (sw / w as f32).min(sh / h as f32);
    let (x0, y0) = ((sw - w as f32 * k) / 2.0, (sh - h as f32 * k) / 2.0);
    let at = |x: u32, y: u32| soft.get_pixel(x.min(127), y.min(127)).0.map(|v| v as f32);
    let mut seed = 0x2545_F491u32;
    for (y, row) in buf.make_mut_slice().chunks_exact_mut(w as usize).enumerate() {
        let fy = (y0 + (y as f32 + 0.5) * k - 0.5).max(0.0);
        let (yi, ty) = (fy as u32, fy.fract());
        let shade = 0.74 - 0.20 * y as f32 / h as f32;
        for (x, p) in row.iter_mut().enumerate() {
            let fx = (x0 + (x as f32 + 0.5) * k - 0.5).max(0.0);
            let (xi, tx) = (fx as u32, fx.fract());
            let (a, b, c, d) = (at(xi, yi), at(xi + 1, yi), at(xi, yi + 1), at(xi + 1, yi + 1));
            let v: [f32; 3] = std::array::from_fn(|i| {
                let t = a[i] + (b[i] - a[i]) * tx;
                let u = c[i] + (d[i] - c[i]) * tx;
                t + (u - t) * ty
            });
            // Açık kapaklarda parlaklık sınırlanır, renk korunur.
            let l = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
            let m = shade * (132.0 / l.max(1.0)).min(1.0);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            // Yarım birimlik gürültü renk basamaklarını gizler.
            let n = (seed >> 24) as f32 / 256.0;
            let q = v.map(|c| (c * m + 6.0 + n) as u8);
            *p = Rgb8Pixel { r: q[0], g: q[1], b: q[2] };
        }
    }
    buf
}

/// Kapağın en canlı üç rengi, Aura Mode'un ışıkları için parlatılmış.
fn palette(px: &image::RgbaImage) -> [[f32; 3]; 3] {
    let mut bins = [([0f32; 3], 0f32); 12];
    let mut all = 0f32;
    for p in px.pixels().step_by(11) {
        let c = [p.0[0], p.0[1], p.0[2]].map(|v| v as f32 / 255.0);
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let w = (hi - lo) * hi;
        all += 1.0;
        let b = &mut bins[(hue(c) * 12.0) as usize % 12];
        (0..3).for_each(|i| b.0[i] += c[i] * w);
        b.1 += w;
    }
    let total: f32 = bins.iter().map(|b| b.1).sum();
    if total / all.max(1.0) < 0.035 {
        return GREY;
    }
    let mut order: Vec<usize> = (0..12).collect();
    order.sort_by(|a, b| bins[*b].1.total_cmp(&bins[*a].1));
    let mut picked: Vec<usize> = Vec::new();
    for i in order {
        let far = picked.iter().all(|p: &usize| { let d = p.abs_diff(i); d.min(12 - d) >= 2 });
        if far && bins[i].1 > total * 0.04 && picked.len() < 3 {
            picked.push(i);
        }
    }
    let main = hue(bins[picked[0]].0);
    let hues: Vec<f32> = picked.iter().map(|i| hue(bins[*i].0)).collect();
    // Kapakta tek renk varsa komşu tonlarla tamamlanır.
    let h = |i: usize| hues.get(i).copied().unwrap_or((main + [0.0, 0.09, 0.90][i]).fract());
    [glow(h(0), 0.72, 0.66), glow(h(1), 0.66, 1.0), glow(h(2), 0.70, 0.94)]
}

fn hue(c: [f32; 3]) -> f32 {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = (hi - lo).max(1e-6);
    let h = if hi == c[0] { (c[1] - c[2]) / d } else if hi == c[1] { 2.0 + (c[2] - c[0]) / d } else { 4.0 + (c[0] - c[1]) / d };
    (h / 6.0).rem_euclid(1.0)
}

fn glow(h: f32, s: f32, v: f32) -> [f32; 3] {
    [5.0f32, 3.0, 1.0].map(|n| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    })
}

/// Kapak geçişi: yeni kapak, dalgalı bir kıyı çizgisiyle eskisinin üstüne gelir.
pub fn wipe(old: &Pixels, new: &Pixels, t: f32, accent: [u8; 3]) -> Pixels {
    let (w, h) = (new.width(), new.height());
    let mut out = Pixels::new(w, h);
    let t = t * t * (3.0 - 2.0 * t);
    let k = w as f32 / 280.0;
    let amp = 20.0 * k * (t * std::f32::consts::PI).sin();
    let (a, b) = (old.as_slice(), new.as_slice());
    let front = t * (w as f32 + 60.0 * k) - 30.0 * k;
    for (y, row) in out.make_mut_slice().chunks_exact_mut(w as usize).enumerate() {
        let fy = y as f32 / k;
        let edge = front + amp * ((fy * 0.055 + t * 7.0).sin() * 0.7 + (fy * 0.021 - t * 5.0).sin() * 0.45);
        for (x, p) in row.iter_mut().enumerate() {
            let i = y * w as usize + x;
            let d = edge - x as f32;
            *p = if d > 0.0 { b[i] } else { *a.get(i).unwrap_or(&b[i]) };
            // Kıyıda parlayan köpük
            let foam = (1.0 - (d / (5.0 * k)).abs()).max(0.0);
            if foam > 0.0 {
                let m = |c: u8, a: u8| (c as f32 + (a as f32 * 0.5 + 127.0 - c as f32) * foam) as u8;
                *p = Rgba8Pixel { r: m(p.r, accent[0]), g: m(p.g, accent[1]), b: m(p.b, accent[2]), a: p.a };
            }
        }
    }
    out
}

/// Çalarken dalgalı, durunca düz çizgi: ilerleme çubuğunun iki hâli.
pub fn wave(w: u32, h: u32, scale: f32, moving: bool) -> Image {
    let mut buf = Pixels::new(w, h);
    let (mid, amp) = (h as f32 / 2.0, if moving { h as f32 * 0.24 } else { 0.0 });
    let half = 1.6 * scale;
    let y_at = |x: f32| {
        let t = x / scale;
        // İki dalganın toplamı düzenli zikzak yerine deniz gibi görünür.
        let edge = (t / 14.0).min((w as f32 / scale - t) / 14.0).clamp(0.0, 1.0);
        mid + edge * amp * ((t * 0.36).sin() * 0.72 + (t * 0.13 + 1.0).sin() * 0.42)
    };
    let px = buf.make_mut_slice();
    for x in 0..w {
        let fx = x as f32 + 0.5;
        let (y, y2) = (y_at(fx), y_at(fx + 1.0));
        let stretch = (1.0 + (y2 - y).powi(2)).sqrt();
        for row in 0..h {
            let d = ((row as f32 + 0.5) - y).abs() / stretch;
            let a = (half - d + 0.5).clamp(0.0, 1.0);
            px[(row * w + x) as usize] = Rgba8Pixel { r: 255, g: 255, b: 255, a: (a * 255.0) as u8 };
        }
    }
    Image::from_rgba8(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_follows_the_cover() {
        let img = image::RgbaImage::from_fn(64, 64, |x, _| image::Rgba(if x < 40 { [220, 30, 30, 255] } else { [20, 60, 220, 255] }));
        let p = palette(&img);
        assert!(p[0][0] > p[0][2] && p[1][2] > p[1][0], "{p:?}");
        let grey = palette(&image::RgbaImage::from_pixel(64, 64, image::Rgba([90, 90, 90, 255])));
        assert!(grey.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
        for p in [p, grey] {
            let a = accent(&p).map(|v| v as f32);
            assert!(0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2] > 125.0, "{a:?}");
        }
        let white = backdrop(&image::RgbImage::from_pixel(128, 128, image::Rgb([255; 3])), 300, 170);
        assert!(white.as_slice().iter().all(|p| p.r < 110));
        for h in [0.0, 0.2, 0.5, 0.8] {
            assert!((hue(glow(h, 0.7, 0.9)) - h).abs() < 0.01);
        }
    }

    #[test]
    fn tone_is_dark_enough_for_light_text() {
        for c in [[255, 255, 255], [250, 240, 20], [10, 10, 10], [200, 30, 40]] {
            let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([c[0], c[1], c[2], 255]));
            let t = tone(&img);
            let l = 0.2126 * t[0] as f32 + 0.7152 * t[1] as f32 + 0.0722 * t[2] as f32;
            assert!(l <= 62.0, "{c:?} -> {t:?}");
        }
    }
}

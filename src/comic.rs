//! "Poyraz: Fırtına Sayısı": tek bir listeye saklanmış çizgi roman teması.
//! Kâğıt şeritler, paneller ve balonlar burada, gereken boyda çizilir.
use slint::{Image, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};

type C = [f32; 3];
const INK: C = [17.0, 16.0, 40.0];
const CREAM: C = [250.0, 238.0, 212.0];
const MUSTARD: C = [255.0, 193.0, 69.0];
const CORAL: C = [255.0, 94.0, 77.0];
const TEAL: C = [23.0, 158.0, 152.0];
const NAVY: C = [27.0, 30.0, 74.0];

pub const PANEL: i32 = 5;
pub const BURST: i32 = 6;
pub const BUBBLE: i32 = 7;
pub const CAPTION: i32 = 8;

/// Fırtına sayfasını pencere boyuna getirir.
pub fn page(w: u32, h: u32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    let img = image::load_from_memory(include_bytes!("../ui/sahne/firtina.jpg")).ok()?;
    let img = img.into_rgb8();
    let (iw, ih) = (img.width() as usize, img.height() as usize);
    let src = img.as_raw();
    // Ara kopya tutmadan, doğrudan hedefe iki yönlü örnekleme
    let step = (iw as f32 / w as f32).min(ih as f32 / h as f32);
    let (ox, oy) = ((iw as f32 - w as f32 * step) / 2.0, (ih as f32 - h as f32 * step) / 2.0);
    let pos = |i: usize, o: f32, n: usize| {
        let p = ((i as f32 + 0.5) * step + o - 0.5).clamp(0.0, n as f32 - 1.001);
        (p as usize, ((p - p.floor()) * 256.0) as u32)
    };
    let cols: Vec<_> = (0..w as usize).map(|x| pos(x, ox, iw)).collect();
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(w, h);
    for (y, row) in buf.make_mut_slice().chunks_exact_mut(w as usize).enumerate() {
        let (sy, fy) = pos(y, oy, ih);
        let (a, b) = (sy * iw * 3, (sy + 1).min(ih - 1) * iw * 3);
        for (p, &(sx, fx)) in row.iter_mut().zip(&cols) {
            let (l, r) = (sx * 3, (sx + 1).min(iw - 1) * 3);
            let at = |c: usize| {
                let top = src[a + l + c] as u32 * (256 - fx) + src[a + r + c] as u32 * fx;
                let low = src[b + l + c] as u32 * (256 - fx) + src[b + r + c] as u32 * fx;
                ((top * (256 - fy) + low * fy) >> 16) as u8
            };
            *p = Rgb8Pixel { r: at(0), g: at(1), b: at(2) };
        }
    }
    Some(buf)
}

fn rnd(n: i32) -> f32 {
    let mut x = (n as u32).wrapping_mul(0x9E37_79B9) ^ 0x2545_F491;
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    (x ^ (x >> 13)) as f32 / u32::MAX as f32
}

/// Parçanın kenarına uzaklık; içerisi artı.
fn inside(kind: i32, x: f32, y: f32, w: f32, h: f32, k: f32) -> f32 {
    match kind {
        BURST => {
            let (dx, dy) = ((x - w / 2.0) / (w / 2.0), (y - h / 2.0) / (h / 2.0));
            let a = dy.atan2(dx) * 13.0 / std::f32::consts::TAU;
            let tooth = ((a - a.floor()) - 0.5).abs() * 2.0;
            let r = 0.66 + 0.30 * tooth * (0.8 + 0.4 * rnd(a.floor() as i32 + 40));
            (r.min(0.97) - (dx * dx + dy * dy).sqrt()) * w.min(h) * 0.42
        }
        BUBBLE => {
            // Yuvarlak köşeli balon; kuyruğu sağda, Poyraz'a bakar
            let (bw, r) = (w - 26.0 * k, 16.0 * k);
            let (qx, qy) = ((x - bw / 2.0).abs() - bw / 2.0 + r, (y - h / 2.0).abs() - h / 2.0 + r);
            let round = r - (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() - qx.max(qy).min(0.0);
            let t = (x - bw + 4.0 * k) / (30.0 * k);
            let tail = if t > 0.0 { (13.0 * k * (1.0 - t) - (y - h * 0.62 + 5.0 * k * t).abs()).min(w - x) } else { -99.0 };
            round.max(tail)
        }
        PANEL => x.min(y).min(w - x).min(h - y),
        _ => {
            // Makasla eğri kesilmiş şerit
            let s = |n: i32| rnd(kind * 17 + n) * 6.0 * k;
            let (u, v) = (x / w, y / h);
            let top = s(1) + (s(2) - s(1)) * u;
            let bottom = h - s(3) - (s(4) - s(3)) * u;
            let left = (s(5) + (s(6) - s(5)) * v) * 1.7;
            let right = w - (s(7) + (s(8) - s(7)) * v) * 1.7;
            (y - top).min(bottom - y).min(x - left).min(right - x)
        }
    }
}

/// Gölgesi, mürekkep çizgisi ve baskı noktalarıyla bir kâğıt parçası.
pub fn sheet(kind: i32, w: u32, h: u32, k: f32) -> Image {
    let (w, h) = (w.clamp(4, 4096), h.clamp(4, 4096));
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let off = if kind == PANEL { 0.0 } else { 5.0 * k };
    let (bw, bh) = (w as f32 - off, h as f32 - off);
    let (paper, shadow, dot, line) = match kind {
        PANEL => (NAVY, INK, TEAL, 3.0),
        BURST => (MUSTARD, CORAL, CORAL, 4.0),
        BUBBLE => (CREAM, TEAL, CREAM, 3.0),
        CAPTION | 4 => (MUSTARD, CORAL, CORAL, 3.0),
        n if n % 2 == 0 => (CREAM, CORAL, MUSTARD, 3.0),
        _ => (CREAM, TEAL, TEAL, 3.0),
    };
    let line = line * k;
    let cell = 7.0 * k;
    for (i, p) in buf.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
        let d = inside(kind, x, y, bw, bh, k);
        let a = (d + 0.5).clamp(0.0, 1.0);
        let s = if off > 0.0 { (inside(kind, x - off, y - off, bw, bh, k) + 0.5).clamp(0.0, 1.0) } else { 0.0 };
        if a == 0.0 && s == 0.0 {
            continue;
        }
        let mut c = paper;
        // Noktalar bir köşeden yayılır
        let (u, v) = ((x + y) / cell * 0.7071, (x - y) / cell * 0.7071);
        let (du, dv) = (u - u.floor() - 0.5, v - v.floor() - 0.5);
        let cover = match kind {
            PANEL => (y / bh * 0.42 - 0.10).max(0.0) + ((x / bw - 0.8) * 0.5).max(0.0),
            BURST => 0.30,
            BUBBLE => 0.0,
            _ => ((x / bw - 0.80) * 1.5).max(0.0) + ((0.05 - x / bw) * 5.0).max(0.0),
        };
        let t = (((cover.min(0.5) / std::f32::consts::PI).sqrt() - (du * du + dv * dv).sqrt()) * cell + 0.5).clamp(0.0, 1.0) * if cover > 0.01 { 1.0 } else { 0.0 } * if kind == PANEL { 0.34 } else { 0.75 };
        (0..3).for_each(|i| c[i] += (dot[i] - c[i]) * t);
        // Kenar: mürekkep; koyu panelde dıştan krem, içten mürekkep
        let edge = (line - d + 0.5).clamp(0.0, 1.0);
        let ink = if kind == PANEL { CREAM } else { INK };
        (0..3).for_each(|i| c[i] += (ink[i] - c[i]) * edge);
        let body = if kind == PANEL { a * (0.95 + 0.05 * edge) } else { a };
        let out = body + s * (1.0 - body);
        let m = |i: usize| ((c[i] * body + shadow[i] * s * (1.0 - body)) / out.max(0.001)).clamp(0.0, 255.0) as u8;
        *p = Rgba8Pixel { r: m(0), g: m(1), b: m(2), a: (out * 255.0) as u8 };
    }
    Image::from_rgba8(buf)
}

/// Poyraz'ın balonda söyledikleri. Tıkladıkça sıradaki gelir.
pub const TALK: [&str; 8] = [
    "Gizli sayıyı buldun!",
    "Fırtına yaklaşıyor. Sesi aç!",
    "Bu atkıyı kendim ördüm.",
    "Fener yanıyorsa parti var.",
    "Bir şarkı seç, gerisi bende.",
    "Lodos kuzenim olur.",
    "Islanmak serbest!",
    "Kanat çırpmadan dinlenmez.",
];

pub const SFX: [&str; 7] = ["VUUUŞ!", "ŞLAP!", "GÜÜÜM!", "FIRRRT!", "ÇATIRT!", "HUUUP!", "ZIIINK!"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sheet_has_a_body_and_clear_corners() {
        for kind in 0..=8 {
            let i = sheet(kind, 240, 80, 1.0).to_rgba8().unwrap();
            let at = |x: usize, y: usize| i.as_slice()[y * 240 + x].a;
            assert!(at(120, 40) > 200, "{kind}");
            assert!(kind == PANEL || at(239, 0) < 40, "{kind}");
        }
        assert!(page(320, 180).is_some());
    }
}

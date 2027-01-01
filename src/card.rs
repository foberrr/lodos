//! Paylaşmalık şarkı kartı: bulanık kapak, kapak, ad, sanatçı ve Lodos dalgası.
use crate::{
    art,
    aura::text::{Face, Shaped, Type},
};
use image::{Rgb, RgbImage, RgbaImage};

const W: u32 = 1080;
const H: u32 = 1350;

fn stamp(out: &mut RgbImage, s: &Shaped, cx: f32, cy: f32, c: [f32; 3], alpha: f32) {
    for g in &s.glyphs {
        let (x0, y0) = ((cx + g.x).round() as i32, (cy + g.y).round() as i32);
        for y in 0..g.sprite.h {
            for x in 0..g.sprite.w {
                let a = g.sprite.mask[y * g.sprite.w + x] as f32 / 255.0 * alpha;
                let (px, py) = (x0 + x as i32, y0 + y as i32);
                if a > 0.0 && px >= 0 && py >= 0 && (px as u32) < W && (py as u32) < H {
                    let p = out.get_pixel_mut(px as u32, py as u32);
                    (0..3).for_each(|i| p.0[i] = (p.0[i] as f32 + (c[i] - p.0[i] as f32) * a) as u8);
                }
            }
        }
    }
}

/// Yazıyı en çok iki satıra böler, sığana kadar küçültür.
fn lines(ty: &mut Type, text: &str, px: f32) -> Vec<Shaped> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut px = px;
    loop {
        let mut rows = vec![String::new()];
        for w in &words {
            let last = rows.last().unwrap();
            let joined = if last.is_empty() { w.to_string() } else { format!("{last} {w}") };
            if last.is_empty() || ty.shape(&joined, Face::Wide, px).w <= 900.0 {
                *rows.last_mut().unwrap() = joined;
            } else {
                rows.push(w.to_string());
            }
        }
        let out: Vec<Shaped> = rows.iter().map(|r| ty.shape(r, Face::Wide, px)).collect();
        if (out.len() <= 2 && out.iter().all(|s| s.w <= 920.0)) || px < 24.0 {
            return out;
        }
        px *= 0.9;
    }
}

pub fn make(cover: &[u8], title: &str, artist: &str, accent: [u8; 3]) -> Option<RgbImage> {
    let back = art::backdrop(&art::soften(cover)?, W, H);
    let mut out = RgbImage::from_raw(W, H, back.as_bytes().to_vec())?;
    let (px, _, _) = art::cover(cover, 800, 46.0)?;
    let pic = RgbaImage::from_raw(800, 800, px.as_bytes().to_vec())?;
    for (x, y, p) in pic.enumerate_pixels() {
        let q = out.get_pixel_mut(140 + x, 120 + y);
        let a = p.0[3] as f32 / 255.0;
        *q = Rgb(std::array::from_fn(|i| (q.0[i] as f32 + (p.0[i] as f32 - q.0[i] as f32) * a) as u8));
    }
    let c = accent.map(|v| v as f32);
    // Kapağın altındaki dalga
    for x in 140..940u32 {
        let t = (x - 140) as f32;
        let edge = (t / 60.0).min((800.0 - t) / 60.0).clamp(0.0, 1.0);
        let mid = 985.0 + edge * 15.0 * ((t * 0.045).sin() * 0.72 + (t * 0.016 + 1.0).sin() * 0.42);
        for y in 950..1020u32 {
            let a = (4.2 - (y as f32 + 0.5 - mid).abs()).clamp(0.0, 1.0);
            let q = out.get_pixel_mut(x, y);
            (0..3).for_each(|i| q.0[i] = (q.0[i] as f32 + (c[i] - q.0[i] as f32) * a) as u8);
        }
    }
    let mut ty = Type::new();
    ty.prepare(&format!("{title}{artist}"));
    let mut y = 1092.0;
    for s in lines(&mut ty, title, 66.0) {
        stamp(&mut out, &s, 540.0, y, [255.0, 250.0, 242.0], 1.0);
        y += s.px * 1.2;
    }
    if let Some(s) = lines(&mut ty, artist, 34.0).first() {
        stamp(&mut out, s, 540.0, y + 2.0, [255.0, 250.0, 242.0], 0.72);
    }
    let s = ty.shape("lodos", Face::Wide, 24.0);
    stamp(&mut out, &s, 540.0, 1306.0, c, 0.9);
    Some(out)
}

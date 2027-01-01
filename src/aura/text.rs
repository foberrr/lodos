//! Yazıyı harf harf resme çevirir; her harf sonradan ayrı ayrı hareket edebilir.
use cosmic_text::{fontdb, Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent};
use std::{collections::HashMap, sync::Arc};

/// Harf resmi; çevresinde bir piksellik boş kenar vardır ki okurken sınır bakılmasın.
pub struct Sprite {
    pub w: usize,
    pub h: usize,
    pub mask: Vec<u8>,
}

/// Harf: `x`, `y` kelimenin ortasına göre sol üst köşesi.
#[derive(Clone)]
pub struct Glyph {
    pub sprite: Arc<Sprite>,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Default)]
pub struct Shaped {
    pub glyphs: Vec<Glyph>,
    pub w: f32,
    pub px: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Geniş ve kalın: okunan satırlar
    Wide,
    /// Dar ve uzun: patlayan kelimeler
    Tall,
    /// Kirli baskı
    Dirt,
    /// Kalın tırnaklı, gazete başlığı gibi
    Slab,
    /// El yazısı
    Hand,
}

pub struct Type {
    fs: FontSystem,
    swash: SwashCache,
    faces: Vec<(String, fontdb::Weight)>,
    sprites: HashMap<cosmic_text::CacheKey, Option<(Arc<Sprite>, i32, i32)>>,
    bytes: usize,
    system: bool,
}

impl Type {
    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        let fonts: [&'static [u8]; 5] = [
            include_bytes!("../../ui/fonts/Montserrat-ExtraBold.ttf"),
            include_bytes!("../../ui/fonts/Anton-Regular.ttf"),
            include_bytes!("../../ui/fonts/RubikDirt.ttf"),
            include_bytes!("../../ui/fonts/Bitter-Black.ttf"),
            include_bytes!("../../ui/fonts/PatrickHand.ttf"),
        ];
        let mut faces = Vec::new();
        for f in fonts {
            // Yazı tipi programın içinden okunur, belleğe kopyalanmaz
            for id in db.load_font_source(fontdb::Source::Binary(Arc::new(f))) {
                if let Some(f) = db.face(id) {
                    faces.push((f.families[0].0.clone(), f.weight));
                }
            }
        }
        Self {
            fs: FontSystem::new_with_locale_and_db("tr-TR".into(), db),
            swash: SwashCache::new(),
            faces,
            sprites: HashMap::new(),
            bytes: 0,
            system: false,
        }
    }

    /// Latin ve Kiril dışı harf varsa Windows'un kendi yazı tiplerini de yükler.
    pub fn prepare(&mut self, text: &str) {
        let covered = |c: char| matches!(c as u32, 0..=0x24F | 0x400..=0x52F | 0x2010..=0x2026);
        if !self.system && !text.chars().all(covered) {
            self.fs.db_mut().load_system_fonts();
            self.system = true;
        }
    }

    pub fn shape(&mut self, text: &str, face: Face, px: f32) -> Shaped {
        let px = px.max(4.0).round();
        let (family, weight) = self.faces[face as usize].clone();
        let mut b = Buffer::new(&mut self.fs, Metrics::new(px, px * 1.2));
        b.set_size(None, None);
        b.set_text(text, &Attrs::new().family(Family::Name(&family)).weight(weight), Shaping::Advanced, None);
        b.shape_until_scroll(&mut self.fs, false);
        // Büyük harflerin yarı yüksekliği: kelime buna göre ortalanır.
        let mid = px * match face {
            Face::Tall => 0.43,
            Face::Hand => 0.30,
            _ => 0.35,
        };
        let mut out = Shaped { px, ..Default::default() };
        let Some(run) = b.layout_runs().next() else { return out };
        out.w = run.line_w;
        for g in run.glyphs {
            let p = g.physical((0.0, 0.0), 1.0);
            if !self.sprites.contains_key(&p.cache_key) {
                let s = self.swash.get_image_uncached(&mut self.fs, p.cache_key).and_then(|i| {
                    let (w, h) = (i.placement.width as usize, i.placement.height as usize);
                    let mask: Vec<u8> = match i.content {
                        SwashContent::Mask => i.data,
                        _ => i.data.chunks_exact(4).map(|c| c[3]).collect(),
                    };
                    (w * h > 0 && mask.len() >= w * h).then(|| {
                        let mut pad = vec![0u8; (w + 2) * (h + 2)];
                        for (y, r) in mask.chunks_exact(w).take(h).enumerate() {
                            pad[(y + 1) * (w + 2) + 1..][..w].copy_from_slice(r);
                        }
                        (Arc::new(Sprite { w: w + 2, h: h + 2, mask: pad }), i.placement.left - 1, i.placement.top + 1)
                    })
                });
                self.bytes += s.as_ref().map_or(0, |s| s.0.mask.len());
                self.sprites.insert(p.cache_key, s);
            }
            if let Some(Some((s, left, top))) = self.sprites.get(&p.cache_key) {
                out.glyphs.push(Glyph {
                    sprite: s.clone(),
                    x: (p.x + left) as f32 - out.w / 2.0,
                    y: (p.y - top) as f32 + mid,
                });
            }
        }
        out
    }

    /// Harf resimleri birikirse boşaltır; ekrandakiler kendi kopyasını tutar.
    pub fn trim(&mut self) {
        if self.bytes > 12 << 20 {
            self.sprites.clear();
            self.bytes = 0;
        }
    }
}

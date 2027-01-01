//! Aura Mode: sözleri tam ekran bir klibe çevirir. Kendi iş parçacığında çizer,
//! kapanınca bütün belleğini geri verir.
pub mod beat;
mod paint;
mod stage;
pub mod text;

use crate::lyrics::Lyrics;
pub use paint::{Rgb, Scene};
use slint::{Rgb8Pixel, SharedPixelBuffer};
use std::{
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

pub type Frame = SharedPixelBuffer<Rgb8Pixel>;

/// Arayüzün sahneye ilettiği son durum.
#[derive(Clone)]
pub struct Live {
    pub lyrics: Arc<Lyrics>,
    pub title: String,
    pub artist: String,
    pub pal: [Rgb; 3],
    pub pos: u64,
    pub at: Instant,
    pub playing: bool,
    pub size: (u32, u32),
    pub gentle: bool,
    /// Boşsa şarkıya göre seçilir
    pub scene: Option<Scene>,
}

impl Live {
    /// Aynı şarkı her seferinde aynı sahneyi alır.
    fn scene(&self) -> Scene {
        let n = self.title.bytes().chain(self.artist.bytes()).fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
        self.scene.unwrap_or(Scene::ALL[(n >> 3) as usize % Scene::ALL.len()])
    }
}

struct Shared {
    live: Live,
    stop: bool,
    /// Arayüz son kareyi ekrana koydu mu
    shown: bool,
}

pub struct Aura {
    shared: Arc<(Mutex<Shared>, Condvar)>,
}

impl Aura {
    pub fn start(live: Live, send: impl Fn(Frame) + Send + 'static) -> Self {
        let shared = Arc::new((Mutex::new(Shared { live, stop: false, shown: true }), Condvar::new()));
        let s = shared.clone();
        let _ = std::thread::Builder::new().name("aura".into()).stack_size(2 << 20).spawn(move || run(&s, send));
        Self { shared }
    }

    pub fn update(&self, f: impl FnOnce(&mut Live)) {
        f(&mut self.shared.0.lock().unwrap().live);
    }

    pub fn shown(&self) {
        self.shared.0.lock().unwrap().shown = true;
        self.shared.1.notify_one();
    }
}

impl Drop for Aura {
    fn drop(&mut self) {
        self.shared.0.lock().unwrap().stop = true;
        self.shared.1.notify_one();
    }
}

/// Çok büyük ekranlarda yarı boyda çizer; gözle fark edilmez, işlemci rahatlar.
fn canvas((w, h): (u32, u32)) -> (usize, usize) {
    let k = if w as u64 * h as u64 > 4_200_000 { 2 } else { 1 };
    ((w / k).max(64) as usize, (h / k).max(64) as usize)
}

/// Şarkı saatini yumuşatır: küçük düzeltmeler sıçrama değil, hafif hızlanma olur.
#[derive(Default)]
pub struct Clock {
    pos: f32,
    last: Option<Instant>,
}

impl Clock {
    pub fn step(&mut self, target: f32, playing: bool) -> f32 {
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |l| now.duration_since(l).as_secs_f32() * 1000.0);
        self.last = Some(now);
        let guess = self.pos + if playing { dt } else { 0.0 };
        let off = target - guess;
        self.pos = if off.abs() > 420.0 { target } else { guess + off * (dt / 260.0).min(1.0) };
        self.pos
    }
}

fn run(shared: &(Mutex<Shared>, Condvar), send: impl Fn(Frame)) {
    let meter = beat::Meter::new();
    let _ear = beat::listen(meter.clone());
    let born = Instant::now();
    let mut clock = Clock::default();
    let mut size = (0, 0);
    let mut tools: Option<(paint::Painter, stage::Director)> = None;
    let mut spare: Vec<Frame> = Vec::new();
    loop {
        let began = Instant::now();
        let live = {
            let mut g = shared.0.lock().unwrap();
            while !g.shown && !g.stop {
                g = shared.1.wait(g).unwrap();
            }
            if g.stop {
                return;
            }
            g.shown = false;
            g.live.clone()
        };
        let want = canvas(live.size);
        if want != size {
            size = want;
            spare = (0..3).map(|_| Frame::new(want.0 as u32, want.1 as u32)).collect();
            match &mut tools {
                Some((p, d)) => {
                    *p = paint::Painter::new(want.0, want.1);
                    d.resize(want.0, want.1);
                }
                None => tools = Some((paint::Painter::new(want.0, want.1), stage::Director::new(want.0, want.1))),
            }
        }
        let (painter, director) = tools.as_mut().unwrap();
        let target = live.pos as f32 + if live.playing { live.at.elapsed().as_secs_f32() * 1000.0 } else { 0.0 };
        let input = stage::Input {
            scene: live.scene(),
            pos: clock.step(target, live.playing),
            time: born.elapsed().as_secs_f32(),
            heard: meter.read(),
            lyrics: live.lyrics,
            title: live.title,
            artist: live.artist,
            pal: live.pal,
            gentle: live.gentle,
        };
        let (draws, look) = director.frame(&input);
        // Üç tampon dönerek kullanılır; ekrandakine dokunulmaz.
        let mut f = spare.remove(0);
        painter.paint(f.make_mut_bytes(), &draws, &look);
        send(f.clone());
        spare.push(f);
        let gap = if live.playing { 16 } else { 33 };
        std::thread::sleep(Duration::from_millis(gap).saturating_sub(began.elapsed()));
    }
}

/// Test: verilen anların karelerini dosyaya yazar ve hızını ölçer.
#[cfg(feature = "testapi")]
pub fn dump(dir: &str, w: usize, h: usize, lyrics: Arc<Lyrics>, pal: [Rgb; 3], from: f32, to: f32, step: f32, scene: Scene) {
    let (mut p, mut d) = (paint::Painter::new(w, h), stage::Director::new(w, h));
    if scene == Scene::Punk {
        d.frame(&stage::Input { scene, lyrics: lyrics.clone(), title: String::new(), artist: String::new(), pal, pos: 0.0, time: 0.0, heard: beat::Reading::default(), gentle: false });
        std::thread::sleep(Duration::from_millis(2500));
    }
    let mut buf = vec![0u8; w * h * 3];
    let (mut n, mut spent, mut worst) = (0, 0.0f32, 0.0f32);
    let mut t = from;
    while t < to {
        let s = Instant::now();
        // 120 BPM davul çalıyormuş gibi
        let age = (t / 1000.0) % 0.5;
        let heard = beat::Reading { level: 0.45 + 0.4 * (-age * 5.0).exp(), bass: (-age * 7.0).exp(), beat_age: age, live: true };
        let (draws, look) = d.frame(&stage::Input { lyrics: lyrics.clone(), title: "Gece Vapuru".into(), artist: "Örnek Grup".into(), pal, pos: t, time: t / 1000.0, heard, gentle: false, scene });
        p.paint(&mut buf, &draws, &look);
        let ms = s.elapsed().as_secs_f32() * 1000.0;
        (spent, worst, n) = (spent + ms, worst.max(ms), n + 1);
        image::save_buffer(format!("{dir}/{n:05}.png"), &buf, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
        t += step;
    }
    debug_assert_eq!(p.size(), (w, h));
    println!("{n} kare, ortalama {:.1} ms, en uzun {worst:.1} ms", spent / n as f32);
}

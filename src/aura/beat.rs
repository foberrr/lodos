//! Bilgisayarın çaldığı sesi ölçüp vuruşları bulur. Ses kaydedilmez, saklanmaz;
//! yalnızca o anki ses gücü ve son vuruş zamanı tutulur.
use std::{
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
        Arc,
    },
    time::Instant,
};

pub struct Meter {
    born: Instant,
    level: AtomicU32,
    bass: AtomicU32,
    beat_ms: AtomicU64,
    heard_ms: AtomicU64,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Reading {
    pub level: f32,
    pub bass: f32,
    /// Son vuruştan beri geçen saniye
    pub beat_age: f32,
    /// Gerçek ses geliyor mu
    pub live: bool,
}

impl Meter {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            born: Instant::now(),
            level: AtomicU32::new(0),
            bass: AtomicU32::new(0),
            beat_ms: AtomicU64::new(0),
            heard_ms: AtomicU64::new(0),
        })
    }

    pub fn read(&self) -> Reading {
        let now = self.born.elapsed().as_millis() as u64;
        let heard = self.heard_ms.load(Relaxed);
        Reading {
            level: f32::from_bits(self.level.load(Relaxed)),
            bass: f32::from_bits(self.bass.load(Relaxed)),
            beat_age: now.saturating_sub(self.beat_ms.load(Relaxed)) as f32 / 1000.0,
            live: heard > 0 && now.saturating_sub(heard) < 700,
        }
    }
}

/// Örnekleri küçük pencerelere bölüp bas enerjisindeki ani artışları arar.
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Analyzer {
    out: Arc<Meter>,
    rate: f32,
    hop: usize,
    low: [f32; 2],
    n: usize,
    sum: f32,
    sum_low: f32,
    peak: f32,
    peak_low: f32,
    slow: f32,
    rise: f32,
    since_beat: f32,
    smooth: f32,
    smooth_low: f32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Analyzer {
    pub fn new(rate: f32, out: Arc<Meter>) -> Self {
        Self {
            out,
            rate,
            hop: (rate / 90.0) as usize,
            low: [0.0; 2],
            n: 0,
            sum: 0.0,
            sum_low: 0.0,
            peak: 1e-4,
            peak_low: 1e-4,
            slow: 0.0,
            rise: 0.0,
            since_beat: 1.0,
            smooth: 0.0,
            smooth_low: 0.0,
        }
    }

    /// Vuruş bulunursa `true` döner.
    pub fn push(&mut self, s: f32) -> bool {
        // 140 Hz altını geçiren iki basamaklı süzgeç
        let k = (std::f32::consts::TAU * 140.0 / self.rate).min(1.0);
        self.low[0] += k * (s - self.low[0]);
        self.low[1] += k * (self.low[0] - self.low[1]);
        self.sum += s * s;
        self.sum_low += self.low[1] * self.low[1];
        self.n += 1;
        self.n >= self.hop && self.window()
    }

    fn window(&mut self) -> bool {
        let n = self.n as f32;
        let (e, el) = ((self.sum / n).sqrt(), (self.sum_low / n).sqrt());
        (self.n, self.sum, self.sum_low) = (0, 0.0, 0.0);
        let dt = n / self.rate;
        // Ses açık da olsa kısık da olsa aynı tepkiyi ver: yakın geçmişin tepesine oranla.
        let fade = (-dt / 6.0).exp();
        self.peak = (self.peak * fade).max(e).max(1e-4);
        self.peak_low = (self.peak_low * fade).max(el).max(1e-4);
        let (v, b) = (e / self.peak, el / self.peak_low);
        self.smooth = if v > self.smooth { v } else { self.smooth + (v - self.smooth) * (dt * 7.0).min(1.0) };
        self.smooth_low = if b > self.smooth_low { b } else { self.smooth_low + (b - self.smooth_low) * (dt * 9.0).min(1.0) };

        let jump = (b - self.slow).max(0.0);
        self.slow += (b - self.slow) * (dt * 14.0).min(1.0);
        self.since_beat += dt;
        let loud = e > 0.002;
        let beat = loud && jump > 0.18 && jump > self.rise * 2.2 && self.since_beat > 0.24;
        self.rise += (jump - self.rise) * (dt * 1.2).min(1.0);

        let now = self.out.born.elapsed().as_millis() as u64;
        self.out.level.store((if loud { self.smooth } else { 0.0 }).to_bits(), Relaxed);
        self.out.bass.store((if loud { self.smooth_low } else { 0.0 }).to_bits(), Relaxed);
        if loud {
            self.out.heard_ms.store(now.max(1), Relaxed);
        }
        if beat {
            self.since_beat = 0.0;
            self.out.beat_ms.store(now, Relaxed);
        }
        beat
    }
}

/// Varsayılan hoparlöre giden sesi dinlemeye başlar. Dönen değer yaşadıkça sürer.
#[cfg(windows)]
pub fn listen(out: Arc<Meter>) -> Option<cpal::Stream> {
    use cpal::{
        traits::{DeviceTrait, HostTrait, StreamTrait},
        SampleFormat,
    };
    let dev = cpal::default_host().default_output_device()?;
    let sup = dev.default_output_config().ok()?;
    let (ch, format) = (sup.channels().max(1) as usize, sup.sample_format());
    let cfg: cpal::StreamConfig = sup.into();
    let mut a = Analyzer::new(cfg.sample_rate as f32, out);
    let mut feed = move |frame: &mut dyn Iterator<Item = f32>| {
        a.push(frame.sum::<f32>() / ch as f32);
    };
    let quiet = |_| {};
    // Çıkış aygıtında giriş akışı açmak WASAPI'de "loopback" demek.
    let s = match format {
        SampleFormat::F32 => dev.build_input_stream(
            cfg,
            move |d: &[f32], _: &_| d.chunks_exact(ch).for_each(|c| feed(&mut c.iter().copied())),
            quiet,
            None,
        ),
        SampleFormat::I16 => dev.build_input_stream(
            cfg,
            move |d: &[i16], _: &_| d.chunks_exact(ch).for_each(|c| feed(&mut c.iter().map(|v| *v as f32 / 32768.0))),
            quiet,
            None,
        ),
        SampleFormat::I32 => dev.build_input_stream(
            cfg,
            move |d: &[i32], _: &_| d.chunks_exact(ch).for_each(|c| feed(&mut c.iter().map(|v| *v as f32 / 2147483648.0))),
            quiet,
            None,
        ),
        _ => return None,
    }
    .ok()?;
    s.play().ok()?;
    Some(s)
}

#[cfg(not(windows))]
pub fn listen(_out: Arc<Meter>) -> Option<()> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 120 BPM davul + sürekli tiz ses + gürültü; ses şiddeti `gain`.
    fn beats(gain: f32, kick: bool) -> Vec<f32> {
        let sr = 48_000.0;
        let mut a = Analyzer::new(sr, Meter::new());
        let (mut hits, mut seed) = (Vec::new(), 1u32);
        for i in 0..(sr as usize * 10) {
            let t = i as f32 / sr;
            let p = t % 0.5;
            let k = if kick { (-p * 18.0).exp() * (p * 60.0 * std::f32::consts::TAU).sin() * 0.7 } else { 0.0 };
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 16) as f32 / 65536.0 - 0.5;
            let s = k + 0.12 * (t * 880.0 * std::f32::consts::TAU).sin() + 0.05 * noise;
            if a.push(s * gain) {
                hits.push(t);
            }
        }
        hits
    }

    #[test]
    fn finds_every_kick_at_any_volume() {
        for g in [1.0, 0.1, 0.03] {
            let h = beats(g, true);
            let late: Vec<_> = h.iter().filter(|t| **t > 1.0).collect();
            assert!((17..=19).contains(&late.len()), "ses {g}: {} vuruş", late.len());
            assert!(late.iter().all(|t| *t % 0.5 < 0.06), "ses {g}: {late:?}");
        }
    }

    #[test]
    fn steady_sound_has_no_beats() {
        assert!(beats(1.0, false).iter().filter(|t| **t > 1.0).count() <= 1);
    }
}

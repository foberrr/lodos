//! Senkron sözler: LRC biçimini okur, kelime zamanlarını çıkarır.
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub at: u64,
    pub end: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: u64,
    /// Söylenmenin bittiği an (sonraki satırın başı değil)
    pub end: u64,
    pub text: String,
    pub words: Vec<Word>,
    /// Şarkıda tekrar eden satır; büyük olasılıkla nakarat
    pub hot: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub synced: bool,
}

/// `[dd:ss.xx]` ya da `<dd:ss.xx>` içindeki zamanı milisaniyeye çevirir.
fn stamp(s: &str) -> Option<u64> {
    let (m, rest) = s.split_once(':')?;
    let (sec, frac) = rest.split_once(['.', ':']).unwrap_or((rest, "0"));
    let ms = match frac.len() {
        0 => 0,
        n => frac.get(..n.min(3))?.parse::<u64>().ok()? * [100, 10, 1][n.min(3) - 1],
    };
    Some(m.trim().parse::<u64>().ok()? * 60_000 + sec.parse::<u64>().ok()? * 1000 + ms)
}

/// Kelimeyi söylemenin göreli süresi: uzun kelime daha uzun sürer.
fn weight(w: &str) -> f32 {
    1.5 + w.chars().filter(|c| c.is_alphanumeric()).count() as f32
}

/// Boşluk kullanmayan dillerde (Japonca, Çince) satırı birkaç harflik parçalara böler.
fn split(text: &str) -> Vec<String> {
    let cjk = |c: char| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF);
    let mut out = Vec::new();
    for w in text.split_whitespace() {
        let cs: Vec<char> = w.chars().collect();
        if cs.len() > 4 && cs.iter().filter(|c| cjk(**c)).count() * 2 > cs.len() {
            out.extend(cs.chunks(3).map(|c| c.iter().collect::<String>()));
        } else {
            out.push(w.to_string());
        }
    }
    out
}

fn words(raw: &str, start: u64, next: u64) -> (String, Vec<Word>) {
    // Gelişmiş LRC: her kelimenin önünde kendi zamanı var.
    if raw.contains('<') {
        let mut v: Vec<Word> = Vec::new();
        for part in raw.split('<').skip(1) {
            let Some((t, w)) = part.split_once('>') else { continue };
            let Some(at) = stamp(t) else { continue };
            if let Some(l) = v.last_mut() {
                l.end = l.end.min(at);
            }
            if !w.trim().is_empty() {
                v.push(Word { text: w.trim().into(), at, end: next.max(at + 1) });
            }
        }
        if !v.is_empty() {
            let text = v.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            return (text, v);
        }
    }
    let ws = split(raw);
    let total: f32 = ws.iter().map(|w| weight(w)).sum();
    // Satır hızlıysa boşluğu doldurur, yavaşsa insan hızında söyler.
    let gap = next.saturating_sub(start) as f32;
    let sing = (gap * 0.9).min(total * 95.0).max(1.0);
    let mut t = 0.0;
    let v = ws
        .into_iter()
        .map(|text| {
            let at = start + (sing * t / total) as u64;
            t += weight(&text);
            Word { text, at, end: start + (sing * t / total) as u64 }
        })
        .collect();
    (raw.trim().to_string(), v)
}

fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

impl Lyrics {
    pub fn parse_lrc(src: &str, duration: u64) -> Self {
        let mut raw: Vec<(u64, String)> = Vec::new();
        for l in src.lines() {
            let mut rest = l.trim();
            let mut at = Vec::new();
            while let Some(r) = rest.strip_prefix('[') {
                let Some((t, r)) = r.split_once(']') else { break };
                at.extend(stamp(t));
                rest = r.trim_start();
            }
            raw.extend(at.into_iter().map(|t| (t, rest.to_string())));
        }
        raw.sort_by_key(|r| r.0);
        let mut lines: Vec<Line> = Vec::new();
        for i in 0..raw.len() {
            let (start, text) = (raw[i].0, &raw[i].1);
            if text.is_empty() {
                continue;
            }
            let next = raw.get(i + 1).map_or(duration.max(start + 4000), |n| n.0);
            let (text, words) = words(text, start, next);
            if let Some(last) = words.last() {
                lines.push(Line { start, end: last.end, text, hot: false, words });
            }
        }
        let mut seen: HashMap<String, u32> = HashMap::new();
        for l in &lines {
            *seen.entry(key(&l.text)).or_default() += 1;
        }
        for l in &mut lines {
            l.hot = seen[&key(&l.text)] > 1;
        }
        Self { synced: !lines.is_empty(), lines }
    }

    pub fn plain(src: &str) -> Self {
        let line = |t: &str| Line { start: 0, end: 0, text: t.trim().into(), words: Vec::new(), hot: false };
        Self { synced: false, lines: src.trim().lines().map(line).collect() }
    }

    /// Nakaratların başı ve sonu: tekrar eden satırların kümeleri.
    pub fn choruses(&self) -> Vec<(u64, u64)> {
        if !self.synced {
            return Vec::new();
        }
        let mut out: Vec<(u64, u64, usize)> = Vec::new();
        let mut last = usize::MAX;
        for (i, l) in self.lines.iter().enumerate().filter(|(_, l)| l.hot) {
            let end = self.lines.get(i + 1).map_or(l.end + 1500, |n| n.start.min(l.end + 2500));
            match out.last_mut() {
                // Arada tek farklı satır varsa aynı nakarat sayılır
                Some(c) if last != usize::MAX && i - last <= 2 && l.start.saturating_sub(c.1) < 6000 => (c.1, c.2) = (end, c.2 + 1),
                _ => out.push((l.start, end, 1)),
            }
            last = i;
        }
        // Tek tük tekrarlar ve çok kısa kümeler nakarat değildir
        out.into_iter().filter(|c| c.2 >= 2 && c.1 - c.0 >= 5000).map(|c| (c.0, c.1)).collect()
    }

    /// Verilen anda söylenen (ya da en son söylenmiş) satır.
    pub fn at(&self, ms: u64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines.partition_point(|l| l.start <= ms).checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_times_gaps_and_repeats() {
        let l = Lyrics::parse_lrc("[ar:x]\n[00:10.50]deneme satırı bir\n[00:14.00]\n[00:20.00][00:40.000]tekrar eden satır\n", 60_000);
        assert!(l.synced);
        assert_eq!(l.lines.iter().map(|l| l.start).collect::<Vec<_>>(), [10_500, 20_000, 40_000]);
        assert!(l.lines[0].end <= 14_000 && !l.lines[0].hot && l.lines[1].hot);
        assert_eq!(l.lines[0].words.len(), 3);
        assert!(l.lines[0].words.windows(2).all(|w| w[0].at < w[1].at));
        assert_eq!((l.at(0), l.at(10_500), l.at(25_000)), (None, Some(0), Some(1)));
    }

    #[test]
    fn finds_chorus_blocks() {
        let src = "[00:01.00]bir\n[00:05.00]a a\n[00:09.00]b b\n[00:13.00]iki\n[00:20.00]üç\n[00:30.00]a a\n[00:33.00]farklı\n[00:36.00]b b\n[00:45.00]son\n[00:50.00]son";
        let c = Lyrics::parse_lrc(src, 60_000).choruses();
        assert_eq!(c.len(), 3, "{c:?}");
        assert_eq!((c[0].0, c[1].0), (5000, 30_000));
        assert!(c[0].1 <= 13_000 && c[1].1 > 36_000);
    }

    #[test]
    fn uses_word_times_when_given() {
        let l = Lyrics::parse_lrc("[00:01.00]<00:01.00>bir <00:01.50>iki", 5000);
        assert_eq!(l.lines[0].text, "bir iki");
        assert_eq!(l.lines[0].words[1].at, 1500);
        assert_eq!(l.lines[0].words[0].end, 1500);
    }

    #[test]
    fn garbage_is_not_a_crash() {
        for s in ["", "[", "[aa:bb]x", "[00:01.ğ]x", "<", "[00:01.00]<", "[99999999999999999999:00.0]x"] {
            Lyrics::parse_lrc(s, 1000);
        }
    }
}

//! Çalma durumu ve komutları. Motor hazırsa yerel WebSocket ile, değilse
//! Web API üzerinden kullanıcının açık olan başka bir Spotify cihazıyla çalışır.
use crate::{
    api::{Client, Playback},
    engine,
};
use serde_json::{json, Value};
use std::{
    process::Child,
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum EngineState {
    #[default]
    Missing,
    NeedsKey,
    Starting,
    /// Motor çalışıyor, Spotify uygulamasından bir kez seçilmesi bekleniyor.
    NeedsPairing,
    Ready,
    Expired,
    Failed,
}

#[derive(Clone, Default)]
pub struct Now {
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    /// Kart için büyük kapak
    pub cover_big: String,
    pub duration: u64,
    pub position: u64,
    pub at: Option<Instant>,
    pub playing: bool,
    pub volume: u32,
    pub shuffle: bool,
    /// 0 kapalı, 1 liste, 2 şarkı
    pub repeat: u8,
    pub device: String,
    pub engine: EngineState,
}

impl Now {
    pub fn position_now(&self) -> u64 {
        let extra = match self.at {
            Some(t) if self.playing => t.elapsed().as_millis() as u64,
            _ => 0,
        };
        (self.position + extra).min(self.duration)
    }

    fn set_pos(&mut self, ms: u64) {
        self.position = ms;
        self.at = Some(Instant::now());
    }
}

pub enum Cmd {
    /// Çalma listesi varsa `context`; `uris` tıklanan şarkıyla başlar.
    Play { context: Option<String>, uris: Vec<String> },
    Toggle,
    Next,
    Prev,
    Seek(u64),
    Volume(u32),
    Shuffle,
    Repeat,
    Queue(String),
    StartEngine,
    StopEngine,
    /// Bağlantı numarası + mesaj; eski bağlantıdan gelenler atılır.
    Event(u32, Value),
    EventsClosed(u32),
    Refresh,
    Quit(Sender<()>),
}

pub enum Out {
    Now(Now),
    Toast(String),
}

struct Player {
    api: Arc<Client>,
    now: Now,
    child: Option<Child>,
    conn: u32,
    tx: Sender<Cmd>,
    out: Box<dyn Fn(Out) + Send>,
    retries: u32,
}

pub fn spawn(api: Arc<Client>, out: Box<dyn Fn(Out) + Send>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let p = Player {
        api,
        now: Now { volume: 40, ..Default::default() },
        child: None,
        conn: 0,
        tx: tx.clone(),
        out,
        retries: 0,
    };
    std::thread::Builder::new().name("calar".into()).stack_size(512 << 10).spawn(move || p.run(rx)).unwrap();
    tx
}

impl Player {
    fn run(mut self, rx: Receiver<Cmd>) {
        engine::stop_leftover();
        self.start_engine();
        self.emit();
        let mut next_poll = Instant::now();
        loop {
            let wait = next_poll.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(Cmd::Quit(done)) => {
                    self.stop_engine();
                    let _ = done.send(());
                    return;
                }
                Ok(c) => {
                    let user = !matches!(c, Cmd::Event(..) | Cmd::EventsClosed(_));
                    if let Err(e) = self.handle(c) {
                        if !e.is_empty() {
                            (self.out)(Out::Toast(e));
                        }
                    }
                    self.emit();
                    if user && !self.engine_ready() {
                        // Spotify'ın yeni durumu yansıtması biraz sürüyor.
                        next_poll = Instant::now() + Duration::from_millis(900);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    self.check_child();
                    if !self.engine_ready() && self.api.has_login() {
                        self.poll();
                    }
                    self.emit();
                    next_poll = Instant::now() + self.poll_gap();
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn engine_ready(&self) -> bool {
        self.now.engine == EngineState::Ready
    }

    fn poll_gap(&self) -> Duration {
        let secs = if self.engine_ready() {
            20
        } else if self.now.engine == EngineState::Starting {
            1
        } else if self.now.playing {
            let left = self.now.duration.saturating_sub(self.now.position_now()) / 1000 + 1;
            left.clamp(2, 6)
        } else {
            15
        };
        Duration::from_secs(secs)
    }

    fn emit(&self) {
        (self.out)(Out::Now(self.now.clone()));
    }

    // --- Motorun yaşam döngüsü ---

    fn start_engine(&mut self) {
        self.stop_engine();
        self.now.engine = if !engine::installed() {
            EngineState::Missing
        } else if !engine::has_key() {
            EngineState::NeedsKey
        } else {
            match engine::start() {
                Ok(c) => {
                    self.child = Some(c);
                    self.listen();
                    EngineState::Starting
                }
                Err(e) => {
                    (self.out)(Out::Toast(e));
                    EngineState::Failed
                }
            }
        };
    }

    fn stop_engine(&mut self) {
        self.conn += 1;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn check_child(&mut self) {
        let Some(c) = self.child.as_mut() else { return };
        let Ok(Some(status)) = c.try_wait() else { return };
        self.child = None;
        self.conn += 1;
        self.now.playing = false;
        self.now.engine = if status.code() == Some(10) { EngineState::Expired } else { EngineState::Failed };
        if self.now.engine == EngineState::Failed && self.retries < 2 {
            self.retries += 1;
            self.start_engine();
        }
    }

    /// Motor olaylarını ayrı bir iş parçacığında dinler.
    fn listen(&mut self) {
        self.conn += 1;
        let (no, tx) = (self.conn, self.tx.clone());
        let work = move || {
            let mut ws = None;
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(250));
                ws = engine::connect();
                if ws.is_some() {
                    break;
                }
            }
            if let Some(mut ws) = ws {
                let _ = ws.get_ref().set_read_timeout(None);
                while let Ok(m) = ws.read() {
                    if let Ok(v) = serde_json::from_str(m.to_text().unwrap_or("")) {
                        if tx.send(Cmd::Event(no, v)).is_err() {
                            return;
                        }
                    }
                }
            }
            let _ = tx.send(Cmd::EventsClosed(no));
        };
        let _ = std::thread::Builder::new().name("motor-olay".into()).stack_size(256 << 10).spawn(work);
    }

    // --- Komutlar ---

    fn handle(&mut self, c: Cmd) -> Result<(), String> {
        match c {
            Cmd::StartEngine => {
                self.retries = 0;
                self.start_engine();
            }
            Cmd::StopEngine => self.stop_engine(),
            Cmd::EventsClosed(no) if no == self.conn => {
                self.check_child();
                if self.child.is_some() {
                    self.listen();
                }
            }
            Cmd::Event(no, v) if no == self.conn => self.event(&v),
            Cmd::EventsClosed(_) | Cmd::Event(..) | Cmd::Quit(_) => {}
            Cmd::Refresh => {
                if !self.engine_ready() {
                    self.poll();
                }
            }
            Cmd::Play { context, uris } => self.play(context, uris)?,
            Cmd::Toggle => {
                if self.now.playing {
                    self.simple("pause", json!({}), "PUT", "/pause")?;
                    let p = self.now.position_now();
                    self.now.set_pos(p);
                    self.now.playing = false;
                } else if self.engine_ready() {
                    engine::send("activate", json!({}))?;
                    engine::send("play", json!({}))?;
                } else {
                    self.ensure_device()?;
                    self.web("PUT", "/play", None)?;
                    let p = self.now.position;
                    self.now.set_pos(p);
                    self.now.playing = true;
                }
            }
            Cmd::Next => self.simple("skip_next", json!({}), "POST", "/next")?,
            Cmd::Prev => {
                // Şarkının ortasındaysak önce başa sarar.
                if self.now.position_now() > 3000 {
                    self.seek(0)?;
                } else {
                    self.simple("skip_prev", json!({}), "POST", "/previous")?;
                }
            }
            Cmd::Seek(ms) => self.seek(ms)?,
            Cmd::Volume(v) => {
                self.simple("set_volume", json!({"volume": v}), "PUT", &format!("/volume?volume_percent={v}"))?;
                self.now.volume = v;
            }
            Cmd::Shuffle => {
                let on = !self.now.shuffle;
                self.simple("set_shuffle", json!({"enabled": on}), "PUT", &format!("/shuffle?state={on}"))?;
                self.now.shuffle = on;
            }
            Cmd::Repeat => {
                let next = (self.now.repeat + 1) % 3;
                if self.engine_ready() {
                    engine::send("set_repeat_track", json!({"enabled": next == 2}))?;
                    engine::send("set_repeat_context", json!({"enabled": next == 1}))?;
                } else {
                    let s = ["off", "context", "track"][next as usize];
                    self.web("PUT", &format!("/repeat?state={s}"), None)?;
                }
                self.now.repeat = next;
            }
            Cmd::Queue(uri) => {
                self.simple("add_to_queue", json!({"uri": uri}), "POST", &format!("/queue?uri={}", crate::api::enc(&uri)))?;
                (self.out)(Out::Toast("Sıraya eklendi".into()));
            }
        }
        Ok(())
    }

    fn seek(&mut self, ms: u64) -> Result<(), String> {
        self.simple("seek", json!({"position_ms": ms}), "PUT", &format!("/seek?position_ms={ms}"))?;
        self.now.set_pos(ms);
        Ok(())
    }

    fn simple(&self, cmd: &str, extra: Value, method: &str, path: &str) -> Result<(), String> {
        if self.engine_ready() {
            engine::send(cmd, extra)
        } else {
            self.web(method, path, None)
        }
    }

    fn web(&self, method: &str, path: &str, body: Option<Value>) -> Result<(), String> {
        self.api.player(method, path, body).map_err(|e| e.msg)
    }

    fn play(&mut self, context: Option<String>, uris: Vec<String>) -> Result<(), String> {
        let Some(first) = uris.first().cloned() else { return Ok(()) };
        let body = match &context {
            Some(c) => json!({"context_uri": c, "offset": {"uri": first}}),
            None => json!({"uris": uris}),
        };
        if !self.engine_ready() {
            self.ensure_device()?;
            return self.web("PUT", "/play", Some(body));
        }
        // Önce Web API: listeyi doğru şarkıdan başlatabilen tek yol bu.
        let id = self
            .api
            .devices()
            .ok()
            .and_then(|d| d.into_iter().find(|d| d.name == engine::DEVICE && !d.is_restricted))
            .and_then(|d| d.id);
        if let Some(id) = id {
            let path = format!("/play?device_id={}", crate::api::enc(&id));
            if self.api.player("PUT", &path, Some(body)).is_ok() {
                return Ok(());
            }
        }
        // Olmazsa doğrudan motora: şarkıyı çal, devamını sıraya koy.
        engine::send("activate", json!({}))?;
        engine::send("play", json!({"uri": first}))?;
        for u in uris.iter().skip(1).take(20) {
            engine::send("add_to_queue", json!({"uri": u}))?;
        }
        Ok(())
    }

    /// Motor yokken: açık bir Spotify cihazı bulur, gerekirse çalmayı ona aktarır.
    fn ensure_device(&self) -> Result<(), String> {
        let ds = self.api.devices().map_err(|e| e.msg)?;
        if ds.iter().any(|d| d.is_active) {
            return Ok(());
        }
        let Some(id) = ds.into_iter().filter(|d| !d.is_restricted).find_map(|d| d.id) else {
            return Err("Çalacak cihaz yok. Ayarlar'dan ses motorunu kur ya da telefonunda Spotify'ı aç.".into());
        };
        self.web("PUT", "", Some(json!({"device_ids": [id], "play": false})))?;
        std::thread::sleep(Duration::from_millis(500));
        Ok(())
    }

    // --- Durum ---

    fn poll(&mut self) {
        match self.api.playback() {
            Ok(Some(p)) => self.apply_web(p),
            Ok(None) => {
                self.now.playing = false;
                self.now.device.clear();
            }
            Err(_) => {}
        }
    }

    fn apply_web(&mut self, p: Playback) {
        let n = &mut self.now;
        n.playing = p.is_playing;
        n.set_pos(p.progress_ms.unwrap_or(0));
        n.shuffle = p.shuffle_state.unwrap_or(false);
        n.repeat = repeat_no(p.repeat_state.as_deref());
        if let Some(d) = p.device {
            n.device = d.name;
            n.volume = d.volume_percent.unwrap_or(n.volume);
        }
        if let Some(t) = p.item {
            n.title = t.name.clone();
            n.artist = t.artist_line();
            n.album = t.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
            n.cover = t.cover(300);
            n.cover_big = t.cover(640);
            n.duration = t.duration_ms;
            n.uri = t.uri;
        }
    }

    fn event(&mut self, v: &Value) {
        match v["type"].as_str().unwrap_or("") {
            "auth_state" => {
                let on = v["logged_in"].as_bool().unwrap_or(false);
                self.now.engine = if on { EngineState::Ready } else { EngineState::NeedsPairing };
                if on {
                    self.retries = 0;
                    self.now.device = engine::DEVICE.into();
                }
            }
            "playback_state" => {
                self.item(&v["item"]);
                self.status(&v["status"]);
                self.position(&v["position"]);
                self.options(&v["options"]);
                if let Some(x) = v["volume"].as_u64() {
                    self.now.volume = x as u32;
                }
            }
            "track_changed" => {
                self.item(&v["item"]);
                self.now.set_pos(0);
            }
            "playback_changed" => self.status(&v["status"]),
            "position_sync" => self.position(&v["position"]),
            "options_changed" => self.options(&v["options"]),
            "volume_changed" => {
                if let Some(x) = v["volume"].as_u64() {
                    self.now.volume = x as u32;
                }
            }
            _ => {}
        }
    }

    fn status(&mut self, s: &Value) {
        let Some(s) = s.as_str() else { return };
        let p = self.now.position_now();
        self.now.set_pos(p);
        self.now.playing = s == "playing";
    }

    fn position(&mut self, p: &Value) {
        let Some(ms) = p["position_ms"].as_u64() else { return };
        // Motorun ölçtüğü an ile bize ulaştığı an arasındaki fark; sözler için önemli
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let late = p["timestamp_ms"].as_u64().map_or(0, |t| now.saturating_sub(t));
        self.now.set_pos(ms + if self.now.playing && late < 3000 { late } else { 0 });
    }

    fn options(&mut self, o: &Value) {
        if let Some(s) = o["shuffle"].as_bool() {
            self.now.shuffle = s;
        }
        if let Some(r) = o["repeat"].as_str() {
            self.now.repeat = repeat_no(Some(r));
        }
    }

    fn item(&mut self, i: &Value) {
        let Some(uri) = i["uri"].as_str() else { return };
        let d = &i["decorations"];
        let n = &mut self.now;
        n.uri = uri.into();
        n.title = d["identity"]["name"].as_str().unwrap_or("").into();
        n.artist = d["creators"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| c["entity"]["decorations"]["identity"]["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        n.album = d["parent"]["entity"]["decorations"]["identity"]["name"].as_str().unwrap_or("").into();
        n.duration = d["playback"]["duration_ms"].as_u64().unwrap_or(0);
        let size = |want: &[&str]| {
            let c = d["visual_identity"]["cover"].as_array()?;
            want.iter().find_map(|w| c.iter().find(|x| x["size"] == *w))?["url"].as_str().map(String::from)
        };
        n.cover_big = size(&["xlarge", "large", "default"]).unwrap_or_default();
        n.cover = d["visual_identity"]["cover"]
            .as_array()
            .and_then(|c| {
                c.iter()
                    .find(|x| x["size"] == "default")
                    .or_else(|| c.iter().find(|x| x["size"] == "large"))
                    .or(c.first())
            })
            .and_then(|x| x["url"].as_str())
            .unwrap_or("")
            .into();
    }
}

fn repeat_no(s: Option<&str>) -> u8 {
    match s {
        Some("context") => 1,
        Some("track") => 2,
        _ => 0,
    }
}

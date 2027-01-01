//! Spotify Web API istemcisi: giriş (PKCE), jeton yenileme ve uç noktalar.
use crate::{config::Config, lyrics::Lyrics};
use serde::{de::DeserializeOwned, Deserialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const SCOPES: &str = "user-library-read user-library-modify playlist-read-private \
playlist-read-collaborative playlist-modify-private playlist-modify-public user-follow-read user-follow-modify user-read-recently-played user-top-read user-read-playback-state \
user-modify-playback-state user-read-currently-playing";

fn api_base() -> String {
    #[cfg(feature = "testapi")]
    if let Ok(v) = std::env::var("LODOS_API") {
        return v;
    }
    "https://api.spotify.com/v1".into()
}

fn accounts_base() -> String {
    #[cfg(feature = "testapi")]
    if let Ok(v) = std::env::var("LODOS_ACCOUNTS") {
        return v;
    }
    "https://accounts.spotify.com".into()
}

fn lyrics_base() -> String {
    #[cfg(feature = "testapi")]
    if let Ok(v) = std::env::var("LODOS_LYRICS") {
        return v;
    }
    "https://lrclib.net/api".into()
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    pub msg: String,
}

impl ApiError {
    fn new(status: u16, msg: impl Into<String>) -> Self {
        Self { status, msg: msg.into() }
    }
}

pub type Res<T> = Result<T, ApiError>;

// ---------- Spotify'dan gelen veriler (yalnızca kullandığımız alanlar) ----------

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Img {
    pub url: String,
    pub width: Option<u32>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Named {
    pub id: String,
    pub uri: String,
    pub name: String,
    /// Albümde ilk sanatçı ve yıl gösterilir
    pub artists: Option<Vec<Named>>,
    pub release_date: Option<String>,
    pub images: Option<Vec<Img>>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub duration_ms: u64,
    pub artists: Vec<Named>,
    pub album: Option<Named>,
    pub is_local: bool,
}

impl Track {
    pub fn artist_line(&self) -> String {
        let names: Vec<_> = self.artists.iter().map(|a| a.name.as_str()).collect();
        names.join(", ")
    }

    pub fn cover(&self, want: u32) -> String {
        self.album
            .as_ref()
            .and_then(|a| a.images.as_deref())
            .map(|i| pick(i, want))
            .unwrap_or_default()
    }
}

/// İstenen boyuta yeten en küçük görseli seçer.
pub fn pick(images: &[Img], want: u32) -> String {
    images
        .iter()
        .filter(|i| i.width.unwrap_or(640) >= want)
        .min_by_key(|i| i.width.unwrap_or(640))
        .or_else(|| images.first())
        .map(|i| i.url.clone())
        .unwrap_or_default()
}

#[derive(Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
    #[serde(default)]
    pub total: u32,
}

/// Şubat 2026'dan sonra alan adı "item", öncesinde "track"; ikisi de gelebilir.
#[derive(Deserialize)]
pub struct Entry {
    item: Option<Track>,
    track: Option<Track>,
    pub played_at: Option<String>,
}

impl Entry {
    pub fn into_track(self) -> Option<Track> {
        self.item
            .or(self.track)
            .filter(|t| !t.uri.is_empty() && !t.is_local && !t.name.is_empty())
    }
}

#[derive(Deserialize)]
struct Total {
    total: u32,
}

#[derive(Deserialize)]
struct Owner {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
pub struct Playlist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub images: Option<Vec<Img>>,
    owner: Option<Owner>,
    #[serde(default)]
    collaborative: bool,
    items: Option<Total>,
    tracks: Option<Total>,
}

impl Playlist {
    /// Bu hesap listeyi değiştirebilir mi
    pub fn editable(&self, me: &str) -> bool {
        self.collaborative || self.owner.as_ref().is_some_and(|o| !me.is_empty() && o.id == me)
    }

    pub fn total(&self) -> Option<u32> {
        self.items.as_ref().or(self.tracks.as_ref()).map(|t| t.total)
    }
}

#[derive(Deserialize)]
pub struct Device {
    pub id: Option<String>,
    pub name: String,
    pub is_active: bool,
    #[serde(default)]
    pub is_restricted: bool,
}

#[derive(Deserialize)]
pub struct Playback {
    pub is_playing: bool,
    pub progress_ms: Option<u64>,
    pub item: Option<Track>,
    pub shuffle_state: Option<bool>,
    pub repeat_state: Option<String>,
    pub device: Option<PlaybackDevice>,
}

#[derive(Deserialize)]
pub struct PlaybackDevice {
    pub name: String,
    pub volume_percent: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct LyricRes {
    duration: f64,
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

#[derive(Deserialize)]
struct SearchRes {
    tracks: Option<Page<Option<Track>>>,
    artists: Option<Page<Option<Named>>>,
    albums: Option<Page<Option<Named>>>,
    playlists: Option<Page<Option<Playlist>>>,
}

/// Aramanın şarkı dışındaki sonuçları
#[derive(Default)]
pub struct Others {
    pub artists: Vec<Named>,
    pub albums: Vec<Named>,
    pub lists: Vec<Playlist>,
}

#[derive(Deserialize)]
struct Following {
    artists: Followed,
}

#[derive(Deserialize)]
struct Followed {
    items: Vec<Named>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct Devices {
    devices: Vec<Device>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Queue {
    queue: Vec<Option<Track>>,
}

#[derive(Deserialize)]
struct Me {
    id: Option<String>,
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct TokenRes {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

// ---------- İstemci ----------

struct Access {
    token: String,
    until: Instant,
}

pub struct Client {
    agent: ureq::Agent,
    cfg: Mutex<Config>,
    access: Mutex<Option<Access>>,
    login_no: AtomicU32,
}

impl Client {
    pub fn new(cfg: Config) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(25)))
            .max_idle_connections(2)
            .build()
            .into();
        Self { agent, cfg: Mutex::new(cfg), access: Mutex::new(None), login_no: AtomicU32::new(0) }
    }

    pub fn client_id(&self) -> String {
        self.cfg.lock().unwrap().client_id.clone()
    }

    pub fn has_login(&self) -> bool {
        !self.cfg.lock().unwrap().refresh_token.is_empty()
    }

    pub fn gentle(&self) -> bool {
        self.cfg.lock().unwrap().gentle
    }

    pub fn cfg<R>(&self, f: impl FnOnce(&Config) -> R) -> R {
        f(&self.cfg.lock().unwrap())
    }

    /// Ayarı değiştirir ve kaydeder.
    pub fn edit(&self, f: impl FnOnce(&mut Config)) {
        let mut c = self.cfg.lock().unwrap();
        f(&mut c);
        let _ = c.save();
    }

    pub fn logout(&self) {
        *self.access.lock().unwrap() = None;
        let mut c = self.cfg.lock().unwrap();
        c.refresh_token.clear();
        let _ = c.save();
    }

    // --- Giriş ---

    /// Tarayıcıda Spotify izin sayfasını açar ve cevabı 127.0.0.1 üzerinde bekler.
    /// Yeni bir giriş başlatılırsa önceki bekleme kendiliğinden biter.
    pub fn login(&self, client_id: &str) -> Res<()> {
        let my_no = self.login_no.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::sleep(Duration::from_millis(250));
        let listener = TcpListener::bind(("127.0.0.1", 8888))
            .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
            .map_err(|e| ApiError::new(0, format!("Giriş için yerel port açılamadı: {e}")))?;
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(8888);
        let redirect = format!("http://127.0.0.1:{port}/callback");
        let verifier = random_b64(48)?;
        let state = random_b64(18)?;
        let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
        let url = format!(
            "{}/authorize?client_id={}&response_type=code&redirect_uri={}&scope={}&state={}&code_challenge_method=S256&code_challenge={}",
            accounts_base(), enc(client_id), enc(&redirect), enc(SCOPES), state, challenge
        );
        open_url(&url);
        let code = self.wait_code(&listener, &state, my_no)?;
        let tok = self.token(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("client_id", client_id),
            ("code_verifier", &verifier),
        ])?;
        let refresh = tok
            .refresh_token
            .clone()
            .ok_or_else(|| ApiError::new(0, "Spotify oturum anahtarı göndermedi, tekrar dene."))?;
        self.keep(&tok);
        let mut c = self.cfg.lock().unwrap();
        c.client_id = client_id.into();
        c.refresh_token = refresh;
        c.save().map_err(|e| ApiError::new(0, format!("Ayar kaydedilemedi: {e}")))
    }

    fn wait_code(&self, l: &TcpListener, state: &str, my_no: u32) -> Res<String> {
        l.set_nonblocking(true).ok();
        let end = Instant::now() + Duration::from_secs(300);
        while Instant::now() < end {
            if self.login_no.load(Ordering::SeqCst) != my_no {
                return Err(ApiError::new(1, ""));
            }
            let Ok((mut s, _)) = l.accept() else {
                std::thread::sleep(Duration::from_millis(120));
                continue;
            };
            s.set_nonblocking(false).ok();
            s.set_read_timeout(Some(Duration::from_secs(3))).ok();
            let mut buf = [0u8; 4096];
            let mut n = 0;
            while n < buf.len() && !buf[..n].windows(2).any(|w| w == b"\r\n") {
                match s.read(&mut buf[n..]) {
                    Ok(0) | Err(_) => break,
                    Ok(k) => n += k,
                }
            }
            let line = String::from_utf8_lossy(&buf[..n]);
            let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
            let Some(q) = path.strip_prefix("/callback?") else {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            };
            let get = |k: &str| {
                q.split('&').find_map(|p| p.split_once('=').filter(|(a, _)| *a == k).map(|(_, v)| v.to_string()))
            };
            if get("state").as_deref() != Some(state) {
                let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            let code = get("code");
            let text = if code.is_some() {
                "Giriş tamam. Bu sekmeyi kapatıp Lodos'a dönebilirsin."
            } else {
                "Giriş iptal edildi. Lodos'a dönüp tekrar deneyebilirsin."
            };
            let body = format!("<!doctype html><meta charset=utf-8><title>Lodos</title><body style=\"font:20px system-ui;background:#17131d;color:#f4ede4;display:grid;place-items:center;height:90vh\">{text}");
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            return code.ok_or_else(|| ApiError::new(0, "Spotify girişi iptal edildi."));
        }
        Err(ApiError::new(0, "Giriş için çok beklendi, tekrar dene."))
    }

    fn token(&self, form: &[(&str, &str)]) -> Res<TokenRes> {
        let mut r = self
            .agent
            .post(format!("{}/api/token", accounts_base()))
            .send_form(form.iter().copied())
            .map_err(net)?;
        let status = r.status().as_u16();
        if status == 200 {
            return r.body_mut().read_json().map_err(net);
        }
        let text = r.body_mut().read_to_string().unwrap_or_default();
        Err(if text.contains("invalid_grant") {
            ApiError::new(401, "Spotify oturumunun süresi doldu, tekrar giriş yap.")
        } else if text.contains("invalid_client") {
            ApiError::new(400, "Client ID hatalı görünüyor. Panelden tekrar kopyala.")
        } else {
            ApiError::new(status, format!("Spotify girişi başarısız ({status})."))
        })
    }

    fn keep(&self, t: &TokenRes) -> String {
        let until = Instant::now() + Duration::from_secs(t.expires_in.saturating_sub(60));
        *self.access.lock().unwrap() = Some(Access { token: t.access_token.clone(), until });
        t.access_token.clone()
    }

    /// Geçerli jetonu verir. Kilit yenileme boyunca tutulur; böylece iki iş parçacığı
    /// aynı yenileme anahtarını iki kez kullanıp oturumu düşürmez.
    fn bearer(&self, force: bool) -> Res<String> {
        let mut cfg = self.cfg.lock().unwrap();
        if !force {
            if let Some(a) = self.access.lock().unwrap().as_ref() {
                if a.until > Instant::now() {
                    return Ok(a.token.clone());
                }
            }
        }
        if cfg.refresh_token.is_empty() {
            return Err(ApiError::new(401, "Önce Spotify'a giriş yap."));
        }
        let res = self.token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &cfg.refresh_token),
            ("client_id", &cfg.client_id),
        ]);
        match res {
            Ok(t) => {
                if let Some(r) = &t.refresh_token {
                    cfg.refresh_token = r.clone();
                    let _ = cfg.save();
                }
                Ok(self.keep(&t))
            }
            Err(e) => {
                if e.status == 401 {
                    cfg.refresh_token.clear();
                    let _ = cfg.save();
                }
                Err(e)
            }
        }
    }

    // --- İstekler ---

    fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Res<ureq::http::Response<ureq::Body>> {
        let url = if path.starts_with("http") { path.to_string() } else { format!("{}{}", api_base(), path) };
        let mut waited = false;
        let mut refreshed = false;
        loop {
            let auth = format!("Bearer {}", self.bearer(false)?);
            let sent = match (method, &body) {
                ("GET", _) => self.agent.get(&url).header("Authorization", &auth).call(),
                ("DELETE", None) => self.agent.delete(&url).header("Authorization", &auth).call(),
                ("DELETE", Some(v)) => self.agent.delete(&url).header("Authorization", &auth).force_send_body().send_json(v),
                (m, b) => {
                    let rq = if m == "PUT" { self.agent.put(&url) } else { self.agent.post(&url) };
                    let rq = rq.header("Authorization", &auth);
                    match b {
                        Some(v) => rq.send_json(v),
                        None => rq.send_empty(),
                    }
                }
            };
            let mut r = sent.map_err(net)?;
            let s = r.status().as_u16();
            match s {
                200..=299 => return Ok(r),
                401 if !refreshed => {
                    refreshed = true;
                    self.bearer(true)?;
                }
                429 => {
                    let secs = r
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(5);
                    if waited || secs > 5 {
                        return Err(ApiError::new(429, format!("Spotify istek sınırı doldu, {} sonra tekrar dene.", human_wait(secs))));
                    }
                    waited = true;
                    std::thread::sleep(Duration::from_secs(secs));
                }
                _ => {
                    let text = r.body_mut().read_to_string().unwrap_or_default();
                    return Err(ApiError::new(s, explain(s, &text)));
                }
            }
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Res<T> {
        self.call("GET", path, None)?.body_mut().read_json().map_err(net)
    }

    /// Görünen ad ve hesap kimliği
    pub fn me(&self) -> Res<(String, String)> {
        let m = self.get::<Me>("/me")?;
        Ok((m.display_name.unwrap_or_else(|| "Spotify hesabı".into()), m.id.unwrap_or_default()))
    }

    pub fn queue(&self) -> Res<Vec<Track>> {
        let q: Queue = self.get("/me/player/queue")?;
        Ok(q.queue.into_iter().flatten().filter(|t| t.uri.starts_with("spotify:track:")).take(12).collect())
    }

    pub fn add_to_list(&self, id: &str, uri: &str) -> Res<()> {
        self.call("POST", &format!("/playlists/{id}/items"), Some(serde_json::json!({"uris": [uri]}))).map(|_| ())
    }

    pub fn remove_from_list(&self, id: &str, uri: &str) -> Res<()> {
        self.call("DELETE", &format!("/playlists/{id}/items"), Some(serde_json::json!({"items": [{"uri": uri}]}))).map(|_| ())
    }

    pub fn new_list(&self, name: &str) -> Res<String> {
        #[derive(Deserialize)]
        struct New {
            id: String,
        }
        let body = serde_json::json!({"name": name, "public": false, "description": "Lodos ile oluşturuldu"});
        let n: New = self.call("POST", "/me/playlists", Some(body))?.body_mut().read_json().map_err(net)?;
        Ok(n.id)
    }

    pub fn search(&self, q: &str, offset: usize) -> Res<(Vec<Track>, Others, bool)> {
        // Kişisel katmanda bir aramada tür başına en fazla 10 sonuç dönüyor.
        let kinds = if offset == 0 { "track,artist,album,playlist" } else { "track" };
        let r: SearchRes = self.get(&format!("/search?type={kinds}&limit=10&offset={offset}&q={}", enc(q)))?;
        let more = r.tracks.as_ref().is_some_and(|t| t.next.is_some());
        let tracks = r.tracks.map(|t| t.items.into_iter().flatten().collect()).unwrap_or_default();
        Ok((tracks, others(r.artists, r.albums, r.playlists), more))
    }

    /// Tek bir türün sonraki sonuçları: "artist", "album" ya da "playlist"
    pub fn search_more(&self, q: &str, kind: &str, offset: usize) -> Res<Others> {
        let r: SearchRes = self.get(&format!("/search?type={kind}&limit=10&offset={offset}&q={}", enc(q)))?;
        Ok(others(r.artists, r.albums, r.playlists))
    }

    /// Sanatçının öne çıkanları. Spotify'ın hazır listesi kişisel katmanda yok, aramadan süzülür.
    pub fn artist_tracks(&self, id: &str, name: &str) -> Res<Vec<Track>> {
        let mut out: Vec<Track> = Vec::new();
        for offset in [0, 10] {
            let q = enc(&format!("artist:\"{name}\""));
            let r: SearchRes = self.get(&format!("/search?type=track&limit=10&offset={offset}&q={q}"))?;
            let Some(t) = r.tracks else { break };
            for t in t.items.into_iter().flatten() {
                if t.artists.iter().any(|a| a.id == id) && !out.iter().any(|o| o.name == t.name) {
                    out.push(t);
                }
            }
            if out.len() >= 10 {
                break;
            }
        }
        out.truncate(10);
        Ok(out)
    }

    pub fn artist_albums(&self, id: &str, offset: usize) -> Res<Page<Named>> {
        self.get(&format!("/artists/{id}/albums?include_groups=album,single&limit=10&offset={offset}"))
    }

    pub fn artist(&self, id: &str) -> Res<Named> {
        self.get(&format!("/artists/{id}"))
    }

    pub fn album_tracks(&self, id: &str, offset: usize) -> Res<Page<Track>> {
        self.get(&format!("/albums/{id}/tracks?limit=50&offset={offset}"))
    }

    pub fn following(&self) -> Res<Vec<Named>> {
        let mut out: Vec<Named> = Vec::new();
        loop {
            let after = out.last().map(|a| format!("&after={}", a.id)).unwrap_or_default();
            let f: Following = self.get(&format!("/me/following?type=artist&limit=50{after}"))?;
            let done = f.artists.next.is_none() || f.artists.items.is_empty();
            out.extend(f.artists.items);
            if done || out.len() >= 400 {
                return Ok(out);
            }
        }
    }

    pub fn liked(&self, offset: usize) -> Res<Page<Entry>> {
        self.get(&format!("/me/tracks?limit=50&offset={offset}"))
    }

    pub fn recent(&self) -> Res<Page<Entry>> {
        self.get("/me/player/recently-played?limit=50")
    }

    /// Son dört haftada en çok dinlenenler.
    pub fn top_tracks(&self) -> Res<Vec<Track>> {
        Ok(self.get::<Page<Track>>("/me/top/tracks?time_range=short_term&limit=10")?.items)
    }

    pub fn top_artists(&self) -> Res<Vec<Named>> {
        Ok(self.get::<Page<Named>>("/me/top/artists?time_range=short_term&limit=12")?.items)
    }

    pub fn playlists(&self, offset: usize) -> Res<Page<Option<Playlist>>> {
        self.get(&format!("/me/playlists?limit=50&offset={offset}"))
    }

    pub fn playlist_items(&self, id: &str, offset: usize) -> Res<Page<Entry>> {
        self.get(&format!("/playlists/{id}/items?limit=50&offset={offset}"))
    }

    pub fn is_liked(&self, uri: &str) -> Res<bool> {
        Ok(self.get::<Vec<bool>>(&format!("/me/library/contains?uris={}", enc(uri)))?.first().copied().unwrap_or(false))
    }

    pub fn set_liked(&self, uri: &str, on: bool) -> Res<()> {
        self.call(if on { "PUT" } else { "DELETE" }, &format!("/me/library?uris={}", enc(uri)), None).map(|_| ())
    }

    pub fn devices(&self) -> Res<Vec<Device>> {
        Ok(self.get::<Devices>("/me/player/devices")?.devices)
    }

    pub fn playback(&self) -> Res<Option<Playback>> {
        let mut r = self.call("GET", "/me/player", None)?;
        if r.status().as_u16() == 204 {
            return Ok(None);
        }
        r.body_mut().read_json().map(Some).map_err(net)
    }

    pub fn player(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Res<()> {
        self.call(method, &format!("/me/player{path}"), body).map(|_| ())
    }

    fn lyric_get<T: DeserializeOwned>(&self, path: &str) -> Res<Option<T>> {
        let ua = concat!("Lodos/", env!("CARGO_PKG_VERSION"), " (kisisel masaustu oynatici)");
        let mut r = self.agent.get(format!("{}{path}", lyrics_base())).header("User-Agent", ua).call().map_err(net)?;
        match r.status().as_u16() {
            200 => r.body_mut().read_json().map(Some).map_err(net),
            400 | 404 => Ok(None),
            s => Err(ApiError::new(s, "Söz arşivi şu an cevap vermiyor.")),
        }
    }

    /// Sözleri LRCLIB'den ister: önce birebir kayıt, yoksa süresi tutan en yakın kayıt.
    pub fn lyrics(&self, title: &str, artist: &str, album: &str, ms: u64) -> Res<Found> {
        let first = artist.split(", ").next().unwrap_or(artist);
        let secs = ms as f64 / 1000.0;
        let q = format!("track_name={}&artist_name={}", enc(title), enc(first));
        let exact: Option<LyricRes> = self.lyric_get(&format!("/get?{q}&album_name={}&duration={}", enc(album), secs.round()))?;
        let mut all: Vec<LyricRes> = exact.into_iter().collect();
        if !all.iter().any(|l| l.synced_lyrics.is_some() || l.instrumental) {
            let q = format!("track_name={}&artist_name={}", enc(short_title(title)), enc(first));
            all.extend(self.lyric_get::<Vec<LyricRes>>(&format!("/search?{q}"))?.unwrap_or_default());
        }
        // Süresi tutmayan kayıt başka bir düzenlemedir, sözler kayar.
        let near = |l: &LyricRes| (l.duration - secs).abs();
        all.retain(|l| near(l) <= 4.0);
        all.sort_by(|a, b| (a.synced_lyrics.is_none(), near(a)).partial_cmp(&(b.synced_lyrics.is_none(), near(b))).unwrap());
        for l in &all {
            if let Some(s) = l.synced_lyrics.as_deref() {
                let p = Lyrics::parse_lrc(s, ms);
                if p.synced {
                    return Ok(Found::Text(p));
                }
            }
        }
        if let Some(t) = all.iter().find_map(|l| l.plain_lyrics.as_deref().filter(|t| !t.trim().is_empty())) {
            return Ok(Found::Text(Lyrics::plain(t)));
        }
        Ok(if all.iter().any(|l| l.instrumental) { Found::Instrumental } else { Found::Nothing })
    }

    /// Kapak görseli gibi açık adreslerden dosya indirir (jeton göndermez).
    pub fn bytes(&self, url: &str, limit: u64) -> Res<Vec<u8>> {
        let mut r = self.agent.get(url).call().map_err(net)?;
        if r.status().as_u16() != 200 {
            return Err(ApiError::new(r.status().as_u16(), "Dosya indirilemedi."));
        }
        r.body_mut().with_config().limit(limit).read_to_vec().map_err(net)
    }

    pub fn big_download(&self, url: &str) -> Res<Vec<u8>> {
        let mut r = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(Duration::from_secs(900)))
            .build()
            .call()
            .map_err(net)?;
        if r.status().as_u16() != 200 {
            return Err(ApiError::new(r.status().as_u16(), "Motor indirilemedi."));
        }
        r.body_mut().with_config().limit(200 << 20).read_to_vec().map_err(net)
    }
}

fn others(a: Option<Page<Option<Named>>>, b: Option<Page<Option<Named>>>, c: Option<Page<Option<Playlist>>>) -> Others {
    fn flat<T>(p: Option<Page<Option<T>>>) -> Vec<T> {
        p.map(|p| p.items.into_iter().flatten().collect()).unwrap_or_default()
    }
    Others { artists: flat(a), albums: flat(b), lists: flat(c) }
}

pub enum Found {
    Text(Lyrics),
    Instrumental,
    Nothing,
}

/// "Şarkı - 2011 Remaster" ve "Şarkı (feat. X)" gibi ekleri atar.
fn short_title(t: &str) -> &str {
    let cut = [" - ", " (", " ["].iter().filter_map(|m| t.find(m)).min().unwrap_or(t.len());
    if cut == 0 { t } else { &t[..cut] }
}

fn human_wait(s: u64) -> String {
    match s {
        0..=90 => format!("{s} saniye"),
        91..=5400 => format!("{} dakika", s.div_ceil(60)),
        _ => format!("{} saat", s.div_ceil(3600)),
    }
}

fn explain(status: u16, body: &str) -> String {
    if body.contains("PREMIUM_REQUIRED") || body.to_lowercase().contains("premium") {
        return "Bunun için Spotify Premium gerekiyor.".into();
    }
    match status {
        403 => "Spotify bu işleme izin vermedi. Hesabın, geliştirici panelindeki uygulamanın kullanıcıları arasında olmalı.".into(),
        404 if body.contains("NO_ACTIVE_DEVICE") || body.contains("Device not found") => "Çalacak cihaz bulunamadı.".into(),
        404 => "Spotify bunu bulamadı.".into(),
        500..=599 => "Spotify şu an cevap vermiyor, biraz sonra tekrar dene.".into(),
        _ => format!("Spotify hatası ({status})."),
    }
}

fn net(e: ureq::Error) -> ApiError {
    match e {
        ureq::Error::Json(_) => ApiError::new(0, "Spotify'dan beklenmeyen bir cevap geldi."),
        _ => ApiError::new(0, "İnternete ulaşılamadı. Bağlantını kontrol et."),
    }
}

pub fn open_url(url: &str) {
    #[cfg(feature = "testapi")]
    if let Ok(p) = std::env::var("LODOS_OPEN") {
        let _ = std::fs::write(p, url);
        return;
    }
    let _ = webbrowser::open(url);
}

pub fn enc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn b64url(d: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            o.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    o
}

fn random_b64(n: usize) -> Res<String> {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).map_err(|_| ApiError::new(0, "Rastgele sayı üretilemedi."))?;
    Ok(b64url(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_example() {
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(b64url(&Sha256::digest(v.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn entry_accepts_old_and_new_field_names() {
        let t = r#"{"uri":"spotify:track:1","name":"a","duration_ms":1}"#;
        for j in [
            format!(r#"{{"track":{t}}}"#),
            format!(r#"{{"item":{t}}}"#),
            format!(r#"{{"item":{t},"track":{t}}}"#),
        ] {
            assert!(serde_json::from_str::<Entry>(&j).unwrap().into_track().is_some());
        }
        assert!(serde_json::from_str::<Entry>(r#"{"item":null}"#).unwrap().into_track().is_none());
    }

    /// İnternet ister: `cargo test -- --ignored`. Yalnızca satır sayısını yazar.
    #[test]
    #[ignore]
    fn real_archive_answers() {
        let c = Client::new(Config::default());
        for (t, a, al, ms) in [("Bohemian Rhapsody - Remastered 2011", "Queen", "A Night at the Opera", 354_000), ("zzqqxx yok", "zzqqxx", "", 100_000)] {
            match c.lyrics(t, a, al, ms) {
                Ok(Found::Text(l)) => println!("{} satır, senkron: {}", l.lines.len(), l.synced),
                Ok(Found::Instrumental) => println!("enstrümantal"),
                Ok(Found::Nothing) => println!("yok"),
                Err(e) => println!("hata {}", e.msg),
            }
        }
    }

    #[test]
    fn title_extras_are_dropped() {
        assert_eq!(short_title("Deneme - 2011 Remaster"), "Deneme");
        assert_eq!(short_title("Deneme (feat. Biri)"), "Deneme");
        assert_eq!(short_title("(Parantezli) ad"), "(Parantezli) ad");
    }

    #[test]
    fn encodes_turkish() {
        assert_eq!(enc("şu an"), "%C5%9Fu%20an");
    }
}

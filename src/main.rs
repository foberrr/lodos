#![cfg_attr(windows, windows_subsystem = "windows")]
//! Lodos: hafif bir Spotify istemcisi. Bu dosya arayüzü geri kalanına bağlar.
mod api;
mod art;
mod aura;
mod card;
mod chrome;
mod comic;
mod config;
mod engine;
mod lyrics;
mod player;
mod taskbar;
mod tray;

use api::{ApiError, Client, Found, Playlist};
use aura::Aura;
use lyrics::Lyrics;
use player::{Cmd, EngineState, Now, Out};
use slint::{ComponentHandle, Image, Model, ModelRc, Timer, TimerMode, VecModel};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    time::Duration,
};

slint::include_modules!();

/// Bellekte tutulan küçük kapak sayısı (100% ölçekte tanesi 8-12 KB).
const THUMBS: usize = 220;
const REDIRECT: &str = "http://127.0.0.1:8888/callback";

type Job = Box<dyn FnOnce(&Client) + Send>;

/// Bir listenin içeriği ve nerede kaldığı.
#[derive(Default)]
struct Feed {
    model: Rc<VecModel<Track>>,
    offset: usize,
    total: u32,
    more: bool,
    loading: bool,
    /// Yeni sorguda artar; geç gelen eski cevaplar böylece atılır.
    gen: u32,
    error: String,
    /// Süzme ya da sıralama varken ekranda bu durur
    view: Rc<VecModel<Track>>,
}

impl Feed {
    fn reset(&mut self) {
        self.model.set_vec(Vec::new());
        self.offset = 0;
        self.more = true;
        self.loading = false;
        self.gen += 1;
        self.error.clear();
    }
}

#[derive(Default)]
struct Thumbs {
    ready: HashMap<(String, i32), (Image, u64)>,
    asked: HashSet<(String, i32)>,
    clock: u64,
}

struct Ui {
    app: slint::Weak<App>,
    jobs: Sender<Job>,
    covers: Sender<(String, i32, u32)>,
    player: Sender<Cmd>,
    client: Arc<Client>,
    search: Feed,
    liked: Feed,
    recent: Feed,
    list: Feed,
    artist: Feed,
    artist_tile: Tile,
    /// Aramada bulunan sanatçılar, albümler, listeler
    found: [Vec<Tile>; 3],
    found_more: [bool; 3],
    chorus: Vec<(u64, u64)>,
    /// Kendiliğinden açılan Aura'nın biteceği an
    auto_end: Option<u64>,
    /// Bu şarkıda nakarat geçişi istenmedi
    hush: String,
    leaving: Rc<Timer>,
    hidden: bool,
    list_id: String,
    list_uri: String,
    list_tile: Tile,
    tiles: Rc<VecModel<Tile>>,
    lists_loading: bool,
    thumbs: Thumbs,
    now: Now,
    cover_url: String,
    pal: [aura::Rgb; 3],
    lyrics: Arc<Lyrics>,
    lyric_uri: String,
    /// Kullanıcının söz kaydırması, ms
    shift: i32,
    song_clock: aura::Clock,
    aura: Option<Aura>,
    mini: Option<Mini>,
    mini_chrome: bool,
    me: String,
    sort: usize,
    past: Vec<(Tab, Option<Tile>)>,
    /// Çalan şarkının başlatıldığı liste: kimlik ve ad
    from: Option<(String, String)>,
    cover_px: Option<art::Pixels>,
    wipe: Rc<Timer>,
    accent: [u8; 3],
    gull: Timer,
    /// Gizli tema: açık mı, geçiş sürüyor mu
    comic: bool,
    turning: Timer,
    sfx: Timer,
    chat: usize,
    sheets: HashMap<(i32, u32, u32), Image>,
    /// Görev çubuğuna bağlanma bitti mi (başarılı ya da değil)
    bar_done: bool,
    soft: Option<Arc<art::Soft>>,
    back_size: (u32, u32),
    home_recent: Rc<VecModel<Track>>,
    home_top: Rc<VecModel<Track>>,
    name: String,
    scale: f32,
    debounce: Timer,
    toast: Timer,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Ui, &App) -> R) -> Option<R> {
    UI.with(|c| {
        let mut b = c.try_borrow_mut().ok()?;
        let ui = b.as_mut()?;
        let app = ui.app.upgrade()?;
        Some(f(ui, &app))
    })
}

/// Başka iş parçacığından arayüz iş parçacığına geçer.
fn post(f: impl FnOnce(&mut Ui, &App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with(f);
    });
}

/// Görev çubuğu düğmesine basılınca
fn bar_click(id: u32) {
    post(move |ui, app| {
        let _ = match id {
            taskbar::PREV => ui.player.send(Cmd::Prev),
            taskbar::NEXT => ui.player.send(Cmd::Next),
            taskbar::TOGGLE => ui.player.send(Cmd::Toggle),
            taskbar::LIKE => {
                ui.like(app);
                Ok(())
            }
            _ => Ok(()),
        };
    });
}

/// Saatin yanındaki simgeden gelen istek
fn tray_click(id: u32) {
    post(move |ui, _| {
        let _ = match id {
            tray::TOGGLE => ui.player.send(Cmd::Toggle),
            tray::NEXT => ui.player.send(Cmd::Next),
            tray::PREV => ui.player.send(Cmd::Prev),
            tray::QUIT => {
                let _ = slint::quit_event_loop();
                Ok(())
            }
            _ => {
                ui.hidden = false;
                tray::show();
                Ok(())
            }
        };
    });
}

/// Ana sayfa kartı: listedekinden büyük kapakla.
fn card(t: api::Track, want: u32) -> Track {
    let cover = t.cover(want);
    Track { cover: cover.into(), ..row(t, None) }
}

fn local_hour() -> u32 {
    #[cfg(windows)]
    {
        unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }.wHour as u32
    }
    #[cfg(not(windows))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(12, |d| (d.as_secs() / 3600 % 24) as u32)
    }
}

fn hello(name: &str) -> String {
    let h = match local_hour() {
        5..=11 => "Günaydın",
        12..=17 => "İyi günler",
        18..=22 => "İyi akşamlar",
        _ => "İyi geceler",
    };
    if name.is_empty() { h.into() } else { format!("{h}, {name}") }
}

fn clock(ms: u64) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

fn row(t: api::Track, meta: Option<String>) -> Track {
    let first = t.artists.first().cloned().unwrap_or_default();
    Track {
        artist_id: first.id.into(),
        artist_name: first.name.into(),
        album_id: t.album.as_ref().map(|a| a.id.clone()).unwrap_or_default().into(),
        artist: t.artist_line().into(),
        meta: meta.unwrap_or_else(|| t.album.as_ref().map(|a| a.name.clone()).unwrap_or_default()).into(),
        cover: t.cover(64).into(),
        time: clock(t.duration_ms).into(),
        uri: t.uri.into(),
        title: t.name.into(),
    }
}

const LIST: i32 = 0;
const ARTIST: i32 = 1;
const ALBUM: i32 = 2;

fn artist_tile(a: api::Named) -> Tile {
    Tile { kind: ARTIST, cover: a.images.as_deref().map(|i| api::pick(i, 150)).unwrap_or_default().into(), uri: a.uri.into(), id: a.id.into(), name: a.name.into(), count: "Sanatçı".into(), ..Default::default() }
}

fn album_tile(a: api::Named) -> Tile {
    let year = a.release_date.as_deref().and_then(|d| d.get(..4)).unwrap_or("").to_string();
    let who = a.artists.as_ref().and_then(|v| v.first()).map(|a| a.name.clone()).unwrap_or_default();
    let note = [year, who].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    Tile { kind: ALBUM, cover: a.images.as_deref().map(|i| api::pick(i, 150)).unwrap_or_default().into(), uri: a.uri.into(), id: a.id.into(), name: a.name.into(), count: note.into(), ..Default::default() }
}

fn list_tile(p: Playlist, me: &str) -> Tile {
    Tile {
        kind: LIST,
        pinned: false,
        own: p.editable(me),
        count: p.total().map(|t| format!("{t} şarkı")).unwrap_or_else(|| "Çalma listesi".into()).into(),
        cover: p.images.as_deref().map(|i| api::pick(i, 160)).unwrap_or_default().into(),
        id: p.id.into(),
        uri: p.uri.into(),
        name: if p.name.is_empty() { "Adsız liste".into() } else { p.name.into() },
    }
}

/// "2026-12-30T13:20:00Z" -> 1970'ten beri geçen saniye.
fn epoch(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let (era, mp) = (y2.div_euclid(400), (m + 9) % 12);
    let yoe = y2 - era * 400;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d - 1;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

fn ago(played: &str) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let Some(t) = epoch(played) else { return String::new() };
    match (now - t).max(0) {
        0..=89 => "az önce".into(),
        s @ 90..=5399 => format!("{} dakika önce", (s + 30) / 60),
        s @ 5400..=86_399 => format!("{} saat önce", (s + 1800) / 3600),
        s @ 86_400..=172_799 => {
            let _ = s;
            "dün".into()
        }
        s => format!("{} gün önce", s / 86_400),
    }
}

/// Aramada büyük küçük harf ve Türkçe harf farkı gözetilmez.
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| *c != '\u{307}')
        .map(|c| match c {
            'ı' | 'î' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' | 'û' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            'â' => 'a',
            c => c,
        })
        .collect()
}

const SCENES: [&str; 12] = ["Otomatik", "Deniz", "Derinlik", "Gece yolu", "Kaset", "Punk", "Manga", "Defter", "Su altı", "Neon şehir", "Televizyon", "Karanlık orman"];
const PUNK: u8 = 5;
const SORTS: [&str; 4] = ["Liste sırası", "Şarkı adı", "Sanatçı", "Süre"];

fn scene_of(n: u8) -> Option<aura::Scene> {
    aura::Scene::ALL.get((n as usize).checked_sub(1)?).copied()
}

fn seconds(t: &str) -> u32 {
    t.split_once(':').map_or(0, |(m, s)| m.parse::<u32>().unwrap_or(0) * 60 + s.parse::<u32>().unwrap_or(0))
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    Search,
    Liked,
    Recent,
    List,
    Artist,
}

impl Ui {
    fn feed(&mut self, w: Which) -> &mut Feed {
        match w {
            Which::Search => &mut self.search,
            Which::Liked => &mut self.liked,
            Which::Recent => &mut self.recent,
            Which::List => &mut self.list,
            Which::Artist => &mut self.artist,
        }
    }

    fn which(tab: Tab) -> Option<Which> {
        match tab {
            Tab::Search => Some(Which::Search),
            Tab::Liked => Some(Which::Liked),
            Tab::Recent => Some(Which::Recent),
            Tab::List => Some(Which::List),
            Tab::Artist => Some(Which::Artist),
            Tab::Settings | Tab::Lyrics | Tab::Home => None,
        }
    }

    fn toast(&self, app: &App, text: &str) {
        if text.is_empty() {
            return;
        }
        app.set_toast(text.into());
        let weak = self.app.clone();
        let ms = 2200 + 45 * text.chars().count() as u64;
        self.toast.start(TimerMode::SingleShot, Duration::from_millis(ms), move || {
            if let Some(a) = weak.upgrade() {
                a.set_toast("".into());
            }
        });
    }

    /// Açık sekmenin listesini, başlığını ve boş yazılarını ekrana verir.
    fn show(&mut self, app: &App) {
        let Some(w) = Self::which(app.get_tab()) else { return };
        let (name, empty) = match w {
            Which::Search if app.get_query().trim().is_empty() => ("Ara".into(), "Aklındaki şarkıyı yaz, Enter'a gerek yok."),
            Which::Search => ("Ara".into(), "Bu aramayla eşleşen şarkı çıkmadı."),
            Which::Liked => ("Beğendiklerim".into(), "Beğendiğin şarkılar burada görünecek."),
            Which::Recent => ("Son dinlenenler".into(), "Dinlediğin şarkılar burada görünecek."),
            Which::List => (self.list_tile.name.clone(), "Burada çalınabilir şarkı yok."),
            Which::Artist => (self.artist_tile.name.clone(), "Bu sanatçının şarkıları bulunamadı."),
        };
        let f = self.feed(w);
        let n = f.model.row_count();
        let note = match w {
            Which::List => self.list_tile.count.to_string(),
            Which::Liked if self.liked.total > 0 => format!("{} şarkı", self.liked.total),
            _ if n > 0 => format!("{n} şarkı"),
            _ => String::new(),
        };
        app.set_hero_name(name);
        app.set_hero_note(note.into());
        app.set_hero_cover(match w {
            Which::List => self.list_tile.cover.clone(),
            Which::Artist => self.artist_tile.cover.clone(),
            _ => "".into(),
        });
        let (sort, want) = (self.sort, fold(app.get_filter().trim()));
        let plain = matches!(w, Which::Search | Which::Recent | Which::Artist) || (sort == 0 && want.is_empty());
        let f = self.feed(w);
        app.set_loading(f.loading);
        app.set_empty_text(if !f.error.is_empty() { &f.error } else if !want.is_empty() && !plain { "Bu listede eşleşen şarkı yok." } else { empty }.into());
        if plain {
            app.set_tracks(ModelRc::from(f.model.clone()));
            return;
        }
        let mut v: Vec<Track> = f.model.iter().filter(|t| want.is_empty() || fold(&t.title).contains(&want) || fold(&t.artist).contains(&want) || fold(&t.meta).contains(&want)).collect();
        match sort {
            1 => v.sort_by_cached_key(|t| fold(&t.title)),
            2 => v.sort_by_cached_key(|t| (fold(&t.artist), fold(&t.title))),
            3 => v.sort_by_key(|t| seconds(&t.time)),
            _ => {}
        }
        f.view.set_vec(v);
        app.set_tracks(ModelRc::from(f.view.clone()));
        // Süzme ve sıralama bütün listeyi ister: kalan sayfalar da yüklenir.
        if f.more && !f.loading {
            self.load(app, w);
        }
    }

    /// Yeni sayfa: arayüz öteki kopyaya geçer ve giriş animasyonu oynar.
    fn turn(&mut self, app: &App) {
        self.sort = 0;
        app.set_sort_name(SORTS[0].into());
        app.set_filter("".into());
        app.set_menu_open(false);
        app.set_flip(!app.get_flip());
    }

    fn remember(&mut self, app: &App) {
        let here = (app.get_tab(), match app.get_tab() {
            Tab::List => Some(self.list_tile.clone()),
            Tab::Artist => Some(self.artist_tile.clone()),
            _ => None,
        });
        let same = self.past.last().is_some_and(|p| p.0 == here.0 && p.1.as_ref().map(|t| &t.id) == here.1.as_ref().map(|t| &t.id));
        if !same {
            self.past.push(here);
            if self.past.len() > 40 {
                self.past.remove(0);
            }
        }
        app.set_can_back(true);
    }

    fn back(&mut self, app: &App) {
        let Some((tab, tile)) = self.past.pop() else { return };
        match tile {
            Some(t) => self.open_list(app, t, false),
            None => self.open(app, tab),
        }
        app.set_can_back(!self.past.is_empty());
    }

    fn open_list(&mut self, app: &App, t: Tile, record: bool) {
        if t.kind == ARTIST {
            self.open_artist(app, t, record);
            return;
        }
        if app.get_tab() == Tab::List && self.list_id == t.id.as_str() {
            return;
        }
        if record {
            self.remember(app);
        }
        self.list_id = t.id.to_string();
        self.list_uri = t.uri.to_string();
        app.set_list_id(t.id.clone());
        let scene = self.list_scene(&t.id, &t.name);
        app.set_list_scene(SCENES[scene as usize].into());
        self.list_tile = t;
        self.list.reset();
        self.turn(app);
        app.set_tab(Tab::List);
        self.load(app, Which::List);
        self.show(app);
        if scene == PUNK {
            self.fly(app);
        }
    }

    fn open_artist(&mut self, app: &App, t: Tile, record: bool) {
        if t.id.is_empty() || (app.get_tab() == Tab::Artist && self.artist_tile.id == t.id) {
            return;
        }
        if record {
            self.remember(app);
        }
        self.artist.reset();
        self.artist_tile = t.clone();
        self.turn(app);
        app.set_artist_follow(false);
        app.set_artist_albums(ModelRc::default());
        app.set_tab(Tab::Artist);
        self.load(app, Which::Artist);
        self.show(app);
        let (id, uri, bare) = (t.id.to_string(), format!("spotify:artist:{}", t.id), t.cover.is_empty());
        let _ = self.jobs.send(Box::new(move |c| {
            let mut all: Vec<Tile> = Vec::new();
            for page in 0..3 {
                let Ok(p) = c.artist_albums(&id, page * 10) else { break };
                let done = p.next.is_none();
                all.extend(p.items.into_iter().map(album_tile));
                if done {
                    break;
                }
            }
            let follow = c.is_liked(&uri).unwrap_or(false);
            let full = if bare { c.artist(&id).ok().map(artist_tile) } else { None };
            post(move |ui, app| {
                if ui.artist_tile.id != id.as_str() {
                    return;
                }
                app.set_artist_albums(ModelRc::new(VecModel::from(all)));
                app.set_artist_follow(follow);
                if let Some(t) = full {
                    ui.artist_tile = t;
                    ui.show(app);
                }
            });
        }));
    }

    fn follow_artist(&mut self, app: &App) {
        let (on, uri) = (!app.get_artist_follow(), format!("spotify:artist:{}", self.artist_tile.id));
        app.set_artist_follow(on);
        let _ = self.jobs.send(Box::new(move |c| {
            let r = c.set_liked(&uri, on);
            post(move |ui, app| match r {
                Ok(()) => {
                    ui.toast(app, if on { "Takip ediliyor" } else { "Takipten çıkıldı" });
                    ui.load_artists(app);
                }
                Err(e) => {
                    app.set_artist_follow(!on);
                    if e.status == 403 {
                        ui.toast(app, "Takip için Spotify yeni izin istiyor. Kitaplıktaki Sanatçılar'dan tekrar giriş yap.");
                        app.set_artists_locked(true);
                    } else {
                        ui.failed(app, &e);
                    }
                }
            });
        }));
    }

    /// Kitaplıktaki sanatçılar: takip edilenler; izin yoksa en çok dinlenenler.
    fn load_artists(&mut self, _app: &App) {
        let _ = self.jobs.send(Box::new(|c| {
            let r = c.following();
            let locked = r.as_ref().is_err_and(|e| e.status == 403);
            let mut v = r.unwrap_or_default();
            if locked {
                v = c.top_artists().unwrap_or_default();
            }
            v.sort_by_cached_key(|a| fold(&a.name));
            let tiles: Vec<Tile> = v.into_iter().map(artist_tile).collect();
            post(move |_, app| {
                app.set_artists_locked(locked);
                app.set_artists(ModelRc::new(VecModel::from(tiles)));
            });
        }));
    }

    fn show_found(&self, app: &App) {
        let [a, b, c] = &self.found;
        app.set_found_artists(ModelRc::new(VecModel::from(a.clone())));
        app.set_found_albums(ModelRc::new(VecModel::from(b.clone())));
        app.set_found_lists(ModelRc::new(VecModel::from(c.clone())));
    }

    /// Arama sekmesinde türe geçilince o türden daha fazla sonuç getirir.
    fn more_found(&mut self, app: &App, n: usize) {
        let q = app.get_query().trim().to_string();
        if n > 2 || q.is_empty() || !std::mem::take(&mut self.found_more[n]) {
            return;
        }
        let (gen, me) = (self.search.gen, self.me.clone());
        let _ = self.jobs.send(Box::new(move |c| {
            let kind = ["artist", "album", "playlist"][n];
            let mut v: Vec<Tile> = Vec::new();
            for offset in [10, 20] {
                let Ok(o) = c.search_more(&q, kind, offset) else { break };
                v.extend(o.artists.into_iter().map(artist_tile).chain(o.albums.into_iter().map(album_tile)).chain(o.lists.into_iter().map(|p| list_tile(p, &me))));
            }
            post(move |ui, app| {
                if ui.search.gen == gen {
                    for t in v {
                        if !ui.found[n].iter().any(|o| o.id == t.id) {
                            ui.found[n].push(t);
                        }
                    }
                    ui.show_found(app);
                }
            });
        }));
    }

    /// Poyraz ekrandan bir kez süzülür.
    fn fly(&mut self, app: &App) {
        app.set_gull(false);
        app.set_gull(true);
        self.gull.start(TimerMode::SingleShot, Duration::from_millis(2350), || {
            with(|_, app| app.set_gull(false));
        });
    }

    /// Listeye seçilmiş sahne; seçilmemişse çizgi roman film müziği listesi punk sahnesiyle açılır.
    fn list_scene(&self, id: &str, name: &str) -> u8 {
        let default = if fold(name).contains("spider-verse") { PUNK } else { 0 };
        self.client.cfg(|c| c.scenes.get(id).copied()).unwrap_or(default).min(SCENES.len() as u8 - 1)
    }

    // --- Fırtına Sayısı ---

    /// Tema yalnızca bu listenin sayfası açıkken geçerli.
    fn storm(&self, app: &App) -> bool {
        app.get_logged_in() && app.get_tab() == Tab::List && self.list_tile.kind == LIST && fold(&self.list_tile.name).contains("spider-verse")
    }

    /// Temanın durumu sayfayla uyuşmuyorsa geçişi başlatır.
    fn check_storm(&mut self, app: &App) {
        let want = self.storm(app);
        if want == self.comic || app.get_turning() {
            return;
        }
        self.comic = want;
        if want {
            self.chat = 0;
            app.set_talk(comic::TALK[0].into());
            self.paint_page(app);
        }
        app.set_turning_in(want);
        app.set_turning(true);
        // Kâğıtlar ekranı tam kapatınca altında tema değişir
        self.turning.start(TimerMode::SingleShot, Duration::from_millis(500), || {
            with(|ui, app| {
                ui.dress(app);
                ui.turning.start(TimerMode::SingleShot, Duration::from_millis(560), || {
                    with(|ui, app| {
                        app.set_turning(false);
                        // Geçiş sırasında başka sayfaya gidildiyse tema ona uyar
                        ui.check_storm(app);
                    });
                });
            });
        });
    }

    fn dress(&mut self, app: &App) {
        let t = app.global::<Theme>();
        t.set_comic(self.comic);
        app.set_comic(self.comic);
        if self.comic {
            t.set_glass(slint::Color::from_argb_u8(0, 0, 0, 0));
        } else {
            t.set_glass(slint::Color::from_argb_u8(0xa8, 0x14, 0x0f, 0x1a));
            app.set_comic_back(Image::default());
            app.set_sfx("".into());
            self.sheets.clear();
        }
        self.tint(app);
    }

    /// Vurgu rengi: temada hardal sarısı, dışında çalan şarkının rengi.
    fn tint(&self, app: &App) {
        let a = if self.comic { [255, 193, 69] } else { self.accent };
        app.global::<Theme>().set_accent(slint::Color::from_rgb_u8(a[0], a[1], a[2]));
    }

    fn paint_page(&mut self, app: &App) {
        let s = app.window().size();
        if s.width < 64 || s.height < 64 {
            return;
        }
        self.back_size = (s.width, s.height);
        let _ = self.jobs.send(Box::new(move |_| {
            if let Some(px) = comic::page(s.width, s.height) {
                post(move |ui, app| {
                    if ui.comic {
                        app.set_comic_back(Image::from_rgb8(px));
                    }
                });
            }
        }));
    }

    fn sheet(&mut self, kind: i32, w: f32, h: f32) -> Image {
        let key = (kind, (w * self.scale).round().max(1.0) as u32, (h * self.scale).round().max(1.0) as u32);
        if self.sheets.len() > 24 {
            self.sheets.clear();
        }
        let k = self.scale;
        self.sheets.entry(key).or_insert_with(|| comic::sheet(kind, key.1, key.2, k)).clone()
    }

    fn boom(&mut self, app: &App) {
        if !self.comic || !app.get_comic() {
            return;
        }
        self.chat += 1;
        app.set_sfx("".into());
        app.set_sfx(comic::SFX[self.chat % comic::SFX.len()].into());
        self.sfx.start(TimerMode::SingleShot, Duration::from_millis(1000), || {
            with(|_, app| app.set_sfx("".into()));
        });
    }

    /// Aura'nın şu an göstereceği sahne: önce çalan listenin seçimi, sonra genel seçim.
    fn scene(&self) -> u8 {
        let own = self.from.as_ref().map_or(0, |(id, name)| self.list_scene(id, name));
        if own > 0 { own } else { self.client.cfg(|c| c.scene).min(SCENES.len() as u8 - 1) }
    }

    fn next_scene(&mut self, app: &App) {
        if app.get_aura() {
            let n = (self.scene() + 1) % SCENES.len() as u8;
            // Listenin kendi sahnesi varsa o değişir, yoksa genel seçim
            match self.from.clone().filter(|(id, name)| self.list_scene(id, name) > 0) {
                Some((id, _)) if n > 0 => self.client.edit(|c| { c.scenes.insert(id, n); }),
                Some((id, _)) => self.client.edit(|c| { c.scenes.insert(id, 0); c.scene = 0; }),
                None => self.client.edit(|c| c.scene = n),
            }
            app.set_scene_name(SCENES[n as usize].into());
            let s = scene_of(n);
            if let Some(a) = &self.aura {
                a.update(|l| l.scene = s);
            }
            return;
        }
        let id = self.list_id.clone();
        let n = (self.list_scene(&id, &self.list_tile.name) + 1) % SCENES.len() as u8;
        self.client.edit(|c| { c.scenes.insert(id, n); });
        app.set_list_scene(SCENES[n as usize].into());
        if n == PUNK {
            self.fly(app);
        }
    }

    fn pick_scene(&mut self, app: &App, n: u8) {
        let n = n.min(SCENES.len() as u8 - 1);
        let id = self.list_id.clone();
        self.client.edit(|c| {
            c.scenes.insert(id, n);
        });
        app.set_list_scene(SCENES[n as usize].into());
        app.set_scene_menu(false);
        if n == PUNK {
            self.fly(app);
        }
    }

    // --- Saatin yanı ---

    fn close(&mut self, app: &App) {
        if !self.client.cfg(|c| c.no_tray) && tray::hide() {
            self.hidden = true;
            if self.aura.is_some() {
                self.set_aura(app, false, true);
            }
            return;
        }
        let _ = slint::quit_event_loop();
    }

    // --- Sıra, panel, mini oynatıcı ---

    fn load_queue(&mut self, app: &App) {
        if !app.get_panel_open() || self.now.uri.is_empty() {
            return;
        }
        let _ = self.jobs.send(Box::new(|c| {
            let rows: Vec<Track> = c.queue().unwrap_or_default().into_iter().map(|t| row(t, None)).collect();
            post(move |_, app| app.set_queue(ModelRc::new(VecModel::from(rows))));
        }));
    }

    fn open_mini(&mut self, app: &App) {
        if self.mini.is_none() {
            let Ok(m) = Mini::new() else { return };
            m.global::<Art>().on_get(|url, side, _| with(|ui, _| ui.thumb(&url, side)).unwrap_or_default());
            fn cmd(make: fn() -> Cmd) -> impl Fn() {
                move || {
                    with(|ui, _| {
                        let _ = ui.player.send(make());
                    });
                }
            }
            m.on_prev(cmd(|| Cmd::Prev));
            m.on_next(cmd(|| Cmd::Next));
            m.on_toggle(cmd(|| Cmd::Toggle));
            m.on_expand(|| {
                with(|ui, app| {
                    ui.close_mini();
                    app.window().set_minimized(false);
                });
            });
            m.on_hide_me(|| {
                with(|ui, app| {
                    ui.close_mini();
                    app.window().set_minimized(false);
                });
            });
            self.mini_chrome = false;
            self.mini = Some(m);
        }
        self.tell_mini(app);
        if let Some(m) = &self.mini {
            // Ana pencerenin sağ alt köşesinden başlar, sonra istediğin yere sürüklersin
            let (p, w, k) = (app.window().position(), app.window().size(), app.window().scale_factor());
            m.window().set_position(slint::PhysicalPosition::new(p.x + w.width as i32 - (400.0 * k) as i32, p.y + w.height as i32 - (136.0 * k) as i32));
            if m.show().is_ok() {
                app.window().set_minimized(true);
            }
        }
    }

    fn close_mini(&mut self) {
        if let Some(m) = &self.mini {
            let _ = m.hide();
        }
        // Pencere kendi olayının içinden yok edilmesin
        Timer::single_shot(Duration::from_millis(60), || {
            with(|ui, _| ui.mini = None);
        });
    }

    fn tell_mini(&self, app: &App) {
        let Some(m) = &self.mini else { return };
        m.set_title_text(self.now.title.as_str().into());
        m.set_artist(self.now.artist.as_str().into());
        m.set_cover(self.now.cover.as_str().into());
        m.set_playing(self.now.playing);
        m.set_progress(app.get_progress());
        m.set_tone(app.get_tone());
        m.global::<Theme>().set_accent(app.global::<Theme>().get_accent());
        let i = app.get_lyric_active();
        let at = |i: i32| usize::try_from(i).ok().and_then(|i| self.lyrics.lines.get(i)).filter(|_| self.lyrics.synced).map_or("", |l| l.text.as_str());
        m.set_line(at(i).into());
        m.set_next_line(at(i + 1).into());
    }

    fn song_card(&mut self, app: &App) {
        if self.now.uri.is_empty() {
            self.toast(app, "Önce bir şarkı çal.");
            return;
        }
        self.toast(app, "Kart hazırlanıyor…");
        let (n, accent) = (self.now.clone(), self.accent);
        let _ = self.jobs.send(Box::new(move |c| {
            let url = if n.cover_big.is_empty() { &n.cover } else { &n.cover_big };
            let path = c.bytes(url, 12 << 20).ok().and_then(|b| card::make(&b, &n.title, &n.artist, accent)).and_then(|img| {
                let dir = config::pictures();
                std::fs::create_dir_all(&dir).ok()?;
                let name: String = n.title.chars().map(|c| if c.is_alphanumeric() || " .-_".contains(c) { c } else { ' ' }).take(80).collect();
                let path = dir.join(format!("{} kart.png", name.trim()));
                img.save(&path).ok().map(|_| path)
            });
            post(move |ui, app| match path {
                Some(p) => {
                    ui.toast(app, "Kart Resimler klasöründeki Lodos klasörüne kaydedildi");
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer").arg("/select,").arg(&p).spawn();
                    #[cfg(not(windows))]
                    let _ = p;
                }
                None => ui.toast(app, "Kart hazırlanamadı."),
            });
        }));
    }

    // --- Listeleri düzenleme ---

    fn edited(&mut self, app: &App, res: Result<String, ApiError>, reload_list: bool) {
        match res {
            Ok(text) => {
                self.toast(app, &text);
                self.load_lists(app);
                if reload_list && app.get_tab() == Tab::List {
                    self.list.reset();
                    self.load(app, Which::List);
                    self.show(app);
                }
            }
            Err(e) if e.status == 403 => {
                app.set_need_login(true);
                self.toast(app, "Spotify liste düzenlemek için yeni izin istiyor. Listeye ekle menüsünden tekrar giriş yap.");
            }
            Err(e) => self.failed(app, &e),
        }
    }

    fn arrange(&mut self, app: &App, mut tiles: Vec<Tile>) {
        let pins = self.client.cfg(|c| c.pins.clone());
        for t in &mut tiles {
            t.pinned = pins.iter().any(|p| p == t.id.as_str());
        }
        // Sabitlenenler, sabitlenme sırasıyla en üstte
        tiles.sort_by_key(|t| pins.iter().position(|p| p == t.id.as_str()).unwrap_or(usize::MAX));
        let liked = Tile { id: "liked".into(), name: "Beğendiklerim".into(), ..Default::default() };
        let quick: Vec<Tile> = std::iter::once(liked).chain(tiles.iter().take(5).cloned()).collect();
        app.set_home_quick(ModelRc::new(VecModel::from(quick)));
        self.tiles.set_vec(tiles);
    }

    fn load(&mut self, app: &App, w: Which) {
        let (query, list_id) = (app.get_query().trim().to_string(), self.list_id.clone());
        let (album, cover) = (self.list_tile.kind == ALBUM, self.list_tile.clone());
        let who = self.artist_tile.clone();
        if w == Which::Search && query.is_empty() {
            return;
        }
        let f = self.feed(w);
        if f.loading || !f.more {
            return;
        }
        f.loading = true;
        f.error.clear();
        let (gen, offset) = (f.gen, f.offset);
        let _ = self.jobs.send(Box::new(move |c| {
            let mut total = 0;
            let mut extra = None;
            // (satırlar, sonraki başlangıç, devamı var mı)
            let res: Result<(Vec<Track>, usize, bool), ApiError> = match w {
                Which::Search => c.search(&query, offset).map(|(v, o, more)| {
                    let full = !v.is_empty();
                    if offset == 0 {
                        extra = Some(o);
                    }
                    (v.into_iter().map(|t| row(t, None)).collect(), offset + 10, more && full && offset < 90)
                }),
                Which::Recent => c.recent().map(|p| {
                    let mut last = String::new();
                    let rows = p
                        .items
                        .into_iter()
                        .filter_map(|e| {
                            let when = e.played_at.as_deref().map(ago);
                            let t = e.into_track()?;
                            // Aynı şarkı üst üste çalındıysa bir kez göster.
                            if t.uri == last {
                                return None;
                            }
                            last.clone_from(&t.uri);
                            Some(row(t, when))
                        })
                        .collect();
                    (rows, 0, false)
                }),
                Which::Artist => c.artist_tracks(&who.id, &who.name).map(|v| (v.into_iter().map(|t| row(t, None)).collect(), 0, false)),
                Which::List if album => c.album_tracks(&list_id, offset).map(|p| {
                    let n = p.items.len();
                    total = p.total;
                    // Albüm şarkıları kapaksız gelir; kapak albümün kendisinden
                    let rows = p.items.into_iter().filter(|t| !t.uri.is_empty()).map(|t| Track { cover: cover.cover.clone(), album_id: cover.id.clone(), ..row(t, Some(cover.name.to_string())) }).collect();
                    (rows, offset + n, p.next.is_some() && n > 0)
                }),
                Which::Liked | Which::List => {
                    let page = if w == Which::Liked { c.liked(offset) } else { c.playlist_items(&list_id, offset) };
                    page.map(|p| {
                        let n = p.items.len();
                        total = p.total;
                        (p.items.into_iter().filter_map(|e| Some(row(e.into_track()?, None))).collect(), offset + n, p.next.is_some() && n > 0)
                    })
                }
            };
            post(move |ui, app| {
                let f = ui.feed(w);
                if f.gen != gen {
                    return;
                }
                f.loading = false;
                let mut again = false;
                match res {
                    Ok((rows, next, more)) => {
                        again = rows.is_empty() && more;
                        f.model.extend(rows);
                        f.offset = next;
                        f.total = total;
                        if let Some(o) = extra {
                            let me = ui.me.clone();
                            ui.found = [o.artists.into_iter().map(artist_tile).collect(), o.albums.into_iter().map(album_tile).collect(), o.lists.into_iter().map(|p| list_tile(p, &me)).collect()];
                            ui.found_more = [true; 3];
                            ui.show_found(app);
                        }
                        let f = ui.feed(w);
                        f.more = more;
                        let _ = &f.error;
                    }
                    Err(e) => {
                        f.more = f.offset > 0 && e.status != 401;
                        f.error = e.msg.clone();
                        ui.failed(app, &e);
                    }
                }
                if again {
                    ui.load(app, w);
                }
                ui.show(app);
            });
        }));
    }

    fn load_lists(&mut self, app: &App) {
        if self.lists_loading {
            return;
        }
        self.lists_loading = true;
        app.set_tiles_loading(true);
        let _ = self.jobs.send(Box::new(move |c| {
            let mut all: Vec<Playlist> = Vec::new();
            let mut off = 0;
            let res = loop {
                match c.playlists(off) {
                    Ok(p) => {
                        off += p.items.len();
                        let done = p.next.is_none() || p.items.is_empty();
                        all.extend(p.items.into_iter().flatten());
                        if done {
                            break Ok(all);
                        }
                    }
                    Err(e) => break Err(e),
                }
            };
            post(move |ui, app| {
                ui.lists_loading = false;
                app.set_tiles_loading(false);
                match res {
                    Ok(v) => {
                        app.set_tiles_error("Henüz bir çalma listen yok.".into());
                        let me = ui.me.clone();
                        let tiles: Vec<Tile> = v.into_iter().map(|p| list_tile(p, &me)).collect();
                        ui.arrange(app, tiles);
                    }
                    Err(e) => {
                        app.set_tiles_error(e.msg.as_str().into());
                        ui.failed(app, &e);
                    }
                }
            });
        }));
    }

    /// Oturum gerçekten bittiyse giriş ekranına döner, yoksa kısa bir uyarı gösterir.
    fn failed(&mut self, app: &App, e: &ApiError) {
        self.toast(app, &e.msg);
        if e.status == 401 && !self.client.has_login() {
            app.set_logged_in(false);
        }
    }

    fn open(&mut self, app: &App, tab: Tab) {
        if app.get_tab() != tab {
            self.turn(app);
        }
        app.set_tab(tab);
        if tab == Tab::Search {
            app.set_focus_tick(app.get_focus_tick() + 1);
        }
        if tab == Tab::Lyrics {
            self.song_clock = aura::Clock::default();
            self.follow(app);
        }
        if tab == Tab::Home {
            app.set_hello(hello(&self.name).into());
            self.load_home();
        }
        match Self::which(tab) {
            Some(Which::Recent) => {
                // Bu liste sürekli değişir, her açılışta tazelenir.
                if !self.recent.loading {
                    self.recent.reset();
                }
                self.load(app, Which::Recent);
            }
            Some(Which::Liked) if self.liked.model.row_count() == 0 => {
                self.liked.more = true;
                self.load(app, Which::Liked);
            }
            _ => {}
        }
        self.show(app);
    }

    /// Ana sayfa: son dinlenenler ve bu ayın en çok dinlenenleri.
    fn load_home(&mut self) {
        let _ = self.jobs.send(Box::new(|c| {
            let recent: Vec<Track> = c.recent().map(|p| {
                let mut seen = HashSet::new();
                p.items.into_iter().filter_map(|e| e.into_track()).filter(|t| seen.insert(t.uri.clone())).take(14).map(|t| card(t, 200)).collect()
            }).unwrap_or_default();
            post(move |ui, _| {
                if !recent.is_empty() {
                    ui.home_recent.set_vec(recent);
                }
            });
        }));
        if self.home_top.row_count() > 0 {
            return;
        }
        let _ = self.jobs.send(Box::new(|c| {
            let top = c.top_tracks();
            let locked = top.as_ref().is_err_and(|e| e.status == 403);
            let artists = if top.is_ok() { c.top_artists().unwrap_or_default() } else { Vec::new() };
            post(move |ui, app| {
                app.set_home_locked(locked);
                if let Ok(t) = top {
                    ui.home_top.set_vec(t.into_iter().map(|t| card(t, 64)).collect::<Vec<_>>());
                    let a: Vec<Tile> = artists.into_iter().map(artist_tile).collect();
                    app.set_home_artists(ModelRc::new(VecModel::from(a)));
                }
            });
        }));
    }

    /// Ekran ölçeği değiştiyse (ya da ilk kez öğrenildiyse) görselleri yeni boyda ister.
    fn rescale(&mut self, app: &App) {
        let s = app.window().scale_factor().max(1.0);
        if (s - self.scale).abs() < 0.01 {
            return;
        }
        self.scale = s;
        self.thumbs = Thumbs::default();
        draw_waves(app, s);
        let art = app.global::<Art>();
        art.set_tick(art.get_tick() + 1);
        // Büyük kapak, şarkı yeni gelmiş gibi yeniden hazırlanır
        self.cover_url.clear();
        let n = self.now.clone();
        self.now(app, n);
    }

    /// Arka planı pencere boyunda üretir; boy ya da şarkı değişince çağrılır.
    fn repaint_back(&mut self, app: &App) {
        let Some(soft) = self.soft.clone() else { return };
        let s = app.window().size();
        if s.width < 64 || s.height < 64 {
            return;
        }
        self.back_size = (s.width, s.height);
        let url = self.cover_url.clone();
        let _ = self.jobs.send(Box::new(move |_| {
            let px = art::backdrop(&soft, s.width, s.height);
            post(move |ui, app| {
                if ui.cover_url != url {
                    return;
                }
                let (img, flip) = (Image::from_rgb8(px), !app.get_back_flip());
                if flip {
                    app.set_back_b(img);
                } else {
                    app.set_back_a(img);
                }
                app.set_back_flip(flip);
                // Geçiş bitince görünmeyen katmanın belleği bırakılır.
                Timer::single_shot(Duration::from_millis(950), move || {
                    with(|_, app| match app.get_back_flip() {
                        f if f != flip => {}
                        true => app.set_back_a(Image::default()),
                        false => app.set_back_b(Image::default()),
                    });
                });
            });
        }));
    }

    fn enter(&mut self, app: &App) {
        self.home_top.set_vec(Vec::new());
        self.home_recent.set_vec(Vec::new());
        for f in [&mut self.search, &mut self.liked, &mut self.recent, &mut self.list, &mut self.artist] {
            f.reset();
        }
        self.tiles.set_vec(Vec::new());
        app.set_need_login(false);
        self.past.clear();
        app.set_can_back(false);
        app.set_query("".into());
        app.set_waiting(false);
        app.set_logged_in(true);
        app.set_home_locked(false);
        app.set_client_id(self.client.client_id().into());
        self.open(app, Tab::Home);
        let _ = self.player.send(Cmd::Refresh);
        let _ = self.jobs.send(Box::new(|c| {
            // Listelerin hangisinin senin olduğu hesap kimliğinden anlaşılır, o yüzden önce o gelir.
            let me = c.me();
            post(move |ui, app| {
                if let Ok((name, id)) = me {
                    ui.me = id;
                    app.set_user(name.as_str().into());
                    ui.name = name;
                    app.set_hello(hello(&ui.name).into());
                }
                ui.load_lists(app);
                ui.load_artists(app);
            });
        }));
    }

    // --- Kapaklar ---

    fn thumb(&mut self, url: &str, side: i32) -> Image {
        if url.is_empty() {
            return Image::default();
        }
        self.thumbs.clock += 1;
        let clock = self.thumbs.clock;
        let key = (url.to_string(), side);
        if let Some((img, used)) = self.thumbs.ready.get_mut(&key) {
            *used = clock;
            return img.clone();
        }
        if self.thumbs.asked.insert(key) {
            // Ekrandaki tam piksel boyu istenir; çizerken yeniden ölçeklenmez.
            let _ = self.covers.send((url.to_string(), side, (side.unsigned_abs() as f32 * self.scale).round() as u32));
        }
        Image::default()
    }

    fn thumb_ready(&mut self, app: &App, key: (String, i32), px: Option<art::Pixels>) {
        let clock = self.thumbs.clock;
        // İnmeyen kapak "asked" içinde kalır; her karede yeniden denenmez.
        let Some(px) = px else { return };
        self.thumbs.asked.remove(&key);
        self.thumbs.ready.insert(key, (Image::from_rgba8(px), clock));
        if self.thumbs.ready.len() > THUMBS {
            let mut ages: Vec<u64> = self.thumbs.ready.values().map(|v| v.1).collect();
            ages.sort_unstable();
            let cut = ages[THUMBS / 4];
            self.thumbs.ready.retain(|_, v| v.1 > cut);
        }
        let art = app.global::<Art>();
        art.set_tick(art.get_tick() + 1);
        if let Some(m) = &self.mini {
            m.global::<Art>().set_tick(art.get_tick());
        }
    }

    // --- Çalar ---

    fn now(&mut self, app: &App, n: Now) {
        if n.engine != self.now.engine {
            app.set_engine(match n.engine {
                EngineState::Missing => Engine::Missing,
                EngineState::NeedsKey => Engine::NeedsKey,
                EngineState::Starting => Engine::Starting,
                EngineState::NeedsPairing => Engine::NeedsPairing,
                EngineState::Ready => Engine::Ready,
                EngineState::Expired => Engine::Expired,
                EngineState::Failed => Engine::Failed,
            });
        }
        if n.uri != self.now.uri || (n.duration > 0 && n.uri != self.lyric_uri) {
            self.fetch_lyrics(app, &n);
        }
        if n.uri != self.now.uri {
            if self.auto_end.is_some() {
                self.set_aura(app, false, true);
            }
            self.hush.clear();
            tray::tip(&if n.title.is_empty() { "Lodos".to_string() } else { format!("{} · {}", n.title, n.artist) });
            app.set_now_uri(n.uri.as_str().into());
            app.set_now_album(n.album.as_str().into());
            if !n.uri.is_empty() {
                self.boom(app);
            }
            Timer::single_shot(Duration::from_millis(1200), || {
                with(|ui, app| ui.load_queue(app));
            });
            app.set_liked(false);
            if n.uri.starts_with("spotify:track:") && self.client.has_login() {
                let uri = n.uri.clone();
                let _ = self.jobs.send(Box::new(move |c| {
                    if let Ok(on) = c.is_liked(&uri) {
                        post(move |ui, app| {
                            if ui.now.uri == uri {
                                app.set_liked(on);
                            }
                        });
                    }
                }));
            }
        }
        if n.cover != self.cover_url {
            self.cover_url = n.cover.clone();
            app.set_now_cover_url(n.cover.as_str().into());
            if n.cover.is_empty() {
                app.set_now_cover(Image::default());
            } else {
                let (url, size) = (n.cover.clone(), (280.0 * self.scale).round() as u32);
                let radius = 14.0 * self.scale;
                let _ = self.jobs.send(Box::new(move |c| {
                    let Ok(b) = c.bytes(&url, 8 << 20) else { return };
                    let Some((px, t, pal)) = art::cover(&b, size, radius) else { return };
                    let soft = art::soften(&b).map(Arc::new);
                    post(move |ui, app| {
                        if ui.cover_url == url {
                            ui.accent = art::accent(&pal);
                            ui.swap_cover(app, px);
                            app.set_tone(slint::Color::from_rgb_u8(t[0], t[1], t[2]));
                            ui.pal = pal;
                            let a = art::accent(&pal);
                            ui.accent = a;
                            ui.tint(app);
                            ui.soft = soft;
                            ui.repaint_back(app);
                            ui.tell_aura();
                        }
                    });
                }));
            }
        }
        app.set_now_title(n.title.as_str().into());
        app.set_now_artist(n.artist.as_str().into());
        app.set_playing(n.playing);
        app.set_shuffle(n.shuffle);
        app.set_repeat(n.repeat as i32);
        app.set_volume(n.volume as f32 / 100.0);
        app.set_device(n.device.as_str().into());
        taskbar::update(taskbar::State { song: !n.uri.is_empty(), playing: n.playing, liked: app.get_liked() });
        self.now = n;
        self.tick(app);
        self.tell_aura();
        self.tell_mini(app);
    }

    /// Büyük kapağı dalga geçişiyle değiştirir. Görünmüyorsa doğrudan koyar.
    fn swap_cover(&mut self, app: &App, px: art::Pixels) {
        let old = self.cover_px.replace(px.clone());
        let seen = app.get_panel_open() || app.get_tab() == Tab::Lyrics;
        let Some(old) = old.filter(|o| seen && !app.get_aura() && o.width() == px.width()) else {
            self.wipe.stop();
            app.set_now_cover(Image::from_rgba8(px));
            return;
        };
        let (accent, began, timer) = (self.accent, std::time::Instant::now(), Rc::downgrade(&self.wipe));
        self.wipe.start(TimerMode::Repeated, Duration::from_millis(24), move || {
            let t = began.elapsed().as_secs_f32() / 0.75;
            let img = if t >= 1.0 { px.clone() } else { art::wipe(&old, &px, t, accent) };
            with(|_, app| app.set_now_cover(Image::from_rgba8(img)));
            if t >= 1.0 {
                if let Some(t) = timer.upgrade() {
                    t.stop();
                }
            }
        });
    }

    // --- Sözler ---

    fn fetch_lyrics(&mut self, app: &App, n: &Now) {
        // Süre gelmeden aranmaz: doğru kaydı süre belirliyor.
        self.lyrics = Arc::default();
        self.chorus.clear();
        self.shift = 0;
        app.set_lyric_shift(0);
        app.set_lyric_active(-1);
        app.set_lyric_synced(false);
        app.set_lyrics(ModelRc::default());
        self.lyric_uri = if n.duration > 0 { n.uri.clone() } else { String::new() };
        if !n.uri.starts_with("spotify:track:") || n.duration == 0 {
            app.set_lyric_state(if n.uri.is_empty() { "Bir şarkı çalınca sözleri burada akacak." } else { "Burada gösterilecek söz yok." }.into());
            return;
        }
        app.set_lyric_state("Sözler aranıyor…".into());
        let (uri, title, artist, album, ms) = (n.uri.clone(), n.title.clone(), n.artist.clone(), n.album.clone(), n.duration);
        let _ = self.jobs.send(Box::new(move |c| {
            let res = c.lyrics(&title, &artist, &album, ms);
            post(move |ui, app| {
                if ui.lyric_uri != uri {
                    return;
                }
                match res {
                    Ok(Found::Text(l)) => {
                        let rows: Vec<LyricLine> = l.lines.iter().map(|l| LyricLine { text: l.text.as_str().into(), start: l.start as i32 }).collect();
                        app.set_lyric_synced(l.synced);
                        app.set_lyrics(ModelRc::new(VecModel::from(rows)));
                        ui.chorus = l.choruses();
                        ui.lyrics = Arc::new(l);
                        ui.follow(app);
                        ui.tell_aura();
                    }
                    Ok(Found::Instrumental) => app.set_lyric_state("Bu parça enstrümantal. Aura Mode yine de çalışır.".into()),
                    Ok(Found::Nothing) => app.set_lyric_state("Bu şarkının sözleri arşivde yok. Aura Mode yine de çalışır.".into()),
                    Err(e) => app.set_lyric_state(e.msg.as_str().into()),
                }
            });
        }));
    }

    fn lyric_pos(&self) -> u64 {
        (self.now.position_now() as i64 + self.shift as i64).max(0) as u64
    }

    /// Söylenen satırı işaretler; hem söz ekranı hem alttaki küçük sözler bunu kullanır.
    fn follow(&mut self, app: &App) {
        if app.get_aura() || !self.lyrics.synced {
            return;
        }
        let t = self.song_clock.step(self.lyric_pos() as f32, self.now.playing);
        let i = self.lyrics.at(t.max(0.0) as u64 + 120).map_or(-1, |i| i as i32);
        if i != app.get_lyric_active() {
            app.set_lyric_active(i);
            self.tell_mini(app);
        }
    }

    // --- Aura ---

    fn live(&self, size: (u32, u32), gentle: bool) -> aura::Live {
        aura::Live {
            lyrics: self.lyrics.clone(),
            title: self.now.title.clone(),
            artist: self.now.artist.clone(),
            pal: self.pal,
            pos: self.lyric_pos(),
            at: std::time::Instant::now(),
            playing: self.now.playing,
            size,
            gentle,
            scene: scene_of(self.scene()),
        }
    }

    /// Nakarat başlayınca Aura'ya geçer, bitince geri döner.
    fn watch_chorus(&mut self, app: &App) {
        let t = self.lyric_pos();
        if let Some(end) = self.auto_end {
            if t > end || t + 1500 < end.saturating_sub(120_000) || self.chorus.is_empty() || !self.now.playing {
                self.set_aura(app, false, true);
            }
            return;
        }
        let quiet = self.aura.is_some() || !self.now.playing || self.hidden || self.mini.is_some() || !app.get_logged_in() || app.get_menu_open() || app.get_scene_menu() || app.window().is_minimized();
        if quiet || self.hush == self.now.uri || self.client.cfg(|c| c.no_chorus) {
            return;
        }
        // Geçiş, ilk kelimeden hemen önce tamamlanır; nakaratın sonuna gelinmişse hiç açılmaz.
        if let Some(c) = self.chorus.iter().find(|c| t + 750 >= c.0 && t + 3500 < c.1) {
            self.auto_end = Some(c.1);
            self.set_aura(app, true, true);
        }
    }

    fn tell_aura(&self) {
        if let Some(a) = &self.aura {
            let new = self.live((0, 0), false);
            a.update(|l| *l = aura::Live { size: l.size, gentle: l.gentle, ..new });
        }
    }

    /// `auto`: nakaratta kendiliğinden açılıyor; o zaman tam ekran olmaz, pencerenin içinde kalır.
    fn set_aura(&mut self, app: &App, on: bool, auto: bool) {
        if !on {
            if self.aura.is_none() || app.get_aura_leaving() {
                return;
            }
            // Elle kapatıldıysa bu şarkının kalan nakaratlarında açılmaz
            if self.auto_end.take().is_some() && !auto {
                self.hush = self.now.uri.clone();
            }
            app.set_aura_full(false);
            app.set_aura_leaving(true);
            self.leaving.start(TimerMode::SingleShot, Duration::from_millis(760), || {
                with(|ui, app| {
                    ui.aura = None;
                    app.set_aura(false);
                    app.set_aura_leaving(false);
                    app.set_aura_frame(Image::default());
                    app.window().set_fullscreen(false);
                    ui.follow(app);
                });
            });
            return;
        }
        if self.aura.is_some() {
            // Nakaratta açılmışken düğmeye basılırsa kalıcı ve tam ekran olur
            if !auto && self.auto_end.take().is_some() {
                app.window().set_fullscreen(true);
            }
            return;
        }
        app.window().set_fullscreen(!auto);
        // Şeritler önce kapalı çizilir, bir an sonra açılmaya başlar; yoksa geçiş oynamaz
        app.set_aura_leaving(true);
        app.set_aura_full(false);
        app.set_aura_auto(auto);
        app.set_aura(true);
        self.leaving.start(TimerMode::SingleShot, Duration::from_millis(60), || {
            with(|ui, app| {
                app.set_aura_leaving(false);
                ui.leaving.start(TimerMode::SingleShot, Duration::from_millis(780), || {
                    with(|_, app| app.set_aura_full(app.get_aura()));
                });
            });
        });
        app.set_scene_name(SCENES[self.scene() as usize].into());
        let s = app.window().size();
        let live = self.live((s.width, s.height), self.client.gentle());
        self.aura = Some(Aura::start(live, |f| {
            post(move |ui, app| {
                let Some(a) = &ui.aura else { return };
                app.set_aura_frame(Image::from_rgb8(f));
                let s = app.window().size();
                a.update(|l| l.size = (s.width, s.height));
                a.shown();
                #[cfg(feature = "testapi")]
                {
                    thread_local!(static N: std::cell::Cell<(u32, Option<std::time::Instant>)> = const { std::cell::Cell::new((0, None)) });
                    let (n, t) = N.get();
                    let t = t.unwrap_or_else(std::time::Instant::now);
                    if t.elapsed().as_secs() >= 3 {
                        eprintln!("aura {:.0} kare/sn {}x{}", n as f32 / t.elapsed().as_secs_f32(), s.width, s.height);
                        N.set((0, None));
                    } else {
                        N.set((n + 1, Some(t)));
                    }
                }
            });
        }));
    }

    fn tick(&self, app: &App) {
        let d = self.now.duration;
        app.set_duration((d / 1000) as f32);
        app.set_progress(if d == 0 { 0.0 } else { self.now.position_now() as f32 / d as f32 });
    }

    fn mix(&mut self, app: &App) {
        let Some(w) = Self::which(app.get_tab()) else { return };
        let n = self.feed(w).model.row_count();
        if n == 0 {
            return;
        }
        if !self.now.shuffle {
            let _ = self.player.send(Cmd::Shuffle);
        }
        let mut r = [0u8; 4];
        let _ = getrandom::fill(&mut r);
        self.play(app, u32::from_le_bytes(r) as usize % n);
    }

    fn play(&mut self, app: &App, i: usize) {
        let Some(w) = Self::which(app.get_tab()) else { return };
        let context = (w == Which::List && !self.list_uri.is_empty()).then(|| self.list_uri.clone());
        // Listesi olmayan yerlerde tıklanan şarkıdan sonraki 100 şarkı da sıraya girer.
        let uris: Vec<String> = app.get_tracks().iter().skip(i).take(100).map(|t| t.uri.to_string()).collect();
        self.from = (w == Which::List && self.list_tile.kind == LIST).then(|| (self.list_id.clone(), self.list_tile.name.to_string()));
        // Sıralanmış listede sıradakiler de ekrandaki sırayla gelsin
        let context = context.filter(|_| self.sort == 0 && app.get_filter().is_empty());
        let _ = self.player.send(Cmd::Play { context, uris });
    }

    fn like(&mut self, app: &App) {
        let uri = self.now.uri.clone();
        let on = !app.get_liked();
        app.set_liked(on);
        let _ = self.jobs.send(Box::new(move |c| {
            let res = c.set_liked(&uri, on);
            post(move |ui, app| match res {
                Ok(()) => {
                    // Liste, sekme bir sonraki açılışında tazelensin.
                    ui.liked.reset();
                    if app.get_tab() == Tab::Liked {
                        ui.load(app, Which::Liked);
                    }
                    ui.show(app);
                }
                Err(e) => {
                    if ui.now.uri == uri {
                        app.set_liked(!on);
                    }
                    ui.failed(app, &e);
                }
            });
        }));
    }

    fn login(&mut self, app: &App, id: &str) {
        let id = id.trim().to_string();
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.toast(app, "Client ID 32 karakter olmalı, harf ve rakamlardan oluşur.");
            return;
        }
        app.set_waiting(true);
        let c = self.client.clone();
        // Kullanıcının izin vermesi uzun sürebilir; iş kuyruğunu tutmasın.
        std::thread::spawn(move || {
            let res = c.login(&id);
            post(move |ui, app| match res {
                Ok(()) => ui.enter(app),
                Err(e) if e.status == 1 => {}
                Err(e) => {
                    app.set_waiting(false);
                    ui.toast(app, &e.msg);
                }
            });
        });
    }

    fn install(&mut self, app: &App) {
        app.set_engine_busy(true);
        let (c, p) = (self.client.clone(), self.player.clone());
        std::thread::spawn(move || {
            // Çalışan dosyanın üstüne yazılamaz; önce motor durur.
            let _ = p.send(Cmd::StopEngine);
            std::thread::sleep(Duration::from_millis(600));
            let res = engine::install(&c);
            let _ = p.send(Cmd::StartEngine);
            post(move |ui, app| {
                app.set_engine_busy(false);
                match res {
                    Ok(()) => ui.toast(app, "Motor indirildi"),
                    Err(e) => ui.toast(app, &e),
                }
            });
        });
    }

    fn save_key(&mut self, app: &App, key: &str) {
        let key = key.trim().to_string();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
            self.toast(app, "Önce anahtarı yapıştır.");
            return;
        }
        let p = self.player.clone();
        let _ = self.jobs.send(Box::new(move |_| match engine::save_key(&key) {
            Ok(()) => {
                let _ = p.send(Cmd::StartEngine);
            }
            Err(e) => post(move |ui, app| ui.toast(app, &e)),
        }));
    }
}

fn start_workers(client: &Arc<Client>, jobs: Receiver<Job>, covers: Receiver<(String, i32, u32)>) {
    let jobs = Arc::new(Mutex::new(jobs));
    for _ in 0..2 {
        let (jobs, c) = (jobs.clone(), client.clone());
        let work = move || loop {
            let job = jobs.lock().unwrap().recv();
            match job {
                Ok(j) => j(&c),
                Err(_) => return,
            }
        };
        std::thread::Builder::new().name("is".into()).stack_size(1 << 20).spawn(work).unwrap();
    }
    let covers = Arc::new(Mutex::new(covers));
    for _ in 0..2 {
        let (covers, c) = (covers.clone(), client.clone());
        let work = move || loop {
            let Ok((url, side, size)) = covers.lock().unwrap().recv() else { return };
            let px = c.bytes(&url, 4 << 20).ok().and_then(|b| art::cover(&b, size, size as f32 * if side < 0 { 0.5 } else { 0.17 })).map(|x| x.0);
            post(move |ui, app| ui.thumb_ready(app, (url, side), px));
        };
        std::thread::Builder::new().name("kapak".into()).stack_size(1 << 20).spawn(work).unwrap();
    }
}

fn main() -> Result<(), slint::PlatformError> {
    #[cfg(feature = "testapi")]
    if let Ok(dir) = std::env::var("LODOS_FRAMES") {
        let a: Vec<f32> = std::env::args().skip(1).map(|v| v.parse().unwrap()).collect();
        let l = lyrics::Lyrics::parse_lrc(&std::fs::read_to_string("/tmp/t/test.lrc").unwrap(), 60_000);
        aura::dump(&dir, a[0] as usize, a[1] as usize, Arc::new(l), [[0.35, 0.12, 0.62], [1.0, 0.42, 0.30], [0.16, 0.55, 0.95]], a[2], a[3], a[4], aura::Scene::ALL[a[5] as usize]);
        return Ok(());
    }
    let cfg = config::Config::load();
    let client = Arc::new(Client::new(cfg));
    let app = App::new()?;
    app.show()?;
    let scale = app.window().scale_factor().max(1.0);

    let (jobs, jobs_rx) = channel();
    let (covers, covers_rx) = channel();
    start_workers(&client, jobs_rx, covers_rx);
    let player = player::spawn(
        client.clone(),
        Box::new(|o| {
            post(move |ui, app| match o {
                Out::Now(n) => ui.now(app, n),
                Out::Toast(t) => ui.toast(app, &t),
            })
        }),
    );

    draw_waves(&app, scale);
    app.set_client_id(client.client_id().into());
    app.set_gentle(client.gentle());
    app.set_panel_open(client.cfg(|c| c.panel));
    app.set_chorus_on(!client.cfg(|c| c.no_chorus));
    app.set_tray_on(!client.cfg(|c| c.no_tray));
    app.set_scene_names(ModelRc::new(VecModel::from(SCENES.map(slint::SharedString::from).to_vec())));

    let ui = Ui {
        app: app.as_weak(),
        jobs,
        covers,
        player: player.clone(),
        client: client.clone(),
        search: Feed::default(),
        liked: Feed::default(),
        recent: Feed::default(),
        list: Feed::default(),
        artist: Feed::default(),
        artist_tile: Tile::default(),
        found: Default::default(),
        found_more: [false; 3],
        chorus: Vec::new(),
        auto_end: None,
        hush: String::new(),
        leaving: Rc::default(),
        hidden: false,
        list_id: String::new(),
        list_uri: String::new(),
        tiles: Rc::new(VecModel::default()),
        list_tile: Tile::default(),
        lists_loading: false,
        thumbs: Thumbs::default(),
        mini: None,
        mini_chrome: false,
        me: String::new(),
        sort: 0,
        past: Vec::new(),
        from: None,
        cover_px: None,
        wipe: Rc::default(),
        accent: [255, 178, 125],
        gull: Timer::default(),
        comic: false,
        turning: Timer::default(),
        sfx: Timer::default(),
        chat: 0,
        sheets: HashMap::new(),
        bar_done: false,
        soft: None,
        back_size: (0, 0),
        home_recent: Rc::default(),
        home_top: Rc::default(),
        name: String::new(),
        now: Now::default(),
        cover_url: String::new(),
        pal: [[0.36, 0.20, 0.56], [1.0, 0.62, 0.42], [0.42, 0.52, 0.94]],
        lyrics: Arc::default(),
        lyric_uri: String::from("-"),
        shift: 0,
        song_clock: aura::Clock::default(),
        aura: None,
        scale,
        debounce: Timer::default(),
        toast: Timer::default(),
    };
    app.set_tiles(ModelRc::from(ui.tiles.clone()));
    app.set_home_recent(ModelRc::from(ui.home_recent.clone()));
    app.set_home_top(ModelRc::from(ui.home_top.clone()));
    UI.with(|c| *c.borrow_mut() = Some(ui));

    wire(&app);
    if client.has_login() {
        with(|ui, app| ui.enter(app));
    }

    // İlerleme çizgisi saniyede iki kez, yalnızca çalarken güncellenir.
    let progress = Timer::default();
    progress.start(TimerMode::Repeated, Duration::from_millis(500), || {
        with(|ui, app| {
            if ui.now.playing {
                ui.tick(app);
            }
            // Pencere ancak program döngüsü başlayınca oluşuyor; ondan önce ne
            // görev çubuğuna bağlanılabilir ne de gerçek ekran ölçeği bilinir.
            ui.rescale(app);
            app.set_grown(app.window().is_maximized());
            ui.tell_mini(app);
            // Mini oynatıcı görev çubuğundan kapatılan ana pencereyle birlikte asılı kalmasın
            if ui.mini.is_some() && !ui.mini_chrome {
                ui.mini_chrome = match chrome::attach(ui.mini.as_ref().unwrap().window(), chrome::Kind::Mini) {
                    Ok(done) => done,
                    Err(e) => {
                        config::note(&format!("mini oynatıcı: {e}"));
                        true
                    }
                };
            }
            let s = app.window().size();
            if !app.get_aura() && ui.soft.is_some() && ui.back_size != (s.width, s.height) {
                if ui.comic {
                    ui.paint_page(app);
                }
                ui.repaint_back(app);
            }
            taskbar::update(taskbar::State { song: !ui.now.uri.is_empty(), playing: ui.now.playing, liked: app.get_liked() });
        });
    });

    // Pencere oluşur oluşmaz başlık çubuğu gizlenir ve görev çubuğu düğmeleri eklenir.
    let early = Rc::new(Timer::default());
    let weak = Rc::downgrade(&early);
    early.start(TimerMode::Repeated, Duration::from_millis(15), move || {
        let done = with(|ui, app| {
            let mut ready = false;
            for (what, r) in [("başlık çubuğu", chrome::attach(app.window(), chrome::Kind::Main)), ("görev çubuğu", taskbar::attach(app.window(), bar_click)), ("saat yanı", tray::attach(app.window(), tray_click))] {
                match r {
                    Ok(d) => ready = d,
                    Err(e) => {
                        ready = true;
                        config::note(&format!("{what}: {e}"));
                    }
                }
                if !ready {
                    break;
                }
            }
            ui.bar_done = ready;
            ready
        });
        if done == Some(true) {
            if let Some(t) = weak.upgrade() {
                t.stop();
            }
        }
    });

    let words = Timer::default();
    words.start(TimerMode::Repeated, Duration::from_millis(90), || {
        with(|ui, app| {
            if ui.now.playing {
                ui.follow(app);
            }
            ui.watch_chorus(app);
            ui.check_storm(app);
        });
    });

    slint::run_event_loop_until_quit()?;
    tray::remove();
    let _ = app.hide();
    with(|ui, _| ui.aura = None);

    let (done, finished) = channel();
    if player.send(Cmd::Quit(done)).is_ok() {
        let _ = finished.recv_timeout(Duration::from_secs(4));
    }
    Ok(())
}

fn ui_same(app: &App, id: &str) -> bool {
    app.get_list_id() == id
}

fn draw_waves(app: &App, scale: f32) {
    let (w, h) = ((416.0 * scale).round() as u32, (32.0 * scale).round() as u32);
    app.set_wave_moving(art::wave(w, h, scale, true));
    app.set_wave_calm(art::wave(w, h, scale, false));
}

fn wire(app: &App) {
    let art = app.global::<Art>();
    art.on_get(|url, side, _| with(|ui, _| ui.thumb(&url, side)).unwrap_or_default());
    art.on_sheet(|kind, w, h| with(|ui, _| ui.sheet(kind, w, h)).unwrap_or_default());

    let c = app.global::<Ctl>();
    fn cmd(make: impl Fn(&Ui) -> Cmd + 'static) -> impl Fn() {
        move || {
            with(|ui, _| {
                let _ = ui.player.send(make(ui));
            });
        }
    }
    c.on_toggle(cmd(|_| Cmd::Toggle));
    c.on_next(cmd(|_| Cmd::Next));
    c.on_prev(cmd(|_| Cmd::Prev));
    c.on_shuffle(cmd(|_| Cmd::Shuffle));
    c.on_repeat(cmd(|_| Cmd::Repeat));
    c.on_start_engine(cmd(|_| Cmd::StartEngine));
    c.on_seek(|f| {
        with(|ui, app| {
            let ms = (ui.now.duration as f32 * f) as u64;
            // Sunucu cevabını beklerken çizgi geri sıçramasın.
            ui.now.position = ms;
            ui.now.at = Some(std::time::Instant::now());
            ui.tick(app);
            ui.follow(app);
            ui.tell_aura();
            let _ = ui.player.send(Cmd::Seek(ms));
        });
    });
    c.on_volume(|f| {
        with(|ui, app| {
            app.set_volume(f);
            let _ = ui.player.send(Cmd::Volume((f * 100.0).round() as u32));
        });
    });
    c.on_queue(|uri| {
        with(|ui, _| {
            let _ = ui.player.send(Cmd::Queue(uri.to_string()));
        });
    });
    c.on_play(|i| {
        with(|ui, app| ui.play(app, i.max(0) as usize));
    });
    c.on_like(|| {
        with(|ui, app| ui.like(app));
    });
    c.on_search(|_| {
        with(|ui, app| {
            if app.get_tab() != Tab::Search {
                ui.remember(app);
                ui.turn(app);
                app.set_tab(Tab::Search);
                ui.show(app);
            }
            // Yazma durunca arar; her harfte istek göndermez.
            ui.debounce.start(TimerMode::SingleShot, Duration::from_millis(380), || {
                with(|ui, app| {
                    ui.search.reset();
                    ui.found = Default::default();
                    ui.show_found(app);
                    ui.load(app, Which::Search);
                    ui.show(app);
                });
            });
        });
    });
    c.on_more(|| {
        // Liste çizilirken çağrılabilir; bir sonraki adıma bırakılır.
        Timer::single_shot(Duration::ZERO, || {
            with(|ui, app| {
                if let Some(w) = Ui::which(app.get_tab()) {
                    if ui.feed(w).offset > 0 {
                        ui.load(app, w);
                    }
                }
            });
        });
    });
    c.on_open_tab(|t| {
        with(|ui, app| {
            if app.get_tab() != t {
                ui.remember(app);
            }
            ui.open(app, t);
        });
    });
    c.on_back(|| {
        with(|ui, app| ui.back(app));
    });
    c.on_pin(|id| {
        with(|ui, app| {
            ui.client.edit(|c| match c.pins.iter().position(|p| p == id.as_str()) {
                Some(i) => {
                    c.pins.remove(i);
                }
                None => c.pins.push(id.to_string()),
            });
            let tiles: Vec<Tile> = ui.tiles.iter().collect();
            ui.arrange(app, tiles);
        });
    });
    c.on_filter(|_| {
        with(|ui, app| ui.show(app));
    });
    c.on_sort(|| {
        with(|ui, app| {
            ui.sort = (ui.sort + 1) % SORTS.len();
            app.set_sort_name(SORTS[ui.sort].into());
            ui.show(app);
        });
    });
    c.on_scene(|| {
        with(|ui, app| ui.next_scene(app));
    });
    c.on_menu(|t, x, y| {
        with(|ui, app| {
            if t.uri.is_empty() {
                return;
            }
            app.set_menu_removable(app.get_tab() == Tab::List && ui.list_tile.own);
            app.set_menu_track(t);
            app.set_menu_x(x);
            app.set_menu_y(y);
            app.set_menu_open(true);
        });
    });
    c.on_add_to(|id, uri| {
        with(|ui, _| {
            let _ = ui.jobs.send(Box::new(move |c| {
                let r = c.add_to_list(&id, &uri).map(|_| "Listeye eklendi".to_string());
                post(move |ui, app| ui.edited(app, r, ui_same(app, &id)));
            }));
        });
    });
    c.on_new_list(|name, uri| {
        with(|ui, _| {
            let _ = ui.jobs.send(Box::new(move |c| {
                let r = c.new_list(name.trim()).and_then(|id| c.add_to_list(&id, &uri)).map(|_| format!("“{}” oluşturuldu ve şarkı eklendi", name.trim()));
                post(move |ui, app| ui.edited(app, r, false));
            }));
        });
    });
    c.on_remove(|uri| {
        with(|ui, _| {
            let id = ui.list_id.clone();
            let _ = ui.jobs.send(Box::new(move |c| {
                let r = c.remove_from_list(&id, &uri).map(|_| "Listeden çıkarıldı".to_string());
                post(move |ui, app| ui.edited(app, r, true));
            }));
        });
    });
    c.on_card(|| {
        with(|ui, app| ui.song_card(app));
    });
    c.on_panel(|on| {
        with(|ui, app| {
            app.set_panel_open(on);
            ui.client.edit(|c| c.panel = on);
            ui.load_queue(app);
        });
    });
    c.on_play_queue(|i| {
        with(|ui, app| {
            let uris = app.get_queue().iter().skip(i.max(0) as usize).map(|t| t.uri.to_string()).collect();
            let _ = ui.player.send(Cmd::Play { context: None, uris });
        });
    });
    c.on_mini(|on| {
        with(|ui, app| if on { ui.open_mini(app) } else { ui.close_mini() });
    });
    c.on_minimize(|| {
        with(|_, app| app.window().set_minimized(true));
    });
    c.on_maximize(|| {
        with(|_, app| app.window().set_maximized(!app.window().is_maximized()));
    });
    c.on_close(|| {
        with(|ui, app| ui.close(app));
    });
    app.window().on_close_requested(|| {
        // Görev çubuğundan ya da Alt+F4 ile kapatma da aynı yolu izler
        Timer::single_shot(Duration::ZERO, || {
            with(|ui, app| ui.close(app));
        });
        slint::CloseRequestResponse::KeepWindowShown
    });
    c.on_pick_scene(|n| {
        with(|ui, app| if n < 0 { app.set_scene_menu(true) } else { ui.pick_scene(app, n as u8) });
    });
    c.on_chat(|| {
        with(|ui, app| {
            ui.chat += 1;
            app.set_talk(comic::TALK[ui.chat % comic::TALK.len()].into());
        });
    });
    c.on_follow(|| {
        with(|ui, app| ui.follow_artist(app));
    });
    c.on_found(|n| {
        with(|ui, app| {
            app.set_search_kind(n);
            if n >= 2 {
                ui.more_found(app, n as usize - 2);
            }
        });
    });
    c.on_set_chorus(|on| {
        with(|ui, app| {
            app.set_chorus_on(on);
            ui.client.edit(|c| c.no_chorus = !on);
        });
    });
    c.on_set_tray(|on| {
        with(|ui, app| {
            app.set_tray_on(on);
            ui.client.edit(|c| c.no_tray = !on);
        });
    });
    c.on_open_list(|t| {
        with(|ui, app| {
            if t.id == "liked" {
                ui.remember(app);
                ui.open(app, Tab::Liked);
            } else {
                ui.open_list(app, t, true);
            }
        });
    });
    c.on_mix(|| {
        with(|ui, app| ui.mix(app));
    });
    c.on_play_home(|top, i| {
        with(|ui, _| {
            ui.from = None;
            let m = if top { &ui.home_top } else { &ui.home_recent };
            let uris = m.iter().skip(i.max(0) as usize).map(|t| t.uri.to_string()).collect();
            let _ = ui.player.send(Cmd::Play { context: None, uris });
        });
    });
    c.on_find(|q| {
        with(|ui, app| {
            if app.get_tab() != Tab::Search {
                ui.remember(app);
            }
            ui.turn(app);
            app.set_query(q);
            ui.search.reset();
            app.set_tab(Tab::Search);
            ui.load(app, Which::Search);
            ui.show(app);
        });
    });
    fn seek_to(ui: &mut Ui, app: &App, ms: i64) {
        let ms = ms.clamp(0, ui.now.duration as i64) as u64;
        ui.now.position = ms;
        ui.now.at = Some(std::time::Instant::now());
        ui.tick(app);
        ui.follow(app);
        ui.tell_aura();
        let _ = ui.player.send(Cmd::Seek(ms));
    }
    c.on_seek_ms(|ms| {
        with(|ui, app| seek_to(ui, app, ms as i64 - ui.shift as i64));
    });
    c.on_skip(|d| {
        with(|ui, app| seek_to(ui, app, ui.now.position_now() as i64 + d as i64));
    });
    c.on_nudge(|d| {
        with(|ui, app| {
            ui.shift = (ui.shift + d).clamp(-5000, 5000);
            app.set_lyric_shift(ui.shift);
            ui.follow(app);
            ui.tell_aura();
        });
    });
    c.on_aura(|on| {
        // Düğme kendi olayının içinden kaldırılmasın
        Timer::single_shot(Duration::ZERO, move || {
            with(|ui, app| ui.set_aura(app, on, false));
        });
    });
    c.on_gentle(|on| {
        with(|ui, app| {
            ui.client.edit(|c| c.gentle = on);
            app.set_gentle(on);
            if let Some(a) = &ui.aura {
                a.update(|l| l.gentle = on);
            }
        });
    });
    c.on_login(|id| {
        with(|ui, app| ui.login(app, &id));
    });
    c.on_logout(|| {
        with(|ui, app| {
            ui.client.logout();
            app.set_logged_in(false);
            app.set_waiting(false);
        });
    });
    c.on_link(|u| api::open_url(&u));
    c.on_copy_redirect(|| {
        with(|ui, app| match arboard::Clipboard::new().and_then(|mut c| c.set_text(REDIRECT)) {
            Ok(()) => ui.toast(app, "Adres kopyalandı"),
            Err(_) => ui.toast(app, "Kopyalanamadı, adresi elle yaz."),
        });
    });
    c.on_install_engine(|| {
        with(|ui, app| ui.install(app));
    });
    c.on_save_key(|k| {
        with(|ui, app| ui.save_key(app, &k));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_ignores_turkish_letters() {
        for (a, b) in [("IŞIK", "isik"), ("İstanbul", "istanbul"), ("Çağrı Gözü", "cagri gozu")] {
            assert_eq!(fold(a), b);
        }
        assert_eq!(seconds("3:07"), 187);
    }

    #[test]
    fn epoch_is_right() {
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2026-12-30T13:20:00.123Z"), Some(1_798_636_800));
        assert_eq!(epoch("bozuk"), None);
    }
}

//! Spotify'ın resmi başsız istemcisi Soloist'i indirir, başlatır ve yerel
//! WebSocket üzerinden yönetir. Sesi çalan odur; Lodos yalnızca arayüzdür.
use crate::{api::Client, config::engine_dir};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tungstenite::{Message, WebSocket};

pub const DEVICE: &str = "Lodos";
const URL: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";

fn exe() -> PathBuf {
    engine_dir().join(if cfg!(windows) { "soloist.exe" } else { "soloist" })
}

fn data() -> PathBuf {
    engine_dir().join("veri")
}

pub fn installed() -> bool {
    exe().is_file()
}

pub fn has_key() -> bool {
    engine_dir().join("anahtar-kayitli").is_file()
}

fn command() -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe());
    hide(&mut c);
    c
}

#[allow(unused_variables)]
fn hide(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
}

/// Motoru Spotify'ın kendi sunucusundan indirir.
pub fn install(client: &Client) -> Result<(), String> {
    let zip = client.big_download(URL).map_err(|e| e.msg)?;
    let mut ar = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|_| "İnen motor dosyası bozuk, tekrar dene.")?;
    let mut f = ar.by_name("soloist.exe").map_err(|_| "İnen pakette motor bulunamadı.")?;
    let dir = engine_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Klasör açılamadı: {e}"))?;
    let tmp = dir.join("soloist.yeni");
    let mut out = fs::File::create(&tmp).map_err(|e| format!("Motor yazılamadı: {e}"))?;
    std::io::copy(&mut f, &mut out).map_err(|e| format!("Motor yazılamadı: {e}"))?;
    drop(out);
    fs::rename(&tmp, exe()).map_err(|e| format!("Motor yerine konamadı: {e}"))
}

/// Anahtarı motorun kendi deposuna kaydeder; Lodos bir kopyasını tutmaz.
pub fn save_key(key: &str) -> Result<(), String> {
    fs::create_dir_all(data()).map_err(|e| e.to_string())?;
    let mut c = command()
        .arg("setup-api-key")
        .arg("--data-dir")
        .arg(data())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Motor açılamadı: {e}"))?;
    if let Some(mut i) = c.stdin.take() {
        let _ = writeln!(i, "{key}");
    }
    match c.wait() {
        Ok(s) if s.success() => fs::write(engine_dir().join("anahtar-kayitli"), b"").map_err(|e| e.to_string()),
        _ => Err("Motor bu anahtarı kabul etmedi.".into()),
    }
}

fn address() -> Option<String> {
    let port: u16 = fs::read_to_string(data().join("ws.port")).ok()?.trim().parse().ok()?;
    Some(format!("127.0.0.1:{port}"))
}

pub fn connect() -> Option<WebSocket<TcpStream>> {
    let addr = address()?;
    let s = TcpStream::connect_timeout(&addr.parse().ok()?, Duration::from_millis(600)).ok()?;
    s.set_nodelay(true).ok();
    s.set_read_timeout(Some(Duration::from_secs(3))).ok();
    tungstenite::client(format!("ws://{addr}/"), s).ok().map(|(w, _)| w)
}

pub fn start() -> Result<Child, String> {
    // Önceki çalışmadan kalan adres bizi yanlış yere bağlamasın.
    let _ = fs::remove_file(data().join("ws.port"));
    command()
        .args(["--device-name", DEVICE, "--integrator-name", DEVICE, "--ws", "127.0.0.1:0", "--cache-size", "512"])
        .arg("--data-dir")
        .arg(data())
        .arg("--cache-dir")
        .arg(engine_dir().join("onbellek"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Motor başlatılamadı: {e}"))
}

/// Lodos çökmüşse arkada kalan motoru kapatır (yalnızca adı soloist olanı).
pub fn stop_leftover() {
    if connect().is_none() {
        return;
    }
    let Some(pid) = fs::read_to_string(data().join("soloist.pid")).ok().and_then(|p| p.trim().parse::<u32>().ok()) else {
        return;
    };
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        hide(&mut c);
        let _ = c
            .args(["/F", "/FI", &format!("PID eq {pid}"), "/FI", "IMAGENAME eq soloist.exe"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
    std::thread::sleep(Duration::from_millis(400));
}

/// Tek komut gönderir ve motorun cevabını bekler.
pub fn send(command: &str, extra: Value) -> Result<(), String> {
    let mut ws = connect().ok_or("Ses motoruna ulaşılamadı.")?;
    let mut m = json!({"type": "command", "command": command});
    if let (Some(a), Some(b)) = (m.as_object_mut(), extra.as_object()) {
        a.extend(b.clone());
    }
    ws.send(Message::text(m.to_string())).map_err(|_| "Ses motoruna ulaşılamadı.")?;
    for _ in 0..12 {
        let Ok(msg) = ws.read() else { break };
        let Ok(v) = serde_json::from_str::<Value>(msg.to_text().unwrap_or("")) else { continue };
        match v["type"].as_str() {
            Some("command_result") => break,
            Some("error") => return Err(format!("Ses motoru: {}", v["message"].as_str().unwrap_or("bilinmeyen hata"))),
            _ => {}
        }
    }
    let _ = ws.close(None);
    let _ = ws.flush();
    Ok(())
}

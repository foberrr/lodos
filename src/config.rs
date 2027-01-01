//! Ayar dosyası ve klasörler.
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub client_id: String,
    pub refresh_token: String,
    /// Aura Mode'da parlamaları azalt
    pub gentle: bool,
    /// Aura sahnesi; 0 otomatik
    pub scene: u8,
    /// Listeye özel sahneler (liste kimliği -> sahne)
    pub scenes: std::collections::HashMap<String, u8>,
    pub pins: Vec<String>,
    pub panel: bool,
    /// Nakaratta kendiliğinden Aura'ya geçme kapalı mı
    pub no_chorus: bool,
    /// Kapatınca gerçekten kapansın mı (saatin yanına küçülmesin)
    pub no_tray: bool,
}

fn env_dir(windows: &str, unix: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let _ = unix;
        PathBuf::from(std::env::var_os(windows).unwrap_or_else(|| ".".into())).join("Lodos")
    }
    #[cfg(not(windows))]
    {
        let _ = windows;
        PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| ".".into())).join(unix)
    }
}

pub fn config_dir() -> PathBuf {
    env_dir("APPDATA", ".config/lodos")
}

/// Ses motoru, oturumu ve önbelleği burada durur.
pub fn engine_dir() -> PathBuf {
    env_dir("LOCALAPPDATA", ".local/share/lodos").join("motor")
}

impl Config {
    pub fn load() -> Self {
        fs::read(config_dir().join("ayarlar.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Önce geçici dosyaya yazar: yarıda kesilirse eski ayar bozulmaz.
    pub fn save(&self) -> std::io::Result<()> {
        let dir = config_dir();
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("ayarlar.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(tmp, dir.join("ayarlar.json"))
    }
}

/// Sorun ararken bakılacak kısa günlük; büyürse baştan başlar. Kişisel bilgi yazılmaz.
pub fn note(text: &str) {
    use std::io::Write;
    let path = config_dir().join("gunluk.txt");
    let fresh = fs::metadata(&path).map_or(true, |m| m.len() > 64 << 10);
    let _ = fs::create_dir_all(config_dir());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).write(true).append(!fresh).truncate(fresh).open(path) {
        let _ = writeln!(f, "{text}");
    }
}

/// Kartların kaydedildiği yer: Resimler\Lodos
pub fn pictures() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_else(|| ".".into());
    PathBuf::from(home).join("Pictures").join("Lodos")
}

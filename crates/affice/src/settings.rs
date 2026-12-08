//! User preferences and the recent-files list, stored as JSON in the platform config folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    /// Seconds since the Unix epoch.
    pub opened: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark: bool,
    pub ui_scale: f32,
    pub author: String,
    pub recent: Vec<Recent>,
    pub show_status_bar: bool,
    pub doc_zoom: f32,
    pub autosave_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { dark: false, ui_scale: 1.0, author: String::new(), recent: vec![], show_status_bar: true, doc_zoom: 1.0, autosave_minutes: 0 }
    }
}

pub fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Affice"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support/Affice"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|p| p.join("affice"))
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Settings {
    pub fn load() -> Settings {
        if std::env::var_os("AFFICE_NO_SETTINGS").is_some() {
            return Settings::default();
        }
        config_dir()
            .and_then(|d| std::fs::read(d.join("settings.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if std::env::var_os("AFFICE_NO_SETTINGS").is_some() {
            return;
        }
        if let Some(d) = config_dir() {
            let _ = std::fs::create_dir_all(&d);
            if let Ok(s) = serde_json::to_vec_pretty(self) {
                let _ = std::fs::write(d.join("settings.json"), s);
            }
        }
    }

    pub fn touch_recent(&mut self, path: &Path) {
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|r| r.path != path);
        self.recent.insert(0, Recent { path, opened: now() });
        self.recent.truncate(20);
        self.save();
    }
}

/// "Today 14:05", "Yesterday", "3 days ago" or a date, for the recent-files table.
pub fn when(secs: u64) -> String {
    let now = now();
    let d = now.saturating_sub(secs);
    if d < 60 {
        "Just now".into()
    } else if d < 3600 {
        format!("{} min ago", d / 60)
    } else if d < 86400 {
        format!("{} h ago", d / 3600)
    } else if d < 2 * 86400 {
        "Yesterday".into()
    } else if d < 14 * 86400 {
        format!("{} days ago", d / 86400)
    } else {
        let days = (secs / 86400) as i64;
        let (y, m, dd) = civil(days);
        format!("{y}-{m:02}-{dd:02}")
    }
}

fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Today's date as YYYY-MM-DD.
pub fn today() -> String {
    let (y, m, d) = civil((now() / 86400) as i64);
    format!("{y}-{m:02}-{d:02}")
}

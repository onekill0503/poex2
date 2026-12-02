use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(default)]
pub struct Config {
    pub league: String,
    pub price_check_hotkey: String,
    pub advanced_hotkey: String,
    pub regex_hotkey: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            league: "Standard".into(),
            price_check_hotkey: "ctrl+d".into(),
            advanced_hotkey: "ctrl+alt+d".into(),
            regex_hotkey: "ctrl+shift+r".into(),
        }
    }
}

fn candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        v.push(dir.join("config.toml"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        v.push(PathBuf::from(appdata).join("poex2").join("config.toml"));
    }
    v
}

/// First existing config.toml wins; missing or invalid file falls back to defaults.
pub fn load() -> Config {
    for path in candidates() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            match toml::from_str(&text) {
                Ok(cfg) => return cfg,
                Err(e) => eprintln!("poex2: bad {}: {e}", path.display()),
            }
        }
    }
    Config::default()
}

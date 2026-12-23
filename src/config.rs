use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Empty until chosen; the first run picks the current challenge league.
    pub league: String,
    pub price_check_hotkey: String,
    pub advanced_hotkey: String,
    pub regex_hotkey: String,
    pub screen_check_hotkey: String,
    pub waystone_hotkey: String,
    pub app_hotkey: String,
    pub timer_hotkey: String,
    /// PoEx2 Price Service base URL.
    pub price_service_url: String,
    /// Contact sent in the User-Agent so server operators can reach the maintainer.
    pub contact: String,
    /// The "keeps running in the tray" note was shown once.
    pub tray_hint_shown: bool,
    /// Waystone checker ratings that differ from the built-in ones.
    pub waystone_rules: crate::waystone::Rules,
    /// Look for a new release at start and every 6 hours.
    pub check_updates: bool,
    /// Windows: Ctrl + mouse wheel sends one Ctrl + click per tick.
    pub scroll_click: bool,
    /// Price check: how far below the item's roll a mod's minimum starts, in percent; 0 = exact.
    pub price_tolerance: u8,
    /// A release whose banner was dismissed.
    pub skipped_version: String,
    pub chat_commands: Vec<ChatCommand>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
pub struct ChatCommand {
    /// Empty: not bound yet.
    pub hotkey: String,
    /// Starting with "@last " replies to the last whisper.
    pub text: String,
    /// Press Enter after pasting; otherwise the text is left in the chat box.
    pub send: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            league: String::new(),
            price_check_hotkey: "ctrl+d".into(),
            advanced_hotkey: "ctrl+alt+d".into(),
            regex_hotkey: "ctrl+shift+r".into(),
            screen_check_hotkey: "ctrl+shift+d".into(),
            waystone_hotkey: "ctrl+alt+w".into(),
            app_hotkey: "shift+space".into(),
            timer_hotkey: "ctrl+alt+t".into(),
            price_service_url: "https://poex-svc.alwaysbedream.dev".into(),
            contact: "https://github.com/onekill0503/poex2".into(),
            tray_hint_shown: false,
            waystone_rules: Default::default(),
            check_updates: true,
            scroll_click: true,
            price_tolerance: 10,
            skipped_version: String::new(),
            chat_commands: vec![ChatCommand { hotkey: "f5".into(), text: "/hideout".into(), send: true }],
        }
    }
}

/// The current challenge league: first softcore, non-SSF league other than Standard.
pub fn default_league(leagues: &[poex2_types::LeagueInfo]) -> Option<String> {
    leagues
        .iter()
        .map(|l| l.name.as_str())
        .find(|n| !n.eq_ignore_ascii_case("standard") && !n.eq_ignore_ascii_case("hardcore") && !n.starts_with("HC ") && !n.contains("SSF"))
        .map(String::from)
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
    // Never inside the .app bundle: writing there breaks its signature.
    if cfg!(target_os = "macos")
        && let Some(home) = std::env::var_os("HOME")
    {
        v.push(PathBuf::from(home).join("Library/Application Support/poex2/config.toml"));
    }
    v
}

/// Where `save` writes: the file `load` would read, else `%APPDATA%\poex2\config.toml`
/// (`~/Library/Application Support/poex2` on macOS), else beside the executable.
pub fn path() -> Option<PathBuf> {
    let c = candidates();
    c.iter().find(|p| p.is_file()).or(c.last()).cloned()
}

/// Per-user cache: `%LOCALAPPDATA%\poex2\cache` on Windows, `~/Library/Caches/poex2` on macOS,
/// `$XDG_CACHE_HOME/poex2` (or `~/.cache/poex2`) elsewhere.
pub fn cache_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        var("LOCALAPPDATA").or_else(|| var("USERPROFILE").map(|p| p.join("AppData").join("Local"))).map(|p| p.join("poex2").join("cache"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library").join("Caches").join("poex2"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache"))).map(|p| p.join("poex2"))
    }
}

pub fn save(cfg: &Config) -> Result<PathBuf, String> {
    let path = path().ok_or("no place to save config.toml")?;
    let text = toml::to_string(cfg).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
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

#[cfg(test)]
mod tests {
    #[test]
    fn picks_challenge_league() {
        let l = |n: &str| poex2_types::LeagueInfo { name: n.into(), tracked: false, fetched_at: None, checked_at: None };
        let list = [l("HC Dawn"), l("Standard"), l("SSF Dawn"), l("Dawn"), l("Hardcore")];
        assert_eq!(super::default_league(&list).as_deref(), Some("Dawn"));
        assert_eq!(super::default_league(&[l("Standard"), l("Hardcore")]), None);
    }

    #[test]
    fn round_trips() {
        let mut c = super::Config { league: "Dawn".into(), ..Default::default() };
        c.waystone_rules.insert("monsters_are_armoured".into(), crate::waystone::Severity::Good);
        c.chat_commands.push(super::ChatCommand { hotkey: String::new(), text: "@last ty".into(), send: false });
        let back: super::Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert!(back == c);
    }

    #[test]
    fn old_config_gets_defaults() {
        let c: super::Config = toml::from_str("league = \"Dawn\"\nprice_check_hotkey = \"ctrl+d\"\n").unwrap();
        assert!(c.check_updates);
        assert_eq!(c.chat_commands, super::Config::default().chat_commands);
    }
}

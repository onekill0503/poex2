use crate::{Category, Mode, Selection, Threshold};
use serde::{Deserialize, Serialize};
use std::{
    fmt, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A saved search configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub category: Category,
    pub selections: Vec<Selection>,
    pub thresholds: Vec<Threshold>,
    pub mode: Mode,
    /// Seconds since the Unix epoch.
    pub created_at: u64,
}

impl Preset {
    pub fn new(
        name: impl Into<String>,
        category: Category,
        selections: Vec<Selection>,
        thresholds: Vec<Threshold>,
        mode: Mode,
    ) -> Self {
        let created_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self {
            name: name.into(),
            category,
            selections,
            thresholds,
            mode,
            created_at,
        }
    }

    /// Generate the search string for this preset.
    pub fn generate(&self, list: &crate::ModList) -> crate::Output {
        crate::generate(list, &self.selections, &self.thresholds, self.mode)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PresetError {
    /// A preset with this name already exists in the category.
    Duplicate,
    NotFound,
}

impl fmt::Display for PresetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PresetError::Duplicate => "a preset with this name already exists",
            PresetError::NotFound => "preset not found",
        })
    }
}

impl std::error::Error for PresetError {}

/// The stored preset collection. Names are unique per category.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presets {
    presets: Vec<Preset>,
}

impl Presets {
    /// Read presets from `path`. A missing file yields an empty collection.
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(s) => {
                serde_json::from_str(&s).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Write atomically: temp file in the same directory, then rename.
    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
        let path = path.as_ref();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    pub fn add(&mut self, preset: Preset) -> Result<(), PresetError> {
        if self.get(preset.category, &preset.name).is_some() {
            return Err(PresetError::Duplicate);
        }
        self.presets.push(preset);
        Ok(())
    }

    pub fn get(&self, category: Category, name: &str) -> Option<&Preset> {
        self.presets
            .iter()
            .find(|p| p.category == category && p.name == name)
    }

    pub fn rename(&mut self, category: Category, old: &str, new: &str) -> Result<(), PresetError> {
        if old != new && self.get(category, new).is_some() {
            return Err(PresetError::Duplicate);
        }
        let p = self
            .presets
            .iter_mut()
            .find(|p| p.category == category && p.name == old)
            .ok_or(PresetError::NotFound)?;
        p.name = new.to_string();
        Ok(())
    }

    pub fn delete(&mut self, category: Category, name: &str) -> Result<Preset, PresetError> {
        let i = self
            .presets
            .iter()
            .position(|p| p.category == category && p.name == name)
            .ok_or(PresetError::NotFound)?;
        Ok(self.presets.remove(i))
    }

    /// Presets of one category in insertion order.
    pub fn list(&self, category: Category) -> Vec<&Preset> {
        self.presets
            .iter()
            .filter(|p| p.category == category)
            .collect()
    }
}

/// `%APPDATA%\poex2\regex_presets.json` on Windows,
/// `~/Library/Application Support/poex2/regex_presets.json` on macOS,
/// `$XDG_CONFIG_HOME` or `~/.config` + `poex2/regex_presets.json` elsewhere.
pub fn default_path() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library").join("Application Support")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))?
    };
    Some(base.join("poex2").join("regex_presets.json"))
}

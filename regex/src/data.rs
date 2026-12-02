use serde::{Deserialize, Serialize};
use std::{io, path::Path};

/// Item category a search string is generated for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Waystone,
    Vendor,
    Tablet,
    Relic,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Waystone,
        Category::Vendor,
        Category::Tablet,
        Category::Relic,
    ];

    /// File stem used under the data directory.
    pub fn file_stem(self) -> &'static str {
        match self {
            Category::Waystone => "waystone",
            Category::Vendor => "vendor",
            Category::Tablet => "tablet",
            Category::Relic => "relic",
        }
    }

    fn builtin_json(self) -> &'static str {
        match self {
            Category::Waystone => include_str!("../data/waystone.json"),
            Category::Vendor => include_str!("../data/vendor.json"),
            Category::Tablet => include_str!("../data/tablet.json"),
            Category::Relic => include_str!("../data/relic.json"),
        }
    }
}

/// Whether an entry is an explicit modifier or an item property line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Mod,
    Property,
}

/// One searchable line. `text` is the in-game template with `#` for each number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mod {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub dangerous: bool,
    #[serde(default)]
    pub kind: Kind,
    /// The first number may be shown with decimals.
    #[serde(default)]
    pub decimal: bool,
}

/// The mod list of one category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModList {
    pub category: Category,
    pub mods: Vec<Mod>,
}

impl ModList {
    /// The list shipped with the crate.
    pub fn builtin(category: Category) -> Self {
        serde_json::from_str(category.builtin_json()).expect("bundled data is valid")
    }

    /// Load a list from a JSON file (same format as `data/*.json`).
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let s = std::fs::read_to_string(path)?;
        serde_json::from_str(&s).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn get(&self, id: &str) -> Option<&Mod> {
        self.mods.iter().find(|m| m.id == id)
    }
}

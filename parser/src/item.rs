use crate::data::{Item, StatId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
}

/// Where a modifier comes from. Maps to the key used in trade stat IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModKind {
    Explicit,
    Implicit,
    Enchant,
    Rune,
    AddedRune,
    Crafted,
    Fractured,
    Desecrated,
    /// Unrevealed desecrated modifier; has no stats.
    Veiled,
    Scourge,
    Sanctum,
    Skill,
}

impl ModKind {
    pub fn trade_key(self) -> &'static str {
        match self {
            ModKind::Explicit => "explicit",
            ModKind::Implicit => "implicit",
            ModKind::Enchant => "enchant",
            ModKind::Rune | ModKind::AddedRune => "rune",
            ModKind::Crafted => "crafted",
            ModKind::Fractured => "fractured",
            ModKind::Desecrated | ModKind::Veiled => "desecrated",
            ModKind::Scourge => "scourge",
            ModKind::Sanctum => "sanctum",
            ModKind::Skill => "skill",
        }
    }

    /// Kinds that count as a normal explicit modifier on the trade site.
    pub fn is_explicit_like(self) -> bool {
        matches!(
            self,
            ModKind::Explicit
                | ModKind::Crafted
                | ModKind::Fractured
                | ModKind::Desecrated
                | ModKind::Veiled
                | ModKind::Sanctum
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affix {
    Prefix,
    Suffix,
    /// Corruption enhancement.
    Corrupted,
    /// Vaal unique modifier.
    Mutated,
}

/// Numeric values of a stat line. `value`, `min` and `max` average the values when a line
/// has two (damage ranges) or four numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Roll {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    /// Every value in the line, in order, with sign adjusted for "reduced"/"less" forms.
    pub values: Vec<f64>,
    pub dp: bool,
    pub unscalable: bool,
    /// The rolled value was outside the range printed by the advanced text.
    pub legacy: bool,
    /// Matcher value for option stats such as "Allocates X".
    pub option: Option<f64>,
}

/// A stat line resolved to an entry of the stats data.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchedStat {
    pub stat: StatId,
    /// Index into the stat's `matchers`.
    pub matcher: usize,
    pub roll: Option<Roll>,
    /// Source text with the unscalable marker removed; multi-line stats are joined by `\n`.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mod {
    pub kind: ModKind,
    pub affix: Option<Affix>,
    pub name: Option<String>,
    pub tier: Option<u32>,
    pub rank: Option<u32>,
    pub tags: Vec<String>,
    /// "% Increased" scaling shown on the advanced header, if any.
    pub roll_incr: Option<f64>,
    pub stats: Vec<MatchedStat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UnknownLine {
    pub kind: ModKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Requirements {
    pub level: u32,
    pub str: u32,
    pub dex: u32,
    pub int: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackSize {
    pub value: u32,
    pub max: u32,
}

/// Defence and weapon properties. Damage values are `(min, max)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    pub block_chance: Option<u32>,
    pub spirit: Option<u32>,
    pub physical_damage: Option<(f64, f64)>,
    /// Sum of fire, cold and lightning.
    pub elemental_damage: Option<(f64, f64)>,
    pub chaos_damage: Option<(f64, f64)>,
    pub crit_chance: Option<f64>,
    pub attack_speed: Option<f64>,
    pub reload_time: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedItem {
    /// Text after `Item Class: `, when present.
    pub item_class: Option<String>,
    pub rarity: Rarity,
    /// Item name as printed; for normal items and currency this is the base type.
    pub name: String,
    /// Base type as printed on the second name line (rare, unique).
    pub base_line: Option<String>,
    /// Matched record: the unique, the base type (magic, rare, normal), the currency or the gem.
    pub info: Option<Item>,
    /// Base type record when it differs from `info` (unique, magic and rare items).
    pub base: Option<Item>,
    pub item_level: Option<u32>,
    pub quality: Option<i32>,
    pub gem_level: Option<u32>,
    pub stack_size: Option<StackSize>,
    pub requirements: Option<Requirements>,
    /// Number of rune sockets.
    pub sockets: Option<u32>,
    pub properties: Properties,
    pub note: Option<String>,
    pub mods: Vec<Mod>,
    pub unknown: Vec<UnknownLine>,
    pub corrupted: bool,
    pub unidentified: bool,
    pub unidentified_tier: Option<u32>,
    pub mirrored: bool,
    pub sanctified: bool,
    pub fractured: bool,
    pub unmodifiable: bool,
    /// The text used the advanced (Ctrl+Alt+C) format.
    pub advanced: bool,
}

impl ParsedItem {
    /// Category from the data (e.g. "Bow", "Currency"), taken from the base type for uniques.
    pub fn category(&self) -> Option<&str> {
        self.base
            .as_ref()
            .or(self.info.as_ref())
            .and_then(|i| i.category.as_deref())
    }

    pub fn mods_of(&self, kind: ModKind) -> impl Iterator<Item = &Mod> {
        self.mods.iter().filter(move |m| m.kind == kind)
    }
}

//! Price-check panel UI. Takes a parsed item plus price / listing state; knows nothing about
//! where either comes from.
use crate::theme::{
    ACCENT, AMBER, BRONZE, Btn, FAINT, GREEN, LINE, LINE_HI, MUTED, RED, SURFACE, TEXT, UNIQUE, WELL, ago, amount, bold,
    button, caps, T_CAPTION, cinzel_b, currency, gradient, icon_tex, num, ornament_rule, plated, plated_in, row_hover, semi,
    socket, spark, status, subheading, tag, txt, value_chip, wash,
};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Id, Layout, Margin, Rect, RichText, Sense, Shape, Stroke, UiBuilder,
    collapsing_header::CollapsingState, pos2, vec2,
};
use poex2_net::{Query, StatQuery};
use poex2_parser::{Data, ModKind, Ns, ParsedItem, Properties, Rarity, StatId};
use crate::flip;
use crate::market::{compact, shown_price};
use poex2_types::{ExchangeSnapshot, Kind, PriceEntry, PriceSnapshot};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub const ABOUT: &str =
    "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";
const STALE_SECS: u64 = 3 * 3600;

/// Latest price-client state for the stale decision: (upstream checked at, last fetch failed).
static UPSTREAM: Mutex<(Option<u64>, bool)> = Mutex::new((None, false));

pub(crate) fn set_upstream(st: &poex2_net::Status) {
    *UPSTREAM.lock().unwrap_or_else(|e| e.into_inner()) = (st.upstream_checked_at, st.error.is_some());
}

/// How fresh a snapshot is. `fetched_at` is when prices last changed, `checked_at` when the
/// service last confirmed them (falls back to `fetched_at` when the service does not say).
#[derive(Clone, Copy)]
pub(crate) struct Freshness {
    pub changed_age: u64,
    pub checked_age: u64,
    pub stale: bool,
}

pub(crate) fn freshness_at(now: u64, fetched_at: u64, checked_at: Option<u64>, failed: bool) -> Freshness {
    let checked_age = now.saturating_sub(checked_at.unwrap_or(fetched_at));
    Freshness { changed_age: now.saturating_sub(fetched_at), checked_age, stale: failed || checked_age > STALE_SECS }
}

pub(crate) fn freshness(snap: &PriceSnapshot) -> Freshness {
    let (checked, failed) = *UPSTREAM.lock().unwrap_or_else(|e| e.into_inner());
    freshness_at(now(), snap.fetched_at, checked, failed)
}

pub use poex2_net::{ListedItem, ListedMod, ListedProperty, Listing};

pub enum Search {
    Idle,
    Searching,
    Done { total: u32, rows: Vec<Listing>, id: String },
    RateLimited(u32),
    Failed(String),
}

#[derive(PartialEq, Clone, Copy)]
pub enum Tri {
    Any,
    Yes,
    No,
}

/// Which trade stat kind(s) a filter row searches. `Any` means the explicit id or the row's own kind.
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum MatchAs {
    Kind(ModKind),
    Any,
}

pub struct StatFilter {
    pub enabled: bool,
    pub text: String,
    pub kind: ModKind,
    /// How the trade query should match this mod; one of `options`.
    pub match_as: MatchAs,
    pub options: Vec<MatchAs>,
    /// Tier and roll ranges, e.g. "T1 · range 26–39".
    pub info: String,
    pub min: String,
    pub max: String,
    /// `None` for an item property row.
    stat: Option<StatId>,
    /// Option value for stats like "Allocates X"; searched as `id|option`.
    option: Option<f64>,
    /// Identical option lines merged into this row, e.g. 2 for two "Legacy of Topaz".
    dupes: u32,
    has_roll: bool,
    show_max: bool,
    /// The roll can vary between copies (always true for rares; for uniques see `PanelState::new`).
    pub scalable: bool,
    /// Muted caption under the row, e.g. "T1 · 26–39 · 92%".
    caption: String,
    /// Where the roll sits in its range, 0..=1, when the range is known.
    quality: Option<f32>,
    /// A trade-site pseudo total; `stat` is the pseudo stat.
    pseudo: bool,
    /// Index of the multi-stat (hybrid) mod this line belongs to; its lines toggle together.
    hybrid: Option<usize>,
    /// Hybrid mod name and tier, e.g. `"Fortified" T3`.
    hybrid_label: String,
    /// Pseudo filters this line adds into.
    feeds: Vec<usize>,
    /// An item property (DPS, armour, ...) searched through `equipment_filters`.
    prop: Option<Prop>,
    /// Has a trade stat to search (false rows make the search fail when on).
    tradable: bool,
    /// Mod tier from the advanced copy; 1 is the best.
    tier: Option<u32>,
}

impl StatFilter {
    /// Differs between copies of a unique: a roll or an option such as "Legacy of X".
    fn variable(&self) -> bool {
        self.scalable || self.option.is_some()
    }
}

/// An optional minimum filter: (on, value).
type Minimum = (bool, String);

pub struct PanelState {
    pub raw: String,
    pub item: Result<ParsedItem, String>,
    pub filters: Vec<StatFilter>,
    ilvl_on: bool,
    ilvl_min: String,
    pub corrupted: Tri,
    pub search: Search,
    /// Magic and rare items: search the exact base instead of the category.
    by_base: bool,
    /// Listing row whose details are shown regardless of hover (screenshots).
    pub pinned_listing: Option<usize>,
    /// Unique picked from an unidentified item's candidates; searched by name.
    guess: Option<String>,
    lookup: Lookup,
    /// Each filter's initial (enabled, min, max, match), restored by reset.
    defaults: Vec<(bool, String, String, MatchAs)>,
    /// Which filters the craft-base check turns on; `None` when the item is no craft base.
    base_on: Option<Vec<bool>>,
    /// Pricing the item as a craft base: exact base, rarity and item level, best mods only.
    base_mode: bool,
    /// Quality and rune socket minimums, shown when the item has them.
    quality: Option<Minimum>,
    sockets: Option<Minimum>,
    /// The item against what the user saved as equipped in the slots it fits.
    pub(crate) versus: Vec<crate::compare::Versus>,
    fits: &'static [crate::compare::Slot],
    /// Slot this item was just saved to.
    equipped: Option<crate::compare::Slot>,
    /// The compare card beside the price card is open.
    pub(crate) compare_open: bool,
}

/// What the popup shows from the snapshots, built once per snapshot pair rather than per frame.
#[derive(Default)]
struct Lookup {
    key: (usize, u64, usize, u64),
    /// The item against the base currencies, from the exchange digest.
    rates: Vec<flip::Row>,
    hour: u64,
    /// Unidentified uniques: priced uniques on the same base, dearest first.
    guesses: Vec<Guess>,
}

struct Guess {
    name: String,
    price: (f64, &'static str),
    listings: Option<u32>,
}

fn unidentified_unique(it: &ParsedItem) -> bool {
    it.rarity == Rarity::Unique && it.unidentified
}

/// The base type of an unidentified unique (its only name line).
fn base_name(it: &ParsedItem) -> String {
    it.info.as_ref().map_or_else(|| it.name.clone(), |i| i.name.to_string())
}

/// Priced uniques whose base is `base` (any case), dearest first.
fn guesses(snap: &PriceSnapshot, base: &str) -> Vec<Guess> {
    let mut v: Vec<&PriceEntry> =
        snap.entries.iter().filter(|e| e.kind == Kind::Unique && e.base_type.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(base))).collect();
    v.sort_by(|a, b| b.value_divine.total_cmp(&a.value_divine));
    v.into_iter().map(|e| Guess { name: e.name.clone(), price: shown_price(snap, e), listings: e.listings }).collect()
}

/// `n` items at the reference mid (exalted) and at the exchange's hourly low and high (in its pay currency).
fn stack_total(n: u32, mid: Option<f64>, rate: Option<&flip::Row>) -> (Option<f64>, Option<(f64, f64)>) {
    let n = f64::from(n);
    (mid.map(|m| m * n), rate.map(|r| (r.buy * n, r.sell * n)))
}

fn fmt(v: f64, dp: bool) -> String {
    if dp { format!("{v:.1}") } else { format!("{}", v.round()) }
}

impl PanelState {
    pub fn from_text(raw: String, data: &Data) -> Self {
        let item = poex2_parser::parse(&raw, data).map_err(|e| e.to_string());
        Self::new(raw, item, Some(data))
    }

    pub fn error(raw: String, msg: String) -> Self {
        Self::new(raw, Err(msg), None)
    }

    fn new(raw: String, item: Result<ParsedItem, String>, data: Option<&Data>) -> Self {
        let mut filters: Vec<StatFilter> = Vec::new();
        let mut ilvl_min = String::new();
        if let Ok(it) = &item {
            ilvl_min = it.item_level.map(|l| l.to_string()).unwrap_or_default();
            for (mi, m) in it.mods.iter().enumerate() {
                let hybrid = (it.advanced && m.stats.len() > 1).then_some(mi);
                let hybrid_label = [m.name.as_ref().map(|n| format!("\"{n}\"")), m.tier.map(|t| format!("T{t}"))].into_iter().flatten().collect::<Vec<_>>().join(" ");
                for s in &m.stats {
                    let unique = it.rarity == Rarity::Unique;
                    let scalable = match &s.roll {
                        Some(r) if unique => !r.unscalable && r.option.is_none() && (!it.advanced || r.min != r.max),
                        Some(_) => true,
                        None => false,
                    };
                    let quality = s
                        .roll
                        .as_ref()
                        .filter(|r| scalable && r.max != r.min && r.option.is_none())
                        .map(|r| ((r.value - r.min) / (r.max - r.min)).clamp(0.0, 1.0) as f32);
                    let (min, has_roll) = match &s.roll {
                        // Uniques: the roll itself is the point.
                        Some(r) if unique => (if scalable { fmt(r.value, r.dp) } else { String::new() }, scalable),
                        Some(r) => (loosen(r.value, r.dp), true),
                        None => (String::new(), false),
                    };
                    let mut options = vec![MatchAs::Kind(m.kind)];
                    let explicit = data.is_some_and(|d| !d.stat(s.stat).trade_ids(ModKind::Explicit).is_empty());
                    if m.kind != ModKind::Explicit && explicit {
                        options.push(MatchAs::Kind(ModKind::Explicit));
                        if matches!(m.kind, ModKind::Fractured | ModKind::Desecrated | ModKind::Crafted) {
                            options.push(MatchAs::Any);
                        }
                    }
                    let ranges = roll_ranges(&s.text);
                    let mut info = Vec::new();
                    let mut caption = Vec::new();
                    if let Some(t) = m.tier {
                        info.push(format!("T{t}"));
                        caption.push(format!("T{t}"));
                    }
                    if !ranges.is_empty() {
                        info.push(format!("range {ranges}"));
                        caption.push(ranges);
                    }
                    if let Some(q) = quality {
                        caption.push(format!("{:.0}%", q * 100.0));
                    }
                    // Matcher values of non-option stats ("Always Poison on Hit" = 100) are not trade options.
                    let option = s.roll.as_ref().and_then(|r| r.option).filter(|_| data.is_some_and(|d| d.stat(s.stat).option));
                    let text = strip_ranges(&s.text.replace('\n', " / "));
                    if let Some(f) = filters.iter_mut().find(|f| option.is_some() && f.option == option && f.stat == Some(s.stat) && f.kind == m.kind) {
                        f.dupes += 1;
                        f.text = format!("{text} \u{d7}{}", f.dupes);
                        continue;
                    }
                    filters.push(StatFilter {
                        // Unique option stats (Legacy of X, Allocates X) define the variant.
                        enabled: m.kind.is_explicit_like() && (it.rarity != Rarity::Unique || scalable || option.is_some()),
                        scalable,
                        caption: caption.join(" \u{b7} "),
                        quality,
                        text,
                        kind: m.kind,
                        match_as: MatchAs::Kind(m.kind),
                        options,
                        info: info.join(" \u{b7} "),
                        min,
                        max: String::new(),
                        stat: Some(s.stat),
                        option,
                        dupes: 1,
                        has_roll,
                        show_max: false,
                        pseudo: false,
                        hybrid,
                        hybrid_label: hybrid_label.clone(),
                        feeds: Vec::new(),
                        prop: None,
                        tradable: data.is_some_and(|d| !d.stat(s.stat).trade_ids(m.kind).is_empty()),
                        tier: m.tier,
                    });
                }
            }
            if matches!(it.rarity, Rarity::Magic | Rarity::Rare)
                && let Some(d) = data
            {
                for (stat, v) in pseudo_totals(it, d) {
                    let sign = if v >= 0.0 { "+" } else { "" };
                    filters.push(StatFilter {
                        enabled: false,
                        text: d.stat(stat).ref_name.replacen("+#", "#", 1).replacen(
                            '#',
                            &format!("{sign}{v}"),
                            1,
                        ),
                        kind: ModKind::Explicit,
                        match_as: MatchAs::Kind(ModKind::Explicit),
                        options: vec![MatchAs::Kind(ModKind::Explicit)],
                        info: String::new(),
                        min: loosen(v, false),
                        max: String::new(),
                        stat: Some(stat),
                        option: None,
                        dupes: 1,
                        has_roll: true,
                        show_max: false,
                        scalable: true,
                        caption: String::new(),
                        quality: None,
                        pseudo: true,
                        hybrid: None,
                        hybrid_label: String::new(),
                        feeds: Vec::new(),
                        prop: None,
                        tradable: true,
                        tier: None,
                    });
                }
                link_pseudo(&mut filters, d);
            }
            let props = props(it);
            // As EE2's removeUsedStats: the weapon's local damage, speed and crit lines are in its DPS.
            if it.rarity == Rarity::Unique
                && props.iter().any(|p| p.prop.weapon())
                && let Some(d) = data
            {
                for f in &mut filters {
                    if f.stat.and_then(|s| d.stat(s).id.as_deref()).is_some_and(|i| WEAPON_LOCAL.contains(&i)) {
                        f.enabled = false;
                    }
                }
            }
            filters.extend(props.into_iter().map(|p| StatFilter {
                enabled: p.on,
                text: format!("{}: {}{}", p.prop.label(), if p.prop.dp() { format!("{:.2}", p.value) } else { fmt(p.value, false) }, if p.prop.percent() { "%" } else { "" }),
                kind: ModKind::Explicit,
                match_as: MatchAs::Kind(ModKind::Explicit),
                options: vec![MatchAs::Kind(ModKind::Explicit)],
                info: String::new(),
                min: loosen(p.value, p.prop.dp()),
                max: String::new(),
                stat: None,
                option: None,
                dupes: 1,
                has_roll: true,
                show_max: false,
                scalable: true,
                caption: if p.q20 { "at 20% quality".into() } else { String::new() },
                quality: None,
                pseudo: false,
                hybrid: None,
                hybrid_label: String::new(),
                feeds: Vec::new(),
                prop: Some(p.prop),
                tradable: true,
                tier: None,
            }));
            if matches!(it.rarity, Rarity::Magic | Rarity::Rare)
                && let Some(d) = data
            {
                rare_defaults(&mut filters, d);
            }
        }
        // As EE2: an uncorrupted item is priced against uncorrupted ones.
        let corrupted = match &item {
            Ok(it) if !it.corrupted && !it.unmodifiable => Tri::No,
            _ => Tri::Any,
        };
        let versus = match (&item, data) {
            (Ok(it), Some(d)) => crate::compare::against(it, d, crate::compare::get),
            _ => Vec::new(),
        };
        let fits = item.as_ref().map_or(&[][..], crate::compare::slots);
        Self {
            raw,
            item,
            ilvl_on: false,
            ilvl_min,
            corrupted,
            search: Search::Idle,
            by_base: false,
            pinned_listing: None,
            guess: None,
            lookup: Lookup::default(),
            defaults: filters.iter().map(|f| (f.enabled, f.min.clone(), f.max.clone(), f.match_as)).collect(),
            base_on: None,
            base_mode: false,
            quality: None,
            sockets: None,
            versus,
            fits,
            equipped: None,
            compare_open: false,
            filters,
        }
        .with_base_check()
    }

    /// EE2's base item preset for normal and magic gear; normal items open with it.
    fn with_base_check(mut self) -> Self {
        let Ok(it) = &self.item else { return self };
        (self.quality, self.sockets) = quality_sockets(it);
        let base = matches!(it.rarity, Rarity::Normal | Rarity::Magic)
            && !it.unidentified
            && !it.corrupted
            && !it.unmodifiable
            && it.item_level.is_some()
            && it.category().and_then(trade_category).is_some();
        if base {
            self.base_on = Some(self.filters.iter().map(base_default).collect());
            if it.rarity == Rarity::Normal {
                self.set_mode(true);
            }
        }
        self
    }

    /// Switches between the mod check and the craft-base check, each with its own defaults.
    fn set_mode(&mut self, base: bool) {
        self.base_mode = base && self.base_on.is_some();
        self.reset();
    }

    /// The default on/off of each row in the current mode; rows off by default are folded away.
    fn default_on(&self, i: usize) -> bool {
        match &self.base_on {
            Some(b) if self.base_mode => b[i],
            _ => self.defaults[i].0,
        }
    }
}

/// EE2's exact filters: explicit tier 1 and 2 mods and the base's own lines (implicits, runes,
/// enchants); crafted, desecrated, pseudo and property rows off.
fn base_default(f: &StatFilter) -> bool {
    f.tradable
        && !f.pseudo
        && f.prop.is_none()
        && match f.kind {
            ModKind::Explicit => f.tier.is_some_and(|t| t <= 2),
            ModKind::Crafted | ModKind::Desecrated | ModKind::Fractured => false,
            _ => true,
        }
}

/// EE2's quality and socket filters for gear: quality on past 20% (not for rares, whose craft is
/// mostly done), sockets on past the base's own count or when corrupted.
fn quality_sockets(it: &ParsedItem) -> (Option<Minimum>, Option<Minimum>) {
    let gear = it.category().and_then(trade_category).is_some_and(|c| c.starts_with("armour") || c.starts_with("weapon"));
    let quality = it.quality.filter(|q| *q > 0).map(|q| (q > 20 && it.rarity != Rarity::Rare, q.to_string()));
    let normal = if matches!(it.category(), Some("Body Armour" | "Two Hand Axe" | "Two Hand Mace" | "Two Hand Sword" | "Crossbow" | "Bow" | "Warstaff" | "Staff" | "Talisman" | "TrapTool")) { 2 } else { 1 };
    let sockets = it.sockets.filter(|n| gear && *n > 0).map(|n| (n > normal || it.corrupted, n.to_string()));
    (quality, sockets)
}

/// Item level past which a base gains nothing (EE2's maxUsefulItemLevel).
fn useful_ilvl(it: &ParsedItem) -> u32 {
    let cap = if matches!(it.category(), Some("Wand" | "Staff")) { 81 } else { 82 };
    it.item_level.unwrap_or(0).min(cap)
}

static TOLERANCE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(10);

/// Percent the filled-in minimums sit below the item's roll (Settings); 0 keeps the exact value.
pub(crate) fn set_tolerance(pct: u8) {
    TOLERANCE.store(pct.min(100), std::sync::atomic::Ordering::Relaxed);
}

fn loosen(v: f64, dp: bool) -> String {
    loosen_by(v, dp, TOLERANCE.load(std::sync::atomic::Ordering::Relaxed))
}

/// The roll less `pct` percent, rounded down (EE2 defaults to 10).
fn loosen_by(v: f64, dp: bool, pct: u8) -> String {
    let s = if dp { 10.0 } else { 1.0 };
    fmt(((v - v.abs() * f64::from(pct) / 100.0) * s + 1e-9).floor() / s, dp)
}

/// An item property searched through trade2's `equipment_filters` (EE2's item-property.ts).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Prop {
    Dps,
    Pdps,
    Edps,
    Aps,
    Crit,
    Spirit,
    Armour,
    Evasion,
    EnergyShield,
    Block,
}

impl Prop {
    /// The `equipment_filters` key.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Prop::Dps => "dps",
            Prop::Pdps => "pdps",
            Prop::Edps => "edps",
            Prop::Aps => "aps",
            Prop::Crit => "crit",
            Prop::Spirit => "spirit",
            Prop::Armour => "ar",
            Prop::Evasion => "ev",
            Prop::EnergyShield => "es",
            Prop::Block => "block",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Prop::Dps => "Total DPS",
            Prop::Pdps => "Physical DPS",
            Prop::Edps => "Elemental DPS",
            Prop::Aps => "Attacks per Second",
            Prop::Crit => "Critical Hit Chance",
            Prop::Spirit => "Spirit",
            Prop::Armour => "Armour",
            Prop::Evasion => "Evasion Rating",
            Prop::EnergyShield => "Energy Shield",
            Prop::Block => "Block chance",
        }
    }

    fn dp(self) -> bool {
        matches!(self, Prop::Aps | Prop::Crit)
    }

    fn percent(self) -> bool {
        matches!(self, Prop::Crit | Prop::Block)
    }

    fn weapon(self) -> bool {
        matches!(self, Prop::Dps | Prop::Pdps | Prop::Edps | Prop::Aps | Prop::Crit | Prop::Spirit)
    }
}

pub(crate) struct PropRoll {
    pub prop: Prop,
    pub value: f64,
    pub on: bool,
    /// The value was scaled up to 20% quality.
    pub q20: bool,
}

/// Weapon local stats EE2 folds into the DPS properties (its WEAPON_STATS).
const WEAPON_LOCAL: [&str; 8] = [
    "local_minimum_added_physical_damage",
    "local_physical_damage_+%",
    "local_attack_speed_+%",
    "local_critical_strike_chance",
    "local_minimum_added_fire_damage",
    "local_minimum_added_cold_damage",
    "local_minimum_added_lightning_damage",
    "local_spirit_+%",
];

/// Categories whose physical DPS is on by default when it is most of the damage (EE2's isPdpsImportant).
const PDPS_CATEGORIES: [&str; 12] = [
    "One Hand Axe", "Two Hand Axe", "One Hand Sword", "Two Hand Sword", "One Hand Mace", "Two Hand Mace", "Bow", "Warstaff", "Crossbow", "Spear", "Flail", "TrapTool",
];

/// Property filters with EE2's values and defaults. Physical damage and defences are scaled to
/// 20% quality on items that can still be modified (EE2's propAt20Quality); chaos is not in DPS.
pub(crate) fn props(it: &ParsedItem) -> Vec<PropRoll> {
    let Some(cat) = it.category() else { return Vec::new() };
    let Some(trade) = trade_category(cat) else { return Vec::new() };
    let p = &it.properties;
    let q = f64::from(it.quality.unwrap_or(0));
    let raise = !it.corrupted && !it.mirrored && !it.sanctified && !it.unmodifiable && q < 20.0;
    let q20 = |v: f64| if raise { v * 1.2 / (1.0 + q / 100.0) } else { v };
    let mut out = Vec::new();
    let mut push = |prop, value: f64, on, q20| out.push(PropRoll { prop, value, on, q20 });
    if trade.starts_with("weapon.") {
        let aps = p.attack_speed.unwrap_or(0.0);
        let avg = |d: Option<(f64, f64)>| d.map(|(lo, hi)| (lo + hi) / 2.0);
        let pdps = avg(p.physical_damage).map(|v| q20(v) * aps);
        let edps = avg(p.elemental_damage).map(|v| v * aps);
        let dps = pdps.unwrap_or(0.0) + edps.unwrap_or(0.0);
        let scaled = raise && pdps.is_some();
        // As EE2: total DPS only when there is elemental damage; phys alone is the pDPS row.
        if edps.is_some() {
            push(Prop::Dps, dps, true, scaled);
        }
        if let Some(v) = pdps {
            push(Prop::Pdps, v, PDPS_CATEGORIES.contains(&cat) && v / dps >= 0.67, scaled);
        }
        if let Some(e) = edps {
            push(Prop::Edps, e, e / dps >= 0.15, false);
        }
        if let Some(v) = p.attack_speed {
            push(Prop::Aps, v, false, false);
        }
        if let Some(v) = p.crit_chance {
            push(Prop::Crit, v, false, false);
        }
        if let Some(v) = p.spirit {
            push(Prop::Spirit, f64::from(v), true, false);
        }
    } else if trade.starts_with("armour.") && trade != "armour.quiver" && it.rarity != Rarity::Unique {
        // EE2 drops defences of uniques (fixed by the unique itself).
        let defences = [(Prop::Armour, p.armour), (Prop::Evasion, p.evasion), (Prop::EnergyShield, p.energy_shield)];
        // As EE2's isSingleAttrArmour: a hybrid base's defences are each only part of its worth.
        let single = defences.iter().filter(|d| d.1.is_some()).count() == 1;
        for (prop, v) in defences {
            if let Some(v) = v {
                push(prop, q20(f64::from(v)), single, raise);
            }
        }
        if let Some(v) = p.block_chance {
            push(Prop::Block, f64::from(v), false, false);
        }
    }
    out
}

/// Pseudo totals on by default (as EE2), and the single stats that stand in for them.
const DEFAULT_PSEUDO: [&str; 3] = ["#% total Elemental Resistance", "#% total to Chaos Resistance", "+# total maximum Life"];
const DEFAULT_STATS: [&str; 3] = ["base_chaos_damage_resistance_%", "base_maximum_life", "base_movement_velocity_+%"];

/// EE2's defaults for magic and rare items: resistance and life totals and movement speed on,
/// every other mod off, so a first search finds listings.
fn rare_defaults(filters: &mut [StatFilter], data: &Data) {
    let rf = |f: &StatFilter| f.stat.map_or("", |s| &*data.stat(s).ref_name);
    let on = |f: &StatFilter| f.pseudo && DEFAULT_PSEUDO.contains(&rf(f));
    let fed: Vec<&str> = PSEUDO
        .iter()
        .filter(|(p, _)| filters.iter().any(|f| on(f) && rf(f) == *p))
        .flat_map(|(_, parts)| parts.iter().map(|x| x.0))
        .collect();
    let weapon = filters.iter().any(|f| f.prop.is_some_and(|p| p.weapon()));
    for f in filters.iter_mut().filter(|f| f.prop.is_none()) {
        let id = f.stat.and_then(|s| data.stat(s).id.as_deref());
        let counted = id.is_some_and(|i| fed.contains(&i) || (weapon && WEAPON_LOCAL.contains(&i)));
        f.enabled = on(f) || (!f.pseudo && f.kind.is_explicit_like() && (f.option.is_some() || id.is_some_and(|i| DEFAULT_STATS.contains(&i) && !counted)));
    }
}

/// Records on each line the pseudo filters it adds into.
fn link_pseudo(filters: &mut [StatFilter], data: &Data) {
    for p in 0..filters.len() {
        let Some(ps) = filters[p].stat.filter(|_| filters[p].pseudo) else { continue };
        let Some((_, parts)) = PSEUDO.iter().find(|(r, _)| *data.stat(ps).ref_name == **r) else { continue };
        for f in filters.iter_mut().filter(|f| !f.pseudo) {
            if f.stat.and_then(|s| data.stat(s).id.as_deref()).is_some_and(|i| parts.iter().any(|x| x.0 == i)) {
                f.feeds.push(p);
            }
        }
    }
}

impl PanelState {
    /// Toggles row `i`, with the rest of its hybrid mod. Lines already counted by an enabled
    /// pseudo total stay off unless clicked themselves.
    fn toggle(&mut self, i: usize) {
        let on = !self.filters[i].enabled;
        let Some(g) = self.filters[i].hybrid else {
            self.filters[i].enabled = on;
            return;
        };
        for j in 0..self.filters.len() {
            if self.filters[j].hybrid == Some(g) {
                let covered = self.filters[j].feeds.iter().any(|&p| self.filters[p].enabled);
                self.filters[j].enabled = on && (j == i || !covered);
            }
        }
    }
}

impl PanelState {
    /// "all" / "none": every searchable row on or off (uniques: the variable ones).
    fn set_all(&mut self, on: bool) {
        let unique = self.item.as_ref().is_ok_and(|it| it.rarity == Rarity::Unique);
        for f in &mut self.filters {
            f.enabled = on && f.tradable && (!unique || f.variable());
        }
    }

    /// Back to the defaults the panel opened with.
    fn reset(&mut self) {
        for i in 0..self.filters.len() {
            let on = self.default_on(i);
            let (_, min, max, m) = &self.defaults[i];
            let f = &mut self.filters[i];
            (f.enabled, f.match_as, f.show_max) = (on, *m, false);
            f.min.clone_from(min);
            f.max.clone_from(max);
        }
        self.by_base = self.base_mode;
        self.ilvl_on = self.base_mode;
        if let Ok(it) = &self.item {
            let l = if self.base_mode { Some(useful_ilvl(it)) } else { it.item_level };
            self.ilvl_min = l.map(|l| l.to_string()).unwrap_or_default();
            (self.quality, self.sockets) = quality_sockets(it);
        }
    }
}

/// Trade category of an equipment category from the data.
pub(crate) fn trade_category(c: &str) -> Option<&'static str> {
    Some(match c {
        "Body Armour" => "armour.chest",
        "Helmet" => "armour.helmet",
        "Gloves" => "armour.gloves",
        "Boots" => "armour.boots",
        "Shield" | "Targe" | "CrestShield" => "armour.shield",
        "Buckler" => "armour.buckler",
        "Focus" => "armour.focus",
        "Quiver" => "armour.quiver",
        "Amulet" => "accessory.amulet",
        "Ring" => "accessory.ring",
        "Belt" => "accessory.belt",
        "Jewel" => "jewel",
        "Bow" => "weapon.bow",
        "Crossbow" => "weapon.crossbow",
        "Dagger" => "weapon.dagger",
        "Flail" => "weapon.flail",
        "One Hand Axe" => "weapon.oneaxe",
        "One Hand Mace" => "weapon.onemace",
        "One Hand Sword" => "weapon.onesword",
        "Sceptre" => "weapon.sceptre",
        "Spear" => "weapon.spear",
        "Staff" => "weapon.staff",
        "Talisman" => "weapon.talisman",
        "TrapTool" => "weapon.trap",
        "Two Hand Axe" => "weapon.twoaxe",
        "Two Hand Mace" => "weapon.twomace",
        "Two Hand Sword" => "weapon.twosword",
        "Wand" => "weapon.wand",
        "Warstaff" => "weapon.warstaff",
        _ => return None,
    })
}

/// The trade category a magic or rare item searches by default (as EE2; normal items keep their base).
fn relaxed_category(it: &ParsedItem) -> Option<&'static str> {
    if !matches!(it.rarity, Rarity::Magic | Rarity::Rare) || it.unidentified {
        return None;
    }
    it.category().and_then(trade_category)
}

/// Trade pseudo stats (by ref) and the stats that add to them, with multipliers.
pub(crate) const PSEUDO: &[(&str, &[(&str, f64)])] = {
    const FIRE: &[(&str, f64)] = &[
        ("base_fire_damage_resistance_%", 1.0),
        ("base_resist_all_elements_%", 1.0),
        ("fire_and_cold_damage_resistance_%", 1.0),
        ("fire_and_lightning_damage_resistance_%", 1.0),
        ("fire_and_chaos_damage_resistance_%", 1.0),
    ];
    const COLD: &[(&str, f64)] = &[
        ("base_cold_damage_resistance_%", 1.0),
        ("base_resist_all_elements_%", 1.0),
        ("fire_and_cold_damage_resistance_%", 1.0),
        ("cold_and_lightning_damage_resistance_%", 1.0),
        ("cold_and_chaos_damage_resistance_%", 1.0),
    ];
    const LIGHTNING: &[(&str, f64)] = &[
        ("base_lightning_damage_resistance_%", 1.0),
        ("base_resist_all_elements_%", 1.0),
        ("fire_and_lightning_damage_resistance_%", 1.0),
        ("cold_and_lightning_damage_resistance_%", 1.0),
        ("lightning_and_chaos_damage_resistance_%", 1.0),
    ];
    const CHAOS: &[(&str, f64)] = &[
        ("base_chaos_damage_resistance_%", 1.0),
        ("fire_and_chaos_damage_resistance_%", 1.0),
        ("cold_and_chaos_damage_resistance_%", 1.0),
        ("lightning_and_chaos_damage_resistance_%", 1.0),
    ];
    const ELE: &[(&str, f64)] = &[
        ("base_fire_damage_resistance_%", 1.0),
        ("base_cold_damage_resistance_%", 1.0),
        ("base_lightning_damage_resistance_%", 1.0),
        ("base_resist_all_elements_%", 3.0),
        ("fire_and_cold_damage_resistance_%", 2.0),
        ("fire_and_lightning_damage_resistance_%", 2.0),
        ("cold_and_lightning_damage_resistance_%", 2.0),
        ("fire_and_chaos_damage_resistance_%", 1.0),
        ("cold_and_chaos_damage_resistance_%", 1.0),
        ("lightning_and_chaos_damage_resistance_%", 1.0),
    ];
    const ALL_RES: &[(&str, f64)] = &[
        ("base_fire_damage_resistance_%", 1.0),
        ("base_cold_damage_resistance_%", 1.0),
        ("base_lightning_damage_resistance_%", 1.0),
        ("base_chaos_damage_resistance_%", 1.0),
        ("base_resist_all_elements_%", 3.0),
        ("fire_and_cold_damage_resistance_%", 2.0),
        ("fire_and_lightning_damage_resistance_%", 2.0),
        ("cold_and_lightning_damage_resistance_%", 2.0),
        ("fire_and_chaos_damage_resistance_%", 2.0),
        ("cold_and_chaos_damage_resistance_%", 2.0),
        ("lightning_and_chaos_damage_resistance_%", 2.0),
    ];
    const STR: &[(&str, f64)] = &[
        ("additional_strength", 1.0),
        ("additional_all_attributes", 1.0),
        ("additional_strength_and_dexterity", 1.0),
        ("additional_strength_and_intelligence", 1.0),
    ];
    const DEX: &[(&str, f64)] = &[
        ("additional_dexterity", 1.0),
        ("additional_all_attributes", 1.0),
        ("additional_strength_and_dexterity", 1.0),
        ("additional_dexterity_and_intelligence", 1.0),
    ];
    const INT: &[(&str, f64)] = &[
        ("additional_intelligence", 1.0),
        ("additional_all_attributes", 1.0),
        ("additional_strength_and_intelligence", 1.0),
        ("additional_dexterity_and_intelligence", 1.0),
    ];
    const ATTR: &[(&str, f64)] = &[
        ("additional_strength", 1.0),
        ("additional_dexterity", 1.0),
        ("additional_intelligence", 1.0),
        ("additional_all_attributes", 3.0),
        ("additional_strength_and_dexterity", 2.0),
        ("additional_strength_and_intelligence", 2.0),
        ("additional_dexterity_and_intelligence", 2.0),
    ];
    &[
        ("#% total Elemental Resistance", ELE),
        ("#% total Resistance", ALL_RES),
        ("#% total to Fire Resistance", FIRE),
        ("#% total to Cold Resistance", COLD),
        ("#% total to Lightning Resistance", LIGHTNING),
        ("#% total to Chaos Resistance", CHAOS),
        ("+# total maximum Life", &[("base_maximum_life", 1.0)]),
        ("+# total maximum Mana", &[("base_maximum_mana", 1.0)]),
        ("+# total to Attributes", ATTR),
        ("+# total to Strength", STR),
        ("+# total to Dexterity", DEX),
        ("+# total to Intelligence", INT),
    ]
};

/// Pseudo totals that combine at least two mod lines, as (pseudo stat, total).
fn pseudo_totals(it: &ParsedItem, data: &Data) -> Vec<(StatId, f64)> {
    let lines: Vec<(&str, f64)> = it
        .mods
        .iter()
        .flat_map(|m| &m.stats)
        .filter_map(|s| Some((data.stat(s.stat).id.as_deref()?, s.roll.as_ref()?.value)))
        .collect();
    let mut out: Vec<(StatId, f64)> = Vec::new();
    for (pseudo, parts) in PSEUDO {
        let hits: Vec<f64> = lines
            .iter()
            .filter_map(|(id, v)| parts.iter().find(|p| p.0 == *id).map(|p| p.1 * v))
            .collect();
        let total: f64 = hits.iter().sum();
        // Total elemental is on by default, so it stands in even for a single resistance (as EE2).
        let need = if *pseudo == "#% total Elemental Resistance" { 1 } else { 2 };
        // Total resistance equal to total elemental adds nothing.
        let dup = *pseudo == "#% total Resistance" && out.first().is_some_and(|o| o.1 == total);
        if let (true, false, Some(stat)) = (
            hits.len() >= need && total != 0.0,
            dup,
            data.stat_by_ref(pseudo),
        ) {
            out.push((stat, total));
        }
    }
    out
}

impl PanelState {
    fn refresh(&mut self, snap: Option<&PriceSnapshot>, ex: Option<&ExchangeSnapshot>) {
        let Ok(it) = &self.item else { return };
        let key = (snap.map_or(0, |s| std::ptr::from_ref(s) as usize), snap.map_or(0, |s| s.fetched_at), ex.map_or(0, |e| std::ptr::from_ref(e) as usize), ex.map_or(0, |e| e.hour));
        if self.lookup.key == key {
            return;
        }
        let guessing = unidentified_unique(it);
        self.lookup = Lookup {
            key,
            rates: ex.filter(|_| !guessing).map(|e| flip::rates_for(e, &it.name)).unwrap_or_default(),
            hour: ex.map_or(0, |e| e.hour),
            guesses: snap.filter(|_| guessing).map(|s| guesses(s, &base_name(it))).unwrap_or_default(),
        };
    }
}

fn strip_ranges(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('(') {
        out.push_str(&rest[..i]);
        match rest[i..].find(')') {
            Some(j) if is_range(&rest[i + 1..i + j]) => rest = &rest[i + j + 1..],
            _ => {
                out.push('(');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_range(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-') && s.chars().any(|c| c.is_ascii_digit())
}

/// The `26-39` groups of a stat line, joined as `26\u{2013}39 / 44\u{2013}66`.
fn roll_ranges(text: &str) -> String {
    let mut v = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('(') {
        let Some(j) = rest[i..].find(')') else { break };
        let inner = &rest[i + 1..i + j];
        if is_range(inner) {
            v.push(inner.replacen('-', "\u{2013}", 1));
        }
        rest = &rest[i + j + 1..];
    }
    v.join(" / ")
}

pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn rarity_color(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_gray(215),
        Rarity::Magic => Color32::from_rgb(136, 150, 255),
        Rarity::Rare => Color32::from_rgb(255, 240, 130),
        Rarity::Unique => UNIQUE,
        Rarity::Currency => Color32::from_rgb(200, 186, 150),
        Rarity::Gem => Color32::from_rgb(40, 190, 182),
    }
}

fn kind_tag(k: ModKind) -> Option<(&'static str, Color32)> {
    Some(match k {
        ModKind::Explicit => return None,
        ModKind::Implicit => ("implicit", Color32::from_rgb(120, 170, 230)),
        ModKind::Enchant => ("enchant", Color32::from_rgb(190, 130, 240)),
        ModKind::Rune | ModKind::AddedRune => ("rune", Color32::from_rgb(230, 170, 90)),
        ModKind::Crafted => ("crafted", Color32::from_rgb(180, 180, 255)),
        ModKind::Fractured => ("fractured", Color32::from_rgb(210, 180, 120)),
        ModKind::Desecrated => ("desecrated", Color32::from_rgb(90, 200, 120)),
        ModKind::Veiled => ("veiled", Color32::from_rgb(90, 200, 120)),
        ModKind::Scourge => ("scourge", Color32::from_rgb(240, 110, 110)),
        ModKind::Sanctum => ("sanctum", Color32::from_rgb(240, 110, 110)),
        ModKind::Skill => ("skill", Color32::from_rgb(120, 200, 200)),
    })
}

/// Notice for a snapshot of another league than the configured one (kept while the new one loads).
pub fn other_league(snap: Option<&PriceSnapshot>, league: &str) -> Option<String> {
    let s = snap.filter(|s| !league.is_empty() && s.league != league)?;
    Some(format!("Showing {} prices while {league} loads", s.league))
}

pub fn find_price<'a>(snap: &'a PriceSnapshot, item: &ParsedItem) -> Option<&'a PriceEntry> {
    snap.entries.iter().find(|e| e.name == item.name)
}

/// Exalted value of every trade currency id the snapshot prices, e.g. "divine" -> 380.
pub fn exalted_rates(snap: Option<&PriceSnapshot>, data: &Data) -> HashMap<String, f64> {
    let mut rates = HashMap::from([("exalted".to_string(), 1.0)]);
    let Some(s) = snap else { return rates };
    if let Some(r) = s.divine_in_exalted {
        rates.insert("divine".into(), r);
    }
    for e in s.entries.iter().filter(|e| e.kind == Kind::Currency) {
        let value = e.value_exalted.or(s.divine_in_exalted.map(|r| e.value_divine * r));
        let tag = data.item(Ns::Item, &e.name).and_then(|i| i.trade_tag.as_deref());
        if let (Some(v), Some(t)) = (value, tag) {
            rates.entry(t.into()).or_insert(v);
        }
    }
    rates
}

impl PanelState {
    /// The trade query for the current filters.
    pub fn trade_query(&self, data: &Data) -> Result<Query, String> {
        let it = self.item.as_ref().map_err(|e| format!("Cannot search: {e}"))?;
        let mut q = Query::default();
        match it.rarity {
            Rarity::Unique if it.unidentified => {
                q.name = self.guess.clone();
                q.base = Some(base_name(it));
                q.unique = true;
            }
            Rarity::Unique => {
                q.name = Some(it.info.as_ref().map_or(it.name.clone(), |i| i.name.to_string()));
                q.base = it.base.as_ref().map(|b| b.name.to_string()).or(it.base_line.clone());
            }
            Rarity::Normal | Rarity::Magic | Rarity::Rare => {
                q.category = relaxed_category(it).filter(|_| !self.by_base);
                if q.category.is_none() {
                    q.base = it.info.as_ref().map(|b| b.name.to_string()).or(it.base_line.clone());
                }
                q.non_unique = true;
                if self.base_mode {
                    q.rarity = Some(if it.rarity == Rarity::Normal { "normal" } else { "magic" });
                }
                q.ilvl_min = self.ilvl_on.then(|| self.ilvl_min.trim().parse().ok()).flatten();
            }
            _ => return Err("Trade search covers gear only.".into()),
        }
        let num = |s: &str| s.trim().parse::<f64>().ok();
        for f in self.filters.iter().filter(|f| f.enabled) {
            if let Some(p) = f.prop {
                q.equipment.push((p.key(), num(&f.min), num(&f.max)));
                continue;
            }
            let Some(sid) = f.stat else { continue };
            let stat = data.stat(sid);
            let mut ids: Vec<String> = match f.match_as {
                _ if f.pseudo => stat
                    .trade_ids_by_key("pseudo")
                    .iter()
                    .map(|i| i.to_string())
                    .collect(),
                MatchAs::Kind(k) => stat.trade_ids(k).iter().map(|i| i.to_string()).collect(),
                MatchAs::Any => [ModKind::Explicit, f.kind].iter().flat_map(|k| stat.trade_ids(*k)).map(|i| i.to_string()).collect(),
            };
            ids.dedup();
            if ids.is_empty() {
                return Err(format!("\u{201c}{}\u{201d} has no trade stat; turn it off to search.", f.text));
            }
            let (mut min, mut max) = (num(&f.min), num(&f.max));
            if let Some(o) = f.option {
                ids.iter_mut().for_each(|i| *i = format!("{i}|{o}"));
                // Checked on trade2: "Legacy of Topaz" min 2 finds belts with two of them; repeated filters do not.
                (min, max) = ((stat.count && f.dupes > 1).then_some(f64::from(f.dupes)), None);
            } else if stat.inverted {
                (min, max) = (max.map(|v| -v), min.map(|v| -v));
            }
            q.stats.push(StatQuery { ids, min, max });
        }
        let min = |f: &Option<Minimum>| f.as_ref().filter(|f| f.0).and_then(|f| f.1.trim().parse().ok());
        q.quality_min = min(&self.quality);
        q.sockets_min = min(&self.sockets);
        q.corrupted = match self.corrupted {
            Tri::Any => None,
            Tri::Yes => Some(true),
            Tri::No => Some(false),
        };
        Ok(q)
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

pub(crate) fn glow_rule(ui: &egui::Ui, left: f32, right: f32, y: f32, color: Color32) {
    let mut m = egui::Mesh::default();
    let mid = (left + right) / 2.0;
    for (i, x) in [left, mid, right].into_iter().enumerate() {
        let c = if i == 1 { color } else { Color32::TRANSPARENT };
        m.colored_vertex(pos2(x, y), c);
        m.colored_vertex(pos2(x, y + 1.5), c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    m.add_triangle(2, 3, 4);
    m.add_triangle(3, 4, 5);
    ui.painter().add(Shape::mesh(m));
}

/// Item identity and, for priced items, what it is worth: one block, read in one glance.
fn hero(ui: &mut egui::Ui, it: &ParsedItem, snap: Option<&PriceSnapshot>, search: &Search, lookup: &Lookup, variants: bool) {
    let color = rarity_color(it.rarity);
    // An unidentified unique has no name to price: its candidates are listed below instead.
    let priced = matches!(it.rarity, Rarity::Currency | Rarity::Unique | Rarity::Gem) && !unidentified_unique(it);
    let entry = snap.filter(|_| priced).and_then(|s| find_price(s, it));
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if priced {
                price_block(ui, it, snap, entry, lookup.rates.is_empty());
                ui.add_space(10.0);
            } else if let Some((first, mid)) = spread(search, snap.and_then(|s| s.divine_in_exalted)) {
                // No reference price for rares: the trade result is the price.
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let rate = snap.and_then(|s| s.divine_in_exalted);
                    let ((mid, mu), (first, fu)) = (ex_or_div(mid, rate), ex_or_div(first, rate));
                    amount(ui, bold(num(mid), 26.0, ACCENT), mu, 24.0).on_hover_text("Typical price: the median of the cheapest listings");
                    amount(ui, txt(format!("typical \u{b7} from {}", num(first)), 12.0, MUTED), fu, 15.0).on_hover_text("The cheapest listing");
                });
                ui.add_space(10.0);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some(t) = icon_tex(currency(entry.map_or(&it.name, |e| &e.name)).0) {
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    socket(ui.painter(), r.center(), 20.0);
                    ui.painter().image(t.id(), crate::theme::icon_rect(&t, r.center(), 30.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    ui.add_space(4.0);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(egui::Label::new(RichText::new(&it.name).font(cinzel_b(17.0)).color(color).extra_letter_spacing(0.4)).wrap());
                    subline(ui, it);
                });
            });
        });
    });
    if let (Some(s), Some(e)) = (snap, entry) {
        ui.add_space(6.0);
        market(ui, s, e);
        if variants {
            ui.label(txt(format!("{} price covers all variants \u{b7} trade search prices this one", s.source.split(" (").next().unwrap_or(&s.source)), 11.0, FAINT));
        }
    }
    if !lookup.rates.is_empty() {
        ui.add_space(6.0);
        exchange(ui, it, snap.zip(entry).and_then(|(s, e)| crate::market::exalted(s, e)), lookup);
    }
    ui.add_space(4.0);
    let r = ui.available_rect_before_wrap();
    ornament_rule(ui.painter(), r.x_range(), r.top(), color.lerp_to_gamma(BRONZE, 0.5).gamma_multiply(0.85));
    ui.add_space(2.0);
}

/// (physical, elemental, total) damage per second from average hits and attack speed.
pub(crate) fn dps(p: &Properties) -> Option<(f64, f64, f64)> {
    let aps = p.attack_speed?;
    let avg = |d: Option<(f64, f64)>| d.map_or(0.0, |(lo, hi)| (lo + hi) / 2.0 * aps);
    let (phys, ele, chaos) = (avg(p.physical_damage), avg(p.elemental_damage), avg(p.chaos_damage));
    (phys + ele + chaos > 0.0).then_some((phys, ele, phys + ele + chaos))
}

/// Weapon DPS or armour totals of items without property filters.
fn info(it: &ParsedItem) -> Vec<(&'static str, String)> {
    let p = &it.properties;
    let mut stats: Vec<(&'static str, String)> = Vec::new();
    // Gear with property filters shows these values as rows below.
    let shown = !props(it).is_empty();
    if let Some((phys, ele, total)) = dps(p).filter(|_| !shown) {
        for (k, v) in [("pDPS", phys), ("eDPS", ele)] {
            if v > 0.0 {
                stats.push((k, format!("{v:.0}")));
            }
        }
        stats.push(("DPS", format!("{total:.0}")));
        stats.push(("APS", format!("{:.2}", p.attack_speed.unwrap_or(0.0))));
        if let Some(c) = p.crit_chance {
            stats.push(("Crit", format!("{c:.1}%")));
        }
    }
    for (k, v) in [("Armour", p.armour), ("Evasion", p.evasion), ("ES", p.energy_shield)] {
        if let Some(v) = v.filter(|_| !shown) {
            stats.push((k, v.to_string()));
        }
    }
    stats
}

/// The item's page name on the wikis.
fn wiki_name(it: &ParsedItem) -> String {
    match it.rarity {
        Rarity::Unique | Rarity::Currency | Rarity::Gem => it.name.as_str(),
        _ => it.base.as_ref().map(|b| &*b.name).or(it.base_line.as_deref()).unwrap_or(&it.name),
    }
    .replace(' ', "_")
}

/// One strip under the item: the Mods / Craft base switch on the left; compare and the wiki links
/// on the right.
fn toolbar(ui: &mut egui::Ui, st: &mut PanelState, n: &str, stats: Vec<(&str, String)>, gear: bool) {
    ui.horizontal(|ui| {
        ui.set_min_height(24.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        for (k, v) in stats {
            ui.label(txt(k, 11.0, FAINT));
            ui.add_space(-6.0);
            ui.label(bold(v, 12.5, if k == "DPS" { ACCENT } else { TEXT }));
        }
        if gear && st.base_on.is_some() {
            let items = [("Mods", "Price the item by its mods"), ("Craft base", "Price it as a base to craft on: exact base, rarity and item level, tier 1-2 mods")];
            if let Some(i) = segmented(ui, &items, usize::from(st.base_mode)) {
                st.set_mode(i == 1);
                st.search = Search::Idle;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if button(ui, "Wiki", Btn::Ghost, true, 0.0).on_hover_text("Open on poe2wiki.net").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://www.poe2wiki.net/wiki/{n}")));
            }
            if button(ui, "poe2db", Btn::Ghost, true, 0.0).on_hover_text("Open on poe2db.tw").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://poe2db.tw/us/{n}")));
            }
            if gear && !st.fits.is_empty() {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                crate::compare::action(ui, &mut st.versus, st.fits, &mut st.equipped, &st.raw, &mut st.compare_open);
            }
        });
    });
    ui.add_space(4.0);
}

/// A "Name ≥ value" minimum: the name toggles it, typing turns it on.
fn min_chip(ui: &mut egui::Ui, base: egui::Id, (name, tip, key): (&str, &str, &str), on: &mut bool, v: &mut String) {
    let b = egui::Button::new(txt(name, 12.0, if *on { TEXT } else { FAINT })).frame(false);
    if ui.add(b).on_hover_text(tip).clicked() {
        *on = !*on;
    }
    ui.label(txt("\u{2265}", 12.0, FAINT));
    let a = ui.ctx().animate_bool_with_time(base.with((key, "on")), *on, 0.12);
    let r = value_chip(ui, v, base.with(key), "", a);
    if r.gained_focus() || r.changed() {
        *on = true;
    }
    ui.add_space(10.0);
}

/// Segmented control of (label, tip); returns the newly picked index.
fn segmented(ui: &mut egui::Ui, items: &[(&str, &str)], sel: usize) -> Option<usize> {
    let mut picked = None;
    egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(3).inner_margin(Margin::same(2)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, (l, tip)) in items.iter().enumerate() {
            let on = i == sel;
            let b = egui::Button::new(txt(*l, 11.5, if on { crate::theme::GOLD_LIGHT } else { MUTED }))
                .fill(if on { crate::theme::RAISED } else { Color32::TRANSPARENT })
                .stroke(if on { Stroke::new(1.0, ACCENT.gamma_multiply(0.35)) } else { Stroke::NONE })
                .corner_radius(2)
                .min_size(vec2(0.0, 20.0));
            if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(*tip).clicked() && !on {
                picked = Some(i);
            }
        }
    });
    picked
}

/// "Crystal Focus · iLvl 81 · Corrupted", with flags in their own colors.
fn subline(ui: &mut egui::Ui, it: &ParsedItem) {
    let mut parts: Vec<(String, Color32)> = Vec::new();
    if let Some(b) = &it.base_line {
        parts.push((b.clone(), MUTED));
    }
    if let Some(l) = it.item_level {
        parts.push((format!("iLvl {l}"), MUTED));
    }
    if let Some(s) = it.stack_size {
        parts.push((format!("Stack {} / {}", s.value, s.max), MUTED));
    }
    if it.corrupted {
        parts.push(("Corrupted".into(), RED));
    }
    if it.unidentified {
        parts.push(("Unidentified".into(), AMBER));
    }
    if it.mirrored {
        parts.push(("Mirrored".into(), Color32::from_rgb(120, 200, 230)));
    }
    if parts.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, (t, c)) in parts.into_iter().enumerate() {
            if i > 0 {
                ui.label(txt("  \u{b7}  ", 12.0, FAINT));
            }
            ui.label(txt(t, 12.0, c));
        }
    });
}

fn price_block(ui: &mut egui::Ui, it: &ParsedItem, snap: Option<&PriceSnapshot>, entry: Option<&PriceEntry>, stack: bool) {
    ui.with_layout(Layout::top_down(Align::Max), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let Some(e) = entry else {
            ui.label(bold("\u{2014}", 22.0, FAINT));
            ui.label(txt(if snap.is_some() { "no price" } else { "prices not loaded" }, 11.0, FAINT));
            return;
        };
        let exalted = e.value_exalted.or(snap.and_then(|s| s.divine_in_exalted).map(|r| e.value_divine * r));
        let divine = currency(&it.name).0 == "Divine Orb";
        // Worth a divine or more: lead with divines, as the market quotes it.
        match exalted {
            Some(x) if divine || e.value_divine < 1.0 => {
                amount(ui, bold(num(x), 26.0, ACCENT), "ex", 24.0).on_hover_text("poe.ninja price for one");
                if !divine {
                    amount(ui, txt(format!("\u{2248} {}", num(e.value_divine)), 12.0, MUTED), "div", 15.0).on_hover_text("The same price in divines");
                }
            }
            x => {
                amount(ui, bold(num(e.value_divine), 26.0, ACCENT), "div", 24.0).on_hover_text("poe.ninja price for one");
                if let Some(x) = x {
                    amount(ui, txt(format!("\u{2248} {}", num(x)), 12.0, MUTED), "ex", 15.0).on_hover_text("The same price in exalted");
                }
            }
        }
        if let Some(n) = it.stack_size.filter(|s| stack && s.value > 1).map(|s| s.value as f64) {
            let (v, cur) = match exalted {
                Some(x) if e.value_divine * n < 1.0 => (x * n, "ex"),
                _ => (e.value_divine * n, "div"),
            };
            amount(ui, txt(format!("stack {}", num(v)), 12.0, MUTED), cur, 15.0);
        }
    });
}

/// 7-day change bars, change %, depth, source and freshness on one quiet line.
fn market(ui: &mut egui::Ui, snap: &PriceSnapshot, e: &PriceEntry) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(total) = e.sparkline.iter().rev().find_map(|v| *v) {
            // Cumulative change against 7 days ago: the week's change is the last point.
            let col = if total >= 1.0 { GREEN } else if total <= -1.0 { RED } else { MUTED };
            let vals: Vec<f64> = std::iter::once(0.0).chain(crate::market::cumulative(e)).collect();
            let (rect, _) = ui.allocate_exact_size(vec2(44.0, 16.0), Sense::hover());
            spark(ui.painter(), rect.shrink2(vec2(0.0, 1.0)), &vals, col.gamma_multiply(0.9));
            ui.label(bold(format!("{total:+.1}%"), 11.5, col));
            ui.label(txt("7d", 11.0, FAINT));
        }
        let depth = match (e.listings, e.volume) {
            (Some(n), _) => Some(format!("{n} listed")),
            (None, Some(v)) => Some(format!("vol {}", compact(v))),
            _ => None,
        };
        if let Some(d) = depth {
            ui.label(txt("\u{b7}", 11.0, FAINT));
            ui.label(txt(d, 11.0, MUTED));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if e.fallback {
                ui.label(txt("poe2scout \u{b7} uncertain", 11.0, AMBER)).on_hover_text(crate::screen::FALLBACK_TIP);
                return;
            }
            let f = freshness(snap);
            let age = f.changed_age;
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            if f.stale {
                ui.label(txt(format!("{} old", ago(age)), 11.0, AMBER))
                    .on_hover_text(format!("{} prices are stale and may be out of date (checked {} ago)", snap.source, ago(f.checked_age)));
                let (r, _) = ui.allocate_exact_size(vec2(5.0, 5.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 2.5, AMBER);
            } else {
                ui.label(txt(format!("{source} \u{b7} {}", ago(age)), 11.0, FAINT)).on_hover_text(format!("{}\nchecked {} ago", snap.source, ago(f.checked_age)));
            }
        });
    });
}

/// Hourly exchange rates against the base currencies and, for a stack, what it comes to. Every
/// line reads "N item = price", the price in the icon's currency.
fn exchange(ui: &mut egui::Ui, it: &ParsedItem, mid: Option<f64>, lookup: &Lookup) {
    egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(caps("Exchange", 10.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(txt("traded this hour", 10.5, FAINT)));
        });
        let line = |ui: &mut egui::Ui, n: &str, price: egui::RichText, cur: &str, approx: bool| {
            ui.spacing_mut().item_spacing.x = 4.0;
            amount(ui, txt(n, 12.0, MUTED), &it.name, 15.0);
            ui.label(txt(if approx { "\u{2248}" } else { "=" }, 12.0, FAINT));
            amount(ui, price, cur, 15.0)
        };
        let item = currency(&it.name).0;
        if let Some((m, r)) = mid.zip(lookup.rates.iter().find(|r| currency(&r.pay).1 == "ex")).filter(|(m, r)| rates_differ(*m, r.buy, r.sell)) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(txt("Differs from poe.ninja", 10.5, AMBER));
                amount(ui, txt(num(m), 10.5, AMBER), "ex", 12.0);
            })
            .response
            .on_hover_text(format!(
                "poe.ninja: 1 {item} \u{2248} {} Exalted Orb. Currency Exchange this hour: {}\u{2013}{} Exalted Orb. The exchange is the live market; poe.ninja is a smoothed reference.",
                num(m),
                flip::rate(r.buy),
                flip::rate(r.sell)
            ));
        }
        for r in &lookup.rates {
            let pay = currency(&r.pay).0;
            ui.horizontal(|ui| {
                line(ui, "1", bold(format!("{}\u{2013}{}", flip::rate(r.buy), flip::rate(r.sell)), 12.5, TEXT), &r.pay, false)
                    .on_hover_text(format!("1 {item} = {}\u{2013}{} {pay}: bought at {} and sold at {} this hour", flip::rate(r.buy), flip::rate(r.sell), flip::rate(r.buy), flip::rate(r.sell)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    amount(ui, txt(compact(r.volume as f64), 11.5, MUTED), &r.pay, 13.0).on_hover_text(format!("{pay} traded during the hour"));
                });
            });
        }
        if let Some(n) = it.stack_size.map(|s| s.value).filter(|n| *n > 1) {
            let first = lookup.rates.first();
            let (total, range) = stack_total(n, mid, first);
            let n = n.to_string();
            if let (Some(m), Some(t)) = (mid, total) {
                ui.horizontal(|ui| {
                    line(ui, &n, bold(num(t), 13.0, ACCENT), "ex", true).on_hover_text(format!("At the reference price, {} each", num(m)));
                });
            }
            if let (Some((lo, hi)), Some(r)) = (range, first) {
                ui.horizontal(|ui| {
                    line(ui, &n, txt(format!("{}\u{2013}{}", compact(lo), compact(hi)), 12.0, TEXT), &r.pay, false).on_hover_text("The whole stack at this hour's exchange range");
                });
            }
        }
        let age = now().saturating_sub(lookup.hour);
        let c = if age > flip::STALE_SECS { AMBER } else { FAINT };
        ui.label(txt(format!("Currency Exchange \u{b7} hourly range \u{b7} ~{} old", ago(age)), 10.5, c));
    });
}

/// The exchange's middle rate is more than 20% away from the reference price.
fn rates_differ(reference: f64, buy: f64, sell: f64) -> bool {
    reference > 0.0 && ((buy + sell) / 2.0 - reference).abs() / reference > 0.2
}

/// Priced uniques an unidentified item could be. Returns the one clicked, to search by name.
fn guess_list(ui: &mut egui::Ui, list: &[Guess], picked: Option<&str>) -> Option<String> {
    if list.is_empty() {
        ui.label(txt("No priced unique on this base", 12.5, MUTED));
        return None;
    }
    let n = list.len();
    ui.horizontal(|ui| {
        let head = if n == 1 { "One priced unique on this base".to_string() } else { format!("Could be one of {n} uniques") };
        ui.label(caps(&head, 11.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (hi, lo) = (list[0].price, list[n - 1].price);
            amount(ui, bold(compact(hi.0), 12.5, ACCENT), hi.1, 15.0);
            if n > 1 {
                ui.label(txt("\u{2013}", 12.0, FAINT));
                amount(ui, bold(compact(lo.0), 12.5, TEXT), lo.1, 15.0);
            }
        });
    });
    ui.spacing_mut().item_spacing.y = 0.0;
    let base = ui.make_persistent_id("guesses");
    let mut clicked = None;
    for (i, g) in list.iter().enumerate() {
        let id = base.with(i);
        let hov = row_hover(ui, id);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        ui.ctx().data_mut(|d| d.insert_temp(id, rect));
        let p = ui.painter();
        if picked == Some(g.name.as_str()) {
            wash(p, rect, ACCENT.gamma_multiply(0.10));
        } else if hov > 0.0 {
            p.rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
        }
        let y = rect.center().y;
        crate::market::icon(p, pos2(rect.left() + 14.0, y), 22.0, &g.name);
        p.text(pos2(rect.left() + 32.0, y), Align2::LEFT_CENTER, &g.name, FontId::proportional(13.0), UNIQUE);
        crate::market::price_cell(p, rect.right() - 74.0, y, g.price, semi(13.0), TEXT);
        if let Some(l) = g.listings {
            p.text(pos2(rect.right() - 8.0, y), Align2::RIGHT_CENTER, format!("{} listed", compact(f64::from(l))), FontId::proportional(11.0), FAINT);
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("Search trade for {}", g.name)).clicked() {
            clicked = Some(g.name.clone());
        }
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    clicked
}

fn match_label(m: MatchAs) -> (&'static str, Color32) {
    match m {
        MatchAs::Any => ("any", ACCENT),
        MatchAs::Kind(ModKind::Explicit) => ("explicit", MUTED),
        MatchAs::Kind(k) => kind_tag(k).unwrap_or(("explicit", MUTED)),
    }
}

/// One mod. The whole row toggles it; the value chip edits the minimum.
fn mod_row(ui: &mut egui::Ui, f: &mut StatFilter, id: Id) -> bool {
    let ctx = ui.ctx().clone();
    let on = ctx.animate_bool_with_time(id.with("on"), f.enabled, 0.12);
    let hov = row_hover(ui, id);
    let bg = ui.painter().add(Shape::Noop);
    let resp = ui
        .scope_builder(UiBuilder::new().id_salt(id).sense(Sense::click()), |ui| {
            egui::Frame::new().inner_margin(Margin { left: 12, right: 6, top: 4, bottom: 4 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        // Every row keeps the value column, so chips line up down the panel.
                        let (_, col) = ui.allocate_space(vec2(VALUES_W, 22.0));
                        if f.has_roll {
                            let mut c = ui.new_child(UiBuilder::new().max_rect(col).layout(Layout::right_to_left(Align::Center)));
                            values(&mut c, f, id, on, hov);
                        }
                        if f.pseudo {
                            tag(ui, "pseudo", MUTED, on, false);
                            ui.add_space(2.0);
                        } else if f.options.len() > 1 || f.kind != ModKind::Explicit {
                            let (t, c) = match_label(f.match_as);
                            if tag(ui, t, c, on, f.options.len() > 1).clicked() {
                                let i = f.options.iter().position(|o| *o == f.match_as).unwrap_or(0);
                                f.match_as = f.options[(i + 1) % f.options.len()];
                            }
                            ui.add_space(2.0);
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(txt(&f.text, 13.0, FAINT.lerp_to_gamma(TEXT, on))).wrap().selectable(false));
                            if !f.caption.is_empty() {
                                caption(ui, f, on);
                            }
                        });
                    });
                });
            });
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let rect = resp.rect;
    ctx.data_mut(|d| d.insert_temp(id, rect));
    let bar = Rect::from_min_max(pos2(rect.left() + 3.0, rect.top() + 6.0), pos2(rect.left() + 5.0, rect.bottom() - 6.0));
    ui.painter().set(
        bg,
        Shape::Vec(vec![
            Shape::rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8)),
            gradient(rect, [ACCENT.gamma_multiply(0.07 * on), Color32::TRANSPARENT, Color32::TRANSPARENT, ACCENT.gamma_multiply(0.07 * on)]),
            Shape::rect_filled(bar, 0, ACCENT.gamma_multiply(0.75 * on)),
        ]),
    );
    resp.clicked()
}

/// Mod rows `rows` (indices into `filters`); lines of one hybrid mod form a bracketed block.
/// Returns the clicked row.
fn mod_rows(ui: &mut egui::Ui, filters: &mut [StatFilter], rows: &[usize], base: Id) -> Option<usize> {
    let mut hit = None;
    let mut top = 0.0;
    for (p, &i) in rows.iter().enumerate() {
        let g = filters[i].hybrid;
        if g.is_some() && (p == 0 || filters[rows[p - 1]].hybrid != g) {
            top = ui.cursor().top();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.spacing_mut().item_spacing.x = 6.0;
                tag(ui, "hybrid", MUTED, 0.6, false).on_hover_text("One mod with several lines; they toggle together");
                ui.label(txt(&filters[i].hybrid_label, T_CAPTION, FAINT));
            });
        }
        if mod_row(ui, &mut filters[i], base.with(i)) {
            hit = Some(i);
        }
        if g.is_some() && rows.get(p + 1).is_none_or(|&n| filters[n].hybrid != g) {
            let on = filters.iter().filter(|f| f.hybrid == g && f.enabled).count();
            if on > 0 && on < filters.iter().filter(|f| f.hybrid == g).count() {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(txt("Also matches the pure mod", T_CAPTION, AMBER.gamma_multiply(0.8)));
                });
            }
            ui.add_space(4.0);
            let x = ui.max_rect().left() + 0.5;
            ui.painter().vline(x, top + 6.0..=ui.cursor().top() - 4.0, Stroke::new(1.0, LINE_HI));
        }
    }
    hit
}

/// `value_chip`'s width (its desired width includes the frame margin).
const CHIP_W: f32 = crate::theme::CHIP_W;
const SEP_W: f32 = 10.0;
/// Min chip, max chip and their separators; the item spacing inside is 2.
const VALUES_W: f32 = CHIP_W * 2.0 + SEP_W * 2.0 + 6.0;

/// "≥ [min]  max", or "[min] – [max]" once a maximum is set: laid out right to left in a fixed
/// column, so each chip sits at the same x in every row.
fn values(ui: &mut egui::Ui, f: &mut StatFilter, id: Id, on: f32, hov: f32) {
    ui.spacing_mut().item_spacing.x = 2.0;
    let ranged = f.show_max || !f.max.is_empty();
    f.show_max = ranged;
    let sep = |ui: &mut egui::Ui, t: &str, c: Color32| {
        let (_, r) = ui.allocate_space(vec2(SEP_W, 16.0));
        if !t.is_empty() {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(12.0), c);
        }
    };
    if ranged {
        let r = value_chip(ui, &mut f.max, id.with("max"), "max", on);
        if r.gained_focus() || r.changed() {
            f.enabled = true;
        }
    } else {
        // "max" is there when needed: it fades in while the row is hovered.
        let ghost = egui::Button::new(txt("max", 10.5, FAINT.gamma_multiply(hov))).frame(false).min_size(vec2(CHIP_W, 0.0)).sense(if hov > 0.5 { Sense::click() } else { Sense::hover() });
        if ui.add(ghost).on_hover_text("Add a maximum").clicked() {
            f.show_max = true;
            f.enabled = true;
            ui.memory_mut(|m| m.request_focus(id.with("max")));
        }
    }
    sep(ui, if ranged { "\u{2013}" } else { "" }, FAINT);
    let r = value_chip(ui, &mut f.min, id.with("min"), "min", on);
    if r.gained_focus() || r.changed() {
        f.enabled = true;
    }
    sep(ui, if ranged { "" } else { "\u{2265}" }, FAINT.lerp_to_gamma(MUTED, on));
}

/// Tier · range · roll %, with a tiny bar showing where the roll sits in its range.
fn caption(ui: &mut egui::Ui, f: &StatFilter, on: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(q) = f.quality {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 10.0), Sense::hover());
            let track = Rect::from_center_size(r.center(), vec2(r.width(), 3.0));
            let p = ui.painter();
            p.rect_filled(track, 2, LINE_HI);
            let fill = if q >= 0.85 { ACCENT } else { MUTED };
            p.rect_filled(Rect::from_min_size(track.min, vec2((track.width() * q).max(2.0), 3.0)), 2, fill.gamma_multiply(0.4 + 0.6 * on));
        }
        let r = ui.label(txt(&f.caption, 11.0, FAINT));
        if !f.info.is_empty() {
            r.on_hover_text(&f.info);
        }
    });
}

/// A quiet text toggle with a disclosure caret, for secondary groups.
pub(crate) fn disclosure(ui: &mut egui::Ui, id: Id, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let mut cs = CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let open = cs.openness(ui.ctx());
    let b = egui::Button::new(txt(format!("     {label}"), 11.5, MUTED)).frame(false);
    let r = ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand);
    // Caret rotates from right-pointing to down-pointing as the group opens.
    let c = pos2(r.rect.left() + 9.0, r.rect.center().y);
    let rot = egui::emath::Rot2::from_angle(open * std::f32::consts::FRAC_PI_2);
    let pts = [vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5)].map(|v| c + rot * v);
    ui.painter().add(Shape::line(pts.to_vec(), Stroke::new(1.3, if r.hovered() { TEXT } else { MUTED })));
    if r.clicked() {
        cs.toggle(ui);
    }
    cs.show_body_unindented(ui, add);
}

/// Mods, item-level / corruption filters and the search actions. Returns true on Search or Trade.
fn mods(ui: &mut egui::Ui, st: &mut PanelState, searchable: bool, unique: bool) -> bool {
    let base = ui.make_persistent_id("mods");
    ui.spacing_mut().item_spacing.y = 0.0;
    let hidden = st.item.as_ref().is_ok_and(|it| it.unidentified);
    if st.filters.is_empty() && !hidden {
        ui.add_space(4.0);
        ui.label(txt("No modifiers recognised.", 12.5, MUTED));
    }
    let fixed = if unique { st.filters.iter().filter(|f| !f.variable()).count() } else { 0 };
    if unique && fixed == st.filters.len() && fixed > 0 {
        ui.add_space(4.0);
        ui.label(txt("No variable rolls on this item.", 12.5, MUTED));
    }
    let rows: Vec<usize> = (0..st.filters.len()).filter(|&i| !unique || st.filters[i].variable()).collect();
    if !rows.is_empty() {
        filter_head(ui, st, rows.len());
    }
    let mut hit = None;
    for (s, label) in SECTIONS.iter().enumerate() {
        let group: Vec<usize> = rows.iter().copied().filter(|&i| section_of(&st.filters[i]) == s).collect();
        if group.is_empty() {
            continue;
        }
        let enabled = group.iter().filter(|&&i| st.filters[i].enabled).count();
        // As EE2: rows off by default fold away, one click from being added.
        let (shown, folded): (Vec<usize>, Vec<usize>) = group.iter().partition(|&&i| unique || st.default_on(i));
        let more = |st: &PanelState| {
            let on = folded.iter().filter(|&&i| st.filters[i].enabled).count();
            if on > 0 { format!("{} more \u{b7} {on} on", folded.len()) } else { format!("{} more", folded.len()) }
        };
        if shown.is_empty() {
            let mut cs = CollapsingState::load_with_default_open(ui.ctx(), base.with(("more", s, st.base_mode)), false);
            if section(ui, label, enabled, group.len(), Some((&more(st), cs.openness(ui.ctx())))).clicked() {
                cs.toggle(ui);
            }
            cs.show_body_unindented(ui, |ui| hit = hit.or(mod_rows(ui, &mut st.filters, &folded, base)));
            continue;
        }
        section(ui, label, enabled, group.len(), None);
        hit = hit.or(mod_rows(ui, &mut st.filters, &shown, base));
        if !folded.is_empty() {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    let label = more(st);
                    disclosure(ui, base.with(("more", s, st.base_mode)), &label, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        hit = hit.or(mod_rows(ui, &mut st.filters, &folded, base));
                    });
                });
            });
        }
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    if fixed > 0 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                disclosure(ui, base.with("fixed"), &format!("{fixed} fixed mod{}", plural(fixed)), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let rows: Vec<usize> = (0..st.filters.len()).filter(|&i| !st.filters[i].variable()).collect();
                    hit = hit.or(mod_rows(ui, &mut st.filters, &rows, base));
                });
            });
        });
    }
    if let Some(i) = hit {
        st.toggle(i);
    }
    unknown_lines(ui, st);
    ui.add_space(6.0);
    // Minimums: item level, quality, sockets.
    if !unique || st.quality.is_some() || st.sockets.is_some() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if !unique {
                min_chip(ui, base, ("iLvl", "Filter by item level", "ilvl"), &mut st.ilvl_on, &mut st.ilvl_min);
            }
            if let Some((on, v)) = &mut st.quality {
                min_chip(ui, base, ("Quality", "Filter by quality", "quality"), on, v);
            }
            if let Some((on, v)) = &mut st.sockets {
                min_chip(ui, base, ("Sockets", "Filter by rune sockets", "sockets"), on, v);
            }
        });
        ui.add_space(6.0);
    }
    let mut clicked = false;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(c) = st.item.as_ref().ok().and_then(|it| it.category().filter(|_| relaxed_category(it).is_some())) {
            let mut label = if st.by_base { base_name(st.item.as_ref().unwrap()) } else { format!("any {c}") };
            if label.chars().count() > 20 {
                label = format!("{}\u{2026}", label.chars().take(19).collect::<String>());
            }
            let b = egui::Button::new(txt(label, 12.0, MUTED)).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, LINE_HI)).corner_radius(2);
            if ui.add(b).on_hover_text("Click to search the exact base or any item of the category").clicked() {
                st.by_base = !st.by_base;
            }
        }
        let (t, c, next) = match st.corrupted {
            Tri::Any => ("any corruption", FAINT, Tri::Yes),
            Tri::Yes => ("corrupted", RED, Tri::No),
            Tri::No => ("not corrupted", GREEN, Tri::Any),
        };
        let b = egui::Button::new(txt(t, 12.0, c))
            .fill(if st.corrupted == Tri::Any { Color32::TRANSPARENT } else { c.gamma_multiply(0.10) })
            .stroke(Stroke::new(1.0, if st.corrupted == Tri::Any { LINE_HI } else { c.gamma_multiply(0.35) }))
            .corner_radius(2);
        if ui.add(b).on_hover_text("Click to cycle: any / corrupted / not corrupted").clicked() {
            st.corrupted = next;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let busy = matches!(st.search, Search::Searching);
            let n = st.filters.iter().filter(|f| f.enabled).count();
            let label = if busy { "Searching\u{2026}" } else { "Search trade" };
            clicked = button(ui, label, Btn::Primary, searchable && !busy, 112.0)
                .on_hover_text(format!("Search trade with {n} filter{}", plural(n)))
                .clicked();
        });
    });
    clicked
}

const SECTIONS: [&str; 6] = ["Properties", "Pseudo", "Enchant", "Rune", "Implicit", "Explicit"];

/// Index into `SECTIONS`; crafted, fractured and desecrated lines sit with the explicits, tagged.
fn section_of(f: &StatFilter) -> usize {
    match f.kind {
        _ if f.prop.is_some() => 0,
        _ if f.pseudo => 1,
        ModKind::Enchant => 2,
        ModKind::Rune | ModKind::AddedRune => 3,
        ModKind::Implicit => 4,
        _ => 5,
    }
}

/// A section heading with its "on/total" count. With `more` (label, openness) the heading also
/// opens the section's folded rows, so a section with nothing shown takes one line.
fn section(ui: &mut egui::Ui, label: &str, on: usize, n: usize, more: Option<(&str, f32)>) -> egui::Response {
    ui.add_space(6.0);
    let r = ui.available_rect_before_wrap();
    subheading(ui, label, 10.0);
    let head = Rect::from_min_max(r.min, pos2(r.right(), ui.cursor().top()));
    let resp = ui.interact(head, ui.make_persistent_id(("section", label)), if more.is_some() { Sense::click() } else { Sense::hover() });
    let c = if on > 0 { MUTED } else { FAINT };
    let p = ui.painter();
    let count = p.text(pos2(r.right() - 6.0, r.top() + 9.0), Align2::RIGHT_CENTER, format!("{on}/{n}"), FontId::proportional(T_CAPTION), c);
    if let Some((m, open)) = more {
        let col = if resp.hovered() { TEXT } else { MUTED };
        let t = p.text(pos2(count.left() - 14.0, count.center().y), Align2::RIGHT_CENTER, m, FontId::proportional(11.5), col);
        let c = pos2(t.left() - 8.0, t.center().y);
        let rot = egui::emath::Rot2::from_angle(open * std::f32::consts::FRAC_PI_2);
        let pts = [vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5)].map(|v| c + rot * v);
        p.add(Shape::line(pts.to_vec(), Stroke::new(1.3, col)));
    }
    ui.add_space(2.0);
    resp.on_hover_cursor(if more.is_some() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
}

/// "3 filters on" with the all / none / reset quick actions.
fn filter_head(ui: &mut egui::Ui, st: &mut PanelState, n: usize) {
    let on = st.filters.iter().filter(|f| f.enabled).count();
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        let label = match on {
            0 => "No filters on".to_string(),
            1 => "1 filter on".to_string(),
            _ => format!("{on} filters on"),
        };
        ui.label(txt(label, 11.0, FAINT)).on_hover_text(format!("{on} of {n} filters are used in the search"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if button(ui, "reset", Btn::Ghost, true, 0.0).on_hover_text("Back to the default filters").clicked() {
                st.reset();
            }
            if button(ui, "none", Btn::Ghost, true, 0.0).on_hover_text("Turn every filter off").clicked() {
                st.set_all(false);
            }
            if button(ui, "all", Btn::Ghost, true, 0.0).on_hover_text("Turn every filter on").clicked() {
                st.set_all(true);
            }
        });
    });
}

fn unknown_lines(ui: &mut egui::Ui, st: &PanelState) {
    let Ok(it) = &st.item else { return };
    let n = it.unknown.len();
    if n == 0 {
        return;
    }
    let id = ui.make_persistent_id("unknown");
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.vertical(|ui| {
            disclosure(ui, id, &format!("{n} unrecognized line{}", plural(n)), |ui| {
                for u in &it.unknown {
                    ui.label(txt(&u.text, 11.5, FAINT));
                }
            });
        });
    });
}

/// A listing's value in exalted: the trade site's, else its own price when listed in ex or div.
fn value_ex(r: &Listing, div_rate: Option<f64>) -> Option<f64> {
    r.value_exalted.or_else(|| match currency(&r.currency).1 {
        "ex" => Some(r.amount),
        "div" => div_rate.map(|d| r.amount * d),
        _ => None,
    })
}

/// Listing order: cheapest by exalted value, those without one last, ties as listed.
fn cheapest_first(rows: &[Listing], div_rate: Option<f64>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let v = |i: usize| value_ex(&rows[i], div_rate).unwrap_or(f64::INFINITY);
        v(a).total_cmp(&v(b))
    });
    order
}

/// Cheapest and median listing value, in exalted.
fn spread(search: &Search, div_rate: Option<f64>) -> Option<(f64, f64)> {
    let Search::Done { rows, .. } = search else { return None };
    let mut vals: Vec<f64> = rows.iter().filter_map(|r| value_ex(r, div_rate)).collect();
    vals.sort_by(f64::total_cmp);
    Some((*vals.first()?, vals[vals.len() / 2]))
}

/// An exalted amount, in divines once it is worth one or more.
fn ex_or_div(x: f64, div_rate: Option<f64>) -> (f64, &'static str) {
    match div_rate.filter(|r| *r > 0.0 && x >= *r) {
        Some(r) => (x / r, "div"),
        None => (x, "ex"),
    }
}

fn results(ui: &mut egui::Ui, st: &PanelState, summary: bool, div_rate: Option<f64>, league: &str) {
    let search = &st.search;
    let wanted: Vec<(ModKind, String)> = st.filters.iter().filter(|f| f.enabled).map(|f| (f.kind, shape(&f.text))).collect();
    match search {
        Search::Idle => {}
        Search::Searching => {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                ui.label(txt("Searching trade\u{2026}", 12.5, MUTED));
            });
        }
        Search::RateLimited(n) => status(ui, AMBER, &format!("Rate limited \u{2014} retry in {n}s")),
        Search::Failed(e) => status(ui, RED, e),
        Search::Done { total, rows, id } => {
            ui.add_space(6.0);
            let r = ui.available_rect_before_wrap();
            ornament_rule(ui.painter(), r.x_range(), r.top(), BRONZE.gamma_multiply(0.6));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if let Some((first, mid)) = spread(search, div_rate) {
                    ui.label(caps(&format!("{total} listed"), 11.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !summary {
                            ui.add_space(6.0);
                            ui.label(txt(format!("{league} \u{b7} cheapest first"), 11.5, FAINT));
                            return;
                        }
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(6.0);
                        let ((mid, mu), (first, fu)) = (ex_or_div(mid, div_rate), ex_or_div(first, div_rate));
                        amount(ui, bold(num(mid), 13.0, TEXT), mu, 16.0).on_hover_text(format!("Median of the first {}", rows.len()));
                        ui.label(txt("median", 11.5, FAINT));
                        ui.add_space(8.0);
                        amount(ui, bold(num(first), 13.0, ACCENT), fu, 16.0);
                        ui.label(txt("from", 11.5, FAINT));
                    });
                } else {
                    ui.label(caps("No listings found", 11.5));
                }
            });
            ui.add_space(2.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let base = ui.make_persistent_id("listings");
            // Only the listings scroll; they take what is left of the screen above the footer.
            let h = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 72.0).max(120.0);
            egui::ScrollArea::vertical().id_salt("listings").max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                let order = cheapest_first(rows, div_rate);
                // A step from ex to div prices gets a marked rule, so the order reads as rising.
                let big: Vec<bool> = order.iter().map(|&i| value_ex(&rows[i], div_rate).is_some_and(|v| ex_or_div(v, div_rate).1 == "div")).collect();
                let step = crate::theme::div_step(&big).filter(|&k| big[k]);
                // Sellers line up: the slot for a second price is kept on every row once any row has one.
                let slot = if order.iter().any(|&i| extra_cell(&rows[i], div_rate)) { EXTRA_W } else { 0.0 };
                for (k, &i) in order.iter().enumerate() {
                    if step == Some(k) {
                        let x = ui.max_rect().left() + 52.0;
                        crate::theme::div_rule(ui, 22.0, x, true);
                    }
                    listing(ui, &rows[i], base.with(i), st.pinned_listing == Some(i), &wanted, div_rate, slot);
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if button(ui, "Trade", Btn::Secondary, true, 0.0).on_hover_text("Open this search on the trade site").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(poex2_net::site_url(league, id)));
                }
            });
        }
    }
}

/// Room after the lead price for its faint second price (the exalted equivalent or the listed one).
const EXTRA_W: f32 = 78.0;

/// Whether a listing shows a second, faint price after its lead one.
fn extra_cell(r: &Listing, div_rate: Option<f64>) -> bool {
    let native = !matches!(currency(&r.currency).1, "ex" | "div");
    value_ex(r, div_rate).is_some_and(|v| native || ex_or_div(v, div_rate).1 == "div")
}

/// One listing: price right-aligned in its own column so amounts line up.
fn listing(ui: &mut egui::Ui, r: &Listing, id: Id, pinned: bool, wanted: &[(ModKind, String)], div_rate: Option<f64>, slot: f32) {
    let hov = row_hover(ui, id);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.ctx().data_mut(|d| d.insert_temp(id, rect));
    let hov = if pinned { 1.0 } else { hov };
    // A pinned row is brought into view once, so its card sits beside it.
    if pinned && !ui.ctx().data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(id.with("shown")), true)) {
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
    if resp.hovered() || pinned {
        match &r.item {
            Some(it) => item_card(ui, rect, id, r, it, wanted),
            None => {
                resp.on_hover_text(format!("Item level {}", r.item_level));
            }
        }
    }
    let p = ui.painter();
    if pinned {
        wash(p, rect, ACCENT.gamma_multiply(0.10));
    } else if hov > 0.0 {
        p.rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    let y = rect.center().y;
    let icon = |p: &egui::Painter, cur: &str, x: f32, px: f32| -> Option<Rect> {
        let t = icon_tex(currency(cur).0)?;
        let ir = Rect::from_center_size(pos2(x + px / 2.0, y), vec2(px, px));
        p.image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        Some(ir)
    };
    // Lead with the comparable value in ex or div; a price in another currency follows, small.
    let col = rect.left() + 52.0;
    let (full, short) = currency(&r.currency);
    let (lead, lead_cur, native) = match value_ex(r, div_rate) {
        Some(v) => {
            let (v, u) = ex_or_div(v, div_rate);
            (v, u, !matches!(short, "ex" | "div"))
        }
        None => (r.amount, short, false),
    };
    let p = ui.painter();
    p.text(pos2(col, y), Align2::RIGHT_CENTER, num(lead), semi(13.0), TEXT);
    let lead_full = currency(lead_cur).0.to_string();
    let lead_r = icon(p, lead_cur, col + 4.0, 18.0).unwrap_or_else(|| p.text(pos2(col + 4.0, y), Align2::LEFT_CENTER, lead_cur, FontId::proportional(11.5), MUTED));
    let left = lead_r.right() + 10.0;
    ui.interact(Rect::from_min_max(pos2(rect.left(), rect.top()), pos2(lead_r.right(), rect.bottom())), id.with("cur"), Sense::hover())
        .on_hover_text(if native { format!("\u{2248} {} {lead_full}", num(lead)) } else { lead_full });
    // A divine price also reads in exalted, faint, so it compares with the rows above.
    if let (Some(ex), "div") = (value_ex(r, div_rate).filter(|_| !native), lead_cur) {
        let p = ui.painter();
        let t = p.text(pos2(left - 4.0, y), Align2::LEFT_CENTER, format!("\u{2248} {}", num(ex)), FontId::proportional(11.5), FAINT);
        let end = icon(p, "ex", t.right() + 3.0, 14.0).unwrap_or_else(|| p.text(pos2(t.right() + 3.0, y), Align2::LEFT_CENTER, "ex", FontId::proportional(11.5), FAINT));
        ui.interact(t.union(end), id.with("ex"), Sense::hover()).on_hover_text(format!("\u{2248} {} Exalted Orb", num(ex)));
    }
    if native {
        let p = ui.painter();
        let dot = p.text(pos2(left - 4.0, y), Align2::LEFT_CENTER, "\u{b7}", FontId::proportional(11.5), FAINT);
        let t = p.text(pos2(dot.right() + 4.0, y), Align2::LEFT_CENTER, num(r.amount), FontId::proportional(11.5), FAINT);
        let end = icon(p, &r.currency, t.right() + 3.0, 14.0).unwrap_or_else(|| p.text(pos2(t.right() + 3.0, y), Align2::LEFT_CENTER, short, FontId::proportional(11.5), FAINT));
        ui.interact(dot.union(end), id.with("native"), Sense::hover()).on_hover_text(format!("Listed as {} {full}", num(r.amount)));
    }
    let left = col + 32.0 + slot;
    let p = ui.painter();
    let age = p.text(pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, ago(r.listed_secs_ago), FontId::proportional(11.5), FAINT);
    let mut job = egui::text::LayoutJob::simple_singleline(r.account.clone(), FontId::proportional(12.0), MUTED);
    job.wrap = egui::text::TextWrapping::truncate_at_width(age.left() - 10.0 - left);
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(pos2(left, y - g.size().y / 2.0), g, MUTED);
}

/// Mod text with every number replaced by `#`, to match a listed line against a filter.
fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut in_num = false;
    for c in text.chars() {
        if c.is_ascii_digit() || (in_num && c == '.') {
            if !in_num {
                out.push('#');
            }
            in_num = true;
        } else {
            in_num = false;
            out.push(c);
        }
    }
    out
}

// The hover card follows the in-game tooltip's colour language (drawn with plain primitives).
pub(crate) const POE_GREY: Color32 = Color32::from_rgb(0x7F, 0x7F, 0x7F);
pub(crate) const POE_BLUE: Color32 = Color32::from_rgb(0x88, 0x88, 0xFF);
const POE_RED: Color32 = Color32::from_rgb(0xD2, 0x00, 0x00);
const POE_RULE: Color32 = Color32::from_rgb(0x9C, 0x84, 0x52);
pub(crate) const POE_UNIQUE: Color32 = Color32::from_rgb(0xAF, 0x60, 0x25);
const PREFIX: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x60);
const SUFFIX: Color32 = Color32::from_rgb(0x6F, 0xA8, 0xDC);
const CARD_W: f32 = 320.0;
/// Width of the price card's content.
pub(crate) const PANEL_W: f32 = 420.0;

fn poe_rarity(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_rgb(0xC8, 0xC8, 0xC8),
        Rarity::Magic => POE_BLUE,
        Rarity::Rare => Color32::from_rgb(0xFF, 0xFF, 0x77),
        Rarity::Unique => POE_UNIQUE,
        Rarity::Currency => Color32::from_rgb(0xAA, 0x9E, 0x82),
        Rarity::Gem => Color32::from_rgb(0x1B, 0xA2, 0x9B),
    }
}

fn poe_mod_color(k: ModKind) -> Color32 {
    match k {
        ModKind::Fractured => Color32::from_rgb(0xA2, 0x91, 0x62),
        ModKind::Crafted => Color32::from_rgb(0xB4, 0xB4, 0xFF),
        ModKind::Desecrated | ModKind::Veiled => Color32::from_rgb(0x7C, 0xC8, 0x8C),
        ModKind::Scourge | ModKind::Sanctum => Color32::from_rgb(0xFF, 0x6E, 0x25),
        _ => POE_BLUE,
    }
}

/// Hover card with the listed item's full details, placed beside the panel when there is room,
/// else just below the row.
fn item_card(ui: &egui::Ui, row: Rect, id: Id, l: &Listing, it: &ListedItem, wanted: &[(ModKind, String)]) {
    let screen = ui.ctx().content_rect();
    let panel = ui.max_rect();
    let (pos, pivot) = if panel.left() - 10.0 - CARD_W >= screen.left() {
        (pos2(panel.left() - 10.0, row.top()), Align2::RIGHT_TOP)
    } else if panel.right() + 10.0 + CARD_W <= screen.right() {
        (pos2(panel.right() + 10.0, row.top()), Align2::LEFT_TOP)
    } else {
        (pos2(row.right(), row.bottom() + 4.0), Align2::RIGHT_TOP)
    };
    egui::Area::new(id.with("card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .pivot(pivot)
        .constrain(true)
        .interactable(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            let shadow = ui.painter().add(Shape::Noop);
            let r = plated_in(ui, Margin::same(1), (Color32::from_rgb(9, 7, 6), Color32::from_rgb(5, 4, 3)), |ui| {
                ui.set_width(CARD_W);
                ui.spacing_mut().item_spacing.y = 0.0;
                card_body(ui, l, it, wanted);
            });
            ui.painter().set(shadow, egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(r.response.rect, 2));
        });
}

/// One centered line built from coloured parts; optional tier tag at the left edge and a
/// "matches your filter" dot at the right edge.
fn poe_line(ui: &mut egui::Ui, parts: &[(&str, Color32)], font: FontId, tier: Option<&str>, hit: bool) {
    let w = ui.available_width();
    let mut job = egui::text::LayoutJob { halign: Align::Center, ..Default::default() };
    job.wrap.max_width = w - 64.0;
    for (t, c) in parts {
        job.append(t, 0.0, egui::TextFormat::simple(font.clone(), *c));
    }
    let g = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(w, g.size().y + 3.0), Sense::hover());
    let first = rect.top() + font.size * 0.62;
    let p = ui.painter();
    p.galley(pos2(rect.center().x, rect.top()), g, TEXT);
    if let Some(t) = tier {
        let c = match t.chars().next() {
            Some('P') => PREFIX,
            Some('S') => SUFFIX,
            _ => POE_GREY,
        };
        p.text(pos2(rect.left() + 10.0, first), Align2::LEFT_CENTER, t, semi(10.0), c);
    }
    if hit {
        p.circle_filled(pos2(rect.right() - 12.0, first), 2.5, ACCENT);
    }
}

pub(crate) fn poe_rule(ui: &mut egui::Ui) {
    ui.add_space(5.0);
    let r = ui.available_rect_before_wrap();
    glow_rule(ui, r.left() + 24.0, r.right() - 24.0, r.top(), POE_RULE);
    ui.add_space(7.0);
}

fn card_body(ui: &mut egui::Ui, l: &Listing, it: &ListedItem, wanted: &[(ModKind, String)]) {
    // Header band in the rarity colour family: name and base on two centered lines.
    let color = poe_rarity(it.rarity);
    let title = if it.name.is_empty() { it.type_line.as_str() } else { it.name.as_str() };
    let lines: Vec<&str> = if it.name.is_empty() { vec![title] } else { vec![title, &it.type_line] };
    let fmt = |c| egui::TextFormat { font_id: cinzel_b(15.0), color: c, extra_letter_spacing: 0.5, ..Default::default() };
    let galleys: Vec<_> = lines
        .iter()
        .map(|t| {
            let mut job = egui::text::LayoutJob::single_section(t.to_string(), fmt(color));
            job.halign = Align::Center;
            ui.painter().layout_job(job)
        })
        .collect();
    let h = 14.0 + galleys.iter().map(|g| g.size().y).sum::<f32>();
    let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    let shade = |f: f32| Color32::from_rgb((color.r() as f32 * f) as u8, (color.g() as f32 * f) as u8, (color.b() as f32 * f) as u8);
    let (top, bot) = (shade(0.22), shade(0.08));
    p.add(gradient(band, [top, top, bot, bot]));
    for y in [band.top() + 0.5, band.bottom() - 0.5] {
        p.hline(band.x_range(), y, Stroke::new(1.0, color.gamma_multiply(0.45)));
    }
    let mut y = band.top() + 7.0;
    for g in galleys {
        let gh = g.size().y;
        p.galley(pos2(band.center().x, y), g, color);
        y += gh;
    }

    ui.add_space(8.0);
    let label = |t: &str| format!("{t}: ");
    if !it.item_class.is_empty() {
        poe_line(ui, &[(&it.item_class, POE_GREY)], FontId::proportional(12.5), None, false);
    }
    for pr in &it.properties {
        let name = label(&pr.name);
        poe_line(ui, &[(&name, POE_GREY), (&pr.value, if pr.augmented { POE_BLUE } else { TEXT })], FontId::proportional(12.5), None, false);
    }
    let ilvl = it.item_level.map(|v| v.to_string());
    let req = (!it.requirements.is_empty()).then(|| {
        it.requirements.iter().map(|(n, v)| if n == "Level" { format!("Level {v}") } else { format!("{v} {n}") }).collect::<Vec<_>>().join(", ")
    });
    if ilvl.is_some() || req.is_some() {
        poe_rule(ui);
        if let Some(v) = &ilvl {
            poe_line(ui, &[("Item Level: ", POE_GREY), (v, TEXT)], FontId::proportional(12.5), None, false);
        }
        if let Some(r) = &req {
            poe_line(ui, &[("Requires: ", POE_GREY), (r, TEXT)], FontId::proportional(12.5), None, false);
        }
    }
    let group = |k: ModKind| match k {
        ModKind::Enchant | ModKind::Rune | ModKind::AddedRune => 0,
        ModKind::Implicit => 1,
        _ => 2,
    };
    let mut last = None;
    for m in &it.mods {
        let g = group(m.kind);
        if last != Some(g) {
            poe_rule(ui);
        }
        last = Some(g);
        let sh = shape(&m.text);
        let hit = wanted.iter().any(|(k, w)| *w == sh && (*k == m.kind || (k.is_explicit_like() && m.kind.is_explicit_like())));
        poe_line(ui, &[(&m.text, poe_mod_color(m.kind))], FontId::proportional(12.5), m.tier.as_deref(), hit);
    }
    let flags: Vec<(&str, Color32)> = [
        (it.corrupted, "Corrupted", POE_RED),
        (it.unidentified, "Unidentified", POE_RED),
        (it.mirrored, "Mirrored", POE_BLUE),
    ]
    .into_iter()
    .filter(|f| f.0)
    .map(|f| (f.1, f.2))
    .collect();
    if !flags.is_empty() {
        poe_rule(ui);
        for (t, c) in flags {
            poe_line(ui, &[(t, c)], FontId::proportional(12.5), None, false);
        }
    }
    ui.add_space(9.0);

    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE_HI));
    egui::Frame::new().fill(SURFACE).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            amount(ui, bold(num(l.amount), 13.0, ACCENT), &l.currency, 16.0);
            ui.add_space(4.0);
            ui.label(txt(&l.account, 11.5, MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(txt(format!("{} ago", ago(l.listed_secs_ago)), 11.0, FAINT));
            });
        });
        if let Some(n) = &it.note {
            ui.label(txt(n, 11.0, FAINT));
        }
    });
}

/// Draws the whole panel. Returns true when the user asked for a trade search.
pub fn show(
    ui: &mut egui::Ui,
    st: &mut PanelState,
    snap: Option<&PriceSnapshot>,
    ex: Option<&ExchangeSnapshot>,
    league: &str,
    searchable: bool,
) -> bool {
    let mut search = false;
    ui.spacing_mut().item_spacing.y = 6.0;
    st.refresh(snap, ex);
    let rarity = st.item.as_ref().ok().map(|it| it.rarity);
    let mut picked = None;
    match &st.item {
        Err(e) => status(ui, RED, &format!("Cannot read item: {e}")),
        Ok(it) => {
            let variants = it.rarity == Rarity::Unique && st.filters.iter().any(|f| f.enabled && f.option.is_some());
            hero(ui, it, snap, &st.search, &st.lookup, variants);
            if unidentified_unique(it) && snap.is_some() {
                picked = guess_list(ui, &st.lookup.guesses, st.guess.as_deref());
                ui.add_space(4.0);
            }
        }
    }
    let gear = rarity.is_some_and(|r| matches!(r, Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique));
    if let Some((n, stats)) = st.item.as_ref().ok().map(|it| (wiki_name(it), info(it))) {
        toolbar(ui, st, &n, stats, gear);
    }
    if let Some(name) = picked.filter(|_| searchable && !matches!(st.search, Search::Searching)) {
        st.guess = Some(name);
        search = true;
    }
    if let Some(n) = other_league(snap, league) {
        status(ui, AMBER, &n);
    }
    if let Some(r) = rarity
        && gear
    {
        search |= mods(ui, st, searchable, r == Rarity::Unique);
        results(ui, st, r == Rarity::Unique, snap.and_then(|s| s.divine_in_exalted), league);
    } else {
        unknown_lines(ui, st);
    }
    ui.add_space(if gear { 8.0 } else { 2.0 });
    if gear {
        let rr = ui.available_rect_before_wrap();
        ui.painter().hline(rr.x_range(), rr.top(), Stroke::new(1.0, LINE));
        ui.add_space(4.0);
    }
    // One footer line: the notice GGG requires, and the raw item text behind a link.
    let raw_id = ui.make_persistent_id("raw");
    let mut cs = CollapsingState::load_with_default_open(ui.ctx(), raw_id, false);
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(txt(ABOUT, 9.5, FAINT)).truncate()).on_hover_text(format!("{ABOUT}\nLeague: {league}"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = egui::Button::new(txt(if cs.is_open() { "hide" } else { "raw" }, 10.5, FAINT)).frame(false);
            if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("The item text as copied from the game").clicked() {
                cs.toggle(ui);
            }
        });
    });
    cs.show_body_unindented(ui, |ui| {
        egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("raw").max_height(160.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&st.raw).monospace().color(MUTED)).wrap());
            });
        });
    });
    search
}

/// The panel as the overlay shows it: a popup at `pos`; only the trade listings scroll. Returns the
/// rects that take the mouse (the popup and its compare card) and whether the user asked for a
/// trade search.
pub fn overlay(
    ctx: &egui::Context,
    pos: egui::Pos2,
    st: &mut PanelState,
    snap: Option<&PriceSnapshot>,
    ex: Option<&ExchangeSnapshot>,
    league: &str,
    advanced: bool,
) -> (Vec<Rect>, bool) {
    let mut search = false;
    let shown = egui::Area::new(Id::unique("price_panel")).fixed_pos(pos).constrain(true).fade_in(false).show(ctx, |ui| {
        let shadow = ui.painter().add(Shape::Noop);
        let r = plated(ui, Margin { left: 12, right: 12, top: 14, bottom: 10 }, |ui| {
            ui.set_width(PANEL_W);
            if advanced {
                ui.label(caps("Advanced", 9.5));
            }
            search = show(ui, st, snap, ex, league, true);
        });
        ui.painter().set(shadow, egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(160) }.as_shape(r.response.rect, 2));
    });
    let mut rects = vec![shown.response.rect];
    if st.compare_open && !st.fits.is_empty() {
        rects.push(compare_card(ctx, shown.response.rect, st));
    }
    (rects, search)
}

/// The "vs equipped" card beside the price card, with its own scroll.
fn compare_card(ctx: &egui::Context, panel: Rect, st: &mut PanelState) -> Rect {
    let screen = ctx.content_rect();
    let (pos, pivot) = crate::compare::side_pos(screen, panel, crate::compare::CARD_W + 24.0);
    let max_h = (screen.bottom() - panel.top() - 60.0).max(160.0);
    egui::Area::new(Id::unique("compare_card"))
        .fixed_pos(pos)
        .pivot(pivot)
        .constrain(true)
        .fade_in(false)
        .show(ctx, |ui| {
            let shadow = ui.painter().add(Shape::Noop);
            let r = plated(ui, Margin { left: 12, right: 12, top: 12, bottom: 10 }, |ui| {
                ui.set_width(crate::compare::CARD_W);
                ui.horizontal(|ui| {
                    ui.label(caps(if st.versus.is_empty() { "Set as equipped" } else { "Vs equipped" }, 10.5));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Close", Btn::Ghost, true, 0.0).clicked() {
                            st.compare_open = false;
                        }
                    });
                });
                egui::ScrollArea::vertical().id_salt("compare_scroll").max_height(max_h).show(ui, |ui| {
                    crate::compare::section(ui, &mut st.versus, st.fits, &mut st.equipped, &st.raw);
                });
            });
            ui.painter().set(shadow, egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(160) }.as_shape(r.response.rect, 2));
        })
        .response
        .rect
}

#[cfg(test)]
mod tests {
    #[test]
    fn listings_sort_by_exalted_value() {
        let row = |amount: f64, cur: &str, ex: Option<f64>| poex2_net::Listing { amount, currency: cur.into(), account: String::new(), listed_secs_ago: 0, item_level: 0, value_exalted: ex, item: None };
        let rows = [row(8.0, "divine", None), row(60.0, "annul", Some(60.0)), row(16.0, "regal", Some(3.2)), row(4.0, "exalted", None), row(2.0, "mystery", None)];
        assert_eq!(super::cheapest_first(&rows, Some(100.0)), [2, 3, 1, 0, 4]);
        assert_eq!(super::spread(&super::Search::Done { total: 5, rows: rows.to_vec(), id: String::new() }, Some(100.0)), Some((3.2, 60.0)));
    }

    #[test]
    fn rates_differ_past_a_fifth() {
        assert!(!super::rates_differ(160.0, 150.0, 180.0));
        assert!(super::rates_differ(160.0, 471.0, 643.0));
        assert!(!super::rates_differ(0.0, 1.0, 2.0));
    }

    #[test]
    fn ex_or_div_switches_at_one_divine() {
        assert_eq!(super::ex_or_div(50.0, Some(100.0)), (50.0, "ex"));
        assert_eq!(super::ex_or_div(250.0, Some(100.0)), (2.5, "div"));
        assert_eq!(super::ex_or_div(250.0, None), (250.0, "ex"));
    }

    #[test]
    fn dps_sums_hits_times_speed() {
        let p = poex2_parser::Properties { physical_damage: Some((36.0, 61.0)), elemental_damage: Some((10.0, 30.0)), attack_speed: Some(1.2), ..Default::default() };
        let (ph, el, tot) = super::dps(&p).unwrap();
        assert!((ph - 58.2).abs() < 1e-9 && (el - 24.0).abs() < 1e-9 && (tot - 82.2).abs() < 1e-9);
        assert!(super::dps(&poex2_parser::Properties::default()).is_none());
    }

    use super::freshness_at;
    #[test]
    fn freshness_rules() {
        let (now, h) = (1_000_000, 3600);
        assert!(!freshness_at(now, now - 5 * h, Some(now - 60), false).stale, "quiet league, recently checked");
        assert!(freshness_at(now, now - 5 * h, None, false).stale, "no header: falls back to fetched_at");
        assert!(freshness_at(now, now - h, Some(now - 4 * h), false).stale, "checked long ago");
        assert!(freshness_at(now, now - h, Some(now - 60), true).stale, "last fetch failed");
        let f = freshness_at(now, now - 5 * h, Some(now - 240), false);
        assert_eq!((f.changed_age, f.checked_age), (5 * h, 240));
    }

    #[allow(dead_code)]
    mod fixtures {
        include!("../parser/tests/fixtures/mod.rs");
    }

    fn query(text: &str, edit: impl FnOnce(&mut super::PanelState)) -> String {
        let data = crate::load_data().unwrap();
        let mut st = super::PanelState::from_text(text.into(), &data);
        edit(&mut st);
        st.trade_query(&data).unwrap().to_json().to_string()
    }

    #[test]
    fn quality_and_sockets() {
        // Three sockets on a body armour (two by default): on. Quality 20 on a rare: shown, off.
        let q: serde_json::Value = serde_json::from_str(&query(fixtures::ARMOUR_HIGH_VALUE_RARE_ITEM, |st| {
            assert_eq!(st.sockets, Some((true, "3".into())));
            assert_eq!(st.quality, Some((false, "20".into())));
        }))
        .unwrap();
        assert_eq!(q["query"]["filters"]["equipment_filters"]["filters"]["rune_sockets"]["min"], 3);
        assert!(q["query"]["filters"]["type_filters"]["filters"].get("quality").is_none());
        let q: serde_json::Value = serde_json::from_str(&query(fixtures::ARMOUR_HIGH_VALUE_RARE_ITEM, |st| st.quality.as_mut().unwrap().0 = true)).unwrap();
        assert_eq!(q["query"]["filters"]["type_filters"]["filters"]["quality"]["min"], 20);
        // Charms get quality too (corruption can raise it), but no sockets.
        let q: serde_json::Value = serde_json::from_str(&query(fixtures::CHARM_QUALITY, |st| {
            assert_eq!(st.quality, Some((false, "14".into())));
            assert_eq!(st.sockets, None);
            st.quality.as_mut().unwrap().0 = true;
        }))
        .unwrap();
        assert_eq!(q["query"]["filters"]["type_filters"]["filters"]["quality"]["min"], 14);
    }

    #[test]
    fn craft_base_check() {
        let data = crate::load_data().unwrap();
        let q: serde_json::Value = serde_json::from_str(&query(fixtures::NORMAL_ITEM, |st| assert!(st.base_mode))).unwrap();
        let f = &q["query"]["filters"]["type_filters"]["filters"];
        assert_eq!(f["rarity"]["option"], "normal");
        assert_eq!(f["ilvl"]["min"], 81);
        assert!(f.get("category").is_none());
        assert_eq!(q["query"]["type"], "Divine Crown");
        // Magic opens on the mod check and switches to the base check and back.
        let mut st = super::PanelState::from_text(fixtures::MAGIC_ITEM.into(), &data);
        assert!(st.base_on.is_some() && !st.base_mode);
        st.set_mode(true);
        let q = st.trade_query(&data).unwrap().to_json();
        assert_eq!(q["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"], "magic");
        assert!(st.filters.iter().all(|f| !f.enabled || (f.prop.is_none() && !f.pseudo)));
        st.set_mode(false);
        assert!(!st.by_base && !st.ilvl_on);
        assert!(super::PanelState::from_text(fixtures::RARE_ITEM.into(), &data).base_on.is_none());
    }

    #[test]
    fn rare_query() {
        let q = query(fixtures::RARE_ITEM, |st| {
            st.ilvl_on = true;
            st.by_base = true;
            st.filters.iter_mut().filter(|f| !f.pseudo && f.prop.is_none()).for_each(|f| f.enabled = true);
        });
        // Accuracy has a local and a global id, so it becomes a "count >= 1" group (as EE2).
        // Total and elemental DPS are on by default for this mostly-elemental bow.
        assert_eq!(q, r#"{"query":{"filters":{"equipment_filters":{"filters":{"dps":{"min":155.0},"edps":{"min":92.0}}},"misc_filters":{"filters":{"corrupted":{"option":"false"},"mirrored":{"option":"false"},"sanctified":{"option":"false"}}},"type_filters":{"filters":{"ilvl":{"min":80},"rarity":{"option":"nonunique"}}}},"stats":[{"filters":[{"id":"explicit.stat_3336890334","value":{"min":39.0}},{"id":"explicit.stat_709508406","value":{"min":28.0}},{"id":"explicit.stat_1037193709","value":{"min":9.0}},{"id":"explicit.stat_1263695895","value":{"min":13.0}}],"type":"and"},{"filters":[{"id":"explicit.stat_691932474","value":{"min":51.0}},{"id":"explicit.stat_803737631","value":{"min":51.0}}],"type":"count","value":{"min":1}}],"status":{"option":"securable"},"type":"Rider Bow"},"sort":{"price":"asc"}}"#);
    }

    #[test]
    fn helmet_query_shares_one_count_group() {
        // Four local/global stats in separate count groups: trade2 said "Query is too complex"; merged it accepted.
        let helm = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nArmour: 250 (augmented)\nEnergy Shield: 90 (augmented)\n--------\nItem Level: 81\n--------\n+45 to Armour\n+20 to maximum Energy Shield\n+120 to Accuracy Rating\n18% increased Rarity of Items found\n+80 to maximum Life\n+30% to Fire Resistance\n+25% to Cold Resistance\n+15 to Strength\n";
        let q: serde_json::Value = serde_json::from_str(&query(helm, |st| st.filters.iter_mut().for_each(|f| f.enabled = !f.pseudo))).unwrap();
        let stats = q["query"]["stats"].as_array().unwrap();
        assert_eq!(stats.len(), 2, "{q}");
        assert_eq!((stats[0]["filters"].as_array().unwrap().len(), stats[1]["filters"].as_array().unwrap().len()), (4, 8));
        assert_eq!(stats[1]["value"]["min"], 4);
    }

    #[test]
    fn rare_defaults_search_category_with_res_and_life() {
        // As EE2: any helmet, not this base; only total elemental resistance and life on, 10% under the roll.
        let helm = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nItem Level: 81\n--------\n+45 to Armour\n+80 to maximum Life\n+30% to Fire Resistance\n+25% to Cold Resistance\n+15 to Strength\n";
        let q = query(helm, |_| {});
        assert_eq!(q, r#"{"query":{"filters":{"misc_filters":{"filters":{"corrupted":{"option":"false"},"mirrored":{"option":"false"},"sanctified":{"option":"false"}}},"type_filters":{"filters":{"category":{"option":"armour.helmet"},"rarity":{"option":"nonunique"}}}},"stats":[{"filters":[{"id":"explicit.stat_3299347043","value":{"min":72.0}},{"id":"pseudo.pseudo_total_elemental_resistance","value":{"min":49.0}}],"type":"and"}],"status":{"option":"securable"}},"sort":{"price":"asc"}}"#);
        let q = query(helm, |st| st.by_base = true);
        assert!(q.contains(r#""type":"Heavy Crown""#) && !q.contains("category"), "{q}");
        // A single resistance still searches as total elemental.
        let q = query("Item Class: Rings\nRarity: Rare\nGale Loop\nRuby Ring\n--------\nItem Level: 75\n--------\n+30% to Cold Resistance\n", |_| {});
        assert!(q.contains(r#"{"id":"pseudo.pseudo_total_elemental_resistance","value":{"min":27.0}}"#), "{q}");
    }

    const RES_RING: &str = "Item Class: Rings\nRarity: Rare\nGale Loop\nRuby Ring\n--------\nItem Level: 75\n--------\n+25% to Fire Resistance (implicit)\n--------\n+12% to all Elemental Resistances\n+30% to Cold Resistance\n+17% to Chaos Resistance\n+40 to maximum Life\n+10 to Strength\n+5 to all Attributes\n";

    #[test]
    fn pseudo_totals() {
        let data = crate::load_data().unwrap();
        let st = super::PanelState::from_text(RES_RING.into(), &data);
        let rows: Vec<(&str, &str)> = st
            .filters
            .iter()
            .filter(|f| f.pseudo)
            .map(|f| (f.text.as_str(), f.min.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("+91% total Elemental Resistance", "81"),
                ("+108% total Resistance", "97"),
                ("+37% total to Fire Resistance", "33"),
                ("+42% total to Cold Resistance", "37"),
                ("+25 total to Attributes", "22"),
                ("+15 total to Strength", "13"),
            ]
        );
        let on: Vec<&str> = st.filters.iter().filter(|f| f.enabled).map(|f| f.text.as_str()).collect();
        assert_eq!(on, ["+17% to Chaos Resistance", "+40 to maximum Life", "+91% total Elemental Resistance"]);
    }

    #[test]
    fn pseudo_query() {
        let q = query(RES_RING, |st| {
            st.filters
                .iter_mut()
                .for_each(|f| f.enabled = f.text == "+108% total Resistance");
        });
        assert!(
            q.contains(r#"{"id":"pseudo.pseudo_total_resistance","value":{"min":97.0}}"#),
            "{q}"
        );
    }

    #[test]
    fn unique_query() {
        // Only the variable rolls are on by default; fixed unique mods add nothing to a search.
        let q = query(fixtures::UNIQUE_ITEM, |_| {});
        assert_eq!(q, r#"{"query":{"filters":{"misc_filters":{"filters":{"corrupted":{"option":"false"}}}},"name":"The Eternal Spark","stats":[{"filters":[{"id":"explicit.stat_4015621042","value":{"min":56.0}},{"id":"explicit.stat_1671376347","value":{"min":26.0}}],"type":"and"}],"status":{"option":"securable"},"type":"Crystal Focus"},"sort":{"price":"asc"}}"#);
    }

    #[test]
    fn hybrid_lines_toggle_together() {
        let data = crate::load_data().unwrap();
        let mut st = super::PanelState::from_text(fixtures::RARE_ITEM.into(), &data);
        st.filters.iter_mut().for_each(|f| f.enabled = false);
        let g: Vec<usize> = (0..st.filters.len()).filter(|&i| st.filters[i].hybrid.is_some()).collect();
        assert_eq!(g.len(), 2);
        assert_eq!(st.filters[g[0]].hybrid, st.filters[g[1]].hybrid);
        assert_eq!(st.filters[g[0]].hybrid_label, "\"of Radiance\" T1");
        st.toggle(g[1]);
        assert!(st.filters[g[0]].enabled && st.filters[g[1]].enabled);
        let q = st.trade_query(&data).unwrap().to_json().to_string();
        assert!(q.contains(r#""stats":[{"filters":[{"id":"explicit.stat_1263695895","value":{"min":13.0}}],"type":"and"},{"filters":[{"id":"explicit.stat_691932474""#), "{q}");
        st.toggle(g[0]);
        assert!(!st.filters[g[0]].enabled && !st.filters[g[1]].enabled);
        // A line already counted by the enabled total elemental pseudo stays off.
        let ring = "Item Class: Rings\nRarity: Rare\nGale Loop\nRuby Ring\n--------\nItem Level: 75\n--------\n{ Prefix Modifier \"Test\" (Tier: 2) — Life }\n+40(30-49) to maximum Life\n+30(26-30)% to Cold Resistance\n";
        let mut st = super::PanelState::from_text(ring.into(), &data);
        let on: Vec<(&str, bool)> = st.filters.iter().map(|f| (f.text.as_str(), f.enabled)).collect();
        assert_eq!(on, [("+40 to maximum Life", true), ("+30% to Cold Resistance", false), ("+30% total Elemental Resistance", true)]);
        st.toggle(0);
        st.toggle(0);
        assert!(st.filters[0].enabled && !st.filters[1].enabled);
    }

    #[test]
    fn card_is_compact_with_one_footer_line() {
        use eframe::egui;
        let data = crate::load_data().unwrap();
        // Default (folded) view of a rare weapon: was 472 points before folded sections took one line each.
        let mut st = super::PanelState::from_text(fixtures::HIGH_DAMAGE_RARE_ITEM.into(), &data);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(super::PANEL_W + 24.0, 1600.0));
        let mut h = 0.0;
        for _ in 0..3 {
            let mut o = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
                ui.set_width(super::PANEL_W);
                super::show(ui, &mut st, None, None, "Standard", true);
                h = ui.min_rect().height();
            });
            o.textures_delta.clear();
        }
        assert!(h <= 390.0, "card height {h}");
        // The GGG notice is shown whole, on one line, beside the raw-text link.
        let texts = panel_texts(&mut super::PanelState::from_text(fixtures::HIGH_DAMAGE_RARE_ITEM.into(), &data));
        let about = texts.iter().find(|t| t.1 == super::ABOUT).expect("full notice");
        assert!(about.0.height() < 16.0, "{:?}", about.0);
        let raw = texts.iter().find(|t| t.1 == "raw").expect("raw link");
        assert!((raw.0.center().y - about.0.center().y).abs() < 4.0 && raw.0.left() > about.0.right());
    }

    /// Text shapes of the panel after a few frames at overlay-like width.
    fn panel_texts(st: &mut super::PanelState) -> Vec<(eframe::egui::Rect, String)> {
        use eframe::egui;
        // Layout checks cover every row, so none is folded away.
        st.defaults.iter_mut().for_each(|d| d.0 = true);
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(super::PANEL_W + 24.0, 1600.0));
        let mut out = None;
        for _ in 0..3 {
            let mut o = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
                ui.set_width(super::PANEL_W);
                super::show(ui, st, None, None, "Standard", true);
            });
            o.textures_delta.clear();
            out = Some(o);
        }
        out.unwrap()
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((s.shape.visual_bounding_rect().intersect(s.clip_rect), t.galley.text().to_string())),
                _ => None,
            })
            .filter(|(r, _)| r.is_positive())
            .collect()
    }

    #[test]
    fn typing_into_min_chip() {
        use eframe::egui;
        let data = crate::load_data().unwrap();
        let mut st = super::PanelState::from_text(fixtures::RARE_ITEM.into(), &data);
        st.defaults.iter_mut().for_each(|d| d.0 = true);
        let i = st.filters.iter().position(|f| f.prop.is_none() && f.has_roll && !f.min.is_empty()).unwrap();
        let before = st.filters[i].min.clone();
        let ctx = egui::Context::default();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(super::PANEL_W + 24.0, 1600.0));
        let frame = |st: &mut super::PanelState, events: Vec<egui::Event>, focused: bool| {
            let mut o = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), events, focused, ..Default::default() }, |ui| {
                ui.set_width(super::PANEL_W);
                super::show(ui, st, None, None, "Standard", true);
            });
            o.textures_delta.clear();
            o
        };
        let mut chip = None;
        for _ in 0..3 {
            let o = frame(&mut st, vec![], false);
            chip = o.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == before && s.shape.visual_bounding_rect().left() > 200.0 => Some(s.shape.visual_bounding_rect().center()),
                _ => None,
            });
        }
        let p = chip.expect("min chip drawn");
        let press = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut st, vec![egui::Event::PointerMoved(p)], false);
        frame(&mut st, vec![press(true)], false);
        frame(&mut st, vec![press(false)], false);
        eprintln!("focus after click: {:?}", ctx.memory(|m| m.focused()));
        let key = |k, pressed| egui::Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
        let mut ev = vec![key(egui::Key::End, true), key(egui::Key::End, false)];
        for _ in 0..6 {
            ev.push(key(egui::Key::Backspace, true));
            ev.push(key(egui::Key::Backspace, false));
        }
        frame(&mut st, ev, true);
        frame(&mut st, vec![egui::Event::Text("7".into())], true);
        frame(&mut st, vec![], true);
        assert_eq!(st.filters[i].min, "7", "was {before}");
    }

    fn assert_no_overlap(texts: &[(eframe::egui::Rect, String)]) {
        for (i, a) in texts.iter().enumerate() {
            for b in &texts[i + 1..] {
                let o = a.0.intersect(b.0);
                assert!(o.width() < 1.0 || o.height() < 3.0, "text overlap {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn hybrid_block_text_never_overlaps() {
        let data = crate::load_data().unwrap();
        let mut st = super::PanelState::from_text(fixtures::RARE_ITEM.into(), &data);
        let g: Vec<usize> = (0..st.filters.len()).filter(|&i| st.filters[i].hybrid.is_some()).collect();
        st.filters[g[0]].enabled = true;
        st.filters[g[1]].enabled = false;
        let texts = panel_texts(&mut st);
        assert!(texts.iter().any(|t| t.1 == "Also matches the pure mod") && texts.iter().any(|t| t.1 == "\"of Radiance\" T1"));
        assert_no_overlap(&texts);
    }

    #[test]
    fn sections_never_overlap_and_chips_align() {
        let data = crate::load_data().unwrap();
        let helm = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nQuality: +10%\nArmour: 250 (augmented)\nEnergy Shield: 90 (augmented)\n--------\nItem Level: 81\n--------\n+45 to Armour (implicit)\n--------\n+20 to maximum Energy Shield\n+80 to maximum Life\n+30% to Fire Resistance\n+25% to Cold Resistance\n+15 to Strength (crafted)\n";
        for text in [fixtures::RARE_ITEM, fixtures::HIGH_DAMAGE_RARE_ITEM, helm] {
            let mut st = super::PanelState::from_text(text.into(), &data);
            // A maximum on one row must not move the min chips of the others.
            if let Some(f) = st.filters.iter_mut().find(|f| f.has_roll) {
                f.max = "999".into();
            }
            let texts = panel_texts(&mut st);
            for h in ["PROPERTIES", "EXPLICIT"] {
                assert!(texts.iter().any(|t| t.1 == h), "{h} missing in {texts:?}");
            }
            assert!(texts.iter().any(|t| t.1 == "all") && texts.iter().any(|t| t.1 == "reset"));
            assert_no_overlap(&texts);
            let mins: Vec<&str> = st.filters.iter().filter(|f| f.has_roll && !f.min.is_empty()).map(|f| f.min.as_str()).collect();
            let rights: Vec<f32> = texts.iter().filter(|t| t.0.left() > 200.0 && mins.contains(&t.1.as_str())).map(|t| t.0.right()).collect();
            assert!(rights.len() >= 3, "{rights:?}");
            let lo = rights.iter().copied().fold(f32::MAX, f32::min);
            // Right-aligned digits differ by up to 2px in their ink bounds.
            assert!(rights.iter().all(|r| (r - lo).abs() < 2.5), "{rights:?}");
        }
    }

    #[test]
    fn versus_equipped_never_overlaps() {
        let data = crate::load_data().unwrap();
        let old = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nArmour: 200 (augmented)\n--------\nItem Level: 81\n--------\n+40 to maximum Life\n+20% to Fire Resistance\n+10 to Strength\n+15% increased Rarity of Items found\n+30 to Accuracy Rating\n+5% to Lightning Resistance\n+20 to maximum Mana\n";
        let new = "Item Class: Helmets\nRarity: Rare\nDoom Brow\nHeavy Crown\n--------\nArmour: 250 (augmented)\nEnergy Shield: 40 (augmented)\n--------\nItem Level: 82\n--------\n+80 to maximum Life\n+30% to Fire Resistance\n+11% to Chaos Resistance\n+25 to Intelligence\n";
        let mut st = super::PanelState::from_text(new.into(), &data);
        st.versus = crate::compare::against(st.item.as_ref().unwrap(), &data, |s| (s == crate::compare::Slot::Helmet).then(|| old.to_string()));
        assert!(st.versus[0].rows.len() > 5);
        // The price card only carries the toggle; the diff lives in the side card.
        let texts = panel_texts(&mut st);
        assert!(texts.iter().any(|x| x.1 == "Compare"), "{texts:?}");
        assert!(!texts.iter().any(|x| x.1 == "+50 Armour"));
        assert_no_overlap(&texts);
        // The toolbar is one row: compare and the wiki links share a line.
        let row: Vec<f32> = ["Compare", "poe2db", "Wiki"].iter().map(|t| texts.iter().find(|x| x.1 == *t).unwrap().0.center().y).collect();
        assert!(row.iter().all(|y| (y - row[0]).abs() < 3.0), "{row:?}");
        // Nothing saved of this class: only the quiet save button.
        let mut empty = super::PanelState::from_text(new.into(), &data);
        let texts = panel_texts(&mut empty);
        assert!(texts.iter().any(|x| x.1 == "Set equipped") && !texts.iter().any(|x| x.1.contains("Nothing saved")), "{texts:?}");
        st.compare_open = true;
        use eframe::egui;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920.0, 1080.0));
        for x in [40.0, 1500.0] {
            let ctx = egui::Context::default();
            let mut rects = Vec::new();
            let mut o = None;
            for _ in 0..3 {
                let out = ctx.run_pass(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                    rects = super::overlay(ctx, egui::pos2(x, 40.0), &mut st, None, None, "Standard", false).0;
                });
                let mut out = out;
                out.textures_delta.clear();
                o = Some(out);
            }
            assert_eq!(rects.len(), 2);
            let (price, card) = (rects[0], rects[1]);
            assert!(!price.intersects(card), "{price:?} {card:?}");
            assert!(screen.contains_rect(card), "{card:?}");
            assert_eq!(card.left() > price.right(), x < 1000.0);
            let texts: Vec<_> = o.unwrap().shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((s.shape.visual_bounding_rect().intersect(s.clip_rect), t.galley.text().to_string())),
                _ => None,
            }).filter(|(r, _)| r.is_positive() && card.contains_rect(*r)).collect();
            for t in ["VS EQUIPPED", "+40 life,", "Set as equipped", "+50 Armour"] {
                assert!(texts.iter().any(|x| x.1 == t), "{t} missing in {texts:?}");
            }
            assert!(texts.iter().any(|x| x.1.ends_with(" more")));
            assert_no_overlap(&texts);
        }
    }

    fn props(text: &str) -> Vec<(super::Prop, f64, bool, bool)> {
        let data = crate::load_data().unwrap();
        let it = poex2_parser::parse(text, &data).unwrap();
        super::props(&it).into_iter().map(|p| (p.prop, (p.value * 100.0).round() / 100.0, p.on, p.q20)).collect()
    }

    #[test]
    fn weapon_dps_at_20_quality() {
        use super::Prop::*;
        let bow = "Item Class: Bows\nRarity: Rare\nDoom Bane\nRider Bow\n--------\nQuality: +10%\nPhysical Damage: 50-100\nLightning Damage: 10-30 (lightning)\nCritical Hit Chance: 5.00%\nAttacks per Second: 1.20\n--------\nItem Level: 80\n--------\n+57 to Accuracy Rating\n";
        // Phys 75 at Q10 is 81.82 at Q20: pDPS 98.18; eDPS 24 is not scaled.
        assert_eq!(props(bow), [(Dps, 122.18, true, true), (Pdps, 98.18, true, true), (Edps, 24.0, true, false), (Aps, 1.2, false, false), (Crit, 5.0, false, false)]);
        // Corrupted: quality can no longer change, nothing is scaled.
        let corrupted = bow.replace("+57 to Accuracy Rating\n", "+57 to Accuracy Rating\n--------\nCorrupted\n");
        assert_eq!(props(&corrupted)[1], (Pdps, 90.0, true, false));
        // Mostly elemental: pDPS off. Quality above 20 stays as it is.
        let ele = fixtures::RARE_ITEM;
        assert_eq!(props(ele)[..3], [(Dps, 173.04, true, true), (Pdps, 69.84, false, true), (Edps, 103.2, true, false)]);
        let q29 = props(fixtures::HIGH_DAMAGE_RARE_ITEM);
        assert!(q29.iter().all(|p| !p.3), "{q29:?}");
        // Pure physical: no total row (as EE2); a wand-like category keeps pDPS off.
        let staff = "Item Class: Quarterstaves\nRarity: Rare\nX\nWrapped Quarterstaff\n--------\nQuality: +20%\nPhysical Damage: 10-20\nAttacks per Second: 1.40\n--------\nItem Level: 80\n";
        assert_eq!(props(staff)[0], (Pdps, 21.0, true, false));
    }

    #[test]
    fn defences_at_20_quality() {
        use super::Prop::*;
        let helm = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nArmour: 250 (augmented)\nEnergy Shield: 90 (augmented)\n--------\nItem Level: 81\n";
        // Armour and energy shield on one base: neither alone says what it is worth (EE2).
        assert_eq!(props(helm), [(Armour, 300.0, false, true), (EnergyShield, 108.0, false, true)]);
        let shield = "Item Class: Shields\nRarity: Rare\nX\nEffigial Tower Shield\n--------\nQuality: +20%\nBlock chance: 26%\nArmour: 150\n--------\nItem Level: 81\n";
        assert_eq!(props(shield), [(Armour, 150.0, true, false), (Block, 26.0, false, false)]);
        assert!(props(fixtures::UNIQUE_ITEM).is_empty(), "EE2 leaves unique defences out");
    }

    #[test]
    fn property_query_uses_equipment_filters() {
        let helm = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nArmour: 250 (augmented)\nEnergy Shield: 90 (augmented)\n--------\nItem Level: 81\n";
        let q: serde_json::Value = serde_json::from_str(&query(helm, |st| st.filters.iter_mut().filter(|f| f.prop.is_some()).for_each(|f| f.enabled = true))).unwrap();
        assert_eq!(q["query"]["filters"]["equipment_filters"], serde_json::json!({ "filters": { "ar": { "min": 270.0 }, "es": { "min": 97.0 } } }));
        let q: serde_json::Value = serde_json::from_str(&query(fixtures::RARE_ITEM, |st| {
            let f = st.filters.iter_mut().find(|f| f.prop == Some(super::Prop::Dps)).unwrap();
            f.max = "200".into();
        }))
        .unwrap();
        assert_eq!(q["query"]["filters"]["equipment_filters"], serde_json::json!({ "filters": { "dps": { "min": 155.0, "max": 200.0 }, "edps": { "min": 92.0 } } }));
    }

    #[test]
    fn quick_actions() {
        let data = crate::load_data().unwrap();
        let mut st = super::PanelState::from_text(fixtures::RARE_ITEM.into(), &data);
        let on = |st: &super::PanelState| st.filters.iter().filter(|f| f.enabled).map(|f| f.text.clone()).collect::<Vec<_>>();
        let defaults = on(&st);
        assert_eq!(defaults, ["Total DPS: 173", "Elemental DPS: 103"]);
        st.set_all(true);
        assert_eq!(on(&st).len(), st.filters.len());
        st.set_all(false);
        assert!(on(&st).is_empty());
        st.filters[0].min = "1".into();
        st.filters[0].max = "2".into();
        st.reset();
        assert_eq!(on(&st), defaults);
        assert!(st.filters[0].max.is_empty() && st.filters[0].min != "1");
        // A unique keeps its fixed mods out of "all".
        let mut st = super::PanelState::from_text(fixtures::UNIQUE_ITEM.into(), &data);
        st.set_all(true);
        assert!(st.filters.iter().all(|f| f.enabled == f.variable()));
    }

    const MAGEBLOOD: &str = "Item Class: Belts\nRarity: Unique\nMageblood\nUtility Belt\n--------\nRequires: Level 55\n--------\nItem Level: 82\n--------\nHas 3 Charm Slots (implicit)\n20% of Flask Recovery applied Instantly (implicit)\n--------\nLegacy of Topaz\nLegacy of Basalt\nLegacy of Topaz\nLegacy of Gold\nAll Mage's Legacies have 35% increased effect per duplicate Mage's Legacy you have\n--------\nThe blood of the Mages runs thick\n";

    #[test]
    fn mageblood_query() {
        // Legacies are the variant: on by default, duplicates merged and searched with a count min.
        let data = crate::load_data().unwrap();
        let st = super::PanelState::from_text(MAGEBLOOD.into(), &data);
        let rows: Vec<(&str, bool, Option<f64>)> = st.filters.iter().map(|f| (f.text.as_str(), f.enabled, f.option)).collect();
        assert_eq!(rows[2..5], [("Legacy of Topaz \u{d7}2", true, Some(14.0)), ("Legacy of Basalt", true, Some(2.0)), ("Legacy of Gold", true, Some(5.0))]);
        assert!(!rows[0].1 && !rows[1].1, "implicits stay off");
        let q = query(MAGEBLOOD, |_| {});
        assert_eq!(q, r#"{"query":{"filters":{"misc_filters":{"filters":{"corrupted":{"option":"false"}}}},"name":"Mageblood","stats":[{"filters":[{"id":"explicit.stat_264262054|14","value":{"min":2.0}},{"id":"explicit.stat_264262054|2"},{"id":"explicit.stat_264262054|5"},{"id":"explicit.stat_3874491706","value":{"min":35.0}}],"type":"and"}],"status":{"option":"securable"},"type":"Utility Belt"},"sort":{"price":"asc"}}"#);
    }

    #[test]
    fn unidentified_unique_query() {
        let text = "Item Class: Amulets\nRarity: Unique\nStellar Amulet\n--------\nItem Level: 79\n--------\nUnidentified\n";
        let q = query(text, |_| {});
        assert!(q.contains(r#""type":"Stellar Amulet""#) && q.contains(r#""rarity":{"option":"unique"}"#) && !q.contains(r#""name""#), "{q}");
        let q = query(text, |st| st.guess = Some("Astramentis".into()));
        assert!(q.contains(r#""name":"Astramentis""#), "{q}");
    }

    #[test]
    fn shape_ignores_numbers() {
        assert_eq!(super::shape("+4.4% to Critical Hit Chance"), "+#% to Critical Hit Chance");
        assert_eq!(super::shape("Adds 32 to 59 Physical Damage"), super::shape("Adds 1 to 2 Physical Damage"));
    }
}

#[cfg(test)]
mod other_league_tests {
    use super::*;

    fn unique(name: &str, base: &str, div: f64) -> PriceEntry {
        PriceEntry {
            kind: Kind::Unique,
            category: String::new(),
            id: name.into(),
            name: name.into(),
            base_type: Some(base.into()),
            value_divine: div,
            value_exalted: None,
            volume: None,
            listings: Some(3),
            sparkline: vec![],
            icon: None,
            implicits: vec![],
            mods: vec![],
            flavour: None,
            fallback: false,
        }
    }

    #[test]
    fn guesses_match_base_dearest_first() {
        let entries = vec![unique("A", "Stellar Amulet", 0.1), unique("B", "Gold Ring", 9.0), unique("C", "stellar amulet", 2.0), unique("D", "Stellar Amulets", 5.0)];
        let snap = PriceSnapshot { league: "L".into(), source: String::new(), fetched_at: 0, divine_in_exalted: Some(100.0), entries };
        let g = guesses(&snap, "Stellar Amulet");
        assert_eq!(g.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["C", "A"]);
        assert_eq!((g[0].price, g[1].price), ((2.0, "div"), (10.0, "ex")));
        assert!(guesses(&snap, "Heavy Belt").is_empty());
    }

    #[test]
    fn stack_totals() {
        let ex = ExchangeSnapshot {
            league: "L".into(),
            hour: 0,
            pairs: vec![poex2_types::ExchangePair { a: "Exalted Orb".into(), b: "Orb of Annulment".into(), a_id: "x".into(), b_id: "y".into(), volume_a: 1, volume_b: 1, low: 0.01, high: 0.02, stock_a: 0, stock_b: 0 }],
        };
        // Annulment is the second side: 50 to 100 exalted each.
        let r = flip::rates_for(&ex, "Orb of Annulment");
        assert_eq!((r[0].buy, r[0].sell), (50.0, 100.0));
        assert_eq!(stack_total(12, Some(80.0), r.first()), (Some(960.0), Some((600.0, 1200.0))));
        assert_eq!(stack_total(3, None, None), (None, None));
    }

    #[test]
    fn notice_only_for_other_league() {
        let snap = PriceSnapshot { league: "Standard".into(), source: String::new(), fetched_at: 0, divine_in_exalted: None, entries: vec![] };
        assert_eq!(other_league(Some(&snap), "Fate"), Some("Showing Standard prices while Fate loads".into()));
        assert_eq!(other_league(Some(&snap), "Standard"), None);
        assert_eq!(other_league(None, "Fate"), None);
    }

    #[test]
    fn tolerance_lowers_the_minimum() {
        assert_eq!(super::loosen_by(100.0, false, 0), "100");
        assert_eq!(super::loosen_by(100.0, false, 10), "90");
        assert_eq!(super::loosen_by(100.0, false, 25), "75");
        assert_eq!(super::loosen_by(1.55, true, 0), "1.5");
    }
}

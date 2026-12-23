//! Craft page: browse bases and the mods each can get (regular, desecrated, corruption,
//! bloodmark) with tier ladders and pool shares, plus the essences and augments that fit it
//! (data from data/mods.json, data/essences.json and data/augments.json).
use crate::reveal::{self, Base, Db, lord_tint, pretty_tag};
use crate::theme::{self, ACCENT, BRONZE, FAINT, GOLD_LIGHT, LINE, MUTED, SP_L, SP_M, SP_S, TEXT, WELL, cinzel, cinzel_b, plated, semi, txt};
use eframe::egui::{self, Align, Color32, FontId, Id, Layout, Margin, Rect, Sense, Stroke, pos2, vec2};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use crate::craftsim::{Amount, cost, price};
use poex2_types::PriceSnapshot;
use std::sync::{Arc, OnceLock};

const GROUPS: [(&str, &[&str]); 4] = [
    ("Weapons", &["Claw", "Dagger", "Wand", "One Hand Sword", "One Hand Axe", "One Hand Mace", "Sceptre", "Spear", "Flail", "Talisman", "Bow", "Crossbow", "Staff", "Warstaff", "Two Hand Sword", "Two Hand Axe", "Two Hand Mace", "TrapTool"]),
    ("Armour", &["Body Armour", "Helmet", "Gloves", "Boots"]),
    ("Off-hand", &["Quiver", "Focus", "Buckler", "Targe", "CrestShield", "TowerShield"]),
    ("Jewellery", &["Amulet", "Ring", "Belt"]),
];
const LIST_W: f32 = 264.0;
/// Below this page width (a window of about 1100) the mod lists stack and the base list can fold away.
const NARROW_W: f32 = 860.0;
/// A single pool this small fits one column.
const FEW_MODS: usize = 6;
const IMPLICIT: Color32 = Color32::from_rgb(0x9C, 0xA8, 0xE8);
const STR: Color32 = Color32::from_rgb(0xC8, 0x5A, 0x4A);
const DEX: Color32 = Color32::from_rgb(0x7F, 0xB8, 0x6A);
const INT: Color32 = Color32::from_rgb(0x6A, 0x8F, 0xD8);
const MAX_ILVL: u32 = 100;

fn class_name(c: &str) -> &str {
    match c {
        "Warstaff" => "Quarterstaff",
        "TowerShield" => "Tower Shield",
        "CrestShield" => "Crest Shield",
        "TrapTool" => "Trap",
        c => c,
    }
}

/// The tiers of one mod family (same domain, group, affix and text) that can spawn on a base,
/// highest level first, with their spawn weights.
pub struct Family {
    pub prefix: bool,
    pub tiers: Vec<(usize, f64)>,
}

impl Family {
    /// Index into `tiers` of the best tier an item of `ilvl` can roll.
    pub fn best(&self, db: &Db, ilvl: u32) -> Option<usize> {
        self.tiers.iter().position(|(i, _)| db.mods[*i].level <= ilvl)
    }

    pub fn weight(&self, db: &Db, ilvl: u32) -> f64 {
        self.tiers.iter().filter(|(i, _)| db.mods[*i].level <= ilvl).map(|(_, w)| w).sum()
    }
}

pub fn families(db: &Db, tags: &[String], domain: &str) -> Vec<Family> {
    let mut by: HashMap<_, Vec<(usize, f64)>> = HashMap::new();
    for (i, m) in db.mods.iter().enumerate().filter(|(_, m)| m.domain == domain) {
        let w = m.weight(tags);
        if w > 0.0 {
            by.entry((m.group.as_str(), m.affix.as_str(), m.text.as_str(), m.lord.as_deref())).or_default().push((i, w));
        }
    }
    let mut out: Vec<Family> = by
        .into_iter()
        .map(|((_, affix, _, _), mut tiers)| {
            tiers.sort_by(|a, b| db.mods[b.0].level.cmp(&db.mods[a.0].level).then(a.0.cmp(&b.0)));
            Family { prefix: affix == "prefix", tiers }
        })
        .collect();
    out.sort_by_key(|f| f.tiers[0].0);
    out
}

/// Share of the affix pool for each family at `ilvl` (0 when it cannot roll there).
pub fn shares(db: &Db, fams: &[Family], ilvl: u32) -> Vec<f64> {
    let w: Vec<f64> = fams.iter().map(|f| f.weight(db, ilvl)).collect();
    let total = |p: bool| fams.iter().zip(&w).filter(|(f, _)| f.prefix == p).map(|(_, w)| w).sum::<f64>();
    let (tp, ts) = (total(true), total(false));
    fams.iter().zip(&w).map(|(f, w)| { let t = if f.prefix { tp } else { ts }; if t > 0.0 { w / t } else { 0.0 } }).collect()
}

/// A "#" template with each number's range: "+# to Strength", [[5, 8]] -> "+(5–8) to Strength".
pub fn filled(text: &str, ranges: &[[f64; 2]]) -> String {
    let mut out = String::new();
    let mut r = ranges.iter();
    for ch in text.chars() {
        match (ch, if ch == '#' { r.next() } else { None }) {
            (_, Some([a, b])) if a == b => out.push_str(&theme::num(*a)),
            (_, Some([a, b])) => out.push_str(&format!("({}\u{2013}{})", theme::num(a.min(*b)), theme::num(a.max(*b)))),
            _ => out.push(ch),
        }
    }
    out
}

fn ranges_only(ranges: &[[f64; 2]]) -> String {
    ranges.iter().map(|[a, b]| if a == b { theme::num(*a) } else { format!("{}\u{2013}{}", theme::num(a.min(*b)), theme::num(a.max(*b))) }).collect::<Vec<_>>().join(" \u{b7} ")
}

#[derive(Deserialize)]
pub struct Augment {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub level: Option<u32>,
    pub fx: Vec<Effect>,
}

/// What an augment does in one set of base classes.
#[derive(Deserialize)]
pub struct Effect {
    pub classes: Vec<String>,
    pub text: Vec<String>,
    #[serde(default)]
    pub bonded: Vec<String>,
}

pub fn augments() -> &'static [Augment] {
    static A: OnceLock<Vec<Augment>> = OnceLock::new();
    A.get_or_init(|| serde_json::from_slice(&crate::data_file("augments.json", include_bytes!("../data/augments.json"))).unwrap_or_else(|e| {
        eprintln!("augments.json: {e}");
        Vec::new()
    }))
}

#[derive(Deserialize)]
pub struct Essence {
    pub name: String,
    pub tier: String,
    /// What using it does, e.g. "Upgrades a Magic item to a Rare item, adding a guaranteed modifier".
    pub action: String,
    pub fx: Vec<Effect>,
}

pub fn essences() -> &'static [Essence] {
    static E: OnceLock<Vec<Essence>> = OnceLock::new();
    E.get_or_init(|| serde_json::from_slice(&crate::data_file("essences.json", include_bytes!("../data/essences.json"))).unwrap_or_else(|e| {
        eprintln!("essences.json: {e}");
        Vec::new()
    }))
}

/// Tier key in essences.json and its label.
const ESSENCE_TIERS: [(&str, &str); 6] = [("Lesser", "Lesser"), ("Essence", "Normal"), ("Greater", "Greater"), ("Perfect", "Perfect"), ("Special", "Special"), ("Alloy", "Alloy")];

/// Essences that work on a base class with their effect there, in ESSENCE_TIERS order.
pub fn essences_for<'a>(all: &'a [Essence], class: &str) -> Vec<(&'a Essence, &'a Effect)> {
    let mut out: Vec<_> = all.iter().filter_map(|e| Some((e, e.fx.iter().find(|f| f.classes.iter().any(|c| c == class))?))).collect();
    out.sort_by_key(|(e, _)| ESSENCE_TIERS.iter().position(|(t, _)| *t == e.tier).unwrap_or(ESSENCE_TIERS.len()));
    out
}

/// Chance a desecrated reveal offers family `f` (any of its tiers) on an item with `tags` at
/// `ilvl`, under `omens`; the reveal's model, with the family's tiers as one option.
pub fn reveal_odds(db: &Db, tags: &[String], ilvl: u32, f: &Family, omens: &reveal::Omens) -> f64 {
    let key = |i: usize| {
        let m = &db.mods[i];
        (m.group.as_str(), m.text.as_str(), m.lord.as_deref())
    };
    let me = key(f.tiers[0].0);
    let mut opts: Vec<(_, f64)> = Vec::new();
    for (i, w) in reveal::pool(db, &db.mods[f.tiers[0].0].affix, tags, ilvl, &[], omens) {
        match opts.iter_mut().find(|(k, _)| *k == key(i)) {
            Some((_, t)) => *t += w,
            None => opts.push((key(i), w)),
        }
    }
    let Some(at) = opts.iter().position(|(k, _)| *k == me) else { return 0.0 };
    reveal::offer_chance(&opts.iter().map(|o| o.1).collect::<Vec<_>>(), at, reveal::OFFERED)
}

/// The bone that desecrates a class, and whether lord omens work there (weapons and jewellery).
pub(crate) fn bone(class: &str) -> (&'static str, bool) {
    match class {
        "Amulet" | "Ring" | "Belt" => ("Collarbone", true),
        c if c == "Quiver" || GROUPS[0].1.contains(&c) => ("Jawbone", true),
        _ => ("Rib", false),
    }
}

/// A tag as a chip label: conqueror tags by faction ("Ezomyte"), internal ones hidden.
fn tag_label(t: &str) -> Option<String> {
    if let Some(f) = t.strip_prefix("conquerors_").and_then(|r| r.strip_suffix("_mod")) {
        return Some(pretty_tag(f));
    }
    (!t.ends_with("_mod") && !matches!(t, "blue_herring" | "mutatedunique_vaal" | "chaos_warband" | "default")).then(|| pretty_tag(t))
}

const KINDS: [&str; 5] = ["Rune", "Soul Core", "Idol", "Abyssal Eye", "Congealed Mist"];

/// Named runes (Thrud's Might, Breath of Aldur...), ones that destroy sockets and ones with no
/// level: niche, listed last under "Other".
fn special(a: &Augment, e: &Effect) -> bool {
    a.level.is_none() || (a.kind == "Rune" && (a.name.contains('\'') || a.name.contains(" of Aldur") || e.text.iter().any(|t| t.starts_with("Destroys"))))
}

/// Augments that fit a base class with their effect there, in KINDS order, special runes last,
/// then level and name.
pub fn augments_for<'a>(all: &'a [Augment], class: &str) -> Vec<(&'a Augment, &'a Effect)> {
    let mut out: Vec<_> = all.iter().filter_map(|a| Some((a, a.fx.iter().find(|e| e.classes.iter().any(|c| c == class))?))).collect();
    out.sort_by_key(|(a, e)| (KINDS.iter().position(|k| *k == a.kind).unwrap_or(KINDS.len()), special(a, e), a.level.unwrap_or(0), a.name.clone()));
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Regular,
    Desecrated,
    Essence,
    Corrupted,
    Bloodmark,
    Augments,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Regular, Tab::Desecrated, Tab::Essence, Tab::Corrupted, Tab::Bloodmark, Tab::Augments];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Regular => "Regular",
            Tab::Desecrated => "Desecrated",
            Tab::Essence => "Essence",
            Tab::Corrupted => "Corrupted",
            Tab::Bloodmark => "Bloodmark",
            Tab::Augments => "Augments",
        }
    }

    /// Index into `View::fams` for the tabs that list mod families.
    fn fams(self) -> Option<usize> {
        match self {
            Tab::Regular => Some(0),
            Tab::Desecrated => Some(1),
            Tab::Corrupted => Some(2),
            Tab::Bloodmark => Some(3),
            _ => None,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tab::Regular => "Regular prefixes and suffixes, as currency like an Exalted Orb adds them",
            Tab::Desecrated => "Mods a desecrated reveal can offer on this base",
            Tab::Essence => "Essences that work on this base and the mod each adds here",
            Tab::Corrupted => "Enchantments a Vaal Orb's corruption can add to this base",
            Tab::Bloodmark => "Bloodmark suffixes (\u{201c}of Blood\u{201d}) this base can get",
            Tab::Augments => "Runes, soul cores, idols and abyssal eyes that fit this base's sockets, and what they do here",
        }
    }
}

const DOMAINS: [&str; 4] = ["item", "desecrated", "corrupted", "bloodmark"];

/// Everything the page lists for one base, built when the base changes.
struct View {
    base: String,
    fams: [Vec<Family>; 4],
    ess: Vec<(&'static Essence, &'static Effect)>,
    augs: Vec<(&'static Augment, &'static Effect)>,
}

impl View {
    fn new(db: &Db, name: &str, base: &Base) -> Self {
        Self { base: name.to_string(), fams: DOMAINS.map(|d| families(db, &base.tags, d)), ess: essences_for(essences(), &base.class), augs: augments_for(augments(), &base.class) }
    }

    fn count(&self, tab: Tab) -> usize {
        match tab {
            Tab::Essence => self.ess.len(),
            Tab::Augments => self.augs.len(),
            t => self.fams[t.fams().unwrap()].len(),
        }
    }
}

pub struct Craft {
    query: String,
    pub base: Option<String>,
    class: Option<String>,
    ilvl: String,
    filter: String,
    pub tab: Tab,
    tag: Option<String>,
    pub open: HashSet<usize>,
    view: Option<View>,
    all_tags: bool,
    /// Scroll the open class or picked base into view once.
    reveal: bool,
    pub simulate: bool,
    sim: Option<crate::craftsim::Sim>,
    pub prices: Option<Arc<poex2_types::PriceSnapshot>>,
    narrow: bool,
    /// On a narrow page, the base list shows beside a picked base only when opened.
    list_open: bool,
}

impl Default for Craft {
    fn default() -> Self {
        Self { query: String::new(), base: None, class: None, ilvl: "82".into(), filter: String::new(), tab: Tab::Regular, tag: None, open: HashSet::new(), view: None, all_tags: false, reveal: false, simulate: false, sim: None, prices: None, narrow: false, list_open: false }
    }
}

impl Craft {
    fn ilvl(&self) -> u32 {
        self.ilvl.trim().parse::<u32>().map_or(82, |v| v.clamp(1, MAX_ILVL))
    }

    pub fn select(&mut self, base: &str) {
        self.base = Some(base.to_string());
        self.open.clear();
        self.list_open = false;
        if let Ok(db) = reveal::db() {
            self.class = db.bases.get(base).map(|b| b.class.clone());
            self.reveal = true;
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let db = match reveal::db() {
            Ok(db) => db,
            Err(e) => return theme::status(ui, theme::RED, &format!("Mod data could not be read: {e}")),
        };
        let h = ui.available_height();
        self.narrow = ui.available_width() < NARROW_W;
        let folded = self.narrow && self.base.is_some() && !self.list_open;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if !folded {
                ui.allocate_ui_with_layout(vec2(LIST_W, h), Layout::top_down(Align::Min), |ui| {
                    ui.set_min_size(vec2(LIST_W, h));
                    self.browser(ui, db);
                });
                let r = ui.available_rect_before_wrap();
                ui.painter().vline(r.left() + SP_L - 0.5, r.top()..=r.top() + h, Stroke::new(1.0, LINE));
                ui.add_space(SP_L * 2.0);
            }
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w, h), Layout::top_down(Align::Min), |ui| {
                ui.set_min_size(vec2(w, h));
                if folded {
                    if theme::button(ui, "Change base", theme::Btn::Secondary, true, 0.0).on_hover_text("Show the base list").clicked() {
                        self.list_open = true;
                    }
                    ui.add_space(SP_S);
                }
                self.detail(ui, db);
            });
        });
    }

    fn browser(&mut self, ui: &mut egui::Ui, db: &Db) {
        let fold = self.narrow && self.base.is_some();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            theme::input(ui, &mut self.query, Id::unique("craft_base_search"), "Search bases", LIST_W - if fold { 58.0 } else { 22.0 });
            if fold && theme::button(ui, "\u{2039}", theme::Btn::Ghost, true, 30.0).on_hover_text("Hide the base list").clicked() {
                self.list_open = false;
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (k, c) in [("Str", STR), ("Dex", DEX), ("Int", INT)] {
                let (r, _) = ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                theme::diamond(ui.painter(), r.center(), 2.6, c.gamma_multiply(0.85));
                ui.label(txt(k, 10.5, FAINT));
            }
            ui.label(txt("\u{b7} number = drop level", 10.5, FAINT));
        });
        ui.add_space(4.0);
        let needle = self.query.trim().to_lowercase();
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("craft_bases").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if !needle.is_empty() {
                let mut hits: Vec<(&String, &Base)> = db.bases.iter().filter(|(n, b)| GROUPS.iter().any(|(_, cs)| cs.contains(&b.class.as_str())) && n.to_lowercase().contains(&needle)).collect();
                hits.sort_by(|a, b| a.1.level.cmp(&b.1.level).then(a.0.cmp(b.0)));
                if hits.is_empty() {
                    ui.add_space(SP_S);
                    ui.label(txt("No base matches.", 12.0, FAINT));
                }
                for (n, b) in hits.into_iter().take(300) {
                    if base_row(ui, n, b, Some(class_name(&b.class)), self.base.as_ref() == Some(n)).clicked() {
                        pick = Some(n.clone());
                    }
                }
                return;
            }
            for (group, classes) in GROUPS {
                ui.add_space(SP_S);
                theme::subheading(ui, group, 2.0);
                ui.add_space(2.0);
                for class in classes {
                    let mut bases: Vec<(&String, &Base)> = db.bases.iter().filter(|(_, b)| b.class == *class).collect();
                    if bases.is_empty() {
                        continue;
                    }
                    let open = self.class.as_deref() == Some(class);
                    let r = class_row(ui, class_name(class), bases.len(), open);
                    if r.clicked() {
                        self.class = if open { None } else { Some(class.to_string()) };
                    }
                    if open {
                        let has_base = self.base.as_ref().is_some_and(|n| db.bases.get(n).is_some_and(|b| b.class == *class));
                        if self.reveal && !has_base {
                            r.scroll_to_me(Some(Align::Min));
                            self.reveal = false;
                        }
                        bases.sort_by(|a, b| a.1.level.cmp(&b.1.level).then(a.0.cmp(b.0)));
                        for (n, b) in bases {
                            let on = self.base.as_ref() == Some(n);
                            let r = base_row(ui, n, b, None, on);
                            if on && self.reveal {
                                r.scroll_to_me(Some(Align::Center));
                                self.reveal = false;
                            }
                            if r.clicked() {
                                pick = Some(n.clone());
                            }
                        }
                        ui.add_space(4.0);
                    }
                }
            }
            ui.add_space(SP_M);
        });
        if let Some(n) = pick {
            self.select(&n);
            self.reveal = false;
        }
    }

    fn detail(&mut self, ui: &mut egui::Ui, db: &'static Db) {
        let Some((name, base)) = self.base.as_ref().and_then(|n| db.bases.get_key_value(n)) else {
            ui.add_space(SP_L * 3.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("Pick a base").font(cinzel(theme::T_TITLE + 2.0)).color(MUTED));
                ui.add_space(SP_S);
                ui.label(txt("Open an item class on the left and pick a base, or search for one, to see every mod it can roll.", 12.5, FAINT));
            });
            return;
        };
        if self.view.as_ref().is_none_or(|v| v.base != *name) {
            self.view = Some(View::new(db, name, base));
        }
        let view = self.view.as_ref().unwrap();
        if view.count(self.tab) == 0 {
            self.tab = Tab::ALL.into_iter().find(|t| view.count(*t) > 0).unwrap_or(Tab::Regular);
            self.open.clear();
        }
        let ilvl = self.ilvl();
        header(ui, name, base);
        ui.add_space(SP_M);
        // One row of tabs; narrow windows scroll it sideways rather than wrapping.
        egui::ScrollArea::horizontal().id_salt("craft_tabs").show(ui, |ui| ui.horizontal(|ui| {
            let compact = ui.available_width() < 780.0;
            ui.spacing_mut().item_spacing.x = if compact { 0.0 } else { 2.0 };
            let size = if compact { 10.0 } else { 11.5 };
            for t in Tab::ALL {
                let n = view.count(t);
                if n > 0 && theme::tab(ui, t.label(), Some(n), !self.simulate && self.tab == t, size).on_hover_text(t.hint()).clicked() && (self.simulate || self.tab != t) {
                    self.tab = t;
                    self.tag = None;
                    self.open.clear();
                    self.simulate = false;
                }
            }
        }));
        ui.add_space(SP_S);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SP_S;
            ui.set_min_height(30.0);
            if self.simulate || !matches!(self.tab, Tab::Augments | Tab::Essence) {
                ui.label(txt("Item level", 12.0, MUTED));
                if theme::value_chip(ui, &mut self.ilvl, Id::unique("craft_ilvl"), "82", 1.0).on_hover_text("Mods need this item level; higher tiers are dimmed. Scroll to step, Shift for 10.").changed() {
                    let v = self.ilvl.trim().parse::<u32>();
                    if let Ok(v) = v && v > MAX_ILVL {
                        self.ilvl = MAX_ILVL.to_string();
                    }
                }
                ui.add_space(SP_L);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.simulate { "Back to mods" } else { "Simulate" };
                if theme::button(ui, label, if self.simulate { theme::Btn::Ghost } else { theme::Btn::Secondary }, true, 0.0).on_hover_text("Craft a virtual item with currency, essences, bones and omens").clicked() {
                    self.simulate = !self.simulate;
                }
                if self.simulate {
                    return;
                }
                ui.add_space(SP_S);
                theme::input(ui, &mut self.filter, Id::unique("craft_mod_filter"), match self.tab {
                    Tab::Augments => "Filter augments",
                    Tab::Essence => "Filter essences",
                    _ => "Filter mods",
                }, 200.0_f32.min(ui.available_width()));
            });
        });
        if self.simulate {
            ui.add_space(SP_S);
            if self.sim.as_ref().is_none_or(|s| !s.is_for(name, ilvl)) {
                self.sim = Some(crate::craftsim::Sim::new(name, ilvl));
            }
            let prices = self.prices.clone();
            return self.sim.as_mut().unwrap().show(ui, db, base, &view.fams[0], prices.as_deref());
        }
        let needle = self.filter.trim().to_lowercase();
        let tab = self.tab;
        if tab == Tab::Augments {
            ui.add_space(SP_S);
            return augment_list(ui, &view.augs, &needle, class_name(&base.class), self.prices.as_deref(), self.narrow);
        }
        if tab == Tab::Essence {
            ui.add_space(SP_S);
            return essence_list(ui, &view.ess, &needle, &mut self.tag, self.prices.as_deref(), self.narrow);
        }
        let Some(k) = tab.fams() else { return };
        // The mods the tag chips and filters look at: each family's top tier.
        let tops: Vec<usize> = view.fams[k].iter().map(|f| f.tiers[0].0).collect();
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for i in &tops {
            for t in db.mods[*i].tags.iter().filter(|t| tag_label(t).is_some()) {
                match counts.iter_mut().find(|(n, _)| n == t) {
                    Some((_, n)) => *n += 1,
                    None => counts.push((t, 1)),
                }
            }
        }
        let set = |t: &str| tops.iter().copied().filter(|i| db.mods[*i].tags.iter().any(|x| x == t)).collect::<Vec<_>>();
        let sets: Vec<_> = counts.iter().map(|(t, _)| (t.to_string(), set(t))).collect();
        let keep = distinct_tags(&sets);
        let mut at = 0;
        counts.retain(|_| (keep[at], at += 1).0);
        counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        ui.add_space(SP_S);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            if theme::chip(ui, "All", Some(tops.len()), self.tag.is_none()).clicked() {
                self.tag = None;
            }
            let few = if ui.available_width() < 760.0 { 4 } else { 5 };
            let more = counts.len().saturating_sub(few);
            for (k, (t, n)) in counts.iter().enumerate() {
                let on = self.tag.as_deref() == Some(t);
                if k >= few && !self.all_tags && !on {
                    continue;
                }
                if theme::chip(ui, &tag_label(t).unwrap_or_default(), Some(*n), on).clicked() {
                    self.tag = if on { None } else { Some(t.to_string()) };
                }
            }
            if more > 0 && theme::chip(ui, if self.all_tags { "Fewer" } else { "More" }, (!self.all_tags).then_some(more), false).clicked() {
                self.all_tags = !self.all_tags;
            }
        });
        ui.add_space(SP_S);
        let matches = |m: &reveal::ModRec, names: &[usize]| {
            self.tag.as_ref().is_none_or(|t| m.tags.contains(t)) && (needle.is_empty() || m.text.to_lowercase().contains(&needle) || names.iter().any(|j| db.mods[*j].name.as_deref().is_some_and(|n| n.to_lowercase().contains(&needle))))
        };
        let fams = &view.fams[k];
        let shares = shares(db, fams, ilvl);
        // Corruption has one pool; bloodmarks are all suffixes.
        let sides: &[(&str, bool)] = match tab {
            Tab::Corrupted => &[("Corruption", false)],
            _ if fams.iter().all(|f| !f.prefix) => &[("Suffixes", false)],
            _ => &[("Prefixes", true), ("Suffixes", false)],
        };
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); sides.len()];
        for i in (0..fams.len()).filter(|i| matches(&db.mods[fams[*i].tiers[0].0], &fams[*i].tiers.iter().map(|t| t.0).collect::<Vec<_>>())) {
            cols[if sides.len() == 1 { 0 } else { !fams[i].prefix as usize }].push(i);
        }
        for c in &mut cols {
            c.sort_by(|a, b| shares[*b].total_cmp(&shares[*a]).then(db.mods[fams[*a].tiers.last().unwrap().0].level.cmp(&db.mods[fams[*b].tiers.last().unwrap().0].level)));
        }
        let one = one_column(self.narrow, sides.len(), cols.iter().map(Vec::len).sum());
        // One pool fills both columns, continuing from the left one.
        if sides.len() == 1 && !one {
            let half = cols[0].len().div_ceil(2);
            let rest = cols[0].split_off(half);
            cols.push(rest);
        }
        let open = &mut self.open;
        let snap = self.prices.as_deref();
        let mut draw = |ui: &mut egui::Ui, k: usize, col: &[usize]| {
            let (label, prefix) = sides[k.min(sides.len() - 1)];
            if k < sides.len() {
                let n = fams.iter().filter(|f| (sides.len() == 1 || f.prefix == prefix) && f.best(db, ilvl).is_some()).count();
                column_head(ui, label, &format!("{n} can roll"), "Share");
            } else {
                column_head(ui, &format!("{label} cont."), "", "Share");
            }
            let pool: Vec<&usize> = if sides.len() == 1 { cols.iter().flatten().collect() } else { col.iter().collect() };
            let max = pool.iter().map(|i| shares[**i]).fold(0.0, f64::max);
            // Bars that are all the same length say nothing; the % stays.
            let min = pool.iter().map(|i| shares[**i]).filter(|v| *v > 0.0).fold(f64::INFINITY, f64::min);
            let max = if max - min < 1e-9 { 0.0 } else { max };
            if col.is_empty() && k < sides.len() {
                ui.add_space(SP_S);
                ui.label(txt(if sides.len() == 1 || fams.iter().any(|f| f.prefix == prefix) { "Nothing matches the filter." } else { "None on this base." }, 12.0, FAINT));
            }
            for i in col {
                if family_row(ui, db, &fams[*i], shares[*i], max, ilvl, open.contains(i)) && !open.remove(i) {
                    open.insert(*i);
                }
                if open.contains(i) {
                    ladder(ui, db, &fams[*i], fams, ilvl);
                    if tab == Tab::Desecrated {
                        omen_odds(ui, db, base, ilvl, &fams[*i], snap);
                    }
                }
            }
        };
        egui::ScrollArea::vertical().id_salt("craft_mods").auto_shrink([false, false]).show(ui, |ui| {
            if one {
                for (k, col) in cols.iter().enumerate() {
                    if k > 0 {
                        ui.add_space(SP_M);
                    }
                    draw(ui, k, col);
                }
            } else {
                ui.spacing_mut().item_spacing.x = SP_L * 1.5;
                ui.columns(2, |uis| {
                    for (k, col) in cols.iter().enumerate() {
                        draw(&mut uis[k], k, col);
                    }
                });
            }
            ui.add_space(SP_M);
            let what = match tab {
                Tab::Desecrated => "new desecrated mod",
                Tab::Corrupted => "corruption enchantment",
                Tab::Bloodmark => "new bloodmark suffix",
                _ => "new regular mod",
            };
            ui.add(egui::Label::new(txt(format!("Share is the chance a {what} on an item level {ilvl} {name} is that family, from the base's spawn weights. Mods already on the item, omens and essences change it.{}", if tab == Tab::Desecrated { " Open a mod for its reveal odds with omens." } else { "" }), 11.0, FAINT)).wrap());
        });
    }
}

/// Mods go in one column on a narrow page or when a single pool is small.
fn one_column(narrow: bool, sides: usize, mods: usize) -> bool {
    narrow || (sides == 1 && mods <= FEW_MODS)
}

/// Rows down one column, or split over two with the left one filled first.
fn rows_in_columns<T>(ui: &mut egui::Ui, one: bool, rows: &[T], mut row: impl FnMut(&mut egui::Ui, &T)) {
    if one {
        return rows.iter().for_each(|r| row(ui, r));
    }
    ui.spacing_mut().item_spacing.x = SP_L * 1.5;
    let half = rows.len().div_ceil(2);
    ui.columns(2, |uis| {
        for (c, ui) in uis.iter_mut().enumerate() {
            rows.iter().skip(c * half).take(half).for_each(|r| row(ui, r));
        }
    });
}

fn header(ui: &mut egui::Ui, name: &str, b: &Base) {
    plated(ui, Margin { left: 16, right: 16, top: 10, bottom: 10 }, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(egui::RichText::new(name).font(cinzel(theme::T_TITLE)).color(GOLD_LIGHT)).on_hover_text(format!("Tags: {}", b.tags.iter().filter_map(|t| tag_label(t)).collect::<Vec<_>>().join(", ")));
            ui.add_space(4.0);
            ui.label(txt(class_name(&b.class), 12.0, MUTED));
            ui.label(txt("\u{b7}", 12.0, FAINT));
            ui.label(txt(format!("Drop level {}", b.level), 12.0, MUTED));
            let req: Vec<(&str, Color32)> = [("str", STR), ("dex", DEX), ("int", INT)].into_iter().filter(|(k, _)| b.req.contains_key(*k)).collect();
            if !req.is_empty() {
                ui.label(txt("\u{b7}", 12.0, FAINT));
                ui.label(txt("Requires", 12.0, MUTED));
                for (k, c) in req {
                    ui.label(theme::bold(format!("{} {}", b.req[k], k[..1].to_uppercase() + &k[1..]), 12.0, c));
                }
            }
        });
        let p = &b.props;
        let range = |r: [u32; 2]| if r[0] == r[1] { r[0].to_string() } else { format!("{}\u{2013}{}", r[0], r[1]) };
        let mut stats: Vec<(&str, String)> = Vec::new();
        for (label, v) in [("Armour", p.armour), ("Evasion", p.evasion), ("Energy Shield", p.energy_shield), ("Physical Damage", p.physical)] {
            if let Some(v) = v {
                stats.push((label, range(v)));
            }
        }
        if let Some(v) = p.crit {
            stats.push(("Critical Hit Chance", format!("{v:.2}%")));
        }
        if let Some(v) = p.aps {
            stats.push(("Attacks per Second", format!("{v:.2}")));
        }
        if let Some(v) = p.block {
            stats.push(("Block", format!("{v}%")));
        }
        if !stats.is_empty() {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = SP_L;
                for (label, v) in stats {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(txt(label, 12.0, FAINT));
                        ui.label(theme::bold(v, 12.5, TEXT));
                    });
                }
            });
        }
        if !b.implicits.is_empty() {
            let r = ui.available_rect_before_wrap();
            ui.add_space(4.0);
            ui.painter().hline(r.x_range(), r.top() + 1.5, Stroke::new(1.0, LINE));
            for i in &b.implicits {
                ui.add(egui::Label::new(txt(i, 12.5, IMPLICIT)).wrap()).on_hover_text("Implicit");
            }
        }
    });
}

fn column_head(ui: &mut egui::Ui, name: &str, note: &str, right: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let p = ui.painter();
    let g = theme::caps_galley(p, name, 12.0, theme::ENGRAVE);
    p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g.clone(), theme::ENGRAVE);
    p.text(pos2(r.left() + g.size().x + 8.0, r.center().y), egui::Align2::LEFT_CENTER, note, FontId::proportional(11.0), FAINT);
    p.text(pos2(r.right(), r.center().y), egui::Align2::RIGHT_CENTER, right, FontId::proportional(11.0), FAINT);
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, theme::LINE_HI));
}

/// Which tag chips to show: a tag goes when another names the same mods by a longer, clearer name
/// ("Chaos" vs "Chaos Resistance"), when a narrower tag already covers 80% of its mods
/// ("Elemental" when most of them are "Elemental Resistance"), or when it is a two-word tag that is
/// just the overlap of its two word tags ("Elemental Resistance" beside "Elemental" and "Resistance").
fn distinct_tags(sets: &[(String, Vec<usize>)]) -> Vec<bool> {
    let covers = |b: &[usize], a: &[usize]| a.iter().filter(|i| b.contains(i)).count() * 5 >= a.len() * 4;
    let get = |t: &str| sets.iter().find(|(n, _)| n == t).map(|(_, s)| s);
    (0..sets.len())
        .map(|a| {
            let (ta, sa) = &sets[a];
            let overlap = ta.split_once('_').and_then(|(x, y)| Some((get(x)?, get(y)?))).is_some_and(|(x, y)| {
                let both: Vec<&usize> = x.iter().filter(|i| y.contains(i)).collect();
                both.len() == sa.len() && sa.iter().all(|i| both.contains(&i))
            });
            !overlap
                && !sets.iter().enumerate().any(|(b, (tb, sb))| {
                    b != a && if sb == sa { (tb.len(), tb) > (ta.len(), ta) } else { sb.len() < sa.len() && covers(sb, sa) }
                })
        })
        .collect()
}

/// One line of text cut to `w` with an ellipsis.
fn fit(p: &egui::Painter, s: &str, font: FontId, color: Color32, w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
    p.layout_job(job)
}

fn class_row(ui: &mut egui::Ui, label: &str, n: usize, open: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
    let p = ui.painter();
    if hov > 0.0 {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    let c = pos2(r.left() + 10.0, r.center().y);
    let col = if open { ACCENT } else { FAINT.lerp_to_gamma(MUTED, hov) };
    let pts = if open { vec![c + vec2(-3.5, -1.5), c + vec2(3.5, -1.5), c + vec2(0.0, 2.5)] } else { vec![c + vec2(-1.5, -3.5), c + vec2(2.5, 0.0), c + vec2(-1.5, 3.5)] };
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    p.text(pos2(r.left() + 22.0, r.center().y), egui::Align2::LEFT_CENTER, label, cinzel_b(12.5), if open { GOLD_LIGHT } else { MUTED.lerp_to_gamma(TEXT, hov) });
    p.text(pos2(r.right() - 6.0, r.center().y), egui::Align2::RIGHT_CENTER, n.to_string(), FontId::proportional(11.0), FAINT);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn base_row(ui: &mut egui::Ui, name: &str, b: &Base, class: Option<&str>, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if class.is_some() { 36.0 } else { 26.0 }), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
    let p = ui.painter();
    if on {
        theme::wash(p, r, ACCENT.gamma_multiply(0.13));
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.top() + 4.0), pos2(r.left() + 2.0, r.bottom() - 4.0)), 0, ACCENT);
    } else if hov > 0.0 {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    let lvl = p.layout_no_wrap(format!("{}", b.level), FontId::proportional(11.0), FAINT);
    let right = r.right() - 6.0;
    p.galley(pos2(right - lvl.size().x, r.center().y - lvl.size().y / 2.0), lvl.clone(), FAINT);
    let mut x = right - lvl.size().x - 8.0;
    for (k, c) in [("int", INT), ("dex", DEX), ("str", STR)] {
        if b.req.contains_key(k) {
            theme::diamond(p, pos2(x - 3.0, r.center().y), 2.6, c.gamma_multiply(0.85));
            x -= 8.0;
        }
    }
    let left = r.left() + if class.is_some() { 10.0 } else { 22.0 };
    let color = if on { GOLD_LIGHT } else { MUTED.lerp_to_gamma(TEXT, 0.55 + 0.45 * hov) };
    let g = fit(p, name, FontId::proportional(12.5), color, x - left - 6.0);
    match class {
        Some(c) => {
            p.galley(pos2(left, r.top() + 4.0), g, color);
            p.text(pos2(left, r.bottom() - 4.0), egui::Align2::LEFT_BOTTOM, c, FontId::proportional(10.5), FAINT);
        }
        None => p.galley(pos2(left, r.center().y - g.size().y / 2.0), g, color),
    }
    let req: Vec<String> = [("str", "Str"), ("dex", "Dex"), ("int", "Int")].into_iter().filter_map(|(k, l)| b.req.get(k).map(|v| format!("{v} {l}"))).collect();
    let tip = if req.is_empty() { format!("Drop level {}", b.level) } else { format!("Drop level {} \u{b7} requires {}", b.level, req.join(", ")) };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

const TIER_W: f32 = 34.0;
const SHARE_W: f32 = 58.0;

fn family_row(ui: &mut egui::Ui, db: &Db, f: &Family, share: f64, max: f64, ilvl: u32, open: bool) -> bool {
    let w = ui.available_width();
    let best = f.best(db, ilvl);
    let shown = best.unwrap_or(f.tiers.len() - 1);
    let m = &db.mods[f.tiers[shown].0];
    let on = best.is_some();
    let tc = if on { TEXT } else { FAINT };
    let text = filled(&m.text, &m.ranges);
    let galley = ui.painter().layout(text, FontId::proportional(12.5), tc, w - TIER_W - SHARE_W - 8.0);
    let h = galley.size().y.max(if m.lord.is_some() { 30.0 } else { 16.0 }) + 14.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
    let p = ui.painter();
    if open {
        p.rect_filled(r, 2, theme::RAISED);
    } else if hov > 0.0 {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    if let Some(l) = &m.lord {
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.top() + 5.0), pos2(r.left() + 2.0, r.bottom() - 5.0)), 0, lord_tint(l).gamma_multiply(if on { 0.9 } else { 0.4 }));
    }
    let top = r.top() + 7.0;
    let tier = match best {
        Some(b) => format!("T{}", b + 1),
        None => "\u{2014}".into(),
    };
    p.text(pos2(r.left() + 8.0, top), egui::Align2::LEFT_TOP, tier, semi(13.0), if on { ACCENT } else { FAINT });
    p.galley(pos2(r.left() + TIER_W, top), galley, tc);
    let (sv, sc) = if on { (format!("{}%", pct(share)), TEXT) } else { (format!("iLvl {}", m.level), FAINT) };
    p.text(pos2(r.right() - 6.0, top), egui::Align2::RIGHT_TOP, sv, semi(12.5), sc);
    if let Some(l) = &m.lord {
        p.text(pos2(r.right() - 6.0, top + 17.0), egui::Align2::RIGHT_TOP, l, FontId::proportional(10.5), lord_tint(l).gamma_multiply(if on { 1.0 } else { 0.5 }));
    }
    if on && max > 0.0 {
        let bw = (w - TIER_W - 6.0) * (share / max) as f32;
        let y = r.bottom() - 3.0;
        p.hline(r.left() + TIER_W..=r.right() - 6.0, y, Stroke::new(2.0, WELL));
        p.hline(r.left() + TIER_W..=r.left() + TIER_W + bw.max(2.0), y, Stroke::new(2.0, BRONZE.lerp_to_gamma(ACCENT, (share / max) as f32)));
    }
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
    let tip = format!("{} tier{} \u{b7} {}\nTags: {}\nClick for the tier ladder.", f.tiers.len(), if f.tiers.len() == 1 { "" } else { "s" }, m.group, m.tags.iter().filter_map(|t| tag_label(t)).collect::<Vec<_>>().join(", "));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked()
}

/// Essences for the base, filterable by tier, each with its icon and what it adds here.
fn essence_list(ui: &mut egui::Ui, ess: &[(&Essence, &Effect)], needle: &str, tier: &mut Option<String>, snap: Option<&PriceSnapshot>, narrow: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if theme::chip(ui, "All", Some(ess.len()), tier.is_none()).clicked() {
            *tier = None;
        }
        for (key, label) in ESSENCE_TIERS {
            let n = ess.iter().filter(|(e, _)| e.tier == key).count();
            let on = tier.as_deref() == Some(key);
            if n > 0 && theme::chip(ui, label, Some(n), on).clicked() {
                *tier = if on { None } else { Some(key.to_string()) };
            }
        }
    });
    ui.add_space(SP_S);
    let hit = |e: &Essence, f: &Effect| tier.as_ref().is_none_or(|t| e.tier == *t) && (needle.is_empty() || e.name.to_lowercase().contains(needle) || f.text.iter().any(|t| t.to_lowercase().contains(needle)));
    egui::ScrollArea::vertical().id_salt("craft_essences").auto_shrink([false, false]).show(ui, |ui| {
        let mut any = false;
        no_price_note(ui, ess.iter().map(|(e, _)| e.name.as_str()), snap);
        for (key, label) in ESSENCE_TIERS {
            let rows: Vec<&(&Essence, &Effect)> = ess.iter().filter(|(e, f)| e.tier == key && hit(e, f)).collect();
            let Some(first) = rows.first() else { continue };
            any = true;
            let head = match key {
                "Alloy" => "Alloys".to_string(),
                _ => format!("{label} essences"),
            };
            column_head(ui, &head, &format!("{} fit", ess.iter().filter(|(e, _)| e.tier == key).count()), "Price");
            ui.add(egui::Label::new(txt(&first.0.action, 11.0, FAINT)).wrap());
            ui.add_space(2.0);
            rows_in_columns(ui, one_column(narrow, 1, rows.len()), &rows, |ui, (e, f)| essence_row(ui, e, f, snap));
            ui.add_space(SP_M);
        }
        if !any {
            ui.add_space(SP_S);
            ui.label(txt("Nothing matches the filter.", 12.0, FAINT));
        }
        ui.add(egui::Label::new(txt("Essence effects per item class from poe2db. Regular essences add that tier of the regular mod.", 11.0, FAINT)).wrap());
    });
}

const ICON: f32 = 30.0;

const NO_PRICE: &str = "No price data for this league yet";

/// One line for the whole list when most of its items have no price, in place of a label per row.
fn no_price_note<'a>(ui: &mut egui::Ui, names: impl Iterator<Item = &'a str>, snap: Option<&PriceSnapshot>) {
    let (n, missing) = names.fold((0, 0), |(n, m), name| (n + 1, m + usize::from(price(snap, name).is_none())));
    if n > 0 && missing * 2 > n {
        ui.label(txt(format!("{NO_PRICE} for {missing} of {n}; those show \u{b7}."), 11.5, FAINT));
        ui.add_space(SP_S);
    }
}

/// The price of `name` with its currency icon, a faint dot when unknown (the list notes it once).
fn price_amount(p: &egui::Painter, name: &str, snap: Option<&PriceSnapshot>) -> Amount {
    match price(snap, name) {
        Some(v) => Amount::cost(p, v, snap, semi(12.0), GOLD_LIGHT),
        None => Amount::new(p, "\u{b7}".into(), "", FontId::proportional(11.0), FAINT),
    }
}

/// The price of `name` in words for hover text.
fn price_tip(name: &str, snap: Option<&PriceSnapshot>) -> String {
    price(snap, name).map_or(NO_PRICE.to_string(), |v| format!("Price: {}", cost(Some(v), snap)))
}

fn essence_row(ui: &mut egui::Ui, e: &Essence, f: &Effect, snap: Option<&PriceSnapshot>) {
    let w = ui.available_width();
    let left = 8.0 + ICON + 10.0;
    let p = ui.painter();
    let pg = price_amount(p, &e.name, snap);
    let name = fit(p, &e.name, semi(12.5), GOLD_LIGHT, w - left - pg.width() - 14.0);
    let lines: Vec<Arc<egui::Galley>> = f.text.iter().map(|t| p.layout(t.clone(), FontId::proportional(12.0), TEXT, w - left - 6.0)).collect();
    let body = name.size().y + 3.0 + lines.iter().map(|g| g.size().y + 2.0).sum::<f32>();
    let (r, resp) = ui.allocate_exact_size(vec2(w, body.max(ICON) + 16.0), Sense::hover());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, 7));
    }
    crate::market::icon(p, pos2(r.left() + 8.0 + ICON / 2.0, r.top() + 8.0 + ICON / 2.0), ICON, &e.name);
    let mut y = r.top() + 8.0;
    p.galley(pos2(r.left() + left, y), name.clone(), GOLD_LIGHT);
    pg.paint(p, r.right() - 6.0 - pg.width(), y + name.size().y / 2.0);
    y += name.size().y + 3.0;
    for g in lines {
        let gh = g.size().y;
        p.galley(pos2(r.left() + left, y), g, TEXT);
        y += gh + 2.0;
    }
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
    resp.on_hover_text(format!("{}\n{}", e.action, price_tip(&e.name, snap)));
}

/// Under an open desecrated family: its reveal odds now and with each omen that helps it.
/// Expected spend per hit: the summed cost of one try over the chance it hits; None when a price
/// is missing or it never hits.
pub fn per_hit(costs: &[Option<f64>], p: f64) -> Option<f64> {
    let c: Option<f64> = costs.iter().copied().sum();
    c.filter(|_| p > 0.0).map(|c| c / p)
}

type OddsRow<'a> = (Option<&'a str>, String, String, String, Option<f64>);

fn omen_odds(ui: &mut egui::Ui, db: &Db, base: &Base, ilvl: u32, f: &Family, snap: Option<&PriceSnapshot>) {
    let m = &db.mods[f.tiers[0].0];
    let (bone, lords_work) = bone(&base.class);
    let bone_name = crate::craftsim::bone_name(&base.class);
    let bone_cost = price(snap, &bone_name);
    let none = reveal::Omens::default();
    let p0 = reveal_odds(db, &base.tags, ilvl, f, &none);
    let echo = |p: f64| 1.0 - (1.0 - p) * (1.0 - p);
    let side = if m.affix == "prefix" { "Omen of Sinistral Necromancy" } else { "Omen of Dextral Necromancy" };
    let to = |p: f64| format!("{}% \u{2192} {}%", pct(p0), pct(p));
    // Icon, label, the odds or a note, the hover text, and the cost per hit with the omens it uses.
    let mut rows: Vec<OddsRow> = Vec::new();
    let each = |omens: &[&str], p: f64| per_hit(&std::iter::once(bone_cost).chain(omens.iter().map(|o| price(snap, o))).collect::<Vec<_>>(), p);
    if p0 <= 0.0 {
        rows.push((None, format!("Not offered at item level {ilvl}"), String::new(), format!("Needs item level {}.", db.mods[*f.tiers.last().map(|(i, _)| i).unwrap_or(&0)].level), None));
    } else {
        rows.push((None, "Without omens".into(), format!("{}%", pct(p0)), format!("Chance this mod is among the {} options a reveal offers.", reveal::OFFERED), each(&[], p0)));
        match m.lord.as_deref().and_then(|l| Some((l, reveal::lord_omen(l)?))) {
            Some((l, omen)) if lords_work => {
                let mut o = none;
                o.lords[reveal::LORDS.iter().position(|x| *x == l).unwrap_or(0)] = true;
                let p1 = reveal_odds(db, &base.tags, ilvl, f, &o);
                rows.push((Some(omen), omen.into(), to(p1), format!("Only {l} mods are offered."), each(&[omen], p1)));
                rows.push((Some("Omen of Abyssal Echoes"), format!("{} + Abyssal Echoes", omen.trim_start_matches("Omen of the ")), to(echo(p1)), format!("{omen} and Omen of Abyssal Echoes together."), each(&[omen, "Omen of Abyssal Echoes"], echo(p1))));
            }
            Some((l, omen)) => rows.push((Some(omen), omen.into(), "weapons, jewellery".into(), format!("{omen} adds a {l} mod only on weapon or jewellery desecration."), None)),
            None => {}
        }
        rows.push((Some("Omen of Abyssal Echoes"), "Omen of Abyssal Echoes".into(), to(echo(p0)), "Reroll the offered options once.".into(), each(&["Omen of Abyssal Echoes"], echo(p0))));
        rows.push((Some(side), side.into(), format!("{} only", m.affix), format!("The desecrated mod is a {}; helps when the item has room on both sides.", m.affix), None));
    }
    let best = rows.iter().filter_map(|r| r.4.map(|c| (c, r.1.clone()))).min_by(|a, b| a.0.total_cmp(&b.0));
    const ROW: f32 = 24.0;
    let w = ui.available_width();
    let extra = if best.is_some() { ROW } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(vec2(w, 22.0 + ROW * rows.len() as f32 + extra + 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 2, WELL);
    let (x0, xr) = (r.left() + 8.0, r.right() - 8.0);
    p.text(pos2(x0, r.top() + 12.0), egui::Align2::LEFT_CENTER, "Reveal odds", FontId::proportional(10.5), FAINT);
    let ba = bone_cost.map(|v| Amount::cost(p, v, snap, FontId::proportional(10.5), FAINT));
    let bw = ba.as_ref().map_or(0.0, |a| a.width() + 6.0);
    let hg = fit(p, bone, FontId::proportional(10.5), FAINT, xr - x0 - 90.0 - bw);
    p.galley(pos2(xr - bw - hg.size().x, r.top() + 12.0 - hg.size().y / 2.0), hg, FAINT);
    if let Some(a) = ba {
        a.paint(p, xr - a.width(), r.top() + 12.0);
    }
    for (k, (icon, label, right, tip, hit)) in rows.iter().enumerate() {
        let y = r.top() + 22.0 + ROW * k as f32 + ROW / 2.0;
        p.hline(r.left() + 6.0..=r.right() - 6.0, y - ROW / 2.0, Stroke::new(1.0, LINE));
        let mut x = x0;
        if let Some(n) = icon {
            crate::market::icon(p, pos2(x + 9.0, y), 18.0, n);
            x += 24.0;
        }
        let odds = right.contains('%');
        let rg = p.layout_no_wrap(right.clone(), if odds { semi(12.0) } else { FontId::proportional(11.5) }, if k == 0 { TEXT } else if odds { ACCENT } else { MUTED });
        let og = icon.and_then(|n| price(snap, n)).map(|v| Amount::cost(p, v, snap, FontId::proportional(11.0), FAINT));
        let ow = og.as_ref().map_or(0.0, |g| g.width() + 8.0);
        let lg = fit(p, label, FontId::proportional(12.0), TEXT, xr - x - rg.size().x - ow - 12.0);
        let lw = lg.size().x;
        p.galley(pos2(x, y - lg.size().y / 2.0), lg, TEXT);
        if let Some(g) = og {
            g.paint(p, x + lw + 8.0, y);
        }
        p.galley(pos2(xr - rg.size().x, y - rg.size().y / 2.0), rg, TEXT);
        let tip = match hit {
            Some(c) => format!("{tip}\nEstimated cost per hit: {}", cost(Some(*c), snap)),
            None => tip.clone(),
        };
        ui.interact(Rect::from_min_max(pos2(r.left(), y - ROW / 2.0), pos2(r.right(), y + ROW / 2.0)), Id::unique(("omen_row", f.tiers[0].0, k)), Sense::hover()).on_hover_text(tip);
    }
    if let Some((c, how)) = best {
        let y = r.top() + 22.0 + ROW * rows.len() as f32 + ROW / 2.0;
        p.hline(r.left() + 6.0..=r.right() - 6.0, y - ROW / 2.0, Stroke::new(1.0, theme::LINE_HI));
        p.text(pos2(x0, y), egui::Align2::LEFT_CENTER, "Est. cost per hit", FontId::proportional(12.0), MUTED);
        let rg = Amount::cost(p, c, snap, semi(12.5), GOLD_LIGHT);
        let hg = fit(p, &how, FontId::proportional(11.0), FAINT, (xr - x0 - rg.width() - 130.0).max(0.0));
        p.galley(pos2(xr - rg.width() - 10.0 - hg.size().x, y - hg.size().y / 2.0), hg, FAINT);
        rg.paint(p, xr - rg.width(), y);
        ui.interact(Rect::from_min_max(pos2(r.left(), y - ROW / 2.0), pos2(r.right(), y + ROW / 2.0)), Id::unique(("omen_best", f.tiers[0].0)), Sense::hover())
            .on_hover_text("Estimate: the bone and omens of one try divided by the chance it offers this mod, for the cheapest way above. Prices from poe.ninja; ways with a missing price are left out.");
    }
    ui.add_space(4.0);
}

const AUGMENT: Color32 = Color32::from_rgb(0x88, 0x88, 0xFF);

/// Augments for the base, grouped by kind, each with its effect (and bonded effect) here.
fn augment_list(ui: &mut egui::Ui, augs: &[(&Augment, &Effect)], needle: &str, class: &str, snap: Option<&PriceSnapshot>, narrow: bool) {
    let hit = |a: &Augment, e: &Effect| needle.is_empty() || a.name.to_lowercase().contains(needle) || e.text.iter().chain(&e.bonded).any(|t| t.to_lowercase().contains(needle));
    egui::ScrollArea::vertical().id_salt("craft_augments").auto_shrink([false, false]).show(ui, |ui| {
        let mut any = false;
        no_price_note(ui, augs.iter().map(|(a, _)| a.name.as_str()), snap);
        for kind in KINDS.into_iter().chain(["Other"]) {
            let other = kind == "Other";
            let all: Vec<&(&Augment, &Effect)> = augs.iter().filter(|(a, e)| if other { special(a, e) } else { a.kind == kind && !special(a, e) }).collect();
            let rows: Vec<&(&Augment, &Effect)> = all.iter().copied().filter(|(a, e)| hit(a, e)).collect();
            if rows.is_empty() {
                continue;
            }
            any = true;
            let title = if other { "Other".to_string() } else { format!("{kind}s") };
            column_head(ui, &title, &format!("{} fit", all.len()), "Level \u{b7} Price");
            rows_in_columns(ui, one_column(narrow, 1, rows.len()), &rows, |ui, (a, e)| augment_row(ui, a, e, snap));
            ui.add_space(SP_M);
        }
        if !any {
            ui.add_space(SP_S);
            ui.label(txt("Nothing matches the filter.", 12.0, FAINT));
        }
        ui.add(egui::Label::new(txt(format!("Effects shown are what each augment does in a {class}. Bonded effects apply when the augment is bonded."), 11.0, FAINT)).wrap());
    });
}

fn augment_row(ui: &mut egui::Ui, a: &Augment, e: &Effect, snap: Option<&PriceSnapshot>) {
    let w = ui.available_width();
    let p = ui.painter();
    let pg = price_amount(p, &a.name, snap);
    let lv = a.level.map(|l| p.layout_no_wrap(format!("Lv {l}"), FontId::proportional(11.5), MUTED));
    let right = pg.width() + lv.as_ref().map_or(0.0, |g| g.size().x + 10.0);
    let tex = theme::icon_tex(&a.name);
    let nx = if tex.is_some() { 32.0 } else { 8.0 };
    let name = fit(p, &a.name, semi(12.5), GOLD_LIGHT, w - nx - 14.0 - right);
    let lines: Vec<Arc<egui::Galley>> = e.text.iter().map(|t| p.layout(t.clone(), FontId::proportional(12.0), AUGMENT, w - 16.0)).chain(e.bonded.iter().map(|t| p.layout(format!("Bonded: {t}"), FontId::proportional(11.5), MUTED, w - 16.0))).collect();
    let h = 8.0 + name.size().y + 3.0 + lines.iter().map(|g| g.size().y + 2.0).sum::<f32>() + 8.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, 7));
    }
    let mut y = r.top() + 8.0;
    if let Some(t) = tex {
        let ir = Rect::from_center_size(pos2(r.left() + 18.0, y + name.size().y / 2.0), vec2(20.0, 20.0));
        p.image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    p.galley(pos2(r.left() + nx, y), name.clone(), GOLD_LIGHT);
    let px = r.right() - 6.0 - pg.width();
    if let Some(g) = lv {
        p.galley(pos2(px - 10.0 - g.size().x, y + 1.0), g, MUTED);
    }
    pg.paint(p, px, y + name.size().y / 2.0);
    y += name.size().y + 3.0;
    for g in lines {
        let gh = g.size().y;
        p.galley(pos2(r.left() + 8.0, y), g, AUGMENT);
        y += gh + 2.0;
    }
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
    resp.on_hover_text(price_tip(&a.name, snap));
}

fn pct(v: f64) -> String {
    let v = v * 100.0;
    if v >= 10.0 { format!("{v:.1}") } else if v >= 0.1 { format!("{v:.2}") } else { format!("{v:.3}") }
}

/// Tier ladder under an open family: tier, name, level, ranges, weight and pool share.
fn ladder(ui: &mut egui::Ui, db: &Db, f: &Family, fams: &[Family], ilvl: u32) {
    let total: f64 = fams.iter().filter(|o| o.prefix == f.prefix).map(|o| o.weight(db, ilvl)).sum();
    let w = ui.available_width();
    let rows = f.tiers.len() as f32;
    let (r, resp) = ui.allocate_exact_size(vec2(w, 22.0 * (rows + 1.0) + 8.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 2, WELL);
    let x0 = r.left() + 8.0;
    let cols = [x0, x0 + 30.0, x0 + 66.0];
    let (wx, px) = (r.right() - SHARE_W - 4.0, r.right() - 8.0);
    let name_w = ((wx - 34.0 - cols[2]) * 0.28).clamp(50.0, 110.0);
    // Narrow columns drop the name column; names move to the hover text.
    let named = wx - cols[2] > 240.0;
    let vx = if named { cols[2] + name_w + 8.0 } else { cols[2] };
    let head = |x: f32, s: &str, a: egui::Align2| {
        p.text(pos2(x, r.top() + 15.0), a, s, FontId::proportional(10.5), FAINT);
    };
    head(cols[0], "Tier", egui::Align2::LEFT_CENTER);
    head(cols[1], "iLvl", egui::Align2::LEFT_CENTER);
    if named {
        head(cols[2], "Name", egui::Align2::LEFT_CENTER);
    }
    head(vx, "Values", egui::Align2::LEFT_CENTER);
    head(wx, "Weight", egui::Align2::RIGHT_CENTER);
    head(px, "Share", egui::Align2::RIGHT_CENTER);
    for (k, (i, wt)) in f.tiers.iter().enumerate() {
        let m = &db.mods[*i];
        let y = r.top() + 4.0 + 22.0 * (k as f32 + 1.0) + 11.0;
        let ok = m.level <= ilvl;
        let c = if ok { TEXT } else { FAINT.gamma_multiply(0.8) };
        p.hline(r.left() + 6.0..=r.right() - 6.0, y - 11.0, Stroke::new(1.0, LINE));
        p.text(pos2(cols[0], y), egui::Align2::LEFT_CENTER, format!("T{}", k + 1), semi(12.0), if ok { ACCENT } else { FAINT });
        p.text(pos2(cols[1], y), egui::Align2::LEFT_CENTER, m.level.to_string(), FontId::proportional(12.0), if ok { MUTED } else { FAINT });
        if named {
            let name = fit(p, m.name.as_deref().unwrap_or(""), FontId::proportional(12.0), c, name_w);
            p.galley(pos2(cols[2], y - name.size().y / 2.0), name, c);
        }
        let v = fit(p, &ranges_only(&m.ranges), FontId::proportional(12.0), c, wx - 34.0 - vx);
        p.galley(pos2(vx, y - v.size().y / 2.0), v, c);
        p.text(pos2(wx, y), egui::Align2::RIGHT_CENTER, theme::num(*wt), FontId::proportional(12.0), if ok { MUTED } else { FAINT });
        let s = if ok && total > 0.0 { format!("{}%", pct(wt / total)) } else { "\u{2014}".into() };
        p.text(pos2(px, y), egui::Align2::RIGHT_CENTER, s, FontId::proportional(12.0), c);
    }
    if !named {
        resp.on_hover_text(f.tiers.iter().enumerate().map(|(k, (i, _))| format!("T{} {}", k + 1, db.mods[*i].name.as_deref().unwrap_or(""))).collect::<Vec<_>>().join("\n"));
    }
    ui.add_space(4.0);
}

#[cfg(test)]
mod tests {
    #[test]
    fn tag_chips_drop_overlaps() {
        let t = |n: &str, v: &[usize]| (n.to_string(), v.to_vec());
        let sets = [
            t("chaos", &[1, 2]),
            t("chaos_resistance", &[1, 2]),
            t("elemental", &[3, 4, 5, 6, 7]),
            t("elemental_resistance", &[3, 4, 5, 6]),
            t("damage", &[8, 9, 10]),
            t("physical", &[8]),
        ];
        let keep = super::distinct_tags(&sets);
        assert_eq!(keep, [false, true, false, true, true, true]);
        // "Elemental Resistance" is just Elemental ∩ Resistance there.
        let sets = [t("elemental", &[1, 2, 3, 4, 5]), t("resistance", &[1, 2, 3, 6]), t("elemental_resistance", &[1, 2, 3])];
        assert_eq!(super::distinct_tags(&sets), [true, true, false]);
    }

    #[test]
    fn cost_per_hit() {
        assert_eq!(super::per_hit(&[Some(2.0), Some(3.0)], 0.25), Some(20.0));
        assert_eq!(super::per_hit(&[Some(2.0), None], 0.5), None);
        assert_eq!(super::per_hit(&[Some(2.0)], 0.0), None);
    }

    use super::*;
    use crate::reveal::ModRec;

    fn rec(id: &str, affix: &str, level: u32, group: &str, w: f64) -> ModRec {
        ModRec {
            id: id.into(),
            domain: "item".into(),
            affix: affix.into(),
            level,
            group: group.into(),
            tags: vec![],
            text: format!("+# to {group}"),
            ranges: vec![[level as f64, level as f64 + 5.0]],
            weights: vec![("ring".into(), w), ("default".into(), 0.0)],
            lord: None,
            name: None,
        }
    }

    #[test]
    fn pool_share() {
        let mods = vec![rec("S1", "suffix", 1, "Str", 1000.0), rec("S2", "suffix", 60, "Str", 500.0), rec("D1", "suffix", 1, "Dex", 500.0), rec("L1", "prefix", 1, "Life", 800.0), rec("X", "suffix", 1, "Int", 0.0)];
        let bases = HashMap::from([("Ring".to_string(), Base { tags: vec!["ring".into(), "default".into()], ..Default::default() })]);
        let db = Db::new(mods, bases);
        let fams = families(&db, &db.bases["Ring"].tags, "item");
        assert_eq!(fams.len(), 3);
        let at = |ilvl| {
            let s = shares(&db, &fams, ilvl);
            fams.iter().zip(s).map(|(f, s)| (db.mods[f.tiers[0].0].group.clone(), (s * 1000.0).round() as u32, f.best(&db, ilvl))).collect::<Vec<_>>()
        };
        assert_eq!(at(82), vec![("Str".into(), 750, Some(0)), ("Dex".into(), 250, Some(0)), ("Life".into(), 1000, Some(0))]);
        assert_eq!(at(30), vec![("Str".into(), 667, Some(1)), ("Dex".into(), 333, Some(0)), ("Life".into(), 1000, Some(0))]);
        assert_eq!(filled("+# to #", &[[5.0, 8.0], [3.0, 3.0]]), "+(5\u{2013}8) to 3");
    }

    #[test]
    fn augments_fit_classes() {
        let sword = augments_for(augments(), "One Hand Sword");
        let ring = augments_for(augments(), "Ring");
        assert!(sword.len() > 50 && sword.iter().any(|(a, e)| a.name == "Thrud's Might" && !e.text.is_empty()));
        assert!(!ring.is_empty() && ring.len() < sword.len());
        assert!(sword.windows(2).all(|w| KINDS.iter().position(|k| *k == w[0].0.kind) <= KINDS.iter().position(|k| *k == w[1].0.kind)));
        // Named, socket-destroying and level-less runes come after the plain ones, which open with a level.
        let runes: Vec<_> = sword.iter().filter(|(a, _)| a.kind == "Rune").collect();
        let first_special = runes.iter().position(|(a, e)| special(a, e)).unwrap();
        assert!(runes[first_special..].iter().all(|(a, e)| special(a, e)), "{:?}", runes.iter().map(|(a, _)| &a.name).collect::<Vec<_>>());
        assert!(runes[0].0.level.is_some() && runes.iter().any(|(a, _)| a.name == "Aldur's Legacy" && special(a, runes[0].1)));
        assert_eq!(tag_label("conquerors_ezomyte_mod").as_deref(), Some("Ezomyte"));
        assert_eq!(tag_label("blue_herring"), None);
        assert_eq!(tag_label("elemental_resistance").as_deref(), Some("Elemental Resistance"));
    }

    #[test]
    fn essences_fit_classes() {
        let ring = essences_for(essences(), "Ring");
        let body = essences_for(essences(), "Body Armour");
        let names = |v: &[(&Essence, &Effect)]| v.iter().map(|(e, _)| e.name.clone()).collect::<Vec<_>>();
        assert!(ring.iter().any(|(e, f)| e.name == "Perfect Essence of the Mind" && e.tier == "Perfect" && f.text[0].contains("maximum Mana")));
        assert!(!names(&ring).contains(&"Perfect Essence of the Body".to_string()));
        assert!(body.iter().any(|(e, f)| e.name == "Lesser Essence of the Body" && e.tier == "Lesser" && f.text == ["+(30\u{2013}39) to maximum Life"]));
        // A focus can't roll flat life, so the regular life essences skip it.
        assert!(!names(&essences_for(essences(), "Focus")).contains(&"Essence of the Body".to_string()));
        assert!(body.windows(2).all(|w| ESSENCE_TIERS.iter().position(|t| t.0 == w[0].0.tier) <= ESSENCE_TIERS.iter().position(|t| t.0 == w[1].0.tier)));
    }

    #[test]
    fn omen_odds_follow_the_reveal() {
        let mk = |id: &str, affix: &str, lord: Option<&str>| ModRec { domain: "desecrated".into(), lord: lord.map(String::from), ..rec(id, affix, 1, id, 100.0) };
        let mods = vec![mk("K1", "suffix", Some("Kurgal")), mk("K2", "suffix", Some("Kurgal")), mk("U1", "suffix", Some("Ulaman")), mk("U2", "suffix", Some("Ulaman")), mk("U3", "suffix", Some("Ulaman")), mk("P", "prefix", Some("Ulaman"))];
        let bases = HashMap::from([("Ring".to_string(), Base { tags: vec!["ring".into(), "default".into()], class: "Ring".into(), ..Default::default() })]);
        let db = Db::new(mods, bases);
        let tags = &db.bases["Ring"].tags;
        let fams = families(&db, tags, "desecrated");
        let k1 = fams.iter().find(|f| db.mods[f.tiers[0].0].id == "K1").unwrap();
        // Five equal suffixes, three offered: 3/5. Kurgal's omen leaves two, both offered.
        assert!((reveal_odds(&db, tags, 82, k1, &reveal::Omens::default()) - 0.6).abs() < 1e-9);
        let kurgal = reveal::Omens { lords: [true, false, false], ..Default::default() };
        assert!((reveal_odds(&db, tags, 82, k1, &kurgal) - 1.0).abs() < 1e-9);
        assert_eq!(reveal_odds(&db, tags, 0, k1, &reveal::Omens::default()), 0.0);
        assert_eq!(bone("Ring"), ("Collarbone", true));
        assert_eq!(bone("Bow"), ("Jawbone", true));
        assert_eq!(bone("Helmet"), ("Rib", false));
    }

    #[test]
    fn page_text_never_overlaps() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut c = Craft::default();
        let cases = [(Tab::Regular, vec![0, 1, 2]), (Tab::Desecrated, vec![0, 1]), (Tab::Essence, vec![]), (Tab::Corrupted, vec![0]), (Tab::Bloodmark, vec![0]), (Tab::Augments, vec![])];
        let sizes = [(vec2(820.0, 640.0), false), (vec2(820.0, 640.0), true), (vec2(940.0, 700.0), false), (vec2(1200.0, 760.0), false)];
        for (base, (size, list)) in ["Iron Ring", "Broadsword"].into_iter().flat_map(|b| sizes.map(|s| (b, s))) {
            c.select(base);
            for (tab, open) in cases.clone() {
                c.tab = tab;
                c.list_open = list;
                let rect = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut out = None;
                for frame in 0..3 {
                    if frame == 1 {
                        c.open = open.iter().copied().collect();
                    }
                    let mut o = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| c.show(ui));
                    o.textures_delta.clear();
                    out = Some(o);
                }
                let shapes = out.unwrap().shapes;
                let text_shapes = || shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t) if !t.galley.text().is_empty()));
                // Nothing visible runs off the window sideways (scroll areas clip; rows below the fold scroll, so only x counts).
                for r in text_shapes().map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive()) {
                    assert!(r.left() >= -0.5 && r.right() <= size.x + 0.5, "{base} {size:?} {tab:?}: text at {r:?} is outside the window");
                }
                let texts: Vec<Rect> = text_shapes().map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive()).collect();
                assert_eq!(c.tab, tab, "{base}: {tab:?} has nothing");
                assert!(texts.len() > 20, "{base} {tab:?}: {}", texts.len());
                for (i, a) in texts.iter().enumerate() {
                    for b in &texts[i + 1..] {
                        assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{base} {size:?} {tab:?}: {a:?} overlaps {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn small_pools_and_narrow_pages_use_one_column() {
        assert!(one_column(false, 1, FEW_MODS));
        assert!(!one_column(false, 1, FEW_MODS + 1));
        assert!(!one_column(false, 2, 3));
        assert!(one_column(true, 2, 40));
    }
}

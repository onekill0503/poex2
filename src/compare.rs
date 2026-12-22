//! The user's equipped items (one raw item text per slot) and how a price-checked item differs.
use crate::panel::{PSEUDO, dps, trade_category};
use crate::theme::{Btn, FAINT, GREEN, LINE, MUTED, RED, TEXT, bold, button, txt};
use eframe::egui::{self, Align, Layout, Stroke};
use poex2_parser::{Data, ParsedItem, Rarity};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Weapon,
    Offhand,
    Helmet,
    Body,
    Gloves,
    Boots,
    Amulet,
    RingL,
    RingR,
    Belt,
}

pub const SLOTS: [Slot; 10] = [Slot::Weapon, Slot::Offhand, Slot::Helmet, Slot::Body, Slot::Gloves, Slot::Boots, Slot::Amulet, Slot::RingL, Slot::RingR, Slot::Belt];

impl Slot {
    fn key(self) -> &'static str {
        match self {
            Slot::Weapon => "weapon",
            Slot::Offhand => "offhand",
            Slot::Helmet => "helmet",
            Slot::Body => "body",
            Slot::Gloves => "gloves",
            Slot::Boots => "boots",
            Slot::Amulet => "amulet",
            Slot::RingL => "ring_left",
            Slot::RingR => "ring_right",
            Slot::Belt => "belt",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Slot::Weapon => "Main hand",
            Slot::Offhand => "Off hand",
            Slot::Helmet => "Helmet",
            Slot::Body => "Body armour",
            Slot::Gloves => "Gloves",
            Slot::Boots => "Boots",
            Slot::Amulet => "Amulet",
            Slot::RingL => "Left ring",
            Slot::RingR => "Right ring",
            Slot::Belt => "Belt",
        }
    }
}

const ONE_HAND: [&str; 9] = ["Claw", "Dagger", "Flail", "One Hand Axe", "One Hand Mace", "One Hand Sword", "Sceptre", "Spear", "Wand"];

/// The slots an item can be worn in; empty for anything that is not gear.
pub fn slots(it: &ParsedItem) -> &'static [Slot] {
    if !matches!(it.rarity, Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique) || it.unidentified {
        return &[];
    }
    let Some(cat) = it.category() else { return &[] };
    match cat {
        "Helmet" => &[Slot::Helmet],
        "Body Armour" => &[Slot::Body],
        "Gloves" => &[Slot::Gloves],
        "Boots" => &[Slot::Boots],
        "Belt" => &[Slot::Belt],
        "Amulet" => &[Slot::Amulet],
        "Ring" => &[Slot::RingL, Slot::RingR],
        "Shield" | "Targe" | "CrestShield" | "Buckler" | "Focus" | "Quiver" => &[Slot::Offhand],
        c if ONE_HAND.contains(&c) => &[Slot::Weapon, Slot::Offhand],
        c if trade_category(c).is_some_and(|t| t.starts_with("weapon.")) => &[Slot::Weapon],
        _ => &[],
    }
}

fn weapon(it: &ParsedItem) -> bool {
    it.category().and_then(trade_category).is_some_and(|t| t.starts_with("weapon."))
}

static STORE: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> {
    Some(crate::config::path()?.parent()?.join("equipped.toml"))
}

fn with<R>(f: impl FnOnce(&mut BTreeMap<String, String>) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(|| {
        // Tests never read or write the user's file.
        if cfg!(test) {
            return BTreeMap::new();
        }
        file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    });
    f(m)
}

fn save(m: &BTreeMap<String, String>) {
    if cfg!(test) {
        return;
    }
    let Some(p) = file() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(t) = toml::to_string(m)
        && let Err(e) = std::fs::write(&p, t)
    {
        eprintln!("poex2: {}: {e}", p.display());
    }
}

pub fn get(s: Slot) -> Option<String> {
    with(|m| m.get(s.key()).cloned())
}

pub fn set(s: Slot, raw: &str) {
    with(|m| {
        m.insert(s.key().into(), raw.into());
        save(m);
    });
}

pub fn clear(s: Slot) {
    with(|m| {
        m.remove(s.key());
        save(m);
    });
}

/// Name lines of a raw item text: "Grim Visage, Heavy Crown".
pub fn title(raw: &str) -> String {
    raw.lines()
        .skip_while(|l| !l.starts_with("Rarity:"))
        .skip(1)
        .take_while(|l| !l.starts_with("--------"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct Row {
    pub text: String,
    pub good: bool,
}

pub struct Versus {
    pub slot: Slot,
    pub name: String,
    /// The headline changes: "+38 life, +22% res, -15 DPS".
    pub summary: Vec<(String, bool)>,
    pub rows: Vec<Row>,
}

struct Val {
    key: String,
    tmpl: String,
    v: f64,
    dp: bool,
    better: f64,
}

const PSEUDO_ROWS: [(&str, &str, &str); 5] = [
    ("life", "+# total maximum Life", "# maximum Life"),
    ("ele", "#% total Elemental Resistance", "#% total Elemental Resistance"),
    ("chaos", "#% total to Chaos Resistance", "#% Chaos Resistance"),
    ("mana", "+# total maximum Mana", "# maximum Mana"),
    ("attr", "+# total to Attributes", "# total Attributes"),
];

fn values(it: &ParsedItem, data: &Data) -> Vec<Val> {
    let mut out: Vec<Val> = Vec::new();
    let mut add = |key: &str, tmpl: &str, v: f64, dp: bool, better: f64| match out.iter_mut().find(|o| o.key == key) {
        Some(o) => o.v += v,
        None => out.push(Val { key: key.into(), tmpl: tmpl.into(), v, dp, better }),
    };
    let p = &it.properties;
    if let Some((phys, ele, total)) = dps(p) {
        add("dps", "# DPS", total, false, 1.0);
        add("pdps", "# Physical DPS", phys, false, 1.0);
        add("edps", "# Elemental DPS", ele, false, 1.0);
        add("aps", "# Attacks per Second", p.attack_speed.unwrap_or(0.0), true, 1.0);
    }
    if let Some(c) = p.crit_chance.filter(|_| weapon(it)) {
        add("crit", "#% Critical Hit Chance", c, true, 1.0);
    }
    for (key, tmpl, v) in [("ar", "# Armour", p.armour), ("ev", "# Evasion Rating", p.evasion), ("es", "# Energy Shield", p.energy_shield), ("block", "#% Block chance", p.block_chance)] {
        if let Some(v) = v {
            add(key, tmpl, f64::from(v), false, 1.0);
        }
    }
    if let Some(v) = p.spirit {
        add("spirit", "# Spirit", f64::from(v), false, 1.0);
    }
    let spirit = data.stat_by_ref("# to Spirit");
    let lines: Vec<_> = it.mods.iter().flat_map(|m| &m.stats).collect();
    let mut pooled: Vec<&str> = vec!["base_movement_velocity_+%"];
    for (key, pseudo, tmpl) in PSEUDO_ROWS {
        let Some((_, parts)) = PSEUDO.iter().find(|(n, _)| *n == pseudo) else { continue };
        pooled.extend(parts.iter().map(|p| p.0));
        let total: f64 = lines
            .iter()
            .filter_map(|s| Some(parts.iter().find(|p| Some(p.0) == data.stat(s.stat).id.as_deref())?.1 * s.roll.as_ref()?.value))
            .sum();
        if total != 0.0 {
            add(key, tmpl, total, false, 1.0);
        }
    }
    for s in lines {
        let stat = data.stat(s.stat);
        let id = stat.id.as_deref().unwrap_or("");
        let v = s.roll.as_ref().map_or(1.0, |r| r.value);
        let better = if stat.better < 0 { -1.0 } else { 1.0 };
        if Some(s.stat) == spirit {
            add("spirit", "# Spirit", v, false, 1.0);
        } else if id == "base_movement_velocity_+%" {
            add("move", "#% Movement Speed", v, false, 1.0);
        } else if !id.starts_with("local_") && !pooled.contains(&id) {
            // Local stats are already in the item's properties (defences, damage).
            add(&stat.ref_name, &stat.ref_name, v, stat.dp, better);
        }
    }
    out
}

fn num(v: f64, dp: bool) -> String {
    let s = if dp || v.fract().abs() > 0.05 && v.abs() < 10.0 { format!("{v:+.1}") } else { format!("{v:+.0}") };
    s.trim_end_matches(".0").into()
}

fn line(tmpl: &str, d: f64, dp: bool) -> String {
    let t = tmpl.trim_start_matches('+').replace("# to #", "#");
    if t.contains('#') { t.replacen('#', &num(d, dp), 1) } else if d > 0.0 { format!("Gains: {t}") } else { format!("Loses: {t}") }
}

/// How `new` differs from `old` (worn in `slot`), largest-first headline and every changed value.
pub fn versus(slot: Slot, new: &ParsedItem, old: &ParsedItem, data: &Data) -> Versus {
    let (a, b) = (values(new, data), values(old, data));
    let mut keys: Vec<&Val> = a.iter().collect();
    keys.extend(b.iter().filter(|o| !a.iter().any(|n| n.key == o.key)));
    let get = |vals: &[Val], k: &str| vals.iter().find(|v| v.key == k).map_or(0.0, |v| v.v);
    let delta = |k: &str| get(&a, k) - get(&b, k);
    let rows = keys
        .iter()
        .filter_map(|k| {
            let d = delta(&k.key);
            (d.abs() > 1e-6).then(|| Row { text: line(&k.tmpl, d, k.dp), good: d * k.better > 0.0 })
        })
        .collect();
    let mut summary = Vec::new();
    for (keys, unit, label) in [(&["dps"][..], "", "DPS"), (&["life"], "", "life"), (&["ele", "chaos"], "%", "res"), (&["es"], "", "ES"), (&["ar"], "", "armour"), (&["ev"], "", "evasion"), (&["spirit"], "", "spirit"), (&["move"], "%", "move speed")] {
        let d: f64 = keys.iter().map(|k| delta(k)).sum();
        if d.abs() >= 0.5 && summary.len() < 4 {
            summary.push((format!("{}{unit} {label}", num(d, false)), d > 0.0));
        }
    }
    Versus { slot, name: old.name.clone(), summary, rows }
}

/// The comparison against every filled slot the item fits (weapons only against weapons).
pub fn against(it: &ParsedItem, data: &Data, stored: impl Fn(Slot) -> Option<String>) -> Vec<Versus> {
    slots(it)
        .iter()
        .filter_map(|&s| {
            let old = poex2_parser::parse(&stored(s)?, data).ok()?;
            (old.category() == it.category()).then(|| versus(s, it, &old, data))
        })
        .collect()
}

const SHOWN_ROWS: usize = 5;

/// Width of the compare card's content.
pub const CARD_W: f32 = 320.0;

/// Where the compare card opens for a price card at `panel`: to its right when the card of width
/// `w` fits on screen, else to its left; top-aligned with it.
pub fn side_pos(screen: egui::Rect, panel: egui::Rect, w: f32) -> (egui::Pos2, egui::Align2) {
    const GAP: f32 = 8.0;
    if panel.right() + GAP + w <= screen.right() {
        (egui::pos2(panel.right() + GAP, panel.top()), egui::Align2::LEFT_TOP)
    } else {
        (egui::pos2(panel.left() - GAP, panel.top()), egui::Align2::RIGHT_TOP)
    }
}

/// The price card's compare control: Compare when a same-class item is saved, else a quiet way to
/// save this one (straight away for one slot; rings and one-hand weapons pick theirs in the card).
pub fn action(ui: &mut egui::Ui, versus: &mut Vec<Versus>, fits: &[Slot], equipped: &mut Option<Slot>, raw: &str, open: &mut bool) {
    if let Some(v) = versus.first() {
        let label = if *open { "Hide compare" } else { "Compare" };
        let tip = |ui: &mut egui::Ui| {
            let slot = v.slot.label().to_lowercase();
            ui.label(if v.summary.is_empty() {
                format!("Same stats as your {slot}")
            } else {
                format!("vs your {slot}: {}", v.summary.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>().join(", "))
            });
        };
        if button(ui, label, Btn::Ghost, true, 0.0).on_hover_ui(tip).clicked() {
            *open = !*open;
        }
        if let Some((_, good)) = v.summary.first() {
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 3.0, if *good { GREEN } else { RED });
        }
    } else if let Some(s) = equipped {
        ui.label(txt(format!("\u{2713} {}", s.label()), 11.5, GREEN));
    } else {
        let tip = match fits {
            [s] => format!("Save as your {}: later price checks of the same item class compare against it", s.label().to_lowercase()),
            _ => "Save as equipped: pick the slot".to_string(),
        };
        if button(ui, "Set equipped", Btn::Ghost, true, 0.0).on_hover_text(tip).clicked() {
            match fits {
                [s] => {
                    set(*s, raw);
                    *equipped = Some(*s);
                    versus.retain(|v| v.slot != *s);
                }
                _ => *open = true,
            }
        }
    }
}

/// The "vs equipped" block of the price card, with the buttons that store the item.
pub fn section(ui: &mut egui::Ui, versus: &mut Vec<Versus>, fits: &[Slot], equipped: &mut Option<Slot>, raw: &str) {
    if fits.is_empty() {
        return;
    }
    ui.add_space(4.0);
    for v in versus.iter() {
        ui.horizontal(|ui| {
            ui.label(txt(v.slot.label(), 11.0, FAINT));
            ui.add(egui::Label::new(txt(&v.name, 11.0, MUTED)).truncate());
        });
        if v.rows.is_empty() {
            ui.label(txt("Same stats", 12.0, MUTED));
            continue;
        }
        if !v.summary.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let n = v.summary.len();
                for (i, (s, good)) in v.summary.iter().enumerate() {
                    let sep = if i + 1 < n { "," } else { "" };
                    ui.label(bold(format!("{s}{sep}"), 12.5, if *good { GREEN } else { RED }));
                }
            });
        }
        let row = |ui: &mut egui::Ui, r: &Row| {
            ui.add(egui::Label::new(txt(&r.text, 11.5, if r.good { GREEN } else { RED })).wrap());
        };
        for r in v.rows.iter().take(SHOWN_ROWS) {
            row(ui, r);
        }
        if v.rows.len() > SHOWN_ROWS {
            let id = ui.make_persistent_id(("versus_more", v.slot.key()));
            crate::panel::disclosure(ui, id, &format!("{} more", v.rows.len() - SHOWN_ROWS), |ui| {
                for r in &v.rows[SHOWN_ROWS..] {
                    row(ui, r);
                }
            });
        }
        ui.add_space(2.0);
    }
    ui.horizontal(|ui| {
        match equipped {
            Some(s) => {
                ui.label(txt(format!("Saved as your {}", s.label().to_lowercase()), 11.0, GREEN));
            }
            None if versus.is_empty() => {
                ui.label(txt("Nothing saved for this slot", 11.0, FAINT));
            }
            None => {}
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for &s in fits.iter().rev() {
                let label = if fits.len() == 1 { "Set as equipped".to_string() } else { s.label().to_string() };
                if button(ui, &label, Btn::Ghost, true, 0.0).on_hover_text(format!("Compare later items with this one ({})", s.label())).clicked() {
                    set(s, raw);
                    *equipped = Some(s);
                    versus.retain(|v| v.slot != s);
                }
            }
            if fits.len() > 1 {
                ui.label(txt("Set as", 11.0, FAINT));
            }
        });
    });
}

/// Main-window page: what is saved per slot.
pub fn page(ui: &mut egui::Ui) {
    ui.label(txt("Price-check an item and press \"Set as equipped\" to save it here. Later price checks of the same slot show what would change.", 12.0, MUTED));
    ui.add_space(10.0);
    for s in SLOTS {
        let raw = get(s);
        ui.horizontal(|ui| {
            ui.add_sized([110.0, 22.0], egui::Label::new(txt(s.label(), 12.0, FAINT)));
            match &raw {
                Some(r) => {
                    ui.add(egui::Label::new(txt(title(r), 12.5, TEXT)).truncate());
                }
                None => {
                    ui.label(txt("Empty", 12.0, FAINT));
                }
            }
            if raw.is_some() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Clear", Btn::Ghost, true, 0.0).clicked() {
                        clear(s);
                    }
                });
            }
        });
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top() + 2.0, Stroke::new(1.0, LINE));
        ui.add_space(5.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    mod fixtures {
        include!("../parser/tests/fixtures/mod.rs");
    }

    const OLD_HELM: &str = "Item Class: Helmets\nRarity: Rare\nGrim Visage\nHeavy Crown\n--------\nArmour: 200 (augmented)\n--------\nItem Level: 81\n--------\n+40 to maximum Life\n+20% to Fire Resistance\n+10% to Cold Resistance\n+10 to Strength\n";
    const NEW_HELM: &str = "Item Class: Helmets\nRarity: Rare\nDoom Brow\nHeavy Crown\n--------\nArmour: 250 (augmented)\n--------\nItem Level: 82\n--------\n+80 to maximum Life\n+30% to Fire Resistance\n+12% to all Elemental Resistances\n+11% to Chaos Resistance\n";

    #[test]
    fn helmet_diff() {
        let data = crate::load_data().unwrap();
        let new = poex2_parser::parse(NEW_HELM, &data).unwrap();
        assert_eq!(slots(&new), &[Slot::Helmet]);
        let vs = against(&new, &data, |s| (s == Slot::Helmet).then(|| OLD_HELM.to_string()));
        assert_eq!(vs.len(), 1);
        let texts: Vec<(&str, bool)> = vs[0].rows.iter().map(|r| (r.text.as_str(), r.good)).collect();
        // Fire 30 + 3x12 = 66 against 30: +36 total elemental; +11 chaos; +40 life; strength lost.
        for want in [("+50 Armour", true), ("+40 maximum Life", true), ("+36% total Elemental Resistance", true), ("+11% Chaos Resistance", true), ("-10 total Attributes", false)] {
            assert!(texts.contains(&want), "{want:?} not in {texts:?}");
        }
        assert!(!texts.iter().any(|t| t.0.contains("Fire Resistance") && !t.0.contains("total")), "{texts:?}");
        let sum: Vec<&str> = vs[0].summary.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(sum, ["+40 life", "+47% res", "+50 armour"]);
        assert!(against(&new, &data, |_| None).is_empty());
    }

    #[test]
    fn only_the_same_item_class_compares() {
        let data = crate::load_data().unwrap();
        let ring = poex2_parser::parse(fixtures::RARE_WITH_IMPLICIT, &data).unwrap();
        assert_eq!(slots(&ring), &[Slot::RingL, Slot::RingR]);
        let shield = "Item Class: Shields\nRarity: Normal\nSplintered Tower Shield\n--------\nBlock chance: 20%\nArmour: 20\n--------\nItem Level: 10\n";
        let wand = poex2_parser::parse(fixtures::WAND_RARE_ITEM, &data).unwrap();
        assert_eq!(slots(&wand), &[Slot::Weapon, Slot::Offhand]);
        assert!(against(&wand, &data, |s| (s == Slot::Offhand).then(|| shield.to_string())).is_empty());
        // Only the same item class compares: a saved dagger is not a wand.
        let dagger = "Item Class: Daggers\nRarity: Normal\nGlass Shank\n--------\nPhysical Damage: 6-10\nCritical Hit Chance: 5.00%\nAttacks per Second: 1.45\n--------\nItem Level: 10\n";
        assert!(against(&wand, &data, |s| (s == Slot::Weapon).then(|| dagger.to_string())).is_empty());
        assert_eq!(against(&wand, &data, |s| (s == Slot::Offhand).then(|| fixtures::WAND_RARE_ITEM.to_string())).len(), 1);
        assert_eq!(title(OLD_HELM), "Grim Visage, Heavy Crown");
    }
}

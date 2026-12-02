//! Sample items, a fake price snapshot and fake trade listings for `--mock`. No network.
use crate::panel::{self, Listing, PanelState, Search};
use eframe::egui;
use poex2_parser::Data;
use poex2_types::{Kind, PriceEntry, PriceSnapshot};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DIVINE_IN_EXALTED: f64 = 160.0;

const CURRENCY: &str = "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 3/20\n--------\nRandomises the numeric values of the random modifiers on an item\n--------\nRight click this item then left click a magic, rare or unique item to apply it.\n";

const RARE_PLAIN: &str = "Item Class: Bows\nRarity: Rare\nDoom Bane\nRider Bow\n--------\nPhysical Damage: 36-61\nCritical Hit Chance: 5.00%\nAttacks per Second: 1.20\n--------\nRequires: Level 51, 103 Dex\n--------\nItem Level: 80\n--------\nAdds 5 to 82 Lightning Damage\nAdds 27 to 36 Fire Damage\n+57 to Accuracy Rating\n15% increased Light Radius\n";

const UNIQUE: &str = r##"Item Class: Foci
Rarity: Unique
The Eternal Spark
Crystal Focus
--------
Energy Shield: 44 (augmented)
--------
Requires: Level 26, 43 (augmented) Int
--------
Item Level: 81
--------
{ Unique Modifier — Defences }
56(50-70)% increased Energy Shield
{ Unique Modifier — Mana }
40% increased Mana Regeneration Rate while stationary
{ Unique Modifier — Elemental, Lightning, Resistance }
+26(20-30)% to Lightning Resistance
{ Unique Modifier — Elemental, Lightning, Resistance }
+5% to Maximum Lightning Resistance
{ Unique Modifier — Mana }
40% increased Mana Regeneration Rate
--------
A flash of blue, a stormcloud's kiss,
her motionless dance the pulse of bliss
"##;

const RARE_ADVANCED: &str = r##"Item Class: Bows
Rarity: Rare
Miracle Siege
Obliterator Bow
--------
Quality: +25% (augmented)
Physical Damage: 381-705 (augmented)
Critical Hit Chance: 9.40% (augmented)
Attacks per Second: 1.15
--------
Requires: Level 78, 163 (unmet) Dex
--------
Sockets: S S
--------
Item Level: 81
--------
36% increased Physical Damage (rune)
--------
{ Implicit Modifier }
50% reduced Projectile Range
--------
{ Prefix Modifier "Flaring" (Tier: 1) — Damage, Physical, Attack }
Adds 32(26-39) to 59(44-66) Physical Damage (fractured)

{ Prefix Modifier "Bloodthirsty" (Tier: 4) — Damage, Physical, Attack }
134(110-134)% increased Physical Damage

{ Prefix Modifier "Champion's" (Tier: 4) — Damage, Physical, Attack }
54(45-54)% increased Physical Damage
+113(98-123) to Accuracy Rating

{ Suffix Modifier "of the Essence" — Speed }
20(20-25)% chance to gain Onslaught on Killing Hits with this Weapon

{ Suffix Modifier "of the Essence" — Attack }
+3 to Level of all Attack Skills

{ Suffix Modifier "of Ruin" (Tier: 2) — Attack, Critical }
+4.4(3.81-4.4)% to Critical Hit Chance

--------
Fractured Item
"##;

const CORRUPTED: &str = r##"Item Class: Crossbows
Rarity: Rare
Storm Core
Gemini Crossbow
--------
Quality: +20% (augmented)
Physical Damage: 74-231 (augmented)
Lightning Damage: 10-273 (lightning)
Critical Hit Chance: 5.00%
Attacks per Second: 1.89 (augmented)
Reload Time: 0.93 (augmented)
--------
Requires: Level 78, 89 Str, 89 Dex
--------
Sockets: S S
--------
Item Level: 80
--------
45% increased Elemental Damage with Attacks (enchant)
--------
18% increased Physical Damage (rune)
Gain 30 Mana per enemy killed (rune)
--------
{ Implicit Modifier — Attack }
Loads an additional bolt
--------
Grants Skill: Level 18 Cackling Companions
--------
{ Fractured Prefix Modifier "Electrocuting" (Tier: 2) — Damage, Elemental, Lightning, Attack }
Adds 10(1-16) to 273(239-300) Lightning Damage
{ Prefix Modifier "Razor-sharp" (Tier: 3) — Damage, Physical, Attack }
Adds 24(23-35) to 51(39-59) Physical Damage
{ Prefix Modifier "Overpowering" (Tier: 2) — Damage, Elemental, Attack }
109(100-119)% increased Elemental Damage with Attacks
{ Suffix Modifier "of the Drought" (Tier: 1) — Mana, Physical, Attack }
Leeches 7.59(7-7.9)% of Physical Damage as Mana
{ Desecrated Suffix Modifier "of Siphoning" (Tier: 3) — Mana }
Gain 21(21-27) Mana per enemy killed
{ Suffix Modifier "of Acclaim" (Tier: 1) — Attack, Speed }
18(17-19)% increased Attack Speed
--------
Corrupted
--------
Fractured Item
"##;

const SAMPLES: [(&str, &str); 5] = [
    ("Currency stack", CURRENCY),
    ("Unique", UNIQUE),
    ("Rare (Ctrl+C)", RARE_PLAIN),
    ("Rare (Ctrl+Alt+C)", RARE_ADVANCED),
    ("Corrupted rare", CORRUPTED),
];

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn entry(kind: Kind, name: &str, base: Option<&str>, div: f64, spark: [f64; 7]) -> PriceEntry {
    PriceEntry {
        kind,
        category: if kind == Kind::Currency { "Currency" } else { "UniqueFoci" }.into(),
        id: name.to_lowercase().replace(' ', "-"),
        name: name.into(),
        base_type: base.map(Into::into),
        value_divine: div,
        value_exalted: Some(div * DIVINE_IN_EXALTED),
        volume: (kind == Kind::Currency).then_some(1840.0),
        listings: (kind == Kind::Unique).then_some(23),
        sparkline: spark.iter().map(|v| Some(*v)).collect(),
    }
}

pub fn snapshot(stale: bool) -> PriceSnapshot {
    let age = if stale { 5 * 3600 } else { 420 };
    PriceSnapshot {
        league: "Mock League".into(),
        source: "poe.ninja (mock)".into(),
        fetched_at: now().saturating_sub(age),
        divine_in_exalted: Some(DIVINE_IN_EXALTED),
        entries: vec![
            entry(Kind::Currency, "Divine Orb", None, 1.0, [0.0, 1.2, -0.4, 2.0, 0.8, -1.1, 1.5]),
            entry(Kind::Currency, "Exalted Orb", None, 1.0 / DIVINE_IN_EXALTED, [0.3, -0.2, 0.1, 0.0, -0.5, -0.3, -0.8]),
            entry(Kind::Unique, "The Eternal Spark", Some("Crystal Focus"), 0.35, [2.0, 3.5, -1.0, 4.2, 6.0, 1.5, 2.5]),
        ],
    }
}

fn listings(n: usize) -> Search {
    const CUR: [&str; 3] = ["exalted", "divine", "chaos"];
    const ACC: [&str; 5] = ["Maraketh#1234", "Vaal_Trader#8812", "ZizArc#4021", "exiled_one#7777", "Karui#3030"];
    let rows = (0..10)
        .map(|i| Listing {
            amount: (3 + i * 2 + n) as f64,
            currency: CUR[(i / 4) % 3].into(),
            account: ACC[(i + n) % 5].into(),
            listed_secs_ago: 90 * (i as u64 + 1).pow(2),
            item_level: 78 + (i as u32 % 5),
        })
        .collect();
    Search::Done { total: 137, rows }
}

pub struct MockApp {
    data: Result<Data, String>,
    pasted: String,
    selected: usize,
    stale: bool,
    state: Option<PanelState>,
    pending: Option<Instant>,
    searches: usize,
}

impl MockApp {
    pub fn new() -> Self {
        let dir = crate::data_dir();
        let data = Data::load(&dir).map_err(|e| format!("cannot load parser data from {}: {e}", dir.display()));
        let mut app = Self { data, pasted: String::new(), selected: 0, stale: false, state: None, pending: None, searches: 0 };
        app.select(0);
        app
    }

    fn load(&mut self, text: &str) {
        self.pending = None;
        self.state = Some(match &self.data {
            Ok(d) => PanelState::from_text(text.to_string(), d),
            Err(e) => PanelState::error(text.to_string(), e.clone()),
        });
    }

    fn select(&mut self, i: usize) {
        self.selected = i;
        self.load(SAMPLES[i].1);
    }
}

impl eframe::App for MockApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(t) = self.pending {
            if t.elapsed() >= Duration::from_millis(500) {
                self.pending = None;
                self.searches += 1;
                if let Some(s) = &mut self.state {
                    // Every third search hits the mock rate limit.
                    s.search = if self.searches.is_multiple_of(3) { Search::RateLimited(12) } else { listings(self.searches) };
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        egui::Panel::top("bar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, (label, _)) in SAMPLES.iter().enumerate() {
                    if ui.selectable_label(self.selected == i, *label).clicked() {
                        self.select(i);
                    }
                }
                ui.checkbox(&mut self.stale, "stale prices");
            });
            ui.collapsing("Paste item text", |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.pasted).desired_rows(4).desired_width(f32::INFINITY));
                if ui.button("Parse").clicked() {
                    let t = self.pasted.clone();
                    self.selected = usize::MAX;
                    self.load(&t);
                }
            });
        });
        let snap = snapshot(self.stale);
        let mut search = false;
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if let Some(st) = &mut self.state {
                    search = panel::show(ui, st, Some(&snap), &snap.league, true);
                }
            });
        });
        if search {
            if let Some(s) = &mut self.state {
                s.search = Search::Searching;
            }
            self.pending = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_parse_and_price() {
        let data = Data::load(crate::data_dir()).unwrap();
        let snap = snapshot(false);
        for (name, text) in SAMPLES {
            let st = PanelState::from_text(text.to_string(), &data);
            let it = st.item.as_ref().unwrap_or_else(|e| panic!("{name}: {e}"));
            match name {
                "Currency stack" | "Unique" => assert!(panel::find_price(&snap, it).is_some(), "{name}"),
                _ => assert!(!st.filters.is_empty(), "{name}"),
            }
        }
    }
}

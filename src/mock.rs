//! Sample items, a fake price snapshot and fake trade listings for `--mock`. No network.
use crate::panel::{self, Listing, PanelState, Search};
use eframe::egui;
use poex2_parser::Data;
use poex2_types::{Kind, PriceEntry, PriceSnapshot};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DIVINE_IN_EXALTED: f64 = 160.0;

const CURRENCY: &str = "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 3/20\n--------\nRandomises the numeric values of the random modifiers on an item\n--------\nRight click this item then left click a magic, rare or unique item to apply it.\n";

const UNIQUE: &str = "Item Class: Foci\nRarity: Unique\nThe Eternal Spark\nCrystal Focus\n--------\nEnergy Shield: 44 (augmented)\n--------\nRequires: Level 26, 43 (augmented) Int\n--------\nItem Level: 81\n--------\n56% increased Energy Shield\n40% increased Mana Regeneration Rate while stationary\n+26% to Lightning Resistance\n+5% to Maximum Lightning Resistance\n40% increased Mana Regeneration Rate\n--------\nA flash of blue, a stormcloud's kiss,\nher motionless dance the pulse of bliss\n";

const RARE_PLAIN: &str = "Item Class: Bows\nRarity: Rare\nDoom Bane\nRider Bow\n--------\nPhysical Damage: 36-61\nCritical Hit Chance: 5.00%\nAttacks per Second: 1.20\n--------\nRequires: Level 51, 103 Dex\n--------\nItem Level: 80\n--------\nAdds 5 to 82 Lightning Damage\nAdds 27 to 36 Fire Damage\n+57 to Accuracy Rating\n15% increased Light Radius\n";

const UNIQUE_ADV: &str = r##"Item Class: Foci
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

const SAMPLES: [(&str, &str); 6] = [
    ("Currency", CURRENCY),
    ("Unique", UNIQUE),
    ("Unique adv.", UNIQUE_ADV),
    ("Rare", RARE_PLAIN),
    ("Rare adv.", RARE_ADVANCED),
    ("Corrupted", CORRUPTED),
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
    let mut rows: Vec<Listing> = (0..10)
        .map(|i| {
            let (amount, currency) = ((3 + i * 2 + n) as f64, CUR[(i / 4) % 3]);
            let rate = match currency {
                "divine" => DIVINE_IN_EXALTED,
                "chaos" => 0.4,
                _ => 1.0,
            };
            Listing {
                amount,
                currency: currency.into(),
                account: ACC[(i + n) % 5].into(),
                listed_secs_ago: 90 * (i as u64 + 1).pow(2),
                item_level: 78 + (i as u32 % 5),
                value_exalted: amount * rate,
            }
        })
        .collect();
    rows.sort_by(|a, b| a.value_exalted.total_cmp(&b.value_exalted));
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
    shot: Option<Shot>,
}

/// Dev-only: `POEX2_SCREENSHOT=<png>` [`POEX2_SAMPLE=<n>`] [`POEX2_SEARCH=done|loading|limit|error`] [`POEX2_STALE=1`].
struct Shot {
    path: String,
    frame: u32,
    asked: bool,
}

fn crc32(data: &[u8], mut c: u32) -> u32 {
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(c & 1));
        }
    }
    c
}

fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(body);
    out.extend((!crc32(body, crc32(kind, !0))).to_be_bytes());
}

/// Uncompressed (stored-deflate) RGBA PNG.
fn write_png(path: &str, img: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = img.resolution();
    let mut raw = Vec::with_capacity((w * 4 + 1) * h);
    for row in img.pixels().chunks(w) {
        raw.push(0);
        raw.extend(row.iter().flat_map(|c| c.to_array()));
    }
    let mut z = vec![0x78, 0x01];
    let n = raw.chunks(65535).count();
    for (i, c) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == n) as u8);
        z.extend((c.len() as u16).to_le_bytes());
        z.extend((!(c.len() as u16)).to_le_bytes());
        z.extend(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend((w as u32).to_be_bytes());
    ihdr.extend((h as u32).to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    png_chunk(&mut out, b"IHDR", &ihdr);
    png_chunk(&mut out, b"IDAT", &z);
    png_chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out)
}

fn env_usize(k: &str) -> Option<usize> {
    std::env::var(k).ok()?.parse().ok()
}

impl MockApp {
    pub fn new() -> Self {
        let dir = crate::data_dir();
        let data = Data::load(&dir).map_err(|e| format!("cannot load parser data from {}: {e}", dir.display()));
        let shot = std::env::var("POEX2_SCREENSHOT").ok().map(|path| Shot { path, frame: 0, asked: false });
        let stale = std::env::var("POEX2_STALE").is_ok();
        let mut app = Self { data, pasted: String::new(), selected: 0, stale, state: None, pending: None, searches: 0, shot };
        app.select(env_usize("POEX2_SAMPLE").filter(|i| *i < SAMPLES.len()).unwrap_or(0));
        if app.shot.is_some()
            && let Some(s) = &mut app.state
        {
            s.search = match std::env::var("POEX2_SEARCH").as_deref() {
                Ok("done") => listings(1),
                Ok("loading") => Search::Searching,
                Ok("limit") => Search::RateLimited(12),
                Ok("error") => Search::Failed("Trade search failed: upstream returned 502.".into()),
                _ => Search::Idle,
            };
        }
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
        if let Some(sh) = &mut self.shot {
            sh.frame += 1;
            ctx.request_repaint();
            if sh.frame > 5 && !sh.asked {
                sh.asked = true;
                let path = sh.path.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    if let Err(e) = write_png(&path, &img) {
                        eprintln!("poex2: screenshot failed: {e}");
                    }
                    std::process::exit(0);
                })));
            }
        }
        egui::Panel::top("bar").frame(egui::Frame::new().fill(panel::BG).inner_margin(egui::Margin::symmetric(14, 12))).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            egui::Frame::new()
                .fill(panel::CARD)
                .stroke(egui::Stroke::new(1.0, panel::BORDER))
                .corner_radius(8)
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.spacing_mut().button_padding.x = 2.0;
                    ui.horizontal(|ui| {
                        let w = ((ui.available_width() - 2.0 * (SAMPLES.len() - 1) as f32) / SAMPLES.len() as f32).floor() - 1.0;
                        for (i, (label, _)) in SAMPLES.iter().enumerate() {
                            let on = self.selected == i;
                            let t = egui::RichText::new(*label).size(12.0);
                            let b = egui::Button::new(if on { t.strong().color(panel::ACCENT) } else { t.color(panel::MUTED) })
                                .fill(if on { panel::CARD_HI } else { egui::Color32::TRANSPARENT })
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(6)
                                .min_size(egui::vec2(w, 26.0));
                            if ui.add(b).clicked() {
                                self.select(i);
                            }
                        }
                    });
                });
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.stale, egui::RichText::new("Stale prices").size(12.0).color(panel::MUTED));
            });
            egui::Frame::new()
                .fill(panel::CARD)
                .stroke(egui::Stroke::new(1.0, panel::BORDER))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::CollapsingHeader::new(egui::RichText::new("Paste item text").size(12.5).color(panel::MUTED)).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut self.pasted).desired_rows(4).desired_width(f32::INFINITY));
                        if ui.button("Parse").clicked() {
                            let t = self.pasted.clone();
                            self.selected = usize::MAX;
                            self.load(&t);
                        }
                    });
                });
        });
        let snap = snapshot(self.stale);
        let mut search = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(panel::BG).inner_margin(egui::Margin::symmetric(14, 4))).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if let Some(st) = &mut self.state {
                    search = panel::show(ui, st, Some(&snap), &snap.league, true);
                }
                ui.add_space(12.0);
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
                "Currency" | "Unique" | "Unique adv." => assert!(panel::find_price(&snap, it).is_some(), "{name}"),
                _ => assert!(!st.filters.is_empty(), "{name}"),
            }
        }
    }
}

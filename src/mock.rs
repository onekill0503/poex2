//! Sample items, a fake price snapshot and fake trade listings for `--mock`. No network.
use crate::main_ui::{MainUi, Page};
use crate::panel::{self, ListedItem, ListedMod, ListedProperty, Listing, PanelState, Search};
use crate::screen::{self, OcrLine};
use crate::theme;
use eframe::egui;
use poex2_parser::{Data, ModKind, Rarity};
use poex2_types::{ExchangePair, ExchangeSnapshot, Kind, PriceEntry, PriceSnapshot};
use std::sync::Arc;
use std::time::{Duration, Instant};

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

const STACK: &str = "Item Class: Stackable Currency\nRarity: Currency\nOrb of Annulment\n--------\nStack Size: 12/20\n--------\nRemoves a random modifier from an item\n--------\nRight click this item then left click a magic or rare item to apply it.\n";

const UNID_UNIQUE: &str = "Item Class: Amulets\nRarity: Unique\nStellar Amulet\n--------\nRequires: Level 59\n--------\nItem Level: 79\n--------\nUnidentified\n";

const SAMPLES: [(&str, &str); 8] = [
    ("Currency", CURRENCY),
    ("Unique", UNIQUE),
    ("Unique+", UNIQUE_ADV),
    ("Rare", RARE_PLAIN),
    ("Rare+", RARE_ADVANCED),
    ("Corrupted", CORRUPTED),
    ("Stack", STACK),
    ("Unid unique", UNID_UNIQUE),
];

/// Seven points of % change against 7 days ago (poe.ninja's cumulative sparkline), varied but
/// stable per name; `drift` tilts the week up or down.
fn week(name: &str, drift: f64) -> Vec<Option<f64>> {
    let mut x = name.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    let mut total = 0.0;
    (0..7)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            let noise = (x % 1000) as f64 / 1000.0 - 0.5;
            total += drift + noise * 5.0;
            Some((total * 10.0).round() / 10.0)
        })
        .collect()
}

fn entry(kind: Kind, category: &str, name: &str, div: f64, volume: f64, drift: f64) -> PriceEntry {
    PriceEntry {
        kind,
        category: category.into(),
        id: name.to_lowercase().replace(' ', "-"),
        name: name.into(),
        base_type: None,
        value_divine: div,
        value_exalted: Some(div * DIVINE_IN_EXALTED),
        volume: (kind == Kind::Currency).then_some(volume),
        listings: (kind == Kind::Unique).then_some(volume as u32),
        sparkline: week(name, drift),
        icon: None,
        implicits: vec![],
        mods: vec![],
        flavour: None,
        fallback: false,
    }
}

pub fn snapshot(stale: bool) -> PriceSnapshot {
    let age = if stale { 5 * 3600 } else { 420 };
    let ex = 1.0 / DIVINE_IN_EXALTED;
    #[rustfmt::skip]
    let currency: [(&str, &str, f64, f64, f64); 42] = [
        ("Currency", "Divine Orb", 1.0, 48200.0, 0.4),
        ("Currency", "Exalted Orb", ex, 61500.0, -0.2),
        ("Currency", "Chaos Orb", 8.0 * ex, 9200.0, 0.9),
        ("Currency", "Mirror of Kalandra", 2350.0, 41.0, 1.6),
        ("Currency", "Orb of Annulment", 0.6, 3100.0, -1.1),
        ("Currency", "Fracturing Orb", 0.42, 2650.0, 2.4),
        ("Currency", "Perfect Jeweller's Orb", 0.6, 1900.0, -0.6),
        ("Currency", "Greater Jeweller's Orb", 0.07, 740.0, 0.2),
        ("Currency", "Vaal Orb", 0.012, 1400.0, -0.3),
        ("Currency", "Orb of Chance", 0.009, 310.0, 0.0),
        ("Currency", "Gemcutter's Prism", 0.004, 260.0, -0.8),
        ("Currency", "Orb of Alchemy", 0.0025, 880.0, 0.1),
        ("Currency", "Glassblower's Bauble", 0.0021, 95.0, 0.6),
        ("Currency", "Regal Orb", 0.0019, 620.0, -0.4),
        ("Currency", "Arcanist's Etcher", 0.0016, 120.0, 0.3),
        ("Currency", "Artificer's Orb", 0.0011, 150.0, -0.1),
        ("Omens", "Omen of Whittling", 1.6, 820.0, 1.9),
        ("Omens", "Omen of Light", 0.9, 240.0, -1.4),
        ("Omens", "Omen of Dextral Exaltation", 0.24, 510.0, 0.7),
        ("Omens", "Omen of Corruption", 0.18, 330.0, -2.2),
        ("Essences", "Essence of Hysteria", 0.38, 190.0, 1.2),
        ("Essences", "Greater Essence of Haste", 0.03, 420.0, -0.5),
        ("Essences", "Greater Essence of Electricity", 0.012, 260.0, 0.4),
        ("Essences", "Essence of the Body", 0.002, 300.0, -0.2),
        ("Runes", "Greater Iron Rune", 0.005, 380.0, 0.9),
        ("Currency", "Armourer's Scrap", 2.72 * ex, 2400.0, -0.1),
        ("Runes", "Glacial Rune", 13.3 * ex, 170.0, -0.7),
        ("Runes", "Greater Glacial Rune", 0.3074 * ex, 120.0, 0.4),
        ("Runes", "Adept Rune", 37.0 * ex, 90.0, 1.1),
        ("Runes", "Greater Adept Rune", 1.13 * ex, 110.0, -0.5),
        ("Runes", "Rune of Vitality", 24.7 * ex, 60.0, 0.8),
        ("Runes", "Rune of Culmination", 2.73 * ex, 70.0, -1.3),
        ("Runes", "Rune of the Blossom", 29.1 * ex, 55.0, 2.1),
        ("Runes", "Ancient Rune of Splinters", 1.89 * ex, 140.0, 0.2),
        ("Runes", "Storm Rune", 0.0013, 160.0, 0.0),
        ("Runes", "Desert Rune", 0.0011, 140.0, -0.3),
        ("Runes", "Iron Rune", 0.0007, 210.0, -1.0),
        ("Fragments", "Ancient Crisis Fragment", 0.09, 130.0, 2.8),
        ("Fragments", "Simulacrum Splinter", 0.006, 410.0, -0.9),
        ("Fragments", "Breach Splinter", 0.0008, 340.0, 0.5),
        ("Catalysts", "Neural Catalyst", 0.009, 75.0, -0.4),
        ("Catalysts", "Flesh Catalyst", 0.006, 88.0, 0.6),
    ];
    let mut entries: Vec<PriceEntry> = currency.iter().map(|(c, n, d, v, t)| entry(Kind::Currency, c, n, *d, *v, *t)).collect();
    // A missing day, as poe.ninja reports for thinly traded items.
    if let Some(m) = entries.iter_mut().find(|e| e.name == "Mirror of Kalandra") {
        m.sparkline[2] = None;
    }
    // New-league items and uniques have no embedded art: their icons come from the cache.
    let art = |f: &str| Some(format!("https://web.poecdn.com/gen/image/{f}"));
    #[rustfmt::skip]
    let extra = [
        (Kind::Currency, "LineageSupportGems", "Garukhan's Resolve", None, 485.2, 40.0, "WzI1LDE0LHsiZiI6IjJESXRlbXMvR2Vtcy9OZXcvTmV3U3VwcG9ydC9MaW5lYWdlL0dhcnVraGFuIiwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/392773e9fd/Garukhan.png"),
        (Kind::Currency, "LineageSupportGems", "Rakiata's Flow", None, 98.1, 25.0, "WzI1LDE0LHsiZiI6IjJESXRlbXMvR2Vtcy9OZXcvTmV3U3VwcG9ydC9MaW5lYWdlL1Jha2lhdGEiLCJzY2FsZSI6MSwicmVhbG0iOiJwb2UyIn1d/20a70b7bd3/Rakiata.png"),
        (Kind::Unique, "UniqueArmours", "The Eternal Spark", Some("Crystal Focus"), 0.35, 23.0, "WzI1LDE0LHsiZiI6IjJESXRlbXMvT2ZmaGFuZC9Gb2NpL1VuaXF1ZXMvRXRlcm5hbFNwYXJrIiwidyI6MiwiaCI6Mywic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/97e8b781ae/EternalSpark.png"),
        (Kind::Unique, "UniqueWeapons", "Redbeak", Some("Shortsword"), 7358.0, 12.0, "WzI1LDE0LHsiZiI6IjJESXRlbXMvV2VhcG9ucy9PbmVIYW5kV2VhcG9ucy9PbmVIYW5kU3dvcmRzL1VuaXF1ZXMvUmVkYmVhayIsInciOjIsImgiOjMsInNjYWxlIjoxLCJyZWFsbSI6InBvZTIifV0/33c430b8b4/Redbeak.png"),
        (Kind::Unique, "UniqueAccessories", "Headhunter", Some("Heavy Belt"), 87.7, 817.0, "WzI1LDE0LHsiZiI6IjJESXRlbXMvQmVsdHMvVW5pcXVlcy9IZWFkaHVudGVyIiwidyI6MiwiaCI6MSwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/24accb4eec/Headhunter.png"),
        (Kind::Unique, "UniqueAccessories", "Astramentis", Some("Stellar Amulet"), 0.184, 3786.0, "WzI1LDE0LHsiZiI6IjJESXRlbXMvQW11bGV0cy9VbmlxdWVzL0FzdHJhbWVudGlzIiwidyI6MSwiaCI6MSwic2NhbGUiOjEsInJlYWxtIjoicG9lMiJ9XQ/541d1c98f9/Astramentis.png"),
        (Kind::Unique, "UniqueAccessories", "Hinekora's Sight", Some("Stellar Amulet"), 2.1, 214.0, ""),
        (Kind::Unique, "UniqueAccessories", "Strugglescream", Some("Stellar Amulet"), 0.031, 1290.0, ""),
    ];
    for (kind, cat, name, base, div, n, file) in extra {
        let mut e = entry(kind, cat, name, div, n, 1.5);
        e.base_type = base.map(String::from);
        e.icon = (!file.is_empty()).then(|| art(file)).flatten();
        entries.push(e);
    }
    let text = |m: &[&str], f: &str| (m.iter().map(|s| s.to_string()).collect::<Vec<_>>(), Some(f.to_string()));
    for e in &mut entries {
        (e.mods, e.flavour) = match e.name.as_str() {
            "Redbeak" => text(&["Adds (4-6) to (7-10) Physical Damage", "10% increased Attack Speed", "Gain 3 Life per enemy killed", "100% increased Attack Damage while on Low Life"], "As battle calms, blood turns to rust."),
            "The Eternal Spark" => text(&["(50-70)% increased Energy Shield", "40% increased Mana Regeneration Rate while stationary", "+(20-30)% to Lightning Resistance", "+5% to Maximum Lightning Resistance", "40% increased Mana Regeneration Rate"], "A flash of blue, a stormcloud's kiss,\nher motionless dance the pulse of bliss"),
            _ => continue,
        };
    }
    PriceSnapshot {
        league: "Mock League".into(),
        source: "poe.ninja (mock)".into(),
        fetched_at: panel::now().saturating_sub(age),
        divine_in_exalted: Some(DIVINE_IN_EXALTED),
        entries,
    }
}

/// An hour of the exchange digest, shaped like GGG's (pair order and metadata paths as listed).
pub fn exchange() -> ExchangeSnapshot {
    #[rustfmt::skip]
    let pairs = [
        ("Divine Orb", "CurrencyModValues", "Exalted Orb", "CurrencyAddModToRare", 39, 19357, 471.0, 643.0, 367, 1977672),
        ("Chaos Orb", "CurrencyRerollRare", "Divine Orb", "CurrencyModValues", 4153, 554, 0.111111, 0.142857, 25968, 3743),
        ("Chaos Orb", "CurrencyRerollRare", "Exalted Orb", "CurrencyAddModToRare", 121, 4425, 36.0, 89.0, 428, 99180),
        ("Mirror of Kalandra", "CurrencyDuplicate", "Divine Orb", "CurrencyModValues", 2, 14110, 7010.0, 7100.0, 0, 233985),
        ("Omen of Whittling", "OmenOnChaosLowestLevelMod", "Divine Orb", "CurrencyModValues", 104, 1565, 13.0, 16.0, 796, 7466),
        ("Orb of Annulment", "CurrencyRemoveMod", "Exalted Orb", "CurrencyAddModToRare", 17, 1709, 65.0, 216.0, 222, 6344),
        ("Divine Orb", "CurrencyModValues", "Orb of Annulment", "CurrencyRemoveMod", 195, 455, 1.0, 3.0, 1114, 58979),
        ("Divine Orb", "CurrencyModValues", "Perfect Chaos Orb", "CurrencyRerollRare3", 521, 100, 0.1875, 0.25, 10167, 3353),
        ("Omen of Sinistral Erasure", "OmenOnChaosPrefix", "Divine Orb", "CurrencyModValues", 27, 773, 25.0, 34.0, 173, 2760),
        ("Omen of Sinistral Exaltation", "OmenOnExaltAddPrefixes", "Exalted Orb", "CurrencyAddModToRare", 18, 2672, 40.0, 248.0, 7, 21371),
        ("Vaal Orb", "CurrencyCorrupt", "Exalted Orb", "CurrencyAddModToRare", 65, 396, 6.0, 6.1, 48, 45252),
        ("Blacksmith's Whetstone", "CurrencyWeaponQuality", "Divine Orb", "CurrencyModValues", 444, 23, 0.05, 0.0625, 17059, 0),
        ("Perfect Orb of Augmentation", "CurrencyAddModToMagic3", "Exalted Orb", "CurrencyAddModToRare", 19, 430, 10.0, 90.0, 228, 1078),
        // Thin and outlier-driven: hidden by the default minimum volume.
        ("Greater Exalted Orb", "CurrencyAddModToRare2", "Exalted Orb", "CurrencyAddModToRare", 38, 573, 6.0, 346.0, 2, 15964),
    ];
    let path = |tail: &str| format!("Metadata/Items/Currency/{tail}");
    ExchangeSnapshot {
        league: "Mock League".into(),
        hour: (panel::now() - 2 * 3600) / 3600 * 3600,
        pairs: pairs
            .iter()
            .map(|&(a, ai, b, bi, volume_a, volume_b, low, high, stock_a, stock_b)| ExchangePair { a: a.into(), b: b.into(), a_id: path(ai), b_id: path(bi), volume_a, volume_b, low, high, stock_a, stock_b })
            .collect(),
    }
}

fn md(kind: ModKind, tier: &str, text: String) -> ListedMod {
    ListedMod { kind, tier: (!tier.is_empty()).then(|| tier.into()), text }
}

fn prop(name: &str, value: String, augmented: bool) -> ListedProperty {
    ListedProperty { name: name.into(), value, augmented }
}

/// A plausible listed item for the selected sample; `i` varies rolls, tiers and flags.
fn listed_item(sample: usize, i: usize) -> ListedItem {
    use ModKind::*;
    const NAMES: [&str; 10] =
        ["Doom Bane", "Storm Song", "Gale Thirst", "Blight Arc", "Kraken Wing", "Rune Fletch", "Death Mark", "Eagle Strike", "Cloud Spire", "Wrath Loom"];
    let (p, s) = (|best: usize| format!("P{}", best + i % 3), |best: usize| format!("S{}", best + (i + 1) % 3));
    let n = i as u32;
    let req = |lv: u32, v: u32, stat: &str| vec![("Level".to_string(), lv.to_string()), (stat.to_string(), v.to_string())];
    let mut it = match sample {
        1 | 2 => ListedItem {
            name: "The Eternal Spark".into(),
            type_line: "Crystal Focus".into(),
            item_class: "Foci".into(),
            rarity: Rarity::Unique,
            item_level: Some(64 + n * 2),
            requirements: req(26, 43, "Int"),
            properties: vec![prop("Energy Shield", format!("{}", 40 + n * 3), true)],
            mods: vec![
                md(Explicit, "", format!("{}% increased Energy Shield", 50 + n * 2)),
                md(Explicit, "", "40% increased Mana Regeneration Rate while stationary".into()),
                md(Explicit, "", format!("+{}% to Lightning Resistance", 20 + n)),
                md(Explicit, "", "+5% to Maximum Lightning Resistance".into()),
                md(Explicit, "", "40% increased Mana Regeneration Rate".into()),
            ],
            corrupted: false,
            unidentified: false,
            mirrored: false,
            note: None,
        },
        5 => ListedItem {
            name: NAMES[i % 10].into(),
            type_line: "Gemini Crossbow".into(),
            item_class: "Crossbows".into(),
            rarity: Rarity::Rare,
            item_level: Some(79 + n % 3),
            requirements: vec![("Level".into(), "78".into()), ("Str".into(), "89".into()), ("Dex".into(), "89".into())],
            properties: vec![
                prop("Quality", "+20%".into(), true),
                prop("Physical Damage", format!("{}-{}", 70 + n * 3, 220 + n * 5), true),
                prop("Lightning Damage", format!("{}-{}", 5 + n, 250 + n * 4), false),
                prop("Critical Hit Chance", "5.00%".into(), false),
                prop("Attacks per Second", format!("1.{}", 80 + n), true),
            ],
            mods: vec![
                md(Rune, "", "18% increased Physical Damage".into()),
                md(Implicit, "", "Loads an additional bolt".into()),
                md(Fractured, &p(1), format!("Adds {} to {} Lightning Damage", 8 + n, 260 + n * 3)),
                md(Explicit, &p(2), format!("Adds {} to {} Physical Damage", 22 + n, 48 + n)),
                md(Explicit, &p(1), format!("{}% increased Elemental Damage with Attacks", 100 + n * 2)),
                md(Explicit, &s(1), format!("Leeches {}.{}% of Physical Damage as Mana", 7, n)),
                md(Desecrated, &s(2), format!("Gain {} Mana per enemy killed", 20 + n)),
                md(Explicit, &s(1), format!("{}% increased Attack Speed", 16 + n % 4)),
            ],
            corrupted: true,
            unidentified: false,
            mirrored: false,
            note: None,
        },
        _ => {
            let mut mods = vec![md(Rune, "", "36% increased Physical Damage".into()), md(Implicit, "", "50% reduced Projectile Range".into())];
            if sample == 3 {
                mods.extend([
                    md(Explicit, &p(2), format!("Adds {} to {} Lightning Damage", 4 + n, 78 + n * 2)),
                    md(Explicit, &p(3), format!("Adds {} to {} Fire Damage", 25 + n, 34 + n)),
                    md(Explicit, &p(4), format!("+{} to Accuracy Rating", 52 + n * 3)),
                    md(Explicit, &s(2), format!("{}% increased Light Radius", 14 + n % 3)),
                    md(Explicit, &s(3), format!("+{}% to Fire Resistance", 22 + n)),
                ]);
            } else {
                mods.extend([
                    md(if i.is_multiple_of(3) { Fractured } else { Explicit }, &p(1), format!("Adds {} to {} Physical Damage", 28 + n, 52 + n * 2)),
                    md(Explicit, &p(2), format!("{}% increased Physical Damage", 115 + n * 3)),
                    md(Explicit, &p(4), format!("+{} to Accuracy Rating", 95 + n * 4)),
                    md(Explicit, &s(1), format!("+{}.{}% to Critical Hit Chance", 3 + n % 2, 8 - n % 5)),
                    md(Explicit, &s(2), format!("{}% increased Attack Speed", 14 + n % 5)),
                ]);
                if i == 4 {
                    mods.push(md(Crafted, "S2", "+3 to Level of all Attack Skills".into()));
                }
            }
            ListedItem {
                name: NAMES[i % 10].into(),
                type_line: if sample == 3 { "Rider Bow" } else { "Obliterator Bow" }.into(),
                item_class: "Bows".into(),
                rarity: Rarity::Rare,
                item_level: Some(75 + n % 7),
                requirements: req(if sample == 3 { 51 } else { 78 }, if sample == 3 { 103 } else { 163 }, "Dex"),
                properties: vec![
                    prop("Quality", format!("+{}%", 10 + n), true),
                    prop("Physical Damage", format!("{}-{}", 160 + n * 9, 300 + n * 15), true),
                    prop("Critical Hit Chance", "5.00%".into(), false),
                    prop("Attacks per Second", format!("1.{}", 15 + n % 5), i.is_multiple_of(2)),
                ],
                mods,
                corrupted: false,
                unidentified: false,
                mirrored: false,
                note: None,
            }
        }
    };
    it.corrupted |= i == 3;
    if i == 1 {
        it.note = Some("~price 6 exalted".into());
    }
    it
}

fn listings(n: usize, sample: usize) -> Search {
    const CUR: [&str; 5] = ["exalted", "divine", "chaos", "regal", "annul"];
    const ACC: [&str; 5] = ["Maraketh#1234", "Vaal_Trader#8812", "ZizArc#4021", "exiled_one#7777", "Karui#3030"];
    let mut rows: Vec<Listing> = (0..10)
        .map(|i| {
            let (amount, currency) = ((3 + i * 2 + n) as f64, CUR[(i / 2) % 5]);
            let rate = match currency {
                "divine" => DIVINE_IN_EXALTED,
                "chaos" => 0.4,
                "regal" => 0.2,
                "annul" => 3.0,
                _ => 1.0,
            };
            Listing {
                amount,
                currency: currency.into(),
                account: ACC[(i + n) % 5].into(),
                listed_secs_ago: 90 * (i as u64 + 1).pow(2),
                item_level: 78 + (i as u32 % 5),
                value_exalted: Some(amount * rate),
                item: Some(listed_item(sample, i)),
            }
        })
        .collect();
    rows.sort_by(|a, b| a.value_exalted.unwrap_or(0.0).total_cmp(&b.value_exalted.unwrap_or(0.0)));
    Search::Done { total: 137, rows, id: String::new() }
}

pub struct MockApp {
    main: MainUi,
    dev: Dev,
    data: Result<Data, String>,
    /// The simulated overlay's panel.
    state: Option<PanelState>,
    pending: Option<Instant>,
    searches: usize,
    shot: Option<Shot>,
    /// The simulated screen check and its background.
    screen: Option<(screen::View, Option<egui::TextureHandle>, egui::Vec2)>,
    /// The simulated waystone check.
    waystone: Option<crate::waystone::Card>,
}

/// The sidebar's Dev section: stands in for the price-check hotkey.
struct Dev {
    selected: Option<usize>,
    stale: bool,
    paste_open: bool,
    pasted: String,
    /// Set by the section, handled after the frame's UI.
    pick: Option<usize>,
    parse: bool,
    /// Screen check to simulate: `Some(true)` is the desecrated reveal.
    screen: Option<bool>,
    /// Open the waystone check on the sample waystone.
    waystone: bool,
}

/// Dev-only: `POEX2_SCREENSHOT=<png>` [`POEX2_VIEW=currency|regex|settings|price|screen|reveal|waystone|invest|craft`] Craft: [`POEX2_BASE=<base>`] [`POEX2_CRAFT_TAB=<tab label>`] [`POEX2_OPEN=<i,j>`] [`POEX2_TAB=uniques|flip`] [`POEX2_NO_ITEM=1`] [`POEX2_STALE=1`] [`POEX2_OTHER_LEAGUE=1`] [`POEX2_WIDTH=<points>`] [`POEX2_HEIGHT=<points>`].
/// Screen: [`POEX2_SCREEN_BG=<png>`] (a Runeshape Combinations capture, 1264 x 1202).
/// Currency: [`POEX2_ROW=<entry index>`]. Price (the simulated overlay; also the default when
/// `POEX2_SAMPLE` is set): [`POEX2_SAMPLE=<n>`] [`POEX2_ITEM=<item text file>`] [`POEX2_SEARCH=done|loading|limit|error`]
/// [`POEX2_HOVER=<row>`]. Regex: [`POEX2_REGEX_CAT=0..3`] [`POEX2_REGEX_PICK=id,id!,id>=70`]
/// [`POEX2_REGEX_STATE=naming|modified`]. Update banner: [`POEX2_UPDATE=<version>`]
/// [`POEX2_UPDATE_PHASE=<percent>|failed`]. Settings: [`POEX2_CHAT=1`] (sample chat commands)
/// (picks are also saved as an in-memory preset). Title bar: [`POEX2_ICON_SYNC=<done>/<total>[/<failed>]`].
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
    pub fn new(ctx: &egui::Context) -> Self {
        let data = crate::load_data();
        if let Ok(d) = &data {
            theme::init_tags(d);
            crate::ritual::init(d);
        }
        let shot = std::env::var("POEX2_SCREENSHOT").ok().map(|path| Shot { path, frame: 0, asked: false });
        let stale = std::env::var("POEX2_STALE").is_ok();
        let mut regex = crate::regex_ui::RegexUi::new();
        let view = std::env::var("POEX2_VIEW").unwrap_or_default();
        let sample = env_usize("POEX2_SAMPLE").filter(|i| *i < SAMPLES.len());
        if shot.is_some() {
            regex = regex.without_storage();
            if let Some(c) = env_usize("POEX2_REGEX_CAT").and_then(|i| poex2_regex::Category::ALL.get(i)) {
                regex.set_category(*c);
            }
            if let Ok(picks) = std::env::var("POEX2_REGEX_PICK") {
                ["increased_monster_damage!", "monster_elemental_resistances!"].iter().for_each(|p| regex.pick(p));
                let _ = regex.save_preset("Safe");
                picks.split(',').for_each(|p| regex.pick(p));
                let _ = regex.save_preset("Juicy T15");
                match std::env::var("POEX2_REGEX_STATE").as_deref() {
                    Ok("naming") => regex.start_naming(),
                    Ok("modified") => regex.pick("increased_pack_size_in_map"),
                    _ => {}
                }
            } else if std::env::var("POEX2_REGEX_STATE").as_deref() == Ok("naming") {
                regex.pick("item_quantity>=70");
                regex.start_naming();
            }
        }
        let mut cfg = crate::config::load();
        if cfg.league.is_empty() {
            cfg.league = "Mock League".into();
        }
        if std::env::var("POEX2_CHAT").is_ok() {
            use crate::config::ChatCommand;
            let c = |k: &str, t: &str, send| ChatCommand { hotkey: k.into(), text: t.into(), send };
            cfg.chat_commands.extend([c("f6", "@last ty, gl", true), c("ctrl+f7", "/kingsmarch", true), c("", "@last sold, sorry", false)]);
        }
        let mut main = MainUi::new(cfg, regex);
        main.mock_leagues = Some(["Mock League", "Mock Hardcore", "Standard", "Hardcore"].map(String::from).to_vec());
        // Screenshots: a saved price-service snapshot instead of the small mock one.
        let real = std::env::var("POEX2_SNAPSHOT").ok().and_then(|p| {
            let mut s: PriceSnapshot = serde_json::from_slice(&std::fs::read(&p).ok()?).inspect_err(|e| eprintln!("poex2: {p}: {e}")).ok()?;
            s.fetched_at = panel::now().saturating_sub(if stale { 5 * 3600 } else { 420 });
            Some(s)
        });
        let mut snap = real.unwrap_or_else(|| snapshot(stale));
        if std::env::var("POEX2_OTHER_LEAGUE").is_ok() {
            snap.league = "Standard".into();
        }
        // `POEX2_ICON_SYNC=<done>/<total>[/<failed>]` fixes the title bar's icon sync state;
        // otherwise missing icons are downloaded as in the app.
        match std::env::var("POEX2_ICON_SYNC").ok().map(|v| v.split('/').map(|n| n.parse::<usize>().unwrap_or(0)).collect::<Vec<_>>()) {
            Some(v) => {
                let (done, total, failed) = (v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), v.get(2).copied().unwrap_or(0));
                let finished = (done + failed >= total).then(std::time::Instant::now);
                crate::icons::set_progress(crate::icons::Progress { done, total, failed, finished });
            }
            None => {
                let repaint = ctx.clone();
                crate::icons::start(poex2_net::user_agent(env!("CARGO_PKG_VERSION"), "mock"), move || repaint.request_repaint());
            }
        }
        main.snapshot = Some(Arc::new(snap));
        main.exchange = Some(Arc::new(exchange()));
        match std::env::var("POEX2_TAB").as_deref() {
            Ok("uniques") => main.market.tab = Kind::Unique,
            Ok("flip") => main.market.flip = true,
            _ => {}
        }
        if let Ok(q) = std::env::var("POEX2_QUERY") {
            main.market.query = q;
        }
        main.hint = std::env::var("POEX2_HINT").is_ok();
        main.hover_button = env_usize("POEX2_TITLE_HOVER");
        if let Ok(v) = std::env::var("POEX2_UPDATE") {
            let mut u = crate::update::lock(&main.update);
            let page = format!("https://github.com/{}/releases/tag/v{v}", crate::update::REPO);
            u.release = Some(poex2_net::update::Release { version: v, page, exe: None, sum: None });
            u.phase = match std::env::var("POEX2_UPDATE_PHASE").as_deref() {
                Ok("failed") => crate::update::Phase::Failed("the download does not match the release checksum".into()),
                Ok(p) => p.parse::<f32>().map_or(crate::update::Phase::Idle, |p| crate::update::Phase::Downloading(p / 100.0)),
                _ => crate::update::Phase::Idle,
            };
        }
        main.status = (theme::AMBER, "Mock mode".into(), "No game hooks: use the Dev samples below to open the price panel.".into());
        main.page = match view.as_str() {
            "regex" => Page::Regex,
            "settings" => Page::Settings,
            "waystones" => Page::Waystones,
            "invest" => Page::Invest,
            "craft" => Page::Craft,
            "leveling" => Page::Leveling,
            _ => Page::Currency,
        };
        if view == "leveling" {
            let area = std::env::var("POEX2_AREA").unwrap_or("G1_12".into());
            for l in [format!("x [DEBUG Client 1] Generating level 11 area \"{area}\" with seed 1"), "x [INFO Client 1] : Runner (Monk) is now level 9".into(), format!("x [DEBUG Client 1] Generating level 11 area \"{area}\" with seed 1")] {
                main.leveling.on_event(crate::zone::parse(&l).expect("sample log line"));
            }
        }
        main.market.selected = env_usize("POEX2_ROW");
        if let Ok(b) = std::env::var("POEX2_BASE") {
            main.craft.select(&b);
            if let Ok(t) = std::env::var("POEX2_CRAFT_TAB") {
                main.craft.tab = crate::craft::Tab::ALL.into_iter().find(|x| x.label().eq_ignore_ascii_case(&t)).unwrap_or_default();
                main.craft.simulate = t.eq_ignore_ascii_case("simulate");
            }
            main.craft.open = std::env::var("POEX2_OPEN").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect();
        }
        let dev = Dev { selected: None, stale, paste_open: false, pasted: String::new(), pick: None, parse: false, waystone: view == "waystone", screen: match view.as_str() {
            "screen" => Some(false),
            "reveal" => Some(true),
            _ => None,
        } };
        let mut app = Self { main, dev, data, state: None, pending: None, searches: 0, shot, screen: None, waystone: None };
        let price = view == "price" || (view.is_empty() && sample.is_some());
        if let Some(text) = std::env::var("POEX2_ITEM").ok().and_then(|p| std::fs::read_to_string(p).ok()) {
            app.load(&text);
        } else if price {
            app.select(sample.unwrap_or(0));
        }
        // The Favours card for a 1920x1080 capture in POEX2_SCREEN_BG, recognised as in game.
        if view == "favours"
            && let Some((size, rgba)) = std::env::var("POEX2_SCREEN_BG").ok().and_then(|p| theme::decode_png(&std::fs::read(p).ok()?))
        {
            let shot = crate::ritual::Shot { w: size[0], h: size[1], bgra: rgba.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect() };
            let title = OcrLine { text: "Favours".into(), rect: egui::Rect::from_min_max(egui::pos2(575.0, 143.0), egui::pos2(670.0, 165.0)) };
            let found = crate::ritual::check(&[title], &shot, app.main.snapshot.as_ref()).unwrap_or(Err("No Favours grid".into()));
            let bg = ctx.load_texture("screen_bg", egui::ColorImage::from_rgba_unmultiplied(size, &rgba), egui::TextureOptions::LINEAR);
            let size = egui::vec2(size[0] as f32, size[1] as f32);
            app.screen = Some((screen::View::new(found.map(|(h, f)| screen::Found::Ritual(h, f)), None, None), Some(bg), size));
        }
        if app.shot.is_some()
            && let Some(s) = &mut app.state
        {
            s.search = match std::env::var("POEX2_SEARCH").as_deref() {
                Ok("done") => listings(1, app.dev.selected.unwrap_or(0)),
                Ok("loading") => Search::Searching,
                Ok("limit") => Search::RateLimited(12),
                Ok("error") => Search::Failed("Trade search failed: upstream returned 502.".into()),
                _ => Search::Idle,
            };
            s.pinned_listing = env_usize("POEX2_HOVER");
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
        self.dev.selected = Some(i);
        self.load(SAMPLES[i].1);
    }
}

fn link(ui: &mut egui::Ui, text: &str, on: bool) -> bool {
    let r = ui.add(egui::Button::new(theme::txt(text, 11.0, if on { theme::TEXT } else { theme::MUTED })).frame(false));
    if on {
        ui.painter().hline(r.rect.x_range(), r.rect.bottom(), egui::Stroke::new(1.0, theme::ACCENT));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl Dev {
    fn show(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::txt("Samples simulate the price-check hotkey.", 10.5, theme::FAINT));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
            ui.spacing_mut().button_padding = egui::vec2(0.0, 2.0);
            for (i, (label, _)) in SAMPLES.iter().enumerate() {
                if link(ui, label, self.selected == Some(i)) {
                    self.pick = Some(i);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
            ui.spacing_mut().button_padding = egui::vec2(0.0, 2.0);
            if link(ui, "Paste\u{2026}", self.paste_open) {
                self.paste_open = !self.paste_open;
            }
            if link(ui, "Stale prices", self.stale) {
                self.stale = !self.stale;
            }
            if link(ui, "Screen check", false) {
                self.screen = Some(false);
            }
            if link(ui, "Reveal", false) {
                self.screen = Some(true);
            }
            if link(ui, "Waystone", false) {
                self.waystone = true;
            }
        });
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
                    s.search = if self.searches.is_multiple_of(3) { Search::RateLimited(12) } else { listings(self.searches, self.dev.selected.unwrap_or(3)) };
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        if let Some(sh) = &mut self.shot {
            sh.frame += 1;
            ctx.request_repaint();
            if sh.frame > 20 && !sh.asked {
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
        if let Some(s) = &self.main.snapshot {
            crate::icons::sync(s);
        }
        let was_stale = self.dev.stale;
        let dev = &mut self.dev;
        self.main.show(ui, Some(&mut |ui: &mut egui::Ui| dev.show(ui)));
        if self.dev.stale != was_stale {
            self.main.snapshot = Some(Arc::new(snapshot(self.dev.stale)));
        }
        if let Some(i) = self.dev.pick.take() {
            self.select(i);
        }
        if let Some(reveal) = self.dev.screen.take() {
            self.state = None;
            self.dev.selected = None;
            let bg = std::env::var("POEX2_SCREEN_BG").ok().and_then(|p| {
                let (size, buf) = theme::decode_png(&std::fs::read(p).ok()?)?;
                Some(ctx.load_texture("screen_bg", egui::ColorImage::from_rgba_unmultiplied(size, &buf), egui::TextureOptions::LINEAR))
            });
            let (lines, size, item) = if reveal {
                // An ES body armour, as the reference reveal's mods suit; POEX2_NO_ITEM=1 leaves it out.
                let item = std::env::var("POEX2_NO_ITEM").is_err().then(|| crate::reveal::Item { base: "Arcane Raiment".into(), ilvl: 70, groups: vec![] });
                (reveal_lines(), REVEAL_SIZE, item)
            } else {
                (ocr_lines(), OCR_SIZE, None)
            };
            self.screen = Some((screen::View::new(Ok(screen::Found::Lines(lines)), self.main.snapshot.as_deref(), item), bg, size));
        }
        if let Some((view, bg, size)) = &mut self.screen {
            let hot = show_screen(&ctx, view, bg.as_ref(), *size);
            let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !hot.iter().any(|r| r.contains(p))));
            if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.screen = None;
            }
            return;
        }
        if self.dev.paste_open {
            let mut open = true;
            egui::Window::new("Paste item text").open(&mut open).default_width(360.0).collapsible(false).show(&ctx, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.dev.pasted).hint_text("Item text, as Ctrl+C copies it in game").desired_rows(8).desired_width(f32::INFINITY));
                if ui.button("Price check").clicked() {
                    self.dev.parse = true;
                }
            });
            self.dev.paste_open = open;
        }
        if std::mem::take(&mut self.dev.parse) {
            let t = self.dev.pasted.clone();
            self.dev.selected = None;
            self.dev.paste_open = false;
            self.load(&t);
        }
        if std::mem::take(&mut self.dev.waystone) {
            self.state = None;
            self.dev.selected = None;
            self.waystone = crate::waystone::read(crate::waystone::SAMPLE, &self.main.config.waystone_rules);
        }
        if let Some(card) = &self.waystone {
            let rect = crate::waystone::overlay(&ctx, egui::pos2(crate::main_ui::SIDEBAR_W + 12.0, 12.0), card);
            let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
            if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.waystone = None;
            }
            return;
        }
        // The simulated overlay: where the panel would open beside the cursor in game.
        let Some(st) = &mut self.state else { return };
        let snap = self.main.snapshot.as_deref();
        let pos = egui::pos2(crate::main_ui::SIDEBAR_W + 12.0, 12.0);
        let (rects, search) = panel::overlay(&ctx, pos, st, snap, self.main.exchange.as_deref(), &self.main.config.league, false);
        if search {
            st.search = Search::Searching;
            self.pending = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rects.iter().any(|r| r.contains(p))));
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.state = None;
            self.dev.selected = None;
            self.pending = None;
        }
    }
}

/// What Windows OCR returns for the Runeshape Combinations panel at 1264 x 1202, with some of its
/// usual misreads.
const OCR_SIZE: egui::Vec2 = egui::vec2(1264.0, 1202.0);

fn ocr_lines() -> Vec<OcrLine> {
    #[rustfmt::skip]
    let lines: [(&str, [f32; 4]); 11] = [
        ("Runeshape Combinations", [388.0, 85.0, 703.0, 118.0]),
        ("1x Ancient Rune of Splinters", [563.0, 160.0, 1005.0, 196.0]),
        ("1x Rune of the Blossom", [640.0, 250.0, 1005.0, 284.0]),
        ("1x Rune of Cu1mination", [638.0, 338.0, 1005.0, 373.0]),
        ("1x Rune of Vitality", [717.0, 426.0, 1005.0, 462.0]),
        ("6x Armourer\u{2019}s Scrap", [688.0, 515.0, 1005.0, 550.0]),
        ("1x Greater Adept Rune", [656.0, 603.0, 1005.0, 639.0]),
        ("lx Greater Glacial Rune", [643.0, 692.0, 1005.0, 727.0]),
        ("4x Armourers Scrap", [688.0, 781.0, 1005.0, 816.0]),
        ("1x Adept Rune", [785.0, 869.0, 1005.0, 904.0]),
        ("1x Glacial Rune", [771.0, 958.0, 1005.0, 993.0]),
    ];
    lines.iter().map(|(t, [x0, y0, x1, y1])| OcrLine { text: t.to_string(), rect: egui::Rect::from_min_max(egui::pos2(*x0, *y0), egui::pos2(*x1, *y1)) }).collect()
}

/// The desecrated reveal screen at 1480 x 610: three options and Confirm, in small caps.
const REVEAL_SIZE: egui::Vec2 = egui::vec2(1480.0, 610.0);

fn reveal_lines() -> Vec<OcrLine> {
    #[rustfmt::skip]
    let lines: [(&str, [f32; 4]); 4] = [
        ("+10 TO DEXTERITY AND INTELLIGENCE", [398.0, 80.0, 947.0, 115.0]),
        ("20% INCREASED ENERGY SHIELD RECHARGE RATE", [316.0, 230.0, 1030.0, 266.0]),
        ("10% INCREASED SPIRIT RESERVATION EFFICIENCY OF SKILLS", [243.0, 383.0, 1105.0, 418.0]),
        ("CONFIRM", [600.0, 512.0, 742.0, 540.0]),
    ];
    lines.iter().map(|(t, [x0, y0, x1, y1])| OcrLine { text: t.to_string(), rect: egui::Rect::from_min_max(egui::pos2(*x0, *y0), egui::pos2(*x1, *y1)) }).collect()
}

/// The screen check over the background image (or a dark backdrop of the capture's `size`),
/// fitted to the window. Returns the status pill's rect.
fn show_screen(ctx: &egui::Context, view: &mut screen::View, bg: Option<&egui::TextureHandle>, size: egui::Vec2) -> Vec<egui::Rect> {
    let full = ctx.content_rect();
    let size = bg.map_or(size, |t| t.resolution_vec2());
    // The reveal panel sits mid-screen in game, with room on both sides: leave that room here.
    let room = if view.reveal.is_some() { full.shrink2(egui::vec2(full.width() * 0.14, 0.0)) } else { full };
    let scale = (room.width() / size.x).min(room.height() / size.y);
    let img = egui::Rect::from_center_size(full.center(), size * scale);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("screen_bg")));
    p.rect_filled(full, 0.0, theme::BG);
    if let Some(t) = bg {
        p.image(t.id(), img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    }
    screen::draw(ctx, view, full, img.min, scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_parse_and_price() {
        let data = crate::load_data().unwrap();
        let snap = snapshot(false);
        for (name, text) in SAMPLES {
            let st = PanelState::from_text(text.to_string(), &data);
            let it = st.item.as_ref().unwrap_or_else(|e| panic!("{name}: {e}"));
            match name {
                "Currency" | "Unique" | "Unique+" | "Stack" => assert!(panel::find_price(&snap, it).is_some(), "{name}"),
                "Unid unique" => assert!(it.unidentified && it.rarity == Rarity::Unique, "{name}"),
                _ => assert!(!st.filters.is_empty(), "{name}"),
            }
        }
    }
}

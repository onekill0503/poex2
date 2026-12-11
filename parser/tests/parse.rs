mod fixtures;

use std::sync::LazyLock;

use fixtures::*;
use poex2_parser::{Affix, Data, ModKind, ParseError, ParsedItem, Rarity, parse};

static DATA: LazyLock<Data> =
    LazyLock::new(|| Data::load(concat!(env!("CARGO_MANIFEST_DIR"), "/data")).unwrap());

fn item(text: &str) -> ParsedItem {
    parse(text, &DATA).unwrap()
}

fn stat_refs(item: &ParsedItem, kind: ModKind) -> Vec<&str> {
    item.mods_of(kind)
        .flat_map(|m| &m.stats)
        .map(|s| &*DATA.stat(s.stat).ref_name)
        .collect()
}

fn base_name(item: &ParsedItem) -> &str {
    item.info.as_ref().map_or("", |i| &i.name)
}

#[test]
fn normal_item() {
    let i = item(NORMAL_ITEM);
    assert_eq!(i.rarity, Rarity::Normal);
    assert_eq!(i.item_class.as_deref(), Some("Helmets"));
    assert_eq!(i.name, "Superior Divine Crown");
    assert_eq!(base_name(&i), "Divine Crown");
    assert_eq!(i.category(), Some("Helmet"));
    assert_eq!((i.quality, i.item_level), (Some(9), Some(81)));
    assert_eq!(i.properties.armour, Some(174));
    assert_eq!(i.properties.energy_shield, Some(60));
    let req = i.requirements.unwrap();
    assert_eq!((req.level, req.str, req.dex, req.int), (75, 67, 0, 67));
    assert!(i.mods.is_empty() && !i.advanced);
}

#[test]
fn magic_item_resolves_base_and_affixes() {
    let i = item(MAGIC_ITEM);
    assert_eq!(i.rarity, Rarity::Magic);
    assert_eq!(i.name, "Crackling Temple Maul of the Brute");
    assert_eq!(base_name(&i), "Temple Maul");
    assert_eq!(i.category(), Some("Two Hand Mace"));
    assert_eq!(i.properties.physical_damage, Some((35.0, 72.0)));
    assert_eq!(i.properties.elemental_damage, Some((1.0, 50.0)));
    assert_eq!(
        (i.properties.crit_chance, i.properties.attack_speed),
        (Some(5.0), Some(1.2))
    );
    assert!(i.advanced);

    let [prefix, suffix] = &i.mods[..] else {
        panic!("expected two mods")
    };
    assert_eq!(
        (prefix.affix, prefix.tier, prefix.name.as_deref()),
        (Some(Affix::Prefix), Some(7), Some("Crackling"))
    );
    assert_eq!(prefix.tags, ["Damage", "Elemental", "Lightning", "Attack"]);
    assert_eq!((suffix.affix, suffix.tier), (Some(Affix::Suffix), Some(8)));

    let roll = prefix.stats[0].roll.as_ref().unwrap();
    assert_eq!(roll.values, [1.0, 50.0]);
    assert_eq!((roll.value, roll.min, roll.max), (25.5, 23.5, 35.0));
    let roll = suffix.stats[0].roll.as_ref().unwrap();
    assert_eq!((roll.value, roll.min, roll.max), (8.0, 5.0, 8.0));
    assert!(i.unknown.is_empty());
}

#[test]
fn rare_item_with_multi_stat_mod() {
    let i = item(RARE_ITEM);
    assert_eq!(
        (i.rarity, i.name.as_str(), base_name(&i)),
        (Rarity::Rare, "Oblivion Strike", "Rider Bow")
    );
    assert_eq!(i.item_level, Some(80));
    assert_eq!(i.properties.elemental_damage, Some((41.0, 131.0)));
    assert_eq!(i.mods.len(), 4);
    assert_eq!(
        i.mods_of(ModKind::Explicit)
            .filter(|m| m.affix == Some(Affix::Prefix))
            .count(),
        3
    );
    let last = &i.mods[3];
    assert_eq!(last.stats.len(), 2);
    let accuracy = last.stats[0].roll.as_ref().unwrap();
    assert_eq!(
        (accuracy.value, accuracy.min, accuracy.max),
        (57.0, 41.0, 60.0)
    );
    assert_eq!(
        DATA.stat(last.stats[1].stat).ref_name.as_ref(),
        "#% increased Light Radius"
    );
}

#[test]
fn unique_item() {
    let i = item(UNIQUE_ITEM);
    assert_eq!(i.rarity, Rarity::Unique);
    assert_eq!(base_name(&i), "The Eternal Spark");
    assert_eq!(i.base.as_ref().map(|b| &*b.name), Some("Crystal Focus"));
    assert_eq!(i.category(), Some("Focus"));
    assert_eq!(i.properties.energy_shield, Some(44));
    assert_eq!(i.mods.len(), 5);
    assert!(
        i.mods
            .iter()
            .all(|m| m.kind == ModKind::Explicit && m.affix.is_none())
    );
    let es = i.mods[0].stats[0].roll.as_ref().unwrap();
    assert_eq!((es.value, es.min, es.max), (56.0, 50.0, 70.0));
    assert!(i.unknown.is_empty());
}

#[test]
fn rare_with_implicit_groups_mods_by_kind() {
    let i = item(RARE_WITH_IMPLICIT);
    assert_eq!(base_name(&i), "Prismatic Ring");
    assert_eq!(i.mods_of(ModKind::Implicit).count(), 1);
    assert_eq!(
        stat_refs(&i, ModKind::Implicit),
        ["#% to all Elemental Resistances"]
    );
    assert_eq!(i.mods_of(ModKind::Explicit).count(), 4);
    assert_eq!(i.requirements.map(|r| (r.level, r.str)), Some((45, 0)));
}

#[test]
fn currency_and_uncut_gem() {
    let i = item(UNCUT_SKILL_GEM);
    assert_eq!(i.rarity, Rarity::Currency);
    assert_eq!(base_name(&i), "Uncut Skill Gem (Level 19)");
    assert!(i.mods.is_empty());

    let divine = item(
        "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 1,234/20\n--------\n\
         Randomises the numeric values of the random modifiers on an item\n--------\nRight click this item then left click a modifiable item to apply it.\n",
    );
    assert_eq!(base_name(&divine), "Divine Orb");
    assert_eq!(divine.category(), Some("Currency"));
    assert_eq!(
        divine.info.as_ref().and_then(|i| i.trade_tag.as_deref()),
        Some("divine")
    );
    assert_eq!(
        divine.stack_size.map(|s| (s.value, s.max)),
        Some((1234, 20))
    );
    assert!(divine.mods.is_empty() && divine.unknown.is_empty());
}

#[test]
fn meta_gem_has_no_item_class() {
    let i = item(META_SKILL_GEM);
    assert_eq!(i.rarity, Rarity::Gem);
    assert_eq!(i.item_class, None);
    assert_eq!(base_name(&i), "Projected Mirage");
    assert_eq!(i.gem_level, Some(14));
    assert_eq!(i.sockets, Some(4));
}

#[test]
fn fractured_desecrated_and_rune_mods() {
    let i = item(HIGH_DAMAGE_RARE_ITEM);
    assert_eq!(base_name(&i), "Siege Crossbow");
    assert_eq!(
        (i.quality, i.sockets, i.item_level),
        (Some(29), Some(2), Some(82))
    );
    assert_eq!(i.properties.physical_damage, Some((414.0, 1043.0)));
    assert_eq!(i.properties.reload_time, Some(0.6));
    let req = i.requirements.unwrap();
    assert_eq!((req.level, req.str, req.dex), (79, 89, 89));
    assert!(i.fractured && !i.corrupted);

    assert_eq!(
        stat_refs(&i, ModKind::Rune),
        ["#% increased Physical Damage"]
    );
    assert_eq!(i.mods_of(ModKind::Implicit).count(), 1);
    let desecrated: Vec<_> = i.mods_of(ModKind::Desecrated).collect();
    assert_eq!(desecrated.len(), 1);
    assert_eq!(desecrated[0].name.as_deref(), Some("Flaring"));
    let fractured: Vec<_> = i.mods_of(ModKind::Fractured).collect();
    assert_eq!(fractured.len(), 1);
    assert_eq!(fractured[0].tier, None);
    assert_eq!(i.mods_of(ModKind::Explicit).count(), 4);
    assert!(i.unknown.is_empty());
}

#[test]
fn armour_with_reduced_roll_and_note() {
    let i = item(ARMOUR_HIGH_VALUE_RARE_ITEM);
    assert_eq!(base_name(&i), "Soldier Cuirass");
    assert_eq!(
        (i.properties.armour, i.quality, i.sockets),
        (Some(3075), Some(20), Some(3))
    );
    assert_eq!(i.note.as_deref(), Some("~b/o 10 divine"));
    assert_eq!(i.requirements.map(|r| (r.level, r.str)), Some((65, 121)));
    assert_eq!(i.mods_of(ModKind::Rune).count(), 1);
    assert_eq!(i.mods_of(ModKind::Desecrated).count(), 1);

    // "reduced" matches the negated form of "increased": rolls and bounds flip sign.
    let bleed = i
        .mods
        .iter()
        .flat_map(|m| &m.stats)
        .find(|s| s.text.contains("Bleeding"))
        .unwrap();
    let roll = bleed.roll.as_ref().unwrap();
    assert_eq!((roll.value, roll.min, roll.max), (-48.0, -50.0, -46.0));
    assert!(i.unknown.is_empty());
}

#[test]
fn wand_with_granted_skill() {
    let i = item(WAND_RARE_ITEM);
    assert_eq!(base_name(&i), "Withered Wand");
    assert_eq!(i.requirements.map(|r| (r.level, r.int)), Some((90, 125)));
    assert_eq!(
        stat_refs(&i, ModKind::Skill),
        ["Grants Skill: Level # Chaos Bolt"]
    );
    assert_eq!(i.note.as_deref(), Some("~b/o 5 exalted"));
    assert!(i.unknown.is_empty());
}

#[test]
fn shield_properties_and_builtin_skill() {
    let i = item(NORMAL_SHIELD);
    assert_eq!(i.rarity, Rarity::Normal);
    let p = &i.properties;
    assert_eq!(
        (p.armour, p.evasion, p.block_chance),
        (Some(71), Some(64), Some(25))
    );
    assert_eq!(
        stat_refs(&i, ModKind::Skill),
        ["Grants Skill: Raise Shield"]
    );
    assert_eq!(i.mods[0].stats[0].roll, None);
    assert_eq!(i.note.as_deref(), Some("~b/o 1 aug"));
}

#[test]
fn belt_with_two_implicits_and_swapped_bounds() {
    let i = item(TWO_IMPLICIT_ITEM);
    assert_eq!(i.mods_of(ModKind::Implicit).count(), 2);
    let charges = i.mods[0].stats[0].roll.as_ref().unwrap();
    assert_eq!(
        (charges.value, charges.min, charges.max),
        (-14.0, -15.0, -10.0)
    );
    assert!(!charges.legacy);
    let slots = i.mods[1].stats[0].roll.as_ref().unwrap();
    assert_eq!((slots.value, slots.min, slots.max), (2.0, 1.0, 3.0));
    assert_eq!(i.mods_of(ModKind::Explicit).count(), 5);
}

#[test]
fn fractured_flag_from_mod_and_from_section() {
    let marked = item(FRACTURED_ITEM);
    assert!(marked.fractured);
    assert_eq!(marked.mods_of(ModKind::Fractured).count(), 1);
    assert_eq!(marked.mods_of(ModKind::Explicit).count(), 5);

    // Blank lines between mods are tolerated and the section flag is enough.
    let unmarked = item(FRACTURED_ITEM_NO_MOD_MARKED);
    assert!(unmarked.fractured);
    assert_eq!(unmarked.mods_of(ModKind::Fractured).count(), 0);
    assert_eq!(unmarked.mods_of(ModKind::Explicit).count(), 6);
    let crit = unmarked.mods.last().unwrap().stats[0]
        .roll
        .as_ref()
        .unwrap();
    assert!(crit.dp);
    assert_eq!((crit.value, crit.min, crit.max), (4.4, 3.81, 4.4));
}

#[test]
fn unidentified_items() {
    let boots = item(REQUIRES_ONE_ATTRIBUTE);
    assert!(boots.unidentified);
    assert_eq!(boots.unidentified_tier, None);
    assert_eq!(base_name(&boots), "Dunerunner Sandals");
    let req = boots.requirements.unwrap();
    assert_eq!((req.level, req.str, req.dex, req.int), (0, 0, 0, 78));
    assert_eq!(boots.properties.energy_shield, Some(58));

    let wand = item(UNIDENTIFIED_BASE);
    assert!(wand.unidentified);
    assert_eq!(
        (wand.rarity, base_name(&wand)),
        (Rarity::Rare, "Volatile Wand")
    );
    assert_eq!(
        stat_refs(&wand, ModKind::Skill),
        ["Grants Skill: Level # Volatile Dead"]
    );

    let ring = item(UNIDENTIFIED_TIER);
    assert!(ring.unidentified);
    assert_eq!(ring.unidentified_tier, Some(4));
    assert_eq!(ring.rarity, Rarity::Magic);
    assert_eq!(base_name(&ring), "Sapphire Ring");
    assert_eq!(ring.mods_of(ModKind::Implicit).count(), 1);

    let unique = item(
        "Item Class: Foci\nRarity: Unique\nCrystal Focus\n--------\nItem Level: 81\n--------\nUnidentified\n",
    );
    assert!(unique.unidentified);
    assert_eq!(
        (unique.rarity, base_name(&unique)),
        (Rarity::Unique, "Crystal Focus")
    );
    assert!(unique.mods.is_empty());
}

#[test]
fn enchant_and_new_explicit_types() {
    let i = item(NEW_EXPLICIT_TYPE_DEFINITIONS);
    assert!(i.fractured);
    let enchant = i.mods_of(ModKind::Enchant).next().unwrap();
    let stat = &enchant.stats[0];
    assert_eq!(DATA.stat(stat.stat).ref_name.as_ref(), "Allocates #");
    assert!(stat.roll.as_ref().unwrap().option.is_some());
    assert_eq!(
        i.mods_of(ModKind::Fractured).next().and_then(|m| m.affix),
        Some(Affix::Suffix)
    );
    assert_eq!(
        i.mods_of(ModKind::Desecrated)
            .next()
            .and_then(|m| m.name.as_deref()),
        Some("of Amanamu")
    );
    assert_eq!(i.mods_of(ModKind::Implicit).count(), 1);
    assert!(i.unknown.is_empty());
}

#[test]
fn every_modifier_kind_on_a_corrupted_item() {
    let i = item(ITEM_ALL_THE_MODIFIER_TYPES);
    assert!(i.corrupted && i.fractured);
    let count = |k| i.mods_of(k).count();
    assert_eq!(
        [
            ModKind::Enchant,
            ModKind::Rune,
            ModKind::Implicit,
            ModKind::Skill,
            ModKind::Fractured,
            ModKind::Desecrated,
            ModKind::Explicit
        ]
        .map(count),
        [1, 2, 1, 1, 1, 1, 4]
    );
    assert_eq!(
        stat_refs(&i, ModKind::Rune),
        [
            "#% increased Physical Damage",
            "Gain # Mana per enemy killed"
        ]
    );
    assert_eq!(i.properties.elemental_damage, Some((10.0, 273.0)));
    assert!(i.unknown.is_empty());
}

#[test]
fn sceptre_spirit_and_added_damage() {
    let i = item(SPECTRE_INC_SPIRIT);
    assert_eq!((i.properties.spirit, i.sockets), (Some(152), Some(1)));
    let allies = i
        .mods
        .iter()
        .flat_map(|m| &m.stats)
        .find(|s| s.text.starts_with("Allies"))
        .unwrap();
    assert_eq!(allies.roll.as_ref().unwrap().values, [2.0, 34.0]);
    assert!(i.unknown.is_empty());
}

#[test]
fn charm_quality_and_unscalable_implicit() {
    let i = item(CHARM_QUALITY);
    assert_eq!(
        (i.rarity, base_name(&i), i.category()),
        (Rarity::Magic, "Silver Charm", Some("Charm"))
    );
    assert_eq!(i.quality, Some(14));
    assert_eq!(i.requirements.map(|r| r.level), Some(37));
    assert_eq!(
        stat_refs(&i, ModKind::Implicit),
        ["Used when you are affected by a Slow"]
    );
    assert_eq!(i.mods_of(ModKind::Explicit).count(), 2);
    assert!(i.unknown.is_empty());
}

#[test]
fn bow_with_runes_crafted_and_decimal_rolls() {
    let i = item(BOW_THREE_AUGMENTS);
    assert!(i.corrupted);
    assert_eq!(i.sockets, Some(3));
    assert_eq!(i.properties.elemental_damage, Some((47.0, 92.0)));
    assert_eq!(i.properties.crit_chance, Some(8.45));
    assert_eq!(
        stat_refs(&i, ModKind::Rune),
        [
            "#% increased Physical Damage",
            "Bow Attacks fire # additional Arrows"
        ]
    );
    let crafted = i.mods_of(ModKind::Crafted).next().unwrap();
    assert_eq!(
        (crafted.affix, crafted.tier),
        (Some(Affix::Suffix), Some(3))
    );
    let roll = crafted.stats[0].roll.as_ref().unwrap();
    assert!(roll.dp);
    assert_eq!((roll.value, roll.min, roll.max), (3.45, 3.11, 3.8));
    assert_eq!(i.mods_of(ModKind::Desecrated).count(), 1);
    assert!(i.unknown.is_empty());
}

const PLAIN_RARE: &str = "Item Class: Bows
Rarity: Rare
Oblivion Strike
Rider Bow
--------
Physical Damage: 36-61
Critical Hit Chance: 5.00%
Attacks per Second: 1.20
--------
Requires: Level 51, 103 Dex
--------
Sockets: S S
--------
Item Level: 80
--------
36% increased Physical Damage (rune)
--------
50% reduced Projectile Range (implicit)
--------
Adds 5 to 82 Lightning Damage
+57 to Accuracy Rating
15% increased Light Radius
10% reduced Flask Charges used
";

#[test]
fn plain_copy_format() {
    let i = item(PLAIN_RARE);
    assert!(!i.advanced);
    assert_eq!(base_name(&i), "Rider Bow");
    assert_eq!((i.item_level, i.sockets), (Some(80), Some(2)));
    assert_eq!(
        stat_refs(&i, ModKind::Rune),
        ["#% increased Physical Damage"]
    );
    assert_eq!(
        stat_refs(&i, ModKind::Implicit),
        ["#% increased Projectile Range"]
    );
    assert_eq!(
        i.mods_of(ModKind::Implicit).next().unwrap().stats[0]
            .roll
            .as_ref()
            .unwrap()
            .value,
        -50.0
    );
    assert_eq!(
        stat_refs(&i, ModKind::Explicit),
        [
            "Adds # to # Lightning Damage",
            "# to Accuracy Rating",
            "#% increased Light Radius",
            "#% reduced Flask Charges used"
        ]
    );
    let lightning = i.mods_of(ModKind::Explicit).next().unwrap().stats[0]
        .roll
        .as_ref()
        .unwrap();
    assert_eq!(
        (lightning.value, lightning.min, lightning.max),
        (43.5, 43.5, 43.5)
    );
    assert!(i.unknown.is_empty());
}

#[test]
fn plain_unique_ignores_flavour_text_and_reports_unknown_mod_lines() {
    let i = item(
        "Item Class: Foci\nRarity: Unique\nThe Eternal Spark\nCrystal Focus\n--------\nEnergy Shield: 44\n--------\n\
         Item Level: 81\n--------\n56% increased Energy Shield\n+26% to Lightning Resistance\nThis line is not a stat\n--------\n\
         A flash of blue, a stormcloud's kiss,\nher motionless dance the pulse of bliss\n",
    );
    assert_eq!(base_name(&i), "The Eternal Spark");
    assert_eq!(i.mods.len(), 2);
    assert_eq!(i.unknown.len(), 1);
    assert_eq!(i.unknown[0].text, "This line is not a stat");
}

#[test]
fn state_flags() {
    let text = format!(
        "{NORMAL_ITEM}--------\nMirrored\n--------\nSanctified\n--------\nTwice Corrupted\n"
    );
    let i = item(&text);
    assert!(i.mirrored && i.sanctified && i.corrupted && !i.unmodifiable);
    let i = item(&format!("{NORMAL_ITEM}--------\nUnmodifiable\n"));
    assert!(i.corrupted && i.unmodifiable);
}

#[test]
fn cannot_use_line_is_skipped() {
    let text = NORMAL_ITEM.replacen(
        "Rarity: Normal\nSuperior Divine Crown\n",
        "Rarity: Normal\nYou cannot use this item. Its stats will be ignored\n--------\nSuperior Divine Crown\n",
        1,
    );
    let i = item(&text);
    assert_eq!(base_name(&i), "Divine Crown");
    assert_eq!(i.item_level, Some(81));
}

#[test]
fn windows_line_endings() {
    let i = item(&MAGIC_ITEM.replace('\n', "\r\n"));
    assert_eq!(i.mods.len(), 2);
    assert_eq!(base_name(&i), "Temple Maul");
}

#[test]
fn errors() {
    assert_eq!(parse("", &DATA), Err(ParseError::NotAnItem));
    assert_eq!(parse("hello world", &DATA), Err(ParseError::NotAnItem));
    assert_eq!(
        parse("Item Class: Rings\nRarity: Mythic\nFoo\n", &DATA),
        Err(ParseError::UnknownRarity("Mythic".into()))
    );
    assert_eq!(
        parse(
            "Item Class: Rings\nRarity: Rare\nFoo\nNot A Real Base\n--------\nItem Level: 1\n",
            &DATA
        ),
        Err(ParseError::UnknownItem("Not A Real Base".into()))
    );
}

#[test]
fn relic_mods_are_sanctum_stats() {
    let i = item("Item Class: Relics\nRarity: Magic\nAmphora Relic of Honour\n--------\nItem Level: 80\n--------\n10% increased maximum Honour\n");
    let m = &i.mods[0];
    assert_eq!(m.kind, ModKind::Sanctum);
    assert_eq!(DATA.stat(m.stats[0].stat).trade_ids(m.kind).len(), 1);
}

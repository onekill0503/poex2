use std::io::Cursor;
use std::sync::LazyLock;

use poex2_parser::{Data, ModKind};

static DATA: LazyLock<Data> =
    LazyLock::new(|| Data::load(concat!(env!("CARGO_MANIFEST_DIR"), "/data")).unwrap());

fn stat_ref(line: &str, kind: ModKind) -> Option<String> {
    DATA.match_stat(line, kind)
        .map(|m| DATA.stat(m.stat).ref_name.to_string())
}

#[test]
fn loads_data() {
    assert!(DATA.item_count() > 4000);
    assert!(DATA.stat_count() > 2000);
    assert!(DATA.stat_by_ref("#% increased Physical Damage").is_some());
    assert!(Data::load("/nonexistent").is_err());
}

#[test]
fn loads_from_readers() {
    let items = r#"{"name":"Ring","refName":"Ring","namespace":"ITEM","craftable":{"category":"Ring"},"tags":[]}"#;
    let stats = r##"{"ref":"# to Strength","better":1,"matchers":[{"string":"# to Strength"}],"trade":{"ids":{"explicit":["explicit.x"]}}}"##;
    let data = Data::from_readers(Cursor::new(items), Cursor::new(stats)).unwrap();
    assert_eq!(data.item_count(), 1);
    let m = data
        .match_stat("+8(5-8) to Strength", ModKind::Explicit)
        .unwrap();
    assert_eq!(
        data.stat(m.stat).trade_ids(ModKind::Explicit)[0].as_ref(),
        "explicit.x"
    );
    assert!(Data::from_readers(Cursor::new("{bad"), Cursor::new("")).is_err());
}

#[test]
fn matches_with_range_and_exposes_trade_ids() {
    let m = DATA
        .match_stat("180(170-190)% increased Physical Damage", ModKind::Explicit)
        .unwrap();
    let stat = DATA.stat(m.stat);
    assert_eq!(stat.ref_name.as_ref(), "#% increased Physical Damage");
    assert_eq!(stat.id.as_deref(), Some("local_physical_damage_+%"));
    assert_eq!(
        stat.trade_ids(ModKind::Explicit),
        ["explicit.stat_1509134228".into()]
    );
    assert_eq!(
        stat.trade_ids(ModKind::Rune),
        ["rune.stat_1509134228".into()]
    );
    let roll = m.roll.unwrap();
    assert_eq!(
        (roll.value, roll.min, roll.max, roll.legacy),
        (180.0, 170.0, 190.0, false)
    );
}

#[test]
fn legacy_roll_widens_bounds() {
    let roll = DATA
        .match_stat("220(170-190)% increased Physical Damage", ModKind::Explicit)
        .unwrap()
        .roll
        .unwrap();
    assert!(roll.legacy);
    assert_eq!((roll.value, roll.min, roll.max), (220.0, 170.0, 220.0));
}

#[test]
fn negated_matcher_flips_sign() {
    let m = DATA
        .match_stat("10% reduced Physical Damage", ModKind::Explicit)
        .unwrap();
    assert!(DATA.stat(m.stat).matchers[m.matcher].negate);
    assert_eq!(m.roll.unwrap().value, -10.0);
    let m = DATA
        .match_stat("10% increased Physical Damage", ModKind::Explicit)
        .unwrap();
    assert_eq!(m.roll.unwrap().value, 10.0);
}

#[test]
fn exact_text_without_numbers_has_no_roll() {
    let m = DATA
        .match_stat("Players are Cursed with Enfeeble", ModKind::Explicit)
        .unwrap();
    assert_eq!(m.roll, None);
}

#[test]
fn literal_text_with_matcher_value_becomes_option() {
    let roll = DATA
        .match_stat("Loads an additional bolt", ModKind::Explicit)
        .unwrap()
        .roll
        .unwrap();
    assert_eq!((roll.value, roll.option), (1.0, Some(1.0)));
    let roll = DATA
        .match_stat("Loads 3 additional bolts", ModKind::Explicit)
        .unwrap()
        .roll
        .unwrap();
    assert_eq!((roll.value, roll.option), (3.0, None));
    let roll = DATA
        .match_stat("Upgrades Radius to Large", ModKind::Explicit)
        .unwrap()
        .roll
        .unwrap();
    assert_eq!(roll.value, 2.0);
}

#[test]
fn allocates_and_unscalable_marker() {
    let m = DATA
        .match_stat(
            "Allocates Cooked \u{2014} Unscalable Value",
            ModKind::Enchant,
        )
        .unwrap();
    assert_eq!(DATA.stat(m.stat).ref_name.as_ref(), "Allocates #");
    assert!(m.roll.as_ref().unwrap().unscalable);
    assert_eq!(m.text, "Allocates Cooked");
}

#[test]
fn implicit_spanning_two_lines() {
    let lines = ["Adds a Mirror of Delirium to a Map", "17 uses remaining"];
    let (stats, unknown) = DATA.match_stats(&lines, ModKind::Implicit);
    assert!(unknown.is_empty());
    assert_eq!(stats.len(), 1);
    assert!(
        DATA.stat(stats[0].stat)
            .ref_name
            .starts_with("Adds a Mirror of Delirium")
    );
    assert_eq!(stats[0].roll.as_ref().unwrap().value, 17.0);
    assert_eq!(
        stats[0].text,
        "Adds a Mirror of Delirium to a Map\n17 uses remaining"
    );
}

#[test]
fn multi_line_stat() {
    let lines = [
        "10% chance to gain Onslaught for 3 seconds when you kill an",
        " enemy affected by Abyssal Wasting",
    ];
    let (stats, unknown) = DATA.match_stats(&lines, ModKind::Explicit);
    assert!(unknown.is_empty());
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].roll.as_ref().unwrap().value, 10.0);
}

#[test]
fn reminder_text_is_skipped() {
    let lines = [
        "(Reminder text",
        "continues here)",
        "15% increased Light Radius",
        "(One line note)",
    ];
    let (stats, unknown) = DATA.match_stats(&lines, ModKind::Explicit);
    assert_eq!(stats.len(), 1);
    assert!(unknown.is_empty());
}

#[test]
fn unmatched_lines_are_returned() {
    let (stats, unknown) =
        DATA.match_stats(&["+8 to Strength", "no such stat", ""], ModKind::Explicit);
    assert_eq!(stats.len(), 1);
    assert_eq!(unknown, ["no such stat"]);
    assert_eq!(stat_ref("no such stat", ModKind::Explicit), None);
}

#[test]
fn kind_without_trade_ids_falls_back_to_the_stat() {
    assert_eq!(
        stat_ref("+8 to Strength", ModKind::Skill).as_deref(),
        Some("# to Strength")
    );
    assert!(
        DATA.stat_by_ref("# to Strength")
            .map(|s| DATA.stat(s).trade_ids(ModKind::Skill).is_empty())
            .unwrap()
    );
}

#[test]
fn builtin_skills_match_without_trade_ids() {
    let m = DATA
        .match_stat("Grants Skill: Parry", ModKind::Skill)
        .unwrap();
    assert!(DATA.stat(m.stat).trade_ids(ModKind::Skill).is_empty());
}

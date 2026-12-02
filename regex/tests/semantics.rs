use poex2_regex::*;
use regex::Regex;

/// Test-only implementation of the search semantics: blocks split on spaces outside quotes,
/// all blocks must match; a leading `!` negates the block; the rest is a case-insensitive regex.
fn matches(search: &str, text: &str) -> bool {
    let mut blocks = vec![];
    let (mut cur, mut quoted) = (String::new(), false);
    for c in search.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => blocks.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    blocks.push(cur);
    blocks.iter().filter(|b| !b.is_empty()).all(|b| {
        let (neg, body) = b
            .strip_prefix('!')
            .map_or((false, b.as_str()), |r| (true, r));
        Regex::new(&format!("(?im){body}")).unwrap().is_match(text) != neg
    })
}

fn realize(m: &Mod) -> String {
    m.text.replace('#', "37")
}

fn sel(id: &str, choice: Choice) -> Selection {
    Selection {
        mod_id: id.into(),
        choice,
    }
}

#[test]
fn unique_fragment_per_mod() {
    for cat in Category::ALL {
        let list = ModList::builtin(cat);
        let texts: Vec<String> = list.mods.iter().map(realize).collect();
        let mut ambiguous = 0;
        for (i, m) in list.mods.iter().enumerate() {
            let out = generate(&list, &[sel(&m.id, Choice::Want)], &[], Mode::All);
            if !out.warnings.is_empty() {
                ambiguous += 1;
                println!("ambiguous {}", m.id);
                continue;
            }
            for (j, t) in texts.iter().enumerate() {
                assert_eq!(
                    matches(&out.regex, t),
                    i == j,
                    "{cat:?} {} vs {}: {}",
                    m.id,
                    list.mods[j].id,
                    out.regex
                );
            }
        }
        assert!(
            ambiguous * 10 <= list.mods.len(),
            "{cat:?}: {ambiguous} ambiguous"
        );
        println!("{cat:?}: {ambiguous} ambiguous of {}", list.mods.len());
    }
}

#[test]
fn any_mode_matches_exactly_the_wanted_set() {
    let list = ModList::builtin(Category::Vendor);
    let picks = [
        "fire_resistance",
        "cold_resistance",
        "increased_movement_speed",
        "to_level_of_all_skills",
        "to_maximum_life",
    ];
    let sels: Vec<_> = picks
        .iter()
        .map(|p| {
            sel(
                &list.mods.iter().find(|m| m.id.ends_with(p)).unwrap().id,
                Choice::Want,
            )
        })
        .collect();
    let out = generate(&list, &sels, &[], Mode::Any);
    assert!(out.warnings.is_empty(), "{out:?}");
    assert_eq!(out.blocks.len(), 1);
    for m in &list.mods {
        let want = sels.iter().any(|s| s.mod_id == m.id);
        assert_eq!(
            matches(&out.regex, &realize(m)),
            want,
            "{} / {}",
            m.id,
            out.regex
        );
    }
}

#[test]
fn negation_excludes_only_avoided() {
    let list = ModList::builtin(Category::Waystone);
    let dangerous: Vec<&Mod> = list.mods.iter().filter(|m| m.dangerous).take(6).collect();
    let sels: Vec<_> = dangerous
        .iter()
        .map(|m| sel(&m.id, Choice::Avoid))
        .collect();
    let out = generate(&list, &sels, &[], Mode::Any);
    assert!(out.warnings.is_empty(), "{out:?}");
    assert_eq!(out.blocks.len(), 1);
    assert!(out.regex.starts_with("\"!"));
    for m in &list.mods {
        let avoided = dangerous.iter().any(|d| d.id == m.id);
        assert_eq!(
            matches(&out.regex, &realize(m)),
            !avoided,
            "{}: {}",
            m.id,
            out.regex
        );
    }
    let a = &list.mods.iter().find(|m| m.id == "item_rarity").unwrap().id;
    let out = generate(
        &list,
        &[sel(a, Choice::Want), sel(&dangerous[0].id, Choice::Avoid)],
        &[],
        Mode::All,
    );
    let both = format!(
        "{}\n{}",
        list.get(a).unwrap().text.replace('#', "5"),
        realize(dangerous[0])
    );
    assert!(matches(
        &out.regex,
        &list.get(a).unwrap().text.replace('#', "5")
    ));
    assert!(!matches(&out.regex, &both));
}

#[test]
fn number_patterns_exhaustive() {
    for n in [
        1u32, 5, 9, 10, 20, 25, 50, 70, 75, 99, 100, 150, 250, 800, 999,
    ] {
        let re = Regex::new(&format!("^{}$", num::at_least(n).unwrap())).unwrap();
        for x in 0..=999u32 {
            assert_eq!(re.is_match(&x.to_string()), x >= n, "n={n} x={x}");
        }
    }
    assert_eq!(num::at_least(70).unwrap(), "([7-9].|[1-9]..)");
    assert!(num::at_least(0).is_none() && num::at_least(1000).is_none());
}

#[test]
fn thresholds_end_to_end() {
    let list = ModList::builtin(Category::Waystone);
    let others: Vec<String> = list
        .mods
        .iter()
        .filter(|m| m.id != "item_quantity")
        .map(realize)
        .collect();
    for min in [10u32, 70, 135, 200] {
        let out = generate(
            &list,
            &[],
            &[Threshold {
                mod_id: "item_quantity".into(),
                min,
            }],
            Mode::All,
        );
        assert!(out.warnings.is_empty());
        for x in 0..=999u32 {
            assert_eq!(
                matches(&out.regex, &format!("Item Quantity: +{x}%")),
                x >= min,
                "{} x={x}",
                out.regex
            );
        }
        assert!(others.iter().all(|t| !matches(&out.regex, t)));
    }
    let v = ModList::builtin(Category::Vendor);
    let out = generate(
        &v,
        &[],
        &[Threshold {
            mod_id: "increased_movement_speed".into(),
            min: 25,
        }],
        Mode::All,
    );
    for x in 0..=999u32 {
        assert_eq!(
            matches(&out.regex, &format!("{x}% increased Movement Speed")),
            x >= 25,
            "{} x={x}",
            out.regex
        );
    }
    let out = generate(
        &v,
        &[],
        &[Threshold {
            mod_id: "to_fire_resistance".into(),
            min: 30,
        }],
        Mode::All,
    );
    for x in 0..=99u32 {
        assert_eq!(
            matches(&out.regex, &format!("+{x}% to Fire Resistance")),
            x >= 30,
            "{} x={x}",
            out.regex
        );
        assert!(!matches(&out.regex, &format!("+{x}% to Cold Resistance")));
    }
}

#[test]
fn decimals_and_bad_thresholds() {
    let list = ModList {
        category: Category::Vendor,
        mods: serde_json::from_str(
            r#"[{"id":"a","text":"+#% to Alpha","decimal":true},{"id":"b","text":"Beta"}]"#,
        )
        .unwrap(),
    };
    let out = generate(
        &list,
        &[],
        &[Threshold {
            mod_id: "a".into(),
            min: 5,
        }],
        Mode::All,
    );
    for t in ["+5% to Alpha", "+12.5% to Alpha", "+4.9% to Alpha"] {
        assert_eq!(
            matches(&out.regex, t),
            !t.starts_with("+4"),
            "{t} {}",
            out.regex
        );
    }
    let out = generate(
        &list,
        &[],
        &[
            Threshold {
                mod_id: "b".into(),
                min: 5,
            },
            Threshold {
                mod_id: "zz".into(),
                min: 5,
            },
        ],
        Mode::All,
    );
    assert_eq!(
        out.warnings,
        vec![
            Warning::BadThreshold("b".into()),
            Warning::UnknownMod("zz".into())
        ]
    );
}

#[test]
fn too_long_warns_without_truncating() {
    let list = ModList::builtin(Category::Waystone);
    let sels: Vec<_> = list
        .mods
        .iter()
        .filter(|m| m.kind == Kind::Mod)
        .map(|m| sel(&m.id, Choice::Want))
        .collect();
    let out = generate(&list, &sels, &[], Mode::All);
    assert!(out.regex.chars().count() > MAX_LEN);
    assert!(
        out.warnings
            .iter()
            .any(|w| matches!(w, Warning::TooLong { limit: 250, .. }))
    );
    let small = generate(&list, &sels[..2], &[], Mode::All);
    assert!(small.warnings.is_empty());
}

#[test]
fn deterministic() {
    let list = ModList::builtin(Category::Tablet);
    let sels: Vec<_> = list
        .mods
        .iter()
        .take(8)
        .map(|m| sel(&m.id, Choice::Want))
        .collect();
    assert_eq!(
        generate(&list, &sels, &[], Mode::Any),
        generate(&list, &sels, &[], Mode::Any)
    );
}

#[test]
fn preset_round_trip_and_ops() {
    let dir = std::env::temp_dir().join(format!("poex2_regex_test_{}", std::process::id()));
    let path = dir.join("nested").join("p.json");
    assert!(
        Presets::load(&path)
            .unwrap()
            .list(Category::Waystone)
            .is_empty()
    );
    let mut ps = Presets::default();
    let p = Preset::new(
        "good",
        Category::Waystone,
        vec![sel("item_rarity", Choice::Want)],
        vec![Threshold {
            mod_id: "item_quantity".into(),
            min: 70,
        }],
        Mode::All,
    );
    ps.add(p.clone()).unwrap();
    assert_eq!(ps.add(p.clone()), Err(PresetError::Duplicate));
    ps.add(Preset {
        category: Category::Vendor,
        ..p.clone()
    })
    .unwrap();
    ps.save(&path).unwrap();
    assert!(!dir.join("nested").join("p.json.tmp").exists());
    let mut back = Presets::load(&path).unwrap();
    assert_eq!(back, ps);
    back.rename(Category::Waystone, "good", "better").unwrap();
    assert_eq!(
        back.rename(Category::Waystone, "nope", "x"),
        Err(PresetError::NotFound)
    );
    assert_eq!(back.list(Category::Waystone)[0].name, "better");
    assert_eq!(back.list(Category::Vendor)[0].name, "good");
    back.delete(Category::Waystone, "better").unwrap();
    assert!(back.list(Category::Waystone).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn default_path_shape() {
    if std::env::var_os("HOME").is_some() {
        assert!(
            default_path()
                .unwrap()
                .ends_with("poex2/regex_presets.json")
        );
    }
}

#[test]
fn show_examples() {
    let ex = |cat, s: Vec<Selection>, t: Vec<Threshold>, m| {
        let l = ModList::builtin(cat);
        let o = generate(&l, &s, &t, m);
        println!(
            "{cat:?}: {} ({} chars) {:?}",
            o.regex,
            o.regex.chars().count(),
            o.warnings
        );
    };
    let w = |i: &str| sel(i, Choice::Want);
    let a = |i: &str| sel(i, Choice::Avoid);
    let th = |i: &str, min| Threshold {
        mod_id: i.into(),
        min,
    };
    ex(
        Category::Waystone,
        vec![
            w("monsters_are_armoured"),
            a("players_cannot_regenerate_life_mana_or_energy_shield"),
            a("monsters_reflect_of_elemental_damage"),
            a("monsters_reflect_of_physical_damage"),
        ],
        vec![th("item_quantity", 70), th("item_rarity", 50)],
        Mode::All,
    );
    ex(
        Category::Vendor,
        vec![w("to_fire_resistance"), w("to_cold_resistance")],
        vec![th("increased_movement_speed", 25)],
        Mode::Any,
    );
    ex(
        Category::Tablet,
        vec![w("map_contains_breaches"), w("map_contains_ritual_altars")],
        vec![],
        Mode::Any,
    );
    ex(
        Category::Relic,
        vec![w("has_fountain_of_youth"), w("has_hare_foot")],
        vec![],
        Mode::Any,
    );
}

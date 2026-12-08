use std::fmt;

use crate::data::{Data, Item, Ns};
use crate::item::{
    Affix, Mod, ModKind, ParsedItem, Properties, Rarity, Requirements, StackSize, UnknownLine,
};

const SEPARATOR: &str = "--------";
const CANNOT_USE: &str = "You cannot use this item. Its stats will be ignored";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The text has no `Rarity:` line or no name.
    NotAnItem,
    UnknownRarity(String),
    /// Neither the name nor the base type exists in the item data.
    UnknownItem(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::NotAnItem => write!(f, "text is not a Path of Exile 2 item"),
            ParseError::UnknownRarity(r) => write!(f, "unknown rarity: {r}"),
            ParseError::UnknownItem(n) => write!(f, "unknown item: {n}"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses clipboard text from Ctrl+C or Ctrl+Alt+C (advanced) into an item.
pub fn parse(text: &str, data: &Data) -> Result<ParsedItem, ParseError> {
    let mut sections = split_sections(text);
    if sections.len() > 1 && sections[0].last().is_some_and(|l| l == CANNOT_USE) {
        let mut first = sections.remove(0);
        first.pop();
        first.append(&mut sections[0]);
        sections[0] = first;
    }
    if sections.is_empty() {
        return Err(ParseError::NotAnItem);
    }
    let header = sections.remove(0);
    let mut item_class = None;
    let mut rarity_text = None;
    let mut names = Vec::new();
    for line in &header {
        if let Some(c) = line.strip_prefix("Item Class: ") {
            item_class = Some(c.to_string());
        } else if let Some(r) = line.strip_prefix("Rarity: ") {
            rarity_text = Some(r.trim());
        } else {
            names.push(line.as_str());
        }
    }
    let (Some(rarity_text), Some(&name)) = (rarity_text, names.first()) else {
        return Err(ParseError::NotAnItem);
    };
    let rarity = match rarity_text {
        "Normal" | "Quest" => Rarity::Normal,
        "Magic" => Rarity::Magic,
        "Rare" => Rarity::Rare,
        "Unique" => Rarity::Unique,
        "Currency" => Rarity::Currency,
        "Gem" => Rarity::Gem,
        other => return Err(ParseError::UnknownRarity(other.to_string())),
    };
    let base_line = names.get(1).map(|s| s.to_string());
    let unidentified = sections.iter().any(|s| unidentified_tier(&s[0]).is_some());

    let (info, base) = lookup(data, rarity, unidentified, name, base_line.as_deref())
        .ok_or_else(|| ParseError::UnknownItem(base_line.as_deref().unwrap_or(name).to_string()))?;

    let mut item = ParsedItem {
        item_class,
        rarity,
        name: name.to_string(),
        base_line,
        info: Some(info),
        base,
        item_level: None,
        quality: None,
        gem_level: None,
        stack_size: None,
        requirements: None,
        sockets: None,
        properties: Properties::default(),
        note: None,
        mods: Vec::new(),
        unknown: Vec::new(),
        corrupted: false,
        unidentified,
        unidentified_tier: None,
        mirrored: false,
        sanctified: false,
        fractured: false,
        unmodifiable: false,
        advanced: sections.iter().flatten().any(|l| is_info_line(l)),
    };
    let has_mods = matches!(
        rarity,
        Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique
    );
    for section in &sections {
        if flag_section(section, &mut item) || properties(section, &mut item) {
            continue;
        }
        if has_mods {
            parse_mods(section, data, &mut item);
        }
    }
    item.fractured |= item.mods.iter().any(|m| m.kind == ModKind::Fractured);
    // Relic modifiers are Sanctum stats on the trade site, though the copied text doesn't tag them.
    if item.item_class.as_deref() == Some("Relics") {
        item.mods.iter_mut().filter(|m| matches!(m.kind, ModKind::Explicit | ModKind::Implicit)).for_each(|m| m.kind = ModKind::Sanctum);
    }
    Ok(item)
}

fn split_sections(text: &str) -> Vec<Vec<String>> {
    let mut sections = vec![Vec::new()];
    for line in text.lines() {
        let line = line.trim_end();
        if line == SEPARATOR {
            sections.push(Vec::new());
        } else if !line.is_empty() {
            sections
                .last_mut()
                .expect("never empty")
                .push(line.to_string());
        }
    }
    sections.retain(|s| !s.is_empty());
    sections
}

fn strip_quality_prefix(name: &str) -> &str {
    name.strip_prefix("Superior ")
        .or_else(|| name.strip_prefix("Exceptional "))
        .unwrap_or(name)
}

fn find_base<'a>(data: &'a Data, name: &str) -> Option<&'a Item> {
    data.item(Ns::Item, name)
        .or_else(|| data.item(Ns::Item, strip_quality_prefix(name)))
}

/// The longest run of words in a magic name that is a known base type.
fn magic_base<'a>(data: &'a Data, name: &str) -> Option<&'a Item> {
    let words: Vec<&str> = name.split(' ').collect();
    let mut best: Option<(&str, &Item)> = None;
    for start in 0..words.len() {
        for end in start + 1..=words.len() {
            let candidate = words[start..end].join(" ");
            let found = data
                .items(Ns::Item, &candidate)
                .find(|i| i.category.is_some());
            if let Some(item) = found
                && best.is_none_or(|(n, _)| candidate.len() > n.len())
            {
                best = Some((&item.name, item));
            }
        }
    }
    best.map(|(_, item)| item)
}

fn lookup(
    data: &Data,
    rarity: Rarity,
    unidentified: bool,
    name: &str,
    base_line: Option<&str>,
) -> Option<(Item, Option<Item>)> {
    let single = |item: Option<&Item>| item.cloned().map(|i| (i, None));
    match rarity {
        Rarity::Gem => single(data.item(Ns::Gem, name)),
        Rarity::Currency | Rarity::Normal => single(find_base(data, name)),
        Rarity::Magic => single(magic_base(data, name)),
        Rarity::Rare => single(find_base(data, base_line.unwrap_or(name))),
        Rarity::Unique if unidentified => single(find_base(data, base_line.unwrap_or(name))),
        Rarity::Unique => {
            let all: Vec<&Item> = data.items(Ns::Unique, name).collect();
            let matching = base_line.and_then(|b| {
                all.iter()
                    .copied()
                    .find(|i| i.unique_base.as_deref() == Some(b))
            });
            let unique = matching.or_else(|| all.first().copied())?;
            let base = unique
                .unique_base
                .as_deref()
                .and_then(|b| data.item(Ns::Item, b));
            Some((unique.clone(), base.cloned()))
        }
    }
}

fn unidentified_tier(line: &str) -> Option<Option<u32>> {
    let rest = line.strip_prefix("Unidentified")?;
    if rest.is_empty() {
        return Some(None);
    }
    let tier = rest.trim().strip_prefix("(Tier")?.strip_suffix(')')?;
    tier.trim().parse().ok().map(Some)
}

fn flag_section(section: &[String], item: &mut ParsedItem) -> bool {
    if let Some(tier) = unidentified_tier(&section[0]) {
        item.unidentified_tier = tier;
        return true;
    }
    if section.len() != 1 {
        return false;
    }
    match section[0].trim() {
        "Corrupted" | "Twice Corrupted" => item.corrupted = true,
        "Unmodifiable" => {
            item.corrupted = true;
            item.unmodifiable = true;
        }
        "Mirrored" => item.mirrored = true,
        "Sanctified" => item.sanctified = true,
        "Fractured Item" => item.fractured = true,
        "Synthesised Item" => {}
        _ => return false,
    }
    true
}

/// Section lines we read nothing from but that must not be mistaken for modifiers.
const IGNORED_PROPERTY_PREFIXES: &[&str] = &[
    "Lasts ",
    "Consumes ",
    "Currently has ",
    "Recovers ",
    "Revives Available: ",
    "Pack Size: ",
    "Magic Monsters: ",
    "Rare Monsters: ",
    "Waystone Drop Chance: ",
    "Item Rarity: ",
    "Monster Rarity: ",
    "Monster Effectiveness: ",
    "Area Level: ",
    "Waystone Tier: ",
];

/// Reads property lines; returns true when the section is a property section.
fn properties(section: &[String], item: &mut ParsedItem) -> bool {
    let mut recognized = false;
    for line in section {
        recognized |= property(line, item)
            || IGNORED_PROPERTY_PREFIXES
                .iter()
                .any(|p| line.starts_with(p));
    }
    recognized
}

fn property(line: &str, item: &mut ParsedItem) -> bool {
    let Some((key, value)) = line.split_once(": ") else {
        return false;
    };
    let p = &mut item.properties;
    match key {
        "Item Level" => item.item_level = number(value).map(|n| n as u32),
        "Level" => item.gem_level = number(value).map(|n| n as u32),
        "Quality" => item.quality = number(value).map(|n| n as i32),
        "Stack Size" => item.stack_size = stack_size(value),
        "Sockets" => item.sockets = Some(value.split_whitespace().count() as u32),
        "Requires" => item.requirements = requirements(value),
        "Note" => item.note = Some(value.to_string()),
        "Armour" => p.armour = number(value).map(|n| n as u32),
        "Evasion Rating" => p.evasion = number(value).map(|n| n as u32),
        "Energy Shield" => p.energy_shield = number(value).map(|n| n as u32),
        "Block chance" => p.block_chance = number(value).map(|n| n as u32),
        "Spirit" => p.spirit = number(value).map(|n| n as u32),
        "Critical Hit Chance" => p.crit_chance = number(value),
        "Attacks per Second" => p.attack_speed = number(value),
        "Reload Time" => p.reload_time = number(value),
        "Physical Damage" => p.physical_damage = damage(value),
        "Chaos Damage" => p.chaos_damage = damage(value),
        "Elemental Damage" | "Fire Damage" | "Cold Damage" | "Lightning Damage" => {
            let total = value
                .split(", ")
                .filter_map(damage)
                .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
            let (min, max) = p.elemental_damage.unwrap_or_default();
            p.elemental_damage = Some((min + total.0, max + total.1));
        }
        _ => return false,
    }
    true
}

/// Leading number of a value such as `+20% (augmented)` or `1,043 (augmented)`.
fn number(value: &str) -> Option<f64> {
    let value = value.trim();
    let (negative, value) = match value.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, value.trim_start_matches('+')),
    };
    let digits: String = value
        .chars()
        .filter(|c| *c != ',')
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let n: f64 = digits.parse().ok()?;
    Some(if negative { -n } else { n })
}

fn damage(value: &str) -> Option<(f64, f64)> {
    let (min, max) = value.split_once('-')?;
    Some((number(min)?, number(max)?))
}

fn stack_size(value: &str) -> Option<StackSize> {
    let digits: String = value
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '/')
        .collect();
    let (value, max) = digits.split_once('/')?;
    Some(StackSize {
        value: value.parse().ok()?,
        max: max.parse().ok()?,
    })
}

fn requirements(value: &str) -> Option<Requirements> {
    let mut req = Requirements::default();
    let mut any = false;
    for part in value.split(',') {
        let Some(n) = part
            .split(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty())
        else {
            continue;
        };
        let n: u32 = n.parse().ok()?;
        let slot = match part.split_whitespace().last()? {
            _ if part.trim_start().starts_with("Level") => &mut req.level,
            "Str" | "Strength" => &mut req.str,
            "Dex" | "Dexterity" => &mut req.dex,
            "Int" | "Intelligence" => &mut req.int,
            _ => continue,
        };
        *slot = n;
        any = true;
    }
    any.then_some(req)
}

const SUFFIXES: &[(&str, ModKind)] = &[
    (" (scourge)", ModKind::Scourge),
    (" (enchant)", ModKind::Enchant),
    (" (implicit)", ModKind::Implicit),
    (" (fractured)", ModKind::Fractured),
    (" (crafted)", ModKind::Crafted),
    (" (rune)", ModKind::Rune),
    (" (added rune)", ModKind::AddedRune),
    (" (desecrated)", ModKind::Desecrated),
];

fn is_info_line(line: &str) -> bool {
    line.starts_with('{') && line.ends_with('}')
}

fn line_kind(line: &str) -> Option<(ModKind, &str)> {
    SUFFIXES
        .iter()
        .find_map(|(suffix, kind)| line.strip_suffix(suffix).map(|l| (*kind, l)))
}

/// Kind of a whole group: the first suffix (in `SUFFIXES` order) found on any line.
fn group_kind(lines: &[String]) -> (ModKind, Vec<&str>) {
    let kind = SUFFIXES
        .iter()
        .find(|(suffix, _)| lines.iter().any(|l| l.ends_with(suffix)))
        .map_or(ModKind::Explicit, |(_, kind)| *kind);
    let stripped = lines
        .iter()
        .map(|l| match line_kind(l) {
            Some((k, rest)) if k == kind => rest,
            _ => l.as_str(),
        })
        .collect();
    (kind, stripped)
}

fn parse_mods(section: &[String], data: &Data, item: &mut ParsedItem) {
    if !section.iter().any(|l| is_info_line(l)) {
        return plain_mods(section, data, item);
    }
    let mut groups: Vec<(Option<&str>, Vec<String>)> = vec![(None, Vec::new())];
    for line in section {
        if is_info_line(line) {
            groups.push((Some(line), Vec::new()));
        } else {
            groups.last_mut().expect("never empty").1.push(line.clone());
        }
    }
    for (info, lines) in groups {
        if lines.is_empty() && info.is_none() {
            continue;
        }
        let (kind, lines) = group_kind(&lines);
        let mut m = match info {
            Some(info) => parse_info_line(info, kind),
            None => blank_mod(kind),
        };
        if let Some(affix) = unrevealed(lines.first().copied()) {
            m.kind = ModKind::Veiled;
            m.affix = Some(affix);
        } else {
            let (stats, unknown) = data.match_stats(&lines, m.kind);
            m.stats = stats;
            item.unknown.extend(
                unknown
                    .into_iter()
                    .map(|text| UnknownLine { kind: m.kind, text }),
            );
        }
        item.mods.push(m);
    }
}

fn unrevealed(line: Option<&str>) -> Option<Affix> {
    match line? {
        "Desecrated Prefix" => Some(Affix::Prefix),
        "Desecrated Suffix" => Some(Affix::Suffix),
        _ => None,
    }
}

fn blank_mod(kind: ModKind) -> Mod {
    Mod {
        kind,
        affix: None,
        name: None,
        tier: None,
        rank: None,
        tags: Vec::new(),
        roll_incr: None,
        stats: Vec::new(),
    }
}

/// Text after `marker`, up to the closing parenthesis, as a number.
fn paren_number(text: &str, marker: &str) -> Option<u32> {
    let rest = &text[text.find(marker)? + marker.len()..];
    rest[..rest.find(')')?].trim().parse().ok()
}

/// Parses `{ Prefix Modifier "Name" (Tier: 4) — Tag, Tag }`.
fn parse_info_line(line: &str, stat_kind: ModKind) -> Mod {
    let inner = &line[1..line.len() - 1];
    let mut parts = inner.split('\u{2014}').map(str::trim);
    let head = parts.next().unwrap_or_default();
    let second = parts.next();
    let third = parts.next();

    let (type_text, name, tail) = match head.split_once('"') {
        Some((before, rest)) => match rest.split_once('"') {
            Some((name, tail)) => (before, Some(name.to_string()), tail),
            None => (before, None, ""),
        },
        None => {
            let cut = head.find('(').unwrap_or(head.len());
            (&head[..cut], None, &head[cut..])
        }
    };
    let mut type_text = type_text.trim();
    let (mut fractured, mut desecrated, mut crafted) = (false, false, false);
    loop {
        if let Some(rest) = type_text.strip_prefix("Fractured ") {
            (fractured, type_text) = (true, rest);
        } else if let Some(rest) = type_text.strip_prefix("Desecrated ") {
            (desecrated, type_text) = (true, rest);
        } else if let Some(rest) = type_text
            .strip_prefix("Master Crafted ")
            .or_else(|| type_text.strip_prefix("Crafted "))
        {
            (crafted, type_text) = (true, rest);
        } else {
            break;
        }
    }
    let mut kind = stat_kind;
    if fractured {
        kind = ModKind::Fractured;
    } else if desecrated {
        kind = ModKind::Desecrated;
    } else if crafted {
        kind = ModKind::Crafted;
    }
    let mut affix = None;
    match type_text {
        "Prefix Modifier" => affix = Some(Affix::Prefix),
        "Suffix Modifier" => affix = Some(Affix::Suffix),
        "Implicit Modifier" => kind = ModKind::Implicit,
        "Enhancement" => kind = ModKind::Enchant,
        "Corruption Enhancement" => {
            kind = ModKind::Enchant;
            affix = Some(Affix::Corrupted);
        }
        "Vaal Unique Modifier" => affix = Some(Affix::Mutated),
        _ => {}
    }

    let increased = |s: &str| {
        s.strip_suffix("% Increased")
            .and_then(|n| n.trim().parse::<f64>().ok())
    };
    let roll_incr = third
        .and_then(increased)
        .or_else(|| second.and_then(increased));
    let tags_text = second.filter(|s| increased(s).is_none());
    Mod {
        kind,
        affix,
        name,
        tier: paren_number(tail, "(Tier:"),
        rank: paren_number(tail, "(Rank:"),
        tags: tags_text
            .map(|t| t.split(", ").map(str::to_string).collect())
            .unwrap_or_default(),
        roll_incr,
        stats: Vec::new(),
    }
}

/// Sections without `{ ... }` headers (basic copy, runes, enchants, granted skills): every
/// stat becomes its own modifier since the text carries no boundaries.
fn plain_mods(section: &[String], data: &Data, item: &mut ParsedItem) {
    let mut tagged = false;
    let mut runs: Vec<(ModKind, Vec<&str>)> = Vec::new();
    for line in section {
        let (kind, text) = match line_kind(line) {
            Some(found) => found,
            None if line.starts_with("Grants Skill: ") => (ModKind::Skill, line.as_str()),
            None => (ModKind::Explicit, line.as_str()),
        };
        tagged |= kind != ModKind::Explicit;
        match runs.last_mut() {
            Some((k, lines)) if *k == kind => lines.push(text),
            _ => runs.push((kind, vec![text])),
        }
    }
    let mut mods = Vec::new();
    let mut unknown = Vec::new();
    for (kind, lines) in runs {
        if let Some(affix) = unrevealed(lines.first().copied()) {
            mods.push(Mod {
                affix: Some(affix),
                ..blank_mod(ModKind::Veiled)
            });
            continue;
        }
        let (stats, rest) = data.match_stats(&lines, kind);
        mods.extend(stats.into_iter().map(|s| Mod {
            stats: vec![s],
            ..blank_mod(kind)
        }));
        unknown.extend(rest.into_iter().map(|text| UnknownLine { kind, text }));
    }
    // Flavour text and descriptions are plain sections that match nothing.
    if mods.is_empty() && !tagged {
        return;
    }
    item.mods.extend(mods);
    item.unknown.extend(unknown);
}

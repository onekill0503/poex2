//! Waystone checker: rates each mod of a copied waystone by the user's rules, and the page
//! where those rules are picked.
use crate::theme::{
    self, ACCENT, AMBER, BLOOD, Btn, FAINT, GOLD_LIGHT, GREEN, LINE, MUTED, RED, TEXT, WELL, button, caps, disp,
    ornament_rule, plated, txt,
};
use eframe::egui::{self, Color32, Id, Margin, Rect, Sense, Shape, Stroke, pos2, vec2};
use poex2_regex::{Category, Kind, Mod, ModList};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Neutral,
    Good,
    Warn,
    Danger,
}

/// Mod id to severity; only choices that differ from [`default_severity`] are stored.
pub type Rules = BTreeMap<String, Severity>;

impl Severity {
    const ALL: [Severity; 4] = [Severity::Danger, Severity::Warn, Severity::Good, Severity::Neutral];

    fn label(self) -> &'static str {
        match self {
            Severity::Danger => "Danger",
            Severity::Warn => "Warn",
            Severity::Good => "Good",
            Severity::Neutral => "Neutral",
        }
    }

    /// The next rating when the chip is clicked (right-click: `back`).
    fn cycle(self, back: bool) -> Severity {
        const ORDER: [Severity; 4] = [Severity::Neutral, Severity::Good, Severity::Warn, Severity::Danger];
        let i = ORDER.iter().position(|&s| s == self).unwrap_or(0);
        ORDER[if back { (i + 3) % 4 } else { (i + 1) % 4 }]
    }

    fn color(self) -> Color32 {
        match self {
            Severity::Danger => RED,
            Severity::Warn => AMBER,
            Severity::Good => GREEN,
            Severity::Neutral => MUTED,
        }
    }
}

/// Mods that can end a run for most builds.
const DANGER: [&str; 5] = [
    "monsters_reflect_of_elemental_damage",
    "monsters_reflect_of_physical_damage",
    "players_cannot_regenerate_life_mana_or_energy_shield",
    "players_have_less_recovery_rate_of_life_and_energy_shield",
    "players_and_their_minions_deal_no_damage_for_3_out_of_every_10_seconds",
];

/// Mods nearly every player wants on a waystone: more monsters, items and experience.
const GOOD: [&str; 8] = [
    "increased_quantity_of_items_found_in_map",
    "increased_quantity_of_waystones_found_in_map",
    "increased_pack_size_in_map",
    "increased_magic_pack_size",
    "map_has_increased_magic_monsters",
    "map_has_increased_number_of_rare_monsters",
    "area_contains_additional_rare_monsters",
    "area_has_increased_experience_gain",
];

fn list() -> &'static ModList {
    static LIST: OnceLock<ModList> = OnceLock::new();
    LIST.get_or_init(|| ModList::builtin(Category::Waystone))
}

pub fn default_severity(m: &Mod) -> Severity {
    if DANGER.contains(&m.id.as_str()) {
        Severity::Danger
    } else if m.dangerous {
        Severity::Warn
    } else if GOOD.contains(&m.id.as_str()) {
        Severity::Good
    } else {
        Severity::Neutral
    }
}

fn severity(m: &Mod, rules: &Rules) -> Severity {
    rules.get(&m.id).copied().unwrap_or_else(|| default_severity(m))
}

/// Lowercase line with each number (and its sign) as `#` and a trailing "(augmented)"-style note
/// dropped, so an item line and a mod template compare equal.
fn shape(text: &str) -> String {
    let text = match text.rfind(" (") {
        Some(i) if text.ends_with(')') => &text[..i],
        _ => text,
    };
    let mut out = String::new();
    let mut in_num = false;
    for c in text.to_lowercase().chars() {
        if c.is_ascii_digit() || c == '#' || (in_num && c == '.') {
            if !in_num {
                if matches!(out.chars().last(), Some('+' | '-')) {
                    out.pop();
                }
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

pub struct Line {
    pub text: String,
    pub severity: Severity,
    /// Not in the mod list, so no rating applies (a new or misread mod).
    pub unrated: bool,
}

pub struct Card {
    pub name: String,
    pub tier: Option<u32>,
    pub area_level: Option<u32>,
    /// Quantity, rarity and the like, e.g. "Quantity +62%".
    pub props: Vec<String>,
    pub lines: Vec<Line>,
    pub corrupted: bool,
    pub unidentified: bool,
}

impl Card {
    fn count(&self, s: Severity) -> usize {
        self.lines.iter().filter(|l| l.severity == s).count()
    }
}

fn number(s: &str) -> Option<u32> {
    s.trim().trim_end_matches(')').split_whitespace().next()?.parse().ok()
}

/// The waystone in copied item text, rated by `rules`; `None` for any other item.
pub fn read(text: &str, rules: &Rules) -> Option<Card> {
    let mut sections = text.split("--------").map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>());
    let header = sections.next()?;
    if !header.contains(&"Item Class: Waystones") {
        return None;
    }
    let names: Vec<&str> = header.iter().copied().filter(|l| !l.starts_with("Item Class:") && !l.starts_with("Rarity:")).collect();
    let mut card = Card {
        name: names.first().copied().unwrap_or("Waystone").to_string(),
        tier: names.iter().find_map(|n| number(n.split_once("(Tier ")?.1)),
        area_level: None,
        props: Vec::new(),
        lines: Vec::new(),
        corrupted: false,
        unidentified: false,
    };
    let mods = list();
    let find = |line: &str| {
        let s = shape(line);
        mods.mods.iter().find(|m| shape(&m.text) == s)
    };
    let mut past_level = false;
    for sec in sections {
        match sec.as_slice() {
            [] => {}
            ["Corrupted"] => card.corrupted = true,
            ["Unidentified"] => card.unidentified = true,
            [first, ..] if first.starts_with("Item Level:") => past_level = true,
            [first, ..] if first.starts_with("Can be used") => {}
            _ if !past_level => {
                for l in sec {
                    if let Some(v) = l.strip_prefix("Waystone Tier:") {
                        card.tier = number(v).or(card.tier);
                    } else if let Some(v) = l.strip_prefix("Area Level:") {
                        card.area_level = number(v);
                    } else if find(l).is_some_and(|m| m.kind == Kind::Property) {
                        card.props.push(l.trim_end_matches(" (augmented)").trim_start_matches("Item ").replace("Revives Available", "Revives").replace(": ", " "));
                    }
                }
            }
            _ => card.lines.extend(sec.iter().map(|l| Line { text: l.to_string(), severity: find(l).map_or(Severity::Neutral, |m| severity(m, rules)), unrated: find(l).is_none() })),
        }
    }
    Some(card)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn overlay(ctx: &egui::Context, pos: egui::Pos2, card: &Card) -> Rect {
    let shown = egui::Area::new(Id::unique("waystone_card")).fixed_pos(pos).constrain(true).fade_in(false).show(ctx, |ui| {
        let shadow = ui.painter().add(Shape::Noop);
        let r = plated(ui, Margin { left: 14, right: 14, top: 12, bottom: 12 }, |ui| {
            ui.set_width(340.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(caps("Waystone check", 9.5));
            ui.add(egui::Label::new(disp(&card.name, theme::T_TITLE, GOLD_LIGHT)).truncate());
            let mut sub = vec![card.tier.map_or("Waystone".into(), |t| format!("Tier {t}"))];
            sub.extend(card.area_level.map(|a| format!("Area level {a}")));
            if card.corrupted {
                sub.push("Corrupted".into());
            }
            ui.label(txt(sub.join("  \u{b7}  "), 12.0, MUTED));
            if !card.props.is_empty() {
                ui.add(egui::Label::new(txt(card.props.join("  \u{b7}  "), 11.0, FAINT)).wrap());
            }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (d, w, g) = (card.count(Severity::Danger), card.count(Severity::Warn), card.count(Severity::Good));
                if d > 0 {
                    theme::tag(ui, &plural(d, "dangerous mod", "dangerous mods"), RED, 1.0, false);
                }
                if w > 0 {
                    theme::tag(ui, &plural(w, "warning", "warnings"), AMBER, 1.0, false);
                }
                if g > 0 {
                    theme::tag(ui, &plural(g, "good mod", "good mods"), GREEN, 1.0, false);
                }
                if d + w == 0 && !card.unidentified {
                    theme::tag(ui, "Nothing flagged", ACCENT, 1.0, false);
                }
            });
            let y = ui.cursor().top() + 6.0;
            ornament_rule(ui.painter(), ui.max_rect().x_range(), y, theme::BRONZE.gamma_multiply(0.7));
            ui.add_space(12.0);
            if card.unidentified {
                ui.label(txt("Unidentified: its mods are hidden until identified.", 12.0, MUTED));
            } else if card.lines.is_empty() {
                ui.label(txt("No modifiers.", 12.0, MUTED));
            }
            for l in &card.lines {
                mod_line(ui, l);
            }
        });
        ui.painter().set(shadow, egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(160) }.as_shape(r.response.rect, 2));
    });
    shown.response.rect
}

fn mod_line(ui: &mut egui::Ui, l: &Line) {
    let c = l.severity.color();
    let w = ui.available_width();
    let tag = l.unrated.then(|| ui.painter().layout_no_wrap("unrated".into(), egui::FontId::proportional(10.5), FAINT));
    let tw = tag.as_ref().map_or(0.0, |t| t.size().x + 8.0);
    let g = ui.painter().layout(l.text.clone(), egui::FontId::proportional(12.5), if l.severity == Severity::Neutral { TEXT.gamma_multiply(0.85) } else { c }, w - 14.0 - tw);
    let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y + 6.0), Sense::hover());
    let p = ui.painter();
    match l.severity {
        Severity::Danger => theme::wash(p, r, BLOOD.gamma_multiply(0.28)),
        Severity::Warn => theme::wash(p, r, AMBER.gamma_multiply(0.12)),
        _ => {}
    }
    let bar = Rect::from_min_max(pos2(r.left(), r.top() + 2.0), pos2(r.left() + 2.0, r.bottom() - 2.0));
    p.rect_filled(bar, 0, if l.severity == Severity::Neutral { LINE } else { c });
    p.galley(pos2(r.left() + 10.0, r.top() + 3.0), g, c);
    if let Some(t) = tag {
        p.galley(pos2(r.right() - t.size().x, r.top() + 3.0 + (12.5 - t.size().y) / 2.0 + 2.0), t, FAINT);
        resp.on_hover_text("Not in the waystone mod list, so it has no rating. Rate it on the Waystones page once it's added.");
    }
}

pub fn rules_editor(ui: &mut egui::Ui, rules: &mut Rules, query: &mut String) {
    let mods: Vec<&Mod> = list().mods.iter().filter(|m| m.kind == Kind::Mod).collect();
    let tab_id = Id::unique("waystone_tab");
    let mut tab: Option<Severity> = ui.data(|d| d.get_temp(tab_id)).unwrap_or_default();
    ui.horizontal(|ui| {
        theme::input(ui, query, Id::unique("waystone_filter"), "Filter mods", 240.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !rules.is_empty() && button(ui, "Reset", Btn::Ghost, true, 0.0).on_hover_text("Back to the built-in ratings").clicked() {
                rules.clear();
            }
        });
    });
    ui.add_space(theme::SP_S);
    let needle = query.trim().to_lowercase();
    let shown: Vec<&Mod> = mods.iter().copied().filter(|m| needle.is_empty() || m.text.to_lowercase().contains(&needle)).collect();
    let counts = counts(&shown, rules);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if theme::chip(ui, "All", Some(shown.len()), tab.is_none()).clicked() {
            tab = None;
        }
        for (s, n) in Severity::ALL.into_iter().zip(counts) {
            if theme::chip(ui, s.label(), Some(n), tab == Some(s)).clicked() {
                tab = Some(s);
            }
        }
        ui.add_space(theme::SP_M);
        ui.label(txt("Click a rating to step it, right-click to step back", 11.5, FAINT));
    });
    ui.data_mut(|d| d.insert_temp(tab_id, tab));
    ui.add_space(theme::SP_S);
    egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("waystone_rules").max_height((ui.available_height() - 8.0).max(200.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Grouped by the rating each mod had at the start of the frame, so a click doesn't move rows mid-frame.
            let groups: Vec<Severity> = tab.map_or(Severity::ALL.to_vec(), |s| vec![s]);
            for (g, n) in groups.into_iter().map(|g| (g, counts[Severity::ALL.iter().position(|&s| s == g).unwrap_or(0)])) {
                if n == 0 {
                    continue;
                }
                if tab.is_none() {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(caps(g.label(), 10.5).color(g.color()));
                        ui.label(txt(n.to_string(), 11.0, FAINT));
                    });
                    ui.add_space(2.0);
                }
                for m in shown.iter().filter(|m| severity(m, rules) == g).copied().collect::<Vec<_>>() {
                    rule_row(ui, m, rules);
                }
            }
            if shown.is_empty() {
                ui.add_space(8.0);
                ui.label(txt("No mods match the filter", 12.0, MUTED));
            }
        });
    });
}

/// Mods per rating, in [`Severity::ALL`] order.
fn counts(mods: &[&Mod], rules: &Rules) -> [usize; 4] {
    Severity::ALL.map(|s| mods.iter().filter(|m| severity(m, rules) == s).count())
}

fn set(rules: &mut Rules, m: &Mod, s: Severity) {
    if s == default_severity(m) {
        rules.remove(&m.id);
    } else {
        rules.insert(m.id.clone(), s);
    }
}

fn rule_row(ui: &mut egui::Ui, m: &Mod, rules: &mut Rules) {
    let cur = severity(m, rules);
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = rating_chip(ui, cur);
            if r.clicked() {
                set(rules, m, cur.cycle(false));
            } else if r.secondary_clicked() {
                set(rules, m, cur.cycle(true));
            }
            ui.add_space(theme::SP_M);
            let c = if cur == Severity::Neutral { MUTED } else { TEXT };
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(txt(&m.text, 12.5, c)).truncate());
            });
        });
    });
    let r = ui.min_rect();
    ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, LINE));
}

/// The rating of one mod: click steps it forward, right-click back. Neutral is the default and
/// drawn unboxed, so only real ratings stand out.
fn rating_chip(ui: &mut egui::Ui, s: Severity) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(72.0, 22.0), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
    let p = ui.painter();
    let c = s.color();
    if s == Severity::Neutral {
        if hov > 0.0 {
            p.rect_stroke(r, 2, Stroke::new(1.0, LINE.gamma_multiply(hov)), egui::StrokeKind::Inside);
        }
        p.text(r.center(), egui::Align2::CENTER_CENTER, s.label().to_uppercase(), theme::semi(9.5), FAINT.lerp_to_gamma(TEXT, 0.4 * hov));
    } else {
        p.rect_filled(r, 2, c.gamma_multiply(0.16 + 0.08 * hov));
        p.rect_stroke(r, 2, Stroke::new(1.0, c.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        p.text(r.center(), egui::Align2::CENTER_CENTER, s.label().to_uppercase(), theme::semi(9.5), c);
    }
    let tip = format!("{}: click for {}, right-click for {}", s.label(), s.cycle(false).label(), s.cycle(true).label());
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip)
}

/// A sample waystone, for mock mode and the tests.
pub const SAMPLE: &str = "Item Class: Waystones
Rarity: Rare
Haunted Ground
Waystone (Tier 15)
--------
Waystone Tier: 15
Revives Available: 0
Item Quantity: +62% (augmented)
Item Rarity: +38% (augmented)
Pack Size: +21% (augmented)
--------
Item Level: 79
--------
Monsters reflect 18% of Physical Damage
Players have 40% less Recovery Rate of Life and Energy Shield
Monsters deal 28% of Damage as Extra Fire
-10% maximum Player Resistances
24% increased Pack Size in Map
Area contains 2 additional packs of Beasts
Something new this league
--------
Corrupted
--------
Can be used in a Map Device, allowing you to enter a Map. Waystones can only be used once.
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_cycle_and_count() {
        let order = [Severity::Neutral, Severity::Good, Severity::Warn, Severity::Danger];
        for (i, s) in order.into_iter().enumerate() {
            assert_eq!(s.cycle(false), order[(i + 1) % 4]);
            assert_eq!(s.cycle(true).cycle(false), s);
        }
        let mods: Vec<&Mod> = list().mods.iter().filter(|m| m.kind == Kind::Mod).collect();
        let mut rules = Rules::new();
        let before = counts(&mods, &rules);
        assert_eq!(before.iter().sum::<usize>(), mods.len());
        let m = mods.iter().find(|m| default_severity(m) == Severity::Neutral).unwrap();
        set(&mut rules, m, Severity::Neutral.cycle(false));
        let after = counts(&mods, &rules);
        assert_eq!((after[2], after[3]), (before[2] + 1, before[3] - 1));
        // Back to the default rating stores nothing.
        set(&mut rules, m, Severity::Good.cycle(true));
        assert!(rules.is_empty());
    }

    #[test]
    fn rates_waystone_mods() {
        let rules = Rules::new();
        let c = read(SAMPLE, &rules).unwrap();
        let sev: Vec<Severity> = c.lines.iter().map(|l| l.severity).collect();
        use Severity::*;
        assert_eq!(sev, [Danger, Danger, Warn, Warn, Good, Neutral, Neutral]);
        assert_eq!(c.lines.iter().map(|l| l.unrated).collect::<Vec<_>>(), [false, false, false, false, false, false, true]);
        assert_eq!((c.name.as_str(), c.tier, c.corrupted, c.props.len()), ("Haunted Ground", Some(15), true, 4));
        assert!(read("Item Class: Bows\nRarity: Rare\nX\nY\n", &rules).is_none());
    }
}

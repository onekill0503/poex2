//! Desecrated reveal helper: on the reveal screen (three unrevealed-mod options in caps), match
//! each OCR line to a mod template and show its tier, affix, lord, roll and an estimated chance
//! of being offered. Mod data is trimmed from RePoE-fork (see data/README).
use crate::theme::{self, ACCENT, FAINT, LINE, LINE_HI, MUTED, TEXT, WELL};
use crate::screen::{self, OcrLine};
use eframe::egui::{self, Align2, Color32, Id, Margin, Pos2, Rect, Sense, Stroke, pos2, vec2};
use poex2_parser::ModKind;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const OFFERED: usize = 3;

#[derive(Deserialize)]
pub struct ModRec {
    pub id: String,
    pub domain: String,
    pub affix: String,
    pub level: u32,
    pub group: String,
    pub tags: Vec<String>,
    pub text: String,
    pub ranges: Vec<[f64; 2]>,
    /// Spawn weights in game order: the first tag the item has decides.
    pub weights: Vec<(String, f64)>,
    pub lord: Option<String>,
    pub name: Option<String>,
}

impl ModRec {
    /// Spawn weight on an item with `tags`.
    pub fn weight(&self, tags: &[String]) -> f64 {
        self.weights.iter().find(|(t, _)| tags.contains(t)).map_or(0.0, |(_, w)| *w)
    }

    fn desecrated(&self) -> bool {
        self.domain == "desecrated"
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Base {
    pub class: String,
    pub tags: Vec<String>,
    /// Drop level.
    pub level: u32,
    /// Attribute requirements: str, dex, int.
    pub req: HashMap<String, u32>,
    pub props: Props,
    pub implicits: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Props {
    pub armour: Option<[u32; 2]>,
    pub evasion: Option<[u32; 2]>,
    pub energy_shield: Option<[u32; 2]>,
    pub physical: Option<[u32; 2]>,
    pub aps: Option<f64>,
    pub crit: Option<f64>,
    pub block: Option<u32>,
}

/// One template line: its match key and the ranges of its numbers, per mod that prints it.
type Lines = Vec<(String, Cands)>;
/// Mods printing one template line, with the ranges of that line's numbers.
type Cands = Vec<(usize, Vec<[f64; 2]>)>;

pub struct Db {
    pub mods: Vec<ModRec>,
    pub bases: HashMap<String, Base>,
    lines: Lines,
}

impl Db {
    pub fn new(mods: Vec<ModRec>, bases: HashMap<String, Base>) -> Self {
        let mut by_key: HashMap<String, Cands> = HashMap::new();
        // Only regular and desecrated mods appear on a reveal or item; the rest are craft-page data.
        for (i, m) in mods.iter().enumerate().filter(|(_, m)| matches!(m.domain.as_str(), "item" | "desecrated")) {
            let mut next = 0;
            for line in m.text.lines() {
                let n = line.matches('#').count();
                let ranges = m.ranges.get(next..next + n).unwrap_or_default().to_vec();
                next += n;
                by_key.entry(key(line).0).or_default().push((i, ranges));
            }
        }
        let mut lines: Lines = by_key.into_iter().collect();
        lines.sort_by(|a, b| a.0.cmp(&b.0));
        Self { mods, bases, lines }
    }

    pub fn load() -> Result<Self, String> {
        let mods = crate::data_file("mods.json", include_bytes!("../data/mods.json"));
        let bases = crate::data_file("bases.json", include_bytes!("../data/bases.json"));
        let mods = serde_json::from_slice(&mods).map_err(|e| format!("mods.json: {e}"))?;
        let bases = serde_json::from_slice(&bases).map_err(|e| format!("bases.json: {e}"))?;
        Ok(Self::new(mods, bases))
    }

    /// Groups of the mods whose template matches one of `lines` (unmatched lines are skipped).
    pub fn groups_of(&self, lines: &[&str]) -> Vec<String> {
        let mut groups: Vec<String> = Vec::new();
        for l in lines {
            let (k, nums) = key(l);
            if let Ok(at) = self.lines.binary_search_by(|(n, _)| n.as_str().cmp(&k)) {
                let cands = &self.lines[at].1;
                let (i, _) = pick(self, cands, &nums, None);
                if !groups.contains(&self.mods[i].group) {
                    groups.push(self.mods[i].group.clone());
                }
            }
        }
        groups
    }

    /// Tier within the mod's ladder (same domain, group and affix): 1 is the highest level.
    pub fn tier(&self, i: usize) -> u32 {
        let m = &self.mods[i];
        let mut above: Vec<u32> = self
            .mods
            .iter()
            .filter(|o| o.level > m.level && o.domain == m.domain && o.group == m.group && o.affix == m.affix)
            .map(|o| o.level)
            .collect();
        above.sort_unstable();
        above.dedup();
        above.len() as u32 + 1
    }
}

/// Loaded on first use.
pub fn db() -> Result<&'static Db, &'static str> {
    static DB: OnceLock<Result<Db, String>> = OnceLock::new();
    DB.get_or_init(Db::load).as_ref().map_err(|e| e.as_str())
}

/// Match key and numbers: "+10 TO DEXTERITY" -> ("# to dexterity", [10]). Case, signs and
/// punctuation are dropped and OCR's i/l/1 and rn/m confusions folded, as in the price check.
pub fn key(s: &str) -> (String, Vec<f64>) {
    let mut out = String::new();
    let mut nums = Vec::new();
    let mut cur = String::new();
    let mut flush = |cur: &mut String, out: &mut String| {
        if !cur.is_empty() {
            nums.push(cur.trim_end_matches('.').parse().unwrap_or(0.0));
            cur.clear();
            out.push('#');
        }
    };
    for c in s.chars() {
        if c.is_ascii_digit() || (c == '.' && !cur.is_empty()) {
            cur.push(c);
            continue;
        }
        flush(&mut cur, &mut out);
        for c in c.to_lowercase() {
            if c == '#' {
                out.push('#');
            } else if c.is_alphabetic() {
                out.push(if matches!(c, 'i' | '|') { 'l' } else { c });
            } else if c.is_whitespace() && !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    flush(&mut cur, &mut out);
    (out.trim_end().replace("rn", "m"), nums)
}

/// The item the reveal is for: the last item price-checked this session.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub base: String,
    pub ilvl: u32,
    /// Mod groups already on the item; a mod of the same group cannot be offered.
    pub groups: Vec<String>,
}

impl Item {
    /// Base type and item level of a copied item, when it has both.
    pub fn from_parsed(it: &poex2_parser::ParsedItem, db: Option<&Db>) -> Option<Self> {
        let base = it.base.as_ref().or(it.info.as_ref()).map(|i| i.name.to_string()).or_else(|| it.base_line.clone())?;
        let texts = it.mods.iter().filter(|m| matches!(m.kind, ModKind::Explicit | ModKind::Desecrated | ModKind::Fractured | ModKind::Crafted));
        let lines: Vec<&str> = texts.flat_map(|m| &m.stats).flat_map(|s| s.text.lines()).collect();
        Some(Self { base, ilvl: it.item_level?, groups: db.map_or_else(Vec::new, |db| db.groups_of(&lines)) })
    }
}

/// Lord and affix omens that narrow the pool.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Omens {
    pub lords: [bool; 3],
    pub prefix_only: bool,
    pub suffix_only: bool,
}

pub const LORDS: [&str; 3] = ["Kurgal", "Amanamu", "Ulaman"];

/// The omen a player buys to keep only one lord's mods.
pub fn lord_omen(lord: &str) -> Option<&'static str> {
    match lord {
        "Ulaman" => Some("Omen of the Sovereign"),
        "Amanamu" => Some("Omen of the Liege"),
        "Kurgal" => Some("Omen of the Blackblooded"),
        _ => None,
    }
}

/// Chance that `i` is among `k` options drawn without replacement, each draw weighted by
/// `w` among what is left. Exact; O(n^k).
pub fn offer_chance(w: &[f64], i: usize, k: usize) -> f64 {
    fn go(w: &[f64], gone: &mut [bool], total: f64, i: usize, k: usize) -> f64 {
        if k == 0 || total <= 0.0 {
            return 0.0;
        }
        let mut p = w[i] / total;
        for j in 0..w.len() {
            if j == i || gone[j] || w[j] <= 0.0 {
                continue;
            }
            gone[j] = true;
            p += w[j] / total * go(w, gone, total - w[j], i, k - 1);
            gone[j] = false;
        }
        p
    }
    if w[i] <= 0.0 {
        return 0.0;
    }
    go(w, &mut vec![false; w.len()], w.iter().filter(|x| **x > 0.0).sum(), i, k)
}

/// Desecrated mods that can be offered for `affix` on an item with `tags` at `ilvl` that has
/// none of `groups` yet, and their weights.
pub fn pool(db: &Db, affix: &str, tags: &[String], ilvl: u32, groups: &[String], omens: &Omens) -> Vec<(usize, f64)> {
    let any_lord = omens.lords.iter().any(|b| *b);
    if (omens.prefix_only && affix != "prefix") || (omens.suffix_only && affix != "suffix") {
        return Vec::new();
    }
    db.mods
        .iter()
        .enumerate()
        .filter(|(_, m)| m.desecrated() && m.affix == affix && m.level <= ilvl && !groups.contains(&m.group))
        .filter(|(_, m)| !any_lord || LORDS.iter().zip(omens.lords).any(|(l, on)| on && m.lord.as_deref() == Some(l)))
        .map(|(i, m)| (i, m.weight(tags)))
        .filter(|(_, w)| *w > 0.0)
        .collect()
}

/// Chance for one card, or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum Chance {
    Offered { p: f64, pool: usize },
    NoItem,
    UnknownBase,
    /// Not a desecrated mod: the pool here only has those.
    Regular,
    /// Not in the pool for this item, ilvl or omen.
    NotEligible,
}

pub fn chance(db: &Db, i: usize, item: Option<&Item>, omens: &Omens) -> Chance {
    let m = &db.mods[i];
    if !m.desecrated() {
        return Chance::Regular;
    }
    let Some(item) = item else { return Chance::NoItem };
    let Some(base) = db.bases.get(&item.base) else { return Chance::UnknownBase };
    let pool = pool(db, &m.affix, &base.tags, item.ilvl, &item.groups, omens);
    let Some(at) = pool.iter().position(|(j, _)| *j == i) else { return Chance::NotEligible };
    let w: Vec<f64> = pool.iter().map(|(_, w)| *w).collect();
    Chance::Offered { p: offer_chance(&w, at, OFFERED), pool: pool.len() }
}

pub struct Card {
    /// Capture pixels.
    pub rect: Rect,
    pub id: usize,
    pub tier: u32,
    /// First number on the line and its range.
    pub roll: Option<(f64, [f64; 2])>,
    pub chance: Chance,
}

/// The mod a template line names: one whose range holds the numbers, that can spawn on the
/// item, and from the desecrated pool, in that order of preference.
fn pick(db: &Db, cands: &[(usize, Vec<[f64; 2]>)], nums: &[f64], tags: Option<&[String]>) -> (usize, Option<(f64, [f64; 2])>) {
    let fits = |r: &[[f64; 2]]| r.len() == nums.len() && r.iter().zip(nums).all(|([a, b], v)| (a.min(*b)..=a.max(*b)).contains(v));
    let (i, r) = cands
        .iter()
        .max_by_key(|(i, r)| {
            let m = &db.mods[*i];
            (fits(r), tags.is_some_and(|t| m.weight(t) > 0.0), m.desecrated(), m.level)
        })
        .expect("template lines have at least one mod");
    (*i, nums.first().copied().zip(r.first().copied()))
}

/// Lines `a` and `b` are one wrapped mod: `b` right below `a`, overlapping horizontally.
fn wraps(a: Rect, b: Rect) -> bool {
    b.top() >= a.center().y && b.top() - a.bottom() < a.height() * 0.8 && a.x_range().intersects(b.x_range())
}

/// The cards for a reveal screen: at least two lines that read as mods, and no "Nx item" lines
/// (that is a price screen). None otherwise.
pub fn detect(db: &Db, lines: &[OcrLine], item: Option<&Item>, omens: &Omens) -> Option<Vec<Card>> {
    if lines.iter().any(|l| screen::parse_line(&l.text).1 != l.text.trim()) {
        return None;
    }
    let tags = item.and_then(|it| db.bases.get(&it.base)).map(|b| b.tags.as_slice());
    let mut sorted: Vec<&OcrLine> = lines.iter().collect();
    sorted.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
    let find = |text: &str| {
        let (k, nums) = key(text);
        screen::closest(&k, &db.lines).map(|c| (c, nums))
    };
    // Each template line read: its rect, the mods printing it, and its numbers.
    let mut hits: Vec<(Rect, Cands, Vec<f64>)> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let l = sorted[i];
        let joined = sorted.get(i + 1).filter(|n| wraps(l.rect, n.rect)).and_then(|n| Some((find(&format!("{} {}", l.text, n.text))?, l.rect.union(n.rect))));
        let (hit, rect, used) = match joined {
            Some((h, r)) => (Some(h), r, 2),
            None => (find(&l.text), l.rect, 1),
        };
        if let Some((cands, nums)) = hit {
            hits.push((rect, cands.clone(), nums));
        }
        i += used;
    }
    let mut cards = Vec::new();
    let mut j = 0;
    while j < hits.len() {
        let (mut rect, mut cands, mut nums) = hits[j].clone();
        let mut last = rect;
        j += 1;
        // A hybrid mod prints several lines: the stacked lines one mod prints together are one offer.
        while let Some((r, c, n)) = hits.get(j).filter(|h| wraps(last, h.0)) {
            let joint: Cands = cands.iter().filter_map(|(m, a)| c.iter().find(|(o, _)| o == m).map(|(_, b)| (*m, [a.as_slice(), b].concat()))).collect();
            if joint.is_empty() {
                break;
            }
            (cands, last, rect) = (joint, *r, rect.union(*r));
            nums.extend(n);
            j += 1;
        }
        let (id, roll) = pick(db, &cands, &nums, tags);
        cards.push(Card { rect, id, tier: db.tier(id), roll, chance: chance(db, id, item, omens) });
    }
    (cards.len() >= 2).then_some(cards)
}

pub struct Reveal {
    pub cards: Vec<Card>,
    pub item: Option<Item>,
    pub omens: Omens,
}

impl Reveal {
    fn recompute(&mut self, db: &Db) {
        for c in &mut self.cards {
            c.chance = chance(db, c.id, self.item.as_ref(), &self.omens);
        }
    }
}

pub(crate) fn lord_tint(lord: &str) -> Color32 {
    match lord {
        "Kurgal" => Color32::from_rgb(0x7F, 0xB8, 0x86),
        "Amanamu" => Color32::from_rgb(0xD0, 0x7A, 0x72),
        _ => Color32::from_rgb(0x8F, 0x9C, 0xE0),
    }
}

pub(crate) fn pretty_tag(t: &str) -> String {
    t.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn chip(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.14))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.35)))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| ui.label(theme::txt(text, 11.0, color)))
        .inner
}

/// Roll position inside its range, as the panel draws it.
fn roll_bar(ui: &mut egui::Ui, v: f64, [a, b]: [f64; 2]) {
    let (r, _) = ui.allocate_exact_size(vec2(34.0, 4.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 0.0, WELL);
    p.rect_stroke(r, 0.0, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    let f = if b > a { ((v - a) / (b - a)).clamp(0.0, 1.0) as f32 } else { 1.0 };
    p.rect_filled(Rect::from_min_size(r.min, vec2((r.width() * f).max(3.0), r.height())), 0.0, ACCENT.gamma_multiply(0.85));
}

fn card(ui: &mut egui::Ui, db: &Db, c: &Card) {
    let m = &db.mods[c.id];
    ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
    ui.horizontal(|ui| {
        ui.label(theme::disp(format!("T{}", c.tier), 14.0, ACCENT)).on_hover_text(format!("Tier within this mod's ladder; T1 is the highest.\n{}", m.id));
        ui.label(theme::txt(format!("iLvl {}", m.level), 11.5, MUTED));
        screen::sep(ui);
        ui.label(theme::txt(if m.affix == "prefix" { "Prefix" } else { "Suffix" }, 11.5, TEXT));
        match &m.lord {
            Some(l) => chip(ui, l, lord_tint(l)),
            None => chip(ui, "Regular", MUTED).on_hover_text("A regular item mod, not a lord's"),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(t) = m.tags.iter().find(|t| !matches!(t.as_str(), "defences" | "damage")) {
                ui.add(egui::Label::new(theme::txt(pretty_tag(t), 11.0, FAINT)).truncate()).on_hover_text(m.tags.iter().map(|t| pretty_tag(t)).collect::<Vec<_>>().join(", "));
            }
        });
    });
    ui.add(egui::Label::new(theme::txt(mod_text(m, c.roll.map(|(v, _)| v)), 12.5, theme::GOLD_LIGHT)).wrap());
    ui.horizontal(|ui| {
        if let Some((v, [a, b])) = c.roll {
            ui.label(theme::bold(theme::num(v), 12.0, TEXT));
            roll_bar(ui, v, [a, b]);
            let range = if a == b { theme::num(a) } else { format!("{}\u{2013}{}", theme::num(a), theme::num(b)) };
            ui.label(theme::txt(range, 11.0, FAINT)).on_hover_text("Roll range of this tier");
        }
        let (text, color, tip) = match &c.chance {
            Chance::Offered { p, pool } => (
                format!("\u{2248} {}% to be offered", theme::num(p * 100.0)),
                ACCENT,
                format!("Estimate: one of {pool} eligible desecrated {}es for this item, {OFFERED} offered. The exact draw rules aren't published.", m.affix),
            ),
            Chance::NoItem => ("chance: price-check first".into(), FAINT, "The chance depends on the item's base and item level.".into()),
            Chance::UnknownBase => ("chance: unknown base".into(), FAINT, "This base is not in the mod data.".into()),
            Chance::Regular => ("not in the reveal pool".into(), FAINT, "Chances cover the desecrated pool; this is a regular mod.".into()),
            Chance::NotEligible => ("not expected here".into(), FAINT, "Its level, the base's tags or the selected omens rule it out.".into()),
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(theme::txt(text, 11.5, color)).on_hover_text(tip);
        });
    });
}

/// The mod's line(s) with each `#` filled: the first by the read roll when known, the rest by
/// their tier range.
fn mod_text(m: &ModRec, roll: Option<f64>) -> String {
    let mut out = String::new();
    let mut i = 0;
    for ch in m.text.chars() {
        if ch != '#' {
            out.push(ch);
            continue;
        }
        match (i, roll, m.ranges.get(i)) {
            (0, Some(v), _) => out.push_str(&theme::num(v)),
            (_, _, Some([a, b])) if a == b => out.push_str(&theme::num(*a)),
            (_, _, Some([a, b])) => out.push_str(&format!("({}\u{2013}{})", theme::num(*a), theme::num(*b))),
            _ => out.push('#'),
        }
        i += 1;
    }
    out
}

const CARD_W: f32 = 250.0;

/// One column for all cards: right of the widest line, or left of them when the right side has
/// no room.
pub fn column(lines: &[Rect], screen: Rect) -> (f32, Align2) {
    let right = lines.iter().map(|r| r.right()).fold(f32::MIN, f32::max) + 16.0;
    let left = lines.iter().map(|r| r.left()).fold(f32::MAX, f32::min) - 16.0;
    let need = CARD_W + 22.0;
    if right + need <= screen.right() || screen.right() - right >= left - screen.left() {
        (right, Align2::LEFT_CENTER)
    } else {
        (left, Align2::RIGHT_CENTER)
    }
}

/// Cards beside the matched lines (one column, right of the widest line) and the status pill
/// with omen toggles. Returns the pill's rect: clicks there don't close the overlay.
pub fn draw(ctx: &egui::Context, r: &mut Reveal, screen: Rect, origin: Pos2, scale: f32) -> Vec<Rect> {
    let Ok(db) = db() else { return Vec::new() };
    let mut hot = Vec::new();
    let rects: Vec<Rect> = r.cards.iter().map(|c| screen::to_points(c.rect, origin, scale)).collect();
    let (x, pivot) = column(&rects, screen);
    // Cards hang from their line's top and stack below the last one, whatever its height.
    let pivot = Align2([pivot.x(), egui::Align::Min]);
    let mut floor = f32::MIN;
    for (i, (c, rect)) in r.cards.iter().zip(&rects).enumerate() {
        let y = (rect.top() - 8.0).max(floor + 6.0);
        let shown = egui::Area::new(Id::unique(("reveal_card", i)))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos2(x, y))
            .pivot(pivot)
            .constrain_to(screen)
            .fade_in(false)
            .show(ctx, |ui| {
                let shadow = ui.painter().add(egui::Shape::Noop);
                let r = theme::plated(ui, Margin { left: 12, right: 12, top: 8, bottom: 9 }, |ui| {
                    ui.set_width(CARD_W);
                    card(ui, db, c)
                });
                ui.painter().set(shadow, egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(r.response.rect, 2));
            });
        floor = shown.response.rect.bottom();
        hot.push(shown.response.rect);
    }
    let mut omens = r.omens;
    let pill = egui::Area::new(Id::unique("reveal_status"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.center_top() + vec2(0.0, 10.0))
        .pivot(Align2::CENTER_TOP)
        .constrain_to(screen)
        .fade_in(false)
        .show(ctx, |ui| {
            screen::banner(ui, "Desecrated reveal", |ui| {
                match &r.item {
                    Some(it) => ui.label(theme::txt(format!("{} \u{b7} iLvl {}", it.base, it.ilvl), 12.5, MUTED)),
                    None => ui.label(theme::txt("Price-check the item first to see chances", 12.5, theme::AMBER)),
                };
                screen::sep(ui);
                ui.label(theme::txt("Omens", 12.5, FAINT)).on_hover_text("Omens that narrow the pool; chances update");
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, l) in LORDS.iter().enumerate() {
                    let omen = lord_omen(l).unwrap_or(l);
                    toggle(ui, omen.trim_start_matches("Omen of the "), &mut omens.lords[i], lord_tint(l), &format!("{omen}: only {l} mods"));
                }
                let before = (omens.prefix_only, omens.suffix_only);
                toggle(ui, "Sinistral", &mut omens.prefix_only, TEXT, "Omen of Sinistral Necromancy: only prefixes");
                toggle(ui, "Dextral", &mut omens.suffix_only, TEXT, "Omen of Dextral Necromancy: only suffixes");
                if omens.prefix_only && omens.suffix_only {
                    if before.0 { omens.prefix_only = false } else { omens.suffix_only = false }
                }
                ui.spacing_mut().item_spacing.x = 8.0;
                screen::sep(ui);
                ui.label(theme::txt("Esc to close", 12.5, MUTED));
            });
        });
    if omens != r.omens {
        r.omens = omens;
        r.recompute(db);
    }
    hot.push(pill.response.rect);
    hot
}

fn toggle(ui: &mut egui::Ui, label: &str, on: &mut bool, color: Color32, tip: &str) {
    let (fill, stroke, fg) = if *on { (color.gamma_multiply(0.2), color.gamma_multiply(0.6), color) } else { (Color32::TRANSPARENT, LINE_HI, MUTED) };
    let b = egui::Button::new(theme::txt(label, 11.5, fg)).fill(fill).stroke(Stroke::new(1.0, stroke)).corner_radius(2).min_size(vec2(0.0, 22.0));
    if ui.add(b).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *on = !*on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn rec(id: &str, domain: &str, affix: &str, level: u32, group: &str, text: &str, ranges: &[[f64; 2]], weights: &[(&str, f64)], lord: Option<&str>) -> ModRec {
        ModRec {
            id: id.into(),
            domain: domain.into(),
            affix: affix.into(),
            level,
            group: group.into(),
            tags: vec!["attribute".into()],
            text: text.into(),
            ranges: ranges.to_vec(),
            weights: weights.iter().map(|(t, w)| (t.to_string(), *w)).collect(),
            lord: lord.map(String::from),
            name: None,
        }
    }

    fn tiny() -> Db {
        let ring = [("ring", 1.0), ("default", 0.0)];
        let mods = vec![
            rec("A", "desecrated", "suffix", 65, "A", "+# to Dexterity and Intelligence", &[[9.0, 15.0]], &ring, Some("Kurgal")),
            rec("B", "desecrated", "suffix", 40, "B", "#% increased Spirit Reservation Efficiency of Skills", &[[4.0, 8.0]], &ring, Some("Amanamu")),
            rec("C", "desecrated", "suffix", 1, "C", "+#% to Cold Resistance", &[[5.0, 10.0]], &[("ring", 2.0), ("default", 0.0)], Some("Ulaman")),
            rec("D", "desecrated", "suffix", 80, "D", "+# to Spirit", &[[20.0, 30.0]], &ring, None),
            rec("E", "desecrated", "prefix", 1, "E", "+# to maximum Life", &[[10.0, 20.0]], &ring, None),
            rec("F", "desecrated", "suffix", 1, "F", "#% increased Rarity", &[[5.0, 10.0]], &[("amulet", 1.0), ("default", 0.0)], None),
            rec("H", "desecrated", "prefix", 1, "H", "#% increased Armour\n#% increased Attack Damage", &[[5.0, 10.0], [4.0, 8.0]], &ring, None),
            rec("H1", "item", "prefix", 1, "Arm", "#% increased Armour", &[[5.0, 10.0]], &[], None),
            rec("R1", "item", "suffix", 1, "Rech", "#% increased Energy Shield Recharge Rate", &[[5.0, 8.0]], &[], None),
            rec("R5", "item", "suffix", 66, "Rech", "#% increased Energy Shield Recharge Rate", &[[20.0, 23.0]], &[], None),
            rec("R6", "item", "suffix", 81, "Rech", "#% increased Energy Shield Recharge Rate", &[[24.0, 27.0]], &[], None),
        ];
        let bases = HashMap::from([("Ruby Ring".to_string(), Base { tags: vec!["ring".into(), "default".into()], ..Default::default() })]);
        Db::new(mods, bases)
    }

    fn line(t: &str, y: f32) -> OcrLine {
        OcrLine { text: t.into(), rect: Rect::from_min_size(pos2(300.0, y), vec2(600.0, 36.0)) }
    }

    #[test]
    fn cards_show_the_mod_text() {
        let m = rec("H", "desecrated", "prefix", 1, "H", "#% increased Armour\n#% increased Attack Damage", &[[5.0, 10.0], [4.0, 4.0]], &[], None);
        assert_eq!(mod_text(&m, Some(7.0)), "7% increased Armour\n4% increased Attack Damage");
        let m = rec("A", "desecrated", "suffix", 1, "A", "+# to Spirit", &[[20.0, 30.0]], &[], None);
        assert_eq!(mod_text(&m, None), "+(20\u{2013}30) to Spirit");
    }

    #[test]
    fn keys() {
        assert_eq!(key("+10 TO DEXTERITY AND INTELLIGENCE"), (key("+# to Dexterity and Intelligence").0, vec![10.0]));
        assert_eq!(key("12.5% increased"), ("# lncreased".into(), vec![12.5]));
    }

    #[test]
    fn reveal_lines() {
        let db = tiny();
        let item = Item { base: "Ruby Ring".into(), ilvl: 70, groups: vec![] };
        let lines = [
            line("+10 TO DEXTERITY AND INTELLIGENCE", 80.0),
            line("20% INCREASED ENERGY SHIELD RECHARGE RATE", 230.0),
            // Wrapped over two lines, with an OCR slip.
            line("6% INCREASED SPIRIT RESERVATION EFFICIENCY", 383.0),
            line("OF SKlLLS", 421.0),
            line("CONFIRM", 512.0),
        ];
        let cards = detect(&db, &lines, Some(&item), &Omens::default()).unwrap();
        let ids: Vec<&str> = cards.iter().map(|c| db.mods[c.id].id.as_str()).collect();
        assert_eq!(ids, ["A", "R5", "B"]);
        // A hybrid's two lines are one offer, even though each line alone names another mod.
        let hybrid = [
            line("8% INCREASED ARMOUR", 80.0),
            line("6% INCREASED ATTACK DAMAGE", 118.0),
            line("+10 TO DEXTERITY AND INTELLIGENCE", 230.0),
            line("+15 TO MAXIMUM LIFE", 383.0),
        ];
        let hc = detect(&db, &hybrid, Some(&item), &Omens::default()).unwrap();
        let hids: Vec<&str> = hc.iter().map(|c| db.mods[c.id].id.as_str()).collect();
        assert_eq!(hids, ["H", "A", "E"]);
        assert_eq!(hc[0].rect.bottom(), 154.0);
        assert_eq!(cards[0].roll, Some((10.0, [9.0, 15.0])));
        assert_eq!(cards[2].rect.bottom(), 457.0);
        assert!(detect(&db, &[line("1x Rune of Vitality", 0.0), lines[0].clone(), lines[1].clone()], None, &Omens::default()).is_none());
        assert!(detect(&db, &lines[..1], None, &Omens::default()).is_none());
    }

    #[test]
    fn card_column() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        let lines = [Rect::from_min_max(pos2(300.0, 50.0), pos2(600.0, 70.0)), Rect::from_min_max(pos2(250.0, 90.0), pos2(650.0, 110.0))];
        assert_eq!(column(&lines, screen), (666.0, Align2::LEFT_CENTER));
        let wide = [Rect::from_min_max(pos2(400.0, 50.0), pos2(900.0, 70.0))];
        assert_eq!(column(&wide, screen), (384.0, Align2::RIGHT_CENTER));
    }

    #[test]
    fn tiers() {
        let db = tiny();
        let t = |id: &str| db.tier(db.mods.iter().position(|m| m.id == id).unwrap());
        assert_eq!((t("R6"), t("R5"), t("R1")), (1, 2, 3));
        assert_eq!(t("A"), 1);
    }

    #[test]
    fn chances() {
        // Equal weights: k / n.
        assert!((offer_chance(&[1.0; 6], 2, 3) - 0.5).abs() < 1e-12);
        // Fewer options than draws: always offered.
        assert!((offer_chance(&[1.0, 5.0], 0, 3) - 1.0).abs() < 1e-12);
        // Weighted, one draw: share of the weight. Two draws by hand:
        // 1/4 first, or 1/4 * 1/3 after the other 1, or 2/4 * 1/2 after the 2 = 7/12.
        assert!((offer_chance(&[1.0, 3.0], 0, 1) - 0.25).abs() < 1e-12);
        assert!((offer_chance(&[1.0, 1.0, 2.0], 0, 2) - 7.0 / 12.0).abs() < 1e-12);
        assert_eq!(offer_chance(&[0.0, 1.0], 0, 3), 0.0);

        let db = tiny();
        let ring = Item { base: "Ruby Ring".into(), ilvl: 70, groups: vec![] };
        let idx = |id: &str| db.mods.iter().position(|m| m.id == id).unwrap();
        // Ring suffixes at ilvl 70: A, B, C (weight 2); D needs 80, F is amulet only.
        let p = pool(&db, "suffix", &db.bases["Ruby Ring"].tags, 70, &[], &Omens::default());
        assert_eq!(p.iter().map(|(i, _)| db.mods[*i].id.as_str()).collect::<Vec<_>>(), ["A", "B", "C"]);
        assert_eq!(chance(&db, idx("A"), Some(&ring), &Omens::default()), Chance::Offered { p: 1.0, pool: 3 });
        assert_eq!(chance(&db, idx("D"), Some(&ring), &Omens::default()), Chance::NotEligible);
        assert_eq!(chance(&db, idx("R5"), Some(&ring), &Omens::default()), Chance::Regular);
        assert_eq!(chance(&db, idx("A"), None, &Omens::default()), Chance::NoItem);
        let kurgal = Omens { lords: [true, false, false], ..Default::default() };
        assert_eq!(chance(&db, idx("B"), Some(&ring), &kurgal), Chance::NotEligible);
        let prefixes = Omens { prefix_only: true, ..Default::default() };
        assert_eq!(chance(&db, idx("A"), Some(&ring), &prefixes), Chance::NotEligible);
        // A mod whose group is already on the item leaves the pool.
        let with_a = Item { groups: vec![db.mods[idx("A")].group.clone()], ..ring.clone() };
        assert_eq!(chance(&db, idx("A"), Some(&with_a), &Omens::default()), Chance::NotEligible);
        assert_eq!(chance(&db, idx("B"), Some(&with_a), &Omens::default()), Chance::Offered { p: 1.0, pool: 2 });
        assert_eq!(db.groups_of(&["+12 to Dexterity and Intelligence", "nonsense"]), vec![db.mods[idx("A")].group.clone()]);
        let high = Item { ilvl: 85, ..ring.clone() };
        let Chance::Offered { p, pool } = chance(&db, idx("D"), Some(&high), &Omens::default()) else { panic!() };
        // A, B, D weight 1 and C weight 2 (total 5), three drawn.
        assert_eq!(pool, 4);
        assert!((p - offer_chance(&[1.0, 1.0, 2.0, 1.0], 3, 3)).abs() < 1e-12 && p > 0.6 && p < 0.75);
    }

    #[test]
    fn shipped_data() {
        let db = Db::load().unwrap();
        assert!(db.mods.len() > 1000 && db.bases.len() > 500);
        assert!(db.mods.iter().all(|m| match m.domain.as_str() {
            "desecrated" | "item" | "essence" | "bloodmark" => matches!(m.affix.as_str(), "prefix" | "suffix"),
            "corrupted" => m.affix == "corrupted",
            _ => false,
        }));
        assert!(db.mods.iter().all(|m| m.text.matches('#').count() == m.ranges.len() && !m.text.contains('[')));
        let m = db.mods.iter().find(|m| m.id == "AbyssModArmourJewelleryKurgalSuffixDexterityAndIntelligence").unwrap();
        assert_eq!((m.text.as_str(), m.ranges.as_slice(), m.lord.as_deref(), m.level), ("+# to Dexterity and Intelligence", &[[9.0, 15.0]][..], Some("Kurgal"), 65));
        assert!(db.bases["Arcane Raiment"].tags.contains(&"int_armour".to_string()));
        // The reference reveal screen, against the real data, on an ES body armour.
        let item = Item { base: "Arcane Raiment".into(), ilvl: 70, groups: vec![] };
        let lines = [
            line("+10 TO DEXTERITY AND INTELLIGENCE", 80.0),
            line("20% INCREASED ENERGY SHIELD RECHARGE RATE", 230.0),
            line("10% INCREASED SPIRIT RESERVATION EFFICIENCY OF SKILLS", 383.0),
        ];
        let cards = detect(&db, &lines, Some(&item), &Omens::default()).unwrap();
        let got: Vec<(&str, u32)> = cards.iter().map(|c| (db.mods[c.id].id.as_str(), c.tier)).collect();
        assert_eq!(got, [
            ("AbyssModArmourJewelleryKurgalSuffixDexterityAndIntelligence", 1),
            ("EnergyShieldRechargeRate5______", 2),
            ("AbyssModBodyArmourAmanamuSuffixSpiritReservationEfficiency", 1),
        ]);
        assert!(matches!(cards[0].chance, Chance::Offered { .. }));
    }
}

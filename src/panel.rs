//! Price-check panel UI. Takes a parsed item plus price / listing state; knows nothing about
//! where either comes from.
use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, RichText, Stroke, TextStyle, vec2};
use poex2_parser::{Data, ModKind, ParsedItem, Rarity};
use poex2_types::{PriceEntry, PriceSnapshot};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const ABOUT: &str =
    "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";
const STALE_SECS: u64 = 3 * 3600;

pub const BG: Color32 = Color32::from_rgb(0x11, 0x13, 0x18);
pub const CARD: Color32 = Color32::from_rgb(0x1A, 0x1D, 0x24);
pub const CARD_HI: Color32 = Color32::from_rgb(0x23, 0x27, 0x30);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x2E, 0x37);
pub const ACCENT: Color32 = Color32::from_rgb(0xE0, 0xB3, 0x54);
pub const MUTED: Color32 = Color32::from_rgb(0x8A, 0x90, 0x9C);
pub const TEXT: Color32 = Color32::from_rgb(0xE4, 0xE6, 0xEB);
const GREEN: Color32 = Color32::from_rgb(0x5C, 0xCB, 0x7F);
const RED: Color32 = Color32::from_rgb(0xF0, 0x6A, 0x6A);
const AMBER: Color32 = Color32::from_rgb(0xF0, 0xA0, 0x3C);

const ICON_BYTES: [(&str, &[u8]); 3] = [
    ("Exalted Orb", include_bytes!("../assets/currency/exalted.png")),
    ("Divine Orb", include_bytes!("../assets/currency/divine.png")),
    ("Chaos Orb", include_bytes!("../assets/currency/chaos.png")),
];
static ICONS: OnceLock<Vec<(&'static str, egui::TextureHandle)>> = OnceLock::new();

fn load_icons(ctx: &egui::Context) -> Vec<(&'static str, egui::TextureHandle)> {
    ICON_BYTES
        .iter()
        .filter_map(|(name, bytes)| {
            let mut r = png::Decoder::new(std::io::Cursor::new(*bytes)).read_info().ok()?;
            let mut buf = vec![0; r.output_buffer_size()?];
            let info = r.next_frame(&mut buf).ok()?;
            if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
                return None;
            }
            let img = egui::ColorImage::from_rgba_unmultiplied([info.width as usize, info.height as usize], &buf[..info.buffer_size()]);
            Some((*name, ctx.load_texture(*name, img, egui::TextureOptions::LINEAR)))
        })
        .collect()
}

/// Canonical (full name, short label) for a currency name or trade id.
fn currency(name: &str) -> (&str, &str) {
    match name.to_lowercase().trim_end_matches(" orb") {
        "exalted" | "ex" => ("Exalted Orb", "ex"),
        "divine" | "div" => ("Divine Orb", "div"),
        "chaos" => ("Chaos Orb", "chaos"),
        _ => (name, name),
    }
}

fn icon_tex(full: &str) -> Option<&'static egui::TextureHandle> {
    ICONS.get()?.iter().find(|(n, _)| *n == full).map(|(_, t)| t)
}

/// `number` followed by the currency icon (text label when there is no icon). Icon is square, `px` high.
fn amount(ui: &mut egui::Ui, value: RichText, cur: &str, px: f32, text_size: f32, color: Color32) {
    let (full, short) = currency(cur);
    let tex = icon_tex(full);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(value);
        match tex {
            Some(t) => {
                ui.add(egui::Image::new(egui::load::SizedTexture::new(t.id(), vec2(px, px)))).on_hover_text(full);
            }
            None => {
                ui.label(RichText::new(short).size(text_size).color(color));
            }
        }
    });
}

/// Dark theme and type scale; call once at startup.
pub fn apply_theme(ctx: &egui::Context) {
    ICONS.get_or_init(|| load_icons(ctx));
    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    let r = CornerRadius::same(6);
    v.panel_fill = BG;
    v.window_fill = BG;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    for (s, fill) in [(&mut w.inactive, CARD_HI), (&mut w.hovered, Color32::from_rgb(0x2C, 0x31, 0x3B)), (&mut w.active, Color32::from_rgb(0x36, 0x3C, 0x48))] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::new(1.0, BORDER);
        s.fg_stroke = Stroke::new(1.0, TEXT);
        s.corner_radius = r;
    }
    w.noninteractive.corner_radius = r;
    w.open.corner_radius = r;
    w.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.window_margin = Margin::same(12);
        s.spacing.scroll.floating = true;
        for (t, size) in [
            (TextStyle::Heading, 17.0),
            (TextStyle::Body, 13.5),
            (TextStyle::Button, 13.5),
            (TextStyle::Small, 11.0),
            (TextStyle::Monospace, 12.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&t) {
                f.size = size;
            }
        }
    });
}

pub struct Listing {
    pub amount: f64,
    pub currency: String,
    pub account: String,
    pub listed_secs_ago: u64,
    pub item_level: u32,
    /// Price converted to exalted, for summaries and sorting.
    pub value_exalted: f64,
}

pub enum Search {
    Idle,
    Searching,
    Done { total: u32, rows: Vec<Listing> },
    RateLimited(u32),
    Failed(String),
}

#[derive(PartialEq, Clone, Copy)]
pub enum Tri {
    Any,
    Yes,
    No,
}

/// Which trade stat kind(s) a filter row searches. `Any` means the explicit id or the row's own kind.
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum MatchAs {
    Kind(ModKind),
    Any,
}

pub struct StatFilter {
    pub enabled: bool,
    pub text: String,
    pub kind: ModKind,
    /// How the trade query should match this mod; one of `options`.
    pub match_as: MatchAs,
    pub options: Vec<MatchAs>,
    /// Tier and roll ranges, shown on hover.
    pub info: String,
    pub min: String,
    pub max: String,
    has_roll: bool,
    show_max: bool,
    /// The roll can vary between copies (always true for rares; for uniques see `PanelState::new`).
    pub scalable: bool,
    /// Muted caption under the row, e.g. "range 26–39 · 92% roll".
    caption: String,
}

pub struct PanelState {
    pub raw: String,
    pub item: Result<ParsedItem, String>,
    pub filters: Vec<StatFilter>,
    ilvl_on: bool,
    ilvl_min: String,
    pub corrupted: Tri,
    pub search: Search,
}

fn fmt(v: f64, dp: bool) -> String {
    if dp { format!("{v:.1}") } else { format!("{}", v.round()) }
}

impl PanelState {
    pub fn from_text(raw: String, data: &Data) -> Self {
        let item = poex2_parser::parse(&raw, data).map_err(|e| e.to_string());
        Self::new(raw, item, Some(data))
    }

    pub fn error(raw: String, msg: String) -> Self {
        Self::new(raw, Err(msg), None)
    }

    fn new(raw: String, item: Result<ParsedItem, String>, data: Option<&Data>) -> Self {
        let mut filters = Vec::new();
        let mut ilvl_min = String::new();
        if let Ok(it) = &item {
            ilvl_min = it.item_level.map(|l| l.to_string()).unwrap_or_default();
            for m in &it.mods {
                for s in &m.stats {
                    let unique = it.rarity == Rarity::Unique;
                    let scalable = match &s.roll {
                        Some(r) if unique => !r.unscalable && r.option.is_none() && (!it.advanced || r.min != r.max),
                        Some(_) => true,
                        None => false,
                    };
                    let mut caption = String::new();
                    let (min, has_roll) = match &s.roll {
                        // Uniques: the roll itself is the point.
                        Some(r) if unique => {
                            if scalable && r.min != r.max {
                                let q = ((r.value - r.min) / (r.max - r.min)).clamp(0.0, 1.0) * 100.0;
                                caption = format!("range {} \u{b7} {q:.0}% roll", roll_ranges(&s.text));
                            }
                            (if scalable { fmt(r.value, r.dp) } else { String::new() }, scalable)
                        }
                        // Default min is 90% of the roll (110% for negative values).
                        Some(r) => (fmt(r.value * if r.value >= 0.0 { 0.9 } else { 1.1 }, r.dp), true),
                        None => (String::new(), false),
                    };
                    let mut options = vec![MatchAs::Kind(m.kind)];
                    let explicit = data.is_some_and(|d| !d.stat(s.stat).trade_ids(ModKind::Explicit).is_empty());
                    if m.kind != ModKind::Explicit && explicit {
                        options.push(MatchAs::Kind(ModKind::Explicit));
                        if matches!(m.kind, ModKind::Fractured | ModKind::Desecrated | ModKind::Crafted) {
                            options.push(MatchAs::Any);
                        }
                    }
                    let mut info = Vec::new();
                    if let Some(t) = m.tier {
                        info.push(format!("T{t}"));
                    }
                    let ranges = roll_ranges(&s.text);
                    if !ranges.is_empty() {
                        info.push(format!("range {ranges}"));
                    }
                    filters.push(StatFilter {
                        enabled: m.kind.is_explicit_like() && (it.rarity != Rarity::Unique || scalable),
                        scalable,
                        caption,
                        text: strip_ranges(&s.text.replace('\n', " / ")),
                        kind: m.kind,
                        match_as: MatchAs::Kind(m.kind),
                        options,
                        info: info.join(" \u{b7} "),
                        min,
                        max: String::new(),
                        has_roll,
                        show_max: false,
                    });
                }
            }
        }
        Self {
            raw,
            item,
            filters,
            ilvl_on: false,
            ilvl_min,
            corrupted: Tri::Any,
            search: Search::Idle,
        }
    }
}

/// Removes `(26-39)` style roll ranges from a stat line.
fn strip_ranges(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('(') {
        out.push_str(&rest[..i]);
        match rest[i..].find(')') {
            Some(j) if is_range(&rest[i + 1..i + j]) => rest = &rest[i + j + 1..],
            _ => {
                out.push('(');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn is_range(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-') && s.chars().any(|c| c.is_ascii_digit())
}

/// The `26-39` groups of a stat line, joined as `26\u{2013}39 / 44\u{2013}66`.
fn roll_ranges(text: &str) -> String {
    let mut v = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find('(') {
        let Some(j) = rest[i..].find(')') else { break };
        let inner = &rest[i + 1..i + j];
        if is_range(inner) {
            v.push(inner.replacen('-', "\u{2013}", 1));
        }
        rest = &rest[i + j + 1..];
    }
    v.join(" / ")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn rarity_color(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_gray(215),
        Rarity::Magic => Color32::from_rgb(136, 150, 255),
        Rarity::Rare => Color32::from_rgb(255, 240, 130),
        Rarity::Unique => Color32::from_rgb(222, 138, 66),
        Rarity::Currency => Color32::from_rgb(200, 186, 150),
        Rarity::Gem => Color32::from_rgb(40, 190, 182),
    }
}

fn kind_tag(k: ModKind) -> Option<(&'static str, Color32)> {
    Some(match k {
        ModKind::Explicit => return None,
        ModKind::Implicit => ("implicit", Color32::from_rgb(120, 170, 230)),
        ModKind::Enchant => ("enchant", Color32::from_rgb(190, 130, 240)),
        ModKind::Rune | ModKind::AddedRune => ("rune", Color32::from_rgb(230, 170, 90)),
        ModKind::Crafted => ("crafted", Color32::from_rgb(180, 180, 255)),
        ModKind::Fractured => ("fractured", Color32::from_rgb(210, 180, 120)),
        ModKind::Desecrated => ("desecrated", Color32::from_rgb(90, 200, 120)),
        ModKind::Veiled => ("veiled", Color32::from_rgb(90, 200, 120)),
        ModKind::Scourge => ("scourge", Color32::from_rgb(240, 110, 110)),
        ModKind::Sanctum => ("sanctum", Color32::from_rgb(240, 110, 110)),
        ModKind::Skill => ("skill", Color32::from_rgb(120, 200, 200)),
    })
}

pub fn find_price<'a>(snap: &'a PriceSnapshot, item: &ParsedItem) -> Option<&'a PriceEntry> {
    snap.entries.iter().find(|e| e.name == item.name)
}

fn ago(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

fn num(v: f64) -> String {
    let s = if v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(10)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.55)))
        .corner_radius(9)
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(color));
        });
}

fn notice(ui: &mut egui::Ui, color: Color32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn header(ui: &mut egui::Ui, it: &ParsedItem) {
    let color = rarity_color(it.rarity);
    let r = card(ui, |ui| {
        ui.add_space(0.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new(&it.name).size(17.0).strong().color(color));
                if let Some(b) = &it.base_line {
                    ui.label(RichText::new(b).color(MUTED));
                }
                let has_badge = it.item_level.is_some() || it.corrupted || it.unidentified || it.mirrored;
                if has_badge {
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        if let Some(l) = it.item_level {
                            pill(ui, &format!("iLvl {l}"), MUTED);
                        }
                        if it.corrupted {
                            pill(ui, "Corrupted", RED);
                        }
                        if it.unidentified {
                            pill(ui, "Unidentified", AMBER);
                        }
                        if it.mirrored {
                            pill(ui, "Mirrored", Color32::from_rgb(120, 200, 230));
                        }
                    });
                }
            });
        });
    });
    let rc = r.response.rect;
    let bar = egui::Rect::from_min_max(rc.left_top() + vec2(0.0, 10.0), egui::pos2(rc.left() + 4.0, rc.bottom() - 10.0));
    ui.painter().rect_filled(bar, 2, color);
}

fn trend(ui: &mut egui::Ui, spark: &[Option<f64>]) {
    let days: Vec<f64> = spark.iter().map(|v| v.unwrap_or(0.0)).collect();
    if days.is_empty() {
        return;
    }
    let total: f64 = days.iter().sum();
    let up = total >= 0.0;
    let color = if up { GREEN } else { RED };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new("7 days").size(11.0).color(MUTED));
        let (rect, _) = ui.allocate_exact_size(vec2(days.len() as f32 * 8.0, 22.0), egui::Sense::hover());
        let max = days.iter().fold(0.1_f64, |m, v| m.max(v.abs()));
        let mid = rect.center().y;
        for (i, v) in days.iter().enumerate() {
            let h = ((v.abs() / max) as f32 * 10.0).max(1.5);
            let x = rect.left() + i as f32 * 8.0;
            let (top, bot) = if *v >= 0.0 { (mid - h, mid) } else { (mid, mid + h) };
            let c = if *v >= 0.0 { GREEN } else { RED };
            ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(x, top), egui::pos2(x + 5.0, bot)), 1, c);
        }
        ui.label(RichText::new(format!("{} {total:+.1}%", if up { "up" } else { "down" })).strong().color(color));
    });
}

fn empty_state(ui: &mut egui::Ui, title: &str, sub: &str) {
    card(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new(title).size(15.0).strong().color(TEXT));
            ui.label(RichText::new(sub).color(MUTED));
            ui.add_space(6.0);
        });
    });
}

fn price_card(ui: &mut egui::Ui, it: &ParsedItem, snap: Option<&PriceSnapshot>) {
    let Some(snap) = snap else {
        return empty_state(ui, "Prices not loaded", "Price data will appear here once it has been fetched.");
    };
    let Some(e) = find_price(snap, it) else {
        return empty_state(ui, "No price found", &format!("{} has no listing in {}.", it.name, snap.source));
    };
    let ex_rate = snap.divine_in_exalted;
    let exalted = e.value_exalted.or(ex_rate.map(|r| e.value_divine * r));
    let stack = it.stack_size.filter(|s| s.value > 1);
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(RichText::new("WORTH").size(11.0).strong().color(MUTED));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            match exalted {
                Some(x) => {
                    amount(ui, RichText::new(num(x)).size(28.0).strong().color(ACCENT), "ex", 30.0, 20.0, ACCENT);
                    ui.label(RichText::new("=").size(15.0).color(MUTED));
                    amount(ui, RichText::new(num(e.value_divine)).size(15.0).color(MUTED), "div", 20.0, 15.0, MUTED);
                }
                None => {
                    amount(ui, RichText::new(num(e.value_divine)).size(28.0).strong().color(ACCENT), "div", 30.0, 20.0, ACCENT);
                }
            }
        });
        if let Some(s) = stack {
            let n = s.value as f64;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(format!("Stack of {}:", s.value)).size(14.0).color(MUTED));
                amount(ui, RichText::new(num(e.value_divine * n)).size(14.0).strong().color(TEXT), "div", 18.0, 14.0, TEXT);
                if let Some(x) = exalted {
                    ui.label(RichText::new("\u{b7}").color(MUTED));
                    amount(ui, RichText::new(num(x * n)).size(14.0).strong().color(TEXT), "ex", 18.0, 14.0, TEXT);
                }
            });
        }
        ui.add_space(2.0);
        trend(ui, &e.sparkline);
        let mut meta = Vec::new();
        if let Some(v) = e.volume {
            meta.push(format!("volume {v:.0} div"));
        }
        if let Some(n) = e.listings {
            meta.push(format!("{n} listings"));
        }
        if !meta.is_empty() {
            ui.label(RichText::new(meta.join("  ·  ")).size(11.0).color(MUTED));
        }
        ui.separator();
        let age = now().saturating_sub(snap.fetched_at);
        let txt = format!("{} · updated {} ago", snap.source, ago(age));
        if age > STALE_SECS {
            ui.label(RichText::new(format!("STALE · {txt} · prices may be out of date")).size(11.0).color(AMBER));
        } else {
            ui.label(RichText::new(txt).size(11.0).color(MUTED));
        }
    });
}

fn num_field(ui: &mut egui::Ui, s: &mut String, hint: &str, enabled: bool) {
    ui.add_enabled(
        enabled,
        egui::TextEdit::singleline(s).hint_text(RichText::new(hint).color(MUTED)).desired_width(50.0).align(Align2::RIGHT_CENTER),
    );
}

fn chip(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(11.0).strong().color(color))
            .fill(color.gamma_multiply(0.14))
            .stroke(Stroke::new(1.0, color.gamma_multiply(0.5)))
            .corner_radius(9)
            .min_size(vec2(0.0, 20.0)),
    )
}

fn match_label(m: MatchAs) -> (String, Color32) {
    match m {
        MatchAs::Any => ("ANY".into(), ACCENT),
        MatchAs::Kind(ModKind::Explicit) => ("EXPLICIT".into(), TEXT),
        MatchAs::Kind(k) => kind_tag(k).map_or(("EXPLICIT".into(), TEXT), |(t, c)| (t.to_uppercase(), c)),
    }
}

fn stat_row(ui: &mut egui::Ui, f: &mut StatFilter) {
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.checkbox(&mut f.enabled, "");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if f.has_roll {
                if f.show_max || !f.max.is_empty() {
                    f.show_max = true;
                    num_field(ui, &mut f.max, "max", f.enabled);
                } else if ui.add_enabled(f.enabled, egui::Button::new(RichText::new("max").size(11.0).color(MUTED)).small().frame(false)).clicked() {
                    f.show_max = true;
                }
                num_field(ui, &mut f.min, "min", f.enabled);
            }
            if f.options.len() > 1 || f.kind != ModKind::Explicit {
                let (t, c) = match_label(f.match_as);
                let r = chip(ui, &t, c).on_hover_text("Click to change how this mod is matched");
                if r.clicked() {
                    let i = f.options.iter().position(|o| *o == f.match_as).unwrap_or(0);
                    f.match_as = f.options[(i + 1) % f.options.len()];
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let c = if f.enabled { TEXT } else { MUTED };
                if f.caption.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&f.text).color(c)).wrap());
                } else {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(egui::Label::new(RichText::new(&f.text).color(c)).wrap());
                        ui.label(RichText::new(&f.caption).size(11.0).color(MUTED));
                    });
                }
            });
        });
    });
    if !f.info.is_empty() {
        row.response.on_hover_text(&f.info);
    }
}

/// Returns true when the Search button was clicked.
fn filters_card(ui: &mut egui::Ui, st: &mut PanelState, searchable: bool, unique: bool) -> bool {
    let mut clicked = false;
    card(ui, |ui| {
        ui.label(RichText::new(if unique { "Search by rolls" } else { "Filters" }).size(15.0).strong().color(TEXT));
        if st.filters.is_empty() {
            ui.label(RichText::new("No modifiers recognised.").color(MUTED));
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        let fixed = if unique { st.filters.iter().filter(|f| !f.scalable).count() } else { 0 };
        if unique && fixed == st.filters.len() && fixed > 0 {
            ui.label(RichText::new("No variable rolls on this item.").color(MUTED));
        }
        for f in st.filters.iter_mut().filter(|f| !unique || f.scalable) {
            stat_row(ui, f);
        }
        if fixed > 0 {
            egui::CollapsingHeader::new(RichText::new(format!("{fixed} fixed mod{}", if fixed == 1 { "" } else { "s" })).size(12.0).color(MUTED))
                .id_salt("fixed")
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for f in st.filters.iter_mut().filter(|f| !f.scalable) {
                        stat_row(ui, f);
                    }
                });
        }
        ui.add_space(4.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !unique {
                ui.checkbox(&mut st.ilvl_on, "Item level \u{2265}");
                num_field(ui, &mut st.ilvl_min, "", st.ilvl_on);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (t, c, next) = match st.corrupted {
                    Tri::Any => ("Corrupted: any", MUTED, Tri::Yes),
                    Tri::Yes => ("Corrupted", RED, Tri::No),
                    Tri::No => ("Not corrupted", GREEN, Tri::Any),
                };
                if chip(ui, t, c).on_hover_text("Click to cycle: any / corrupted / not corrupted").clicked() {
                    st.corrupted = next;
                }
            });
        });
        ui.add_space(4.0);
        let busy = matches!(st.search, Search::Searching);
        let btn = egui::Button::new(RichText::new(if unique { "Search trade" } else { "Search" }).size(15.0).strong().color(BG))
            .fill(ACCENT)
            .corner_radius(8)
            .min_size(vec2(ui.available_width(), 36.0));
        clicked = ui
            .with_layout(Layout::top_down_justified(Align::Center), |ui| ui.add_enabled(searchable && !busy, btn).clicked())
            .inner;
        if !unknown_hint_free(st) {
            unknown_lines(ui, st);
        }
    });
    clicked
}

fn unknown_hint_free(st: &PanelState) -> bool {
    st.item.as_ref().map_or(true, |it| it.unknown.is_empty())
}

fn unknown_lines(ui: &mut egui::Ui, st: &PanelState) {
    let Ok(it) = &st.item else { return };
    let n = it.unknown.len();
    egui::CollapsingHeader::new(RichText::new(format!("{n} unrecognized line{}", if n == 1 { "" } else { "s" })).size(12.0).color(MUTED))
        .id_salt("unknown")
        .show(ui, |ui| {
            for u in &it.unknown {
                ui.label(RichText::new(&u.text).size(12.0).color(MUTED));
            }
        });
}

fn results(ui: &mut egui::Ui, search: &Search) {
    match search {
        Search::Idle => {}
        Search::Searching => {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Searching trade listings…").color(MUTED));
                });
            });
        }
        Search::RateLimited(n) => notice(ui, AMBER, |ui| {
            ui.label(RichText::new(format!("Rate limited \u{2014} retry in {n}s")).color(AMBER).strong());
        }),
        Search::Failed(e) => notice(ui, RED, |ui| {
            ui.label(RichText::new(e).color(RED));
        }),
        Search::Done { total, rows } => {
            card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let mut vals: Vec<f64> = rows.iter().map(|r| r.value_exalted).collect();
            vals.sort_by(f64::total_cmp);
            if let (Some(first), Some(mid)) = (vals.first(), vals.get(vals.len() / 2)) {
                ui.label(RichText::new(format!("{total} listed")).size(15.0).strong().color(TEXT));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("cheapest").color(MUTED));
                    amount(ui, RichText::new(num(*first)).color(TEXT).strong(), "ex", 16.0, 13.5, TEXT);
                    ui.label(RichText::new(format!("\u{b7} median of first {}:", rows.len())).color(MUTED));
                    amount(ui, RichText::new(num(*mid)).color(TEXT).strong(), "ex", 16.0, 13.5, TEXT);
                });
            } else {
                ui.label(RichText::new("No listings found").size(15.0).strong().color(TEXT));
            }
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, r) in rows.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::hover());
                resp.clone().on_hover_text(format!("Item level {}", r.item_level));
                let bg = if resp.hovered() {
                    Some(CARD_HI.gamma_multiply(1.4))
                } else if i % 2 == 1 {
                    Some(CARD_HI.gamma_multiply(0.6))
                } else {
                    None
                };
                let p = ui.painter();
                if let Some(c) = bg {
                    p.rect_filled(rect, 6, c);
                }
                let y = rect.center().y;
                let amount = p.text(egui::pos2(rect.left() + 10.0, y), Align2::LEFT_CENTER, num(r.amount), FontId::proportional(15.0), ACCENT);
                let (full, short) = currency(&r.currency);
                match icon_tex(full) {
                    Some(t) => {
                        let ir = egui::Rect::from_center_size(egui::pos2(amount.right() + 14.0, y), vec2(22.0, 22.0));
                        p.image(t.id(), ir, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        ui.interact(ir, ui.make_persistent_id(("cur", i)), egui::Sense::hover()).on_hover_text(full);
                    }
                    None => {
                        p.text(egui::pos2(amount.right() + 5.0, y), Align2::LEFT_CENTER, short, FontId::proportional(13.0), TEXT);
                    }
                }
                p.text(
                    egui::pos2(rect.right() - 10.0, y),
                    Align2::RIGHT_CENTER,
                    format!("{} · {} ago", r.account, ago(r.listed_secs_ago)),
                    FontId::proportional(12.0),
                    MUTED,
                );
            }
            });
        }
    }
}

/// Draws the whole panel. Returns true when the user asked for a trade search.
pub fn show(
    ui: &mut egui::Ui,
    st: &mut PanelState,
    snap: Option<&PriceSnapshot>,
    league: &str,
    searchable: bool,
) -> bool {
    let mut search = false;
    ui.spacing_mut().item_spacing.y = 10.0;
    match &st.item {
        Err(e) => notice(ui, RED, |ui| {
            ui.label(RichText::new(format!("Cannot read item: {e}")).color(RED));
        }),
        Ok(it) => {
            header(ui, it);
            if matches!(it.rarity, Rarity::Currency | Rarity::Unique | Rarity::Gem) {
                price_card(ui, it, snap);
            }
        }
    }
    if let Ok(it) = &st.item
        && matches!(it.rarity, Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique)
    {
        let unique = it.rarity == Rarity::Unique;
        search = filters_card(ui, st, searchable, unique);
        results(ui, &st.search);
    } else if !unknown_hint_free(st) {
        unknown_lines(ui, st);
    }
    ui.add_space(4.0);
    egui::CollapsingHeader::new(RichText::new("Raw text").size(12.0).color(MUTED)).show(ui, |ui| {
        ui.label(RichText::new(&st.raw).monospace().color(MUTED));
    });
    ui.horizontal(|ui| {
        pill(ui, league, ACCENT);
    });
    ui.label(RichText::new(ABOUT).size(11.0).color(MUTED));
    search
}

//! Price-check panel UI. Takes a parsed item plus price / listing state; knows nothing about
//! where either comes from.
use eframe::egui::{self, Color32, RichText};
use poex2_parser::{Data, ModKind, ParsedItem, Rarity};
use poex2_types::{PriceEntry, PriceSnapshot};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ABOUT: &str =
    "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";
const STALE_SECS: u64 = 3 * 3600;
const GREY: Color32 = Color32::from_gray(130);

pub struct Listing {
    pub amount: f64,
    pub currency: String,
    pub account: String,
    pub listed_secs_ago: u64,
    pub item_level: u32,
}

pub enum Search {
    Idle,
    Searching,
    Done { total: u32, rows: Vec<Listing> },
    RateLimited(u32),
    Failed(String),
}

#[derive(PartialEq, Clone, Copy)]
enum Tri {
    Any,
    Yes,
    No,
}

pub struct StatFilter {
    pub enabled: bool,
    pub text: String,
    pub kind: ModKind,
    pub min: String,
    pub max: String,
    has_roll: bool,
}

pub struct PanelState {
    pub raw: String,
    pub item: Result<ParsedItem, String>,
    pub filters: Vec<StatFilter>,
    ilvl_on: bool,
    ilvl_min: String,
    corrupted: Tri,
    pub search: Search,
}

fn fmt(v: f64, dp: bool) -> String {
    if dp { format!("{v:.1}") } else { format!("{}", v.round()) }
}

impl PanelState {
    pub fn from_text(raw: String, data: &Data) -> Self {
        let item = poex2_parser::parse(&raw, data).map_err(|e| e.to_string());
        Self::new(raw, item)
    }

    pub fn error(raw: String, msg: String) -> Self {
        Self::new(raw, Err(msg))
    }

    fn new(raw: String, item: Result<ParsedItem, String>) -> Self {
        let mut filters = Vec::new();
        let mut ilvl_min = String::new();
        if let Ok(it) = &item {
            ilvl_min = it.item_level.map(|l| l.to_string()).unwrap_or_default();
            for m in &it.mods {
                for s in &m.stats {
                    let (min, has_roll) = match &s.roll {
                        // Default min is 90% of the roll (110% for negative values).
                        Some(r) => (fmt(r.value * if r.value >= 0.0 { 0.9 } else { 1.1 }, r.dp), true),
                        None => (String::new(), false),
                    };
                    filters.push(StatFilter {
                        enabled: m.kind.is_explicit_like(),
                        text: s.text.replace('\n', " / "),
                        kind: m.kind,
                        min,
                        max: String::new(),
                        has_roll,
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

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn rarity_color(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_gray(210),
        Rarity::Magic => Color32::from_rgb(136, 136, 255),
        Rarity::Rare => Color32::from_rgb(255, 255, 119),
        Rarity::Unique => Color32::from_rgb(175, 96, 37),
        Rarity::Currency => Color32::from_rgb(170, 158, 130),
        Rarity::Gem => Color32::from_rgb(27, 162, 155),
    }
}

fn kind_tag(k: ModKind) -> Option<(&'static str, Color32)> {
    Some(match k {
        ModKind::Explicit => return None,
        ModKind::Implicit => ("implicit", Color32::from_rgb(120, 170, 230)),
        ModKind::Enchant => ("enchant", Color32::from_rgb(180, 120, 230)),
        ModKind::Rune | ModKind::AddedRune => ("rune", Color32::from_rgb(230, 170, 90)),
        ModKind::Crafted => ("crafted", Color32::from_rgb(180, 180, 255)),
        ModKind::Fractured => ("fractured", Color32::from_rgb(200, 170, 110)),
        ModKind::Desecrated => ("desecrated", Color32::from_rgb(90, 200, 120)),
        ModKind::Veiled => ("veiled", Color32::from_rgb(90, 200, 120)),
        ModKind::Scourge => ("scourge", Color32::from_rgb(230, 100, 100)),
        ModKind::Sanctum => ("sanctum", Color32::from_rgb(230, 100, 100)),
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

fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.label(RichText::new(text).small().strong().color(color));
}

fn header(ui: &mut egui::Ui, it: &ParsedItem) {
    let color = rarity_color(it.rarity);
    ui.label(RichText::new(&it.name).heading().color(color));
    if let Some(b) = &it.base_line {
        ui.label(RichText::new(b).color(color));
    }
    ui.horizontal_wrapped(|ui| {
        if let Some(l) = it.item_level {
            ui.label(RichText::new(format!("Item level {l}")).color(GREY));
        }
        if it.corrupted {
            badge(ui, "CORRUPTED", Color32::from_rgb(210, 50, 50));
        }
        if it.unidentified {
            badge(ui, "UNIDENTIFIED", Color32::from_rgb(230, 160, 60));
        }
        if it.mirrored {
            badge(ui, "MIRRORED", Color32::from_rgb(120, 200, 230));
        }
    });
}

fn change_7d(ui: &mut egui::Ui, spark: &[Option<f64>]) {
    let days: Vec<f64> = spark.iter().map(|v| v.unwrap_or(0.0)).collect();
    if days.is_empty() {
        return;
    }
    let total: f64 = days.iter().sum();
    let color = if total >= 0.0 { Color32::from_rgb(90, 200, 120) } else { Color32::from_rgb(220, 80, 80) };
    ui.horizontal(|ui| {
        ui.label("7d");
        let (rect, _) = ui.allocate_exact_size(egui::vec2(days.len() as f32 * 6.0, 16.0), egui::Sense::hover());
        let max = days.iter().fold(0.1_f64, |m, v| m.max(v.abs()));
        let mid = rect.center().y;
        for (i, v) in days.iter().enumerate() {
            let h = (v.abs() / max) as f32 * 8.0;
            let x = rect.left() + i as f32 * 6.0;
            let (top, bot) = if *v >= 0.0 { (mid - h, mid) } else { (mid, mid + h) };
            let bar = egui::Rect::from_min_max(egui::pos2(x, top), egui::pos2(x + 4.0, bot.max(top + 1.0)));
            let c = if *v >= 0.0 { Color32::from_rgb(90, 200, 120) } else { Color32::from_rgb(220, 80, 80) };
            ui.painter().rect_filled(bar, 0.0, c);
        }
        ui.label(RichText::new(format!("{total:+.1}%")).color(color));
    });
}

fn price_section(ui: &mut egui::Ui, it: &ParsedItem, snap: Option<&PriceSnapshot>) {
    let Some(snap) = snap else {
        ui.label(RichText::new("No price data loaded.").color(GREY));
        return;
    };
    let Some(e) = find_price(snap, it) else {
        ui.label(RichText::new(format!("No price data for {}.", it.name)).color(GREY));
        return;
    };
    let ex_rate = snap.divine_in_exalted;
    let exalted = e.value_exalted.or(ex_rate.map(|r| e.value_divine * r));
    ui.horizontal(|ui| {
        if let Some(x) = exalted {
            ui.label(RichText::new(format!("{x:.1} ex")).strong().size(18.0));
        }
        ui.label(RichText::new(format!("{:.2} div", e.value_divine)).strong().size(18.0));
    });
    if let Some(s) = it.stack_size.filter(|s| s.value > 1) {
        ui.label(format!(
            "x{}: {:.2} div{}",
            s.value,
            e.value_divine * s.value as f64,
            exalted.map(|x| format!(" / {:.1} ex", x * s.value as f64)).unwrap_or_default()
        ));
    }
    ui.horizontal(|ui| {
        if let Some(v) = e.volume {
            ui.label(format!("volume {v:.0} div"));
        }
        if let Some(n) = e.listings {
            ui.label(format!("{n} listings"));
        }
    });
    change_7d(ui, &e.sparkline);
    let age = now().saturating_sub(snap.fetched_at);
    let txt = format!("{} - updated {} ago", snap.source, ago(age));
    if age > STALE_SECS {
        ui.colored_label(Color32::from_rgb(230, 160, 60), format!("Data is stale ({txt})"));
    } else {
        ui.label(RichText::new(txt).small().color(GREY));
    }
}

fn num_field(ui: &mut egui::Ui, s: &mut String, enabled: bool) {
    ui.add_enabled(enabled, egui::TextEdit::singleline(s).desired_width(52.0));
}

/// Returns true when the Search button was clicked.
fn filters_section(ui: &mut egui::Ui, st: &mut PanelState, searchable: bool) -> bool {
    egui::Grid::new("filters").num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
        for f in &mut st.filters {
            ui.checkbox(&mut f.enabled, "");
            ui.horizontal_wrapped(|ui| {
                ui.set_max_width(230.0);
                ui.label(RichText::new(&f.text).color(if f.enabled { Color32::from_gray(220) } else { GREY }));
                if let Some((t, c)) = kind_tag(f.kind) {
                    badge(ui, t, c);
                }
            });
            if f.has_roll {
                num_field(ui, &mut f.min, f.enabled);
                num_field(ui, &mut f.max, f.enabled);
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut st.ilvl_on, "Item level >=");
        num_field(ui, &mut st.ilvl_min, st.ilvl_on);
        ui.label("Corrupted");
        egui::ComboBox::from_id_salt("corrupted")
            .selected_text(match st.corrupted {
                Tri::Any => "any",
                Tri::Yes => "yes",
                Tri::No => "no",
            })
            .width(60.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut st.corrupted, Tri::Any, "any");
                ui.selectable_value(&mut st.corrupted, Tri::Yes, "yes");
                ui.selectable_value(&mut st.corrupted, Tri::No, "no");
            });
    });
    ui.add_enabled(searchable && !matches!(st.search, Search::Searching), egui::Button::new("Search"))
        .clicked()
}

fn results(ui: &mut egui::Ui, search: &Search) {
    match search {
        Search::Idle => {}
        Search::Searching => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Searching...");
            });
        }
        Search::RateLimited(n) => {
            ui.colored_label(Color32::from_rgb(230, 160, 60), format!("Rate limited. Retry after {n} seconds."));
        }
        Search::Failed(e) => {
            ui.colored_label(Color32::from_rgb(220, 80, 80), e);
        }
        Search::Done { total, rows } => {
            ui.label(format!("{total} results (showing {})", rows.len()));
            egui::Grid::new("results").striped(true).num_columns(4).spacing([14.0, 3.0]).show(ui, |ui| {
                for h in ["Price", "Seller", "Listed", "iLvl"] {
                    ui.label(RichText::new(h).strong().color(GREY));
                }
                ui.end_row();
                for r in rows {
                    ui.label(format!("{} {}", r.amount, r.currency));
                    ui.label(&r.account);
                    ui.label(ago(r.listed_secs_ago));
                    ui.label(r.item_level.to_string());
                    ui.end_row();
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
    if let Err(e) = &st.item {
        ui.colored_label(Color32::from_rgb(220, 80, 80), format!("Cannot read item: {e}"));
    }
    if let Ok(it) = &st.item {
        header(ui, it);
        ui.separator();
        match it.rarity {
            Rarity::Currency | Rarity::Unique | Rarity::Gem => price_section(ui, it, snap),
            _ => {}
        }
    }
    if let Ok(it) = &st.item
        && matches!(it.rarity, Rarity::Normal | Rarity::Magic | Rarity::Rare)
    {
        if st.filters.is_empty() {
            ui.label(RichText::new("No modifiers recognised.").color(GREY));
        }
        search = filters_section(ui, st, searchable);
        results(ui, &st.search);
    }
    if let Ok(it) = &st.item {
        for u in &it.unknown {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&u.text).color(GREY));
                badge(ui, "unknown", GREY);
            });
        }
    }
    ui.separator();
    egui::CollapsingHeader::new("Raw text").show(ui, |ui| {
        ui.monospace(&st.raw);
    });
    ui.separator();
    ui.small(format!("League: {league}"));
    ui.small(ABOUT);
    search
}

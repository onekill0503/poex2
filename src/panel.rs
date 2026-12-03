//! Price-check panel UI. Takes a parsed item plus price / listing state; knows nothing about
//! where either comes from.
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Layout, Margin, Rect, RichText, Sense, Shape,
    Stroke, TextStyle, TextWrapMode, UiBuilder, WidgetText, collapsing_header::CollapsingState, pos2, vec2,
};
use poex2_net::{Query, StatQuery};
use poex2_parser::{Data, ModKind, Ns, ParsedItem, Rarity, StatId};
use poex2_types::{Kind, PriceEntry, PriceSnapshot};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ABOUT: &str =
    "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";
pub(crate) const STALE_SECS: u64 = 3 * 3600;

// Obsidian surfaces, warm ivory text, one exalted-gold accent. Surfaces differ by a few
// points of lightness only; structure comes from spacing, not boxes.
pub const BG: Color32 = Color32::from_rgb(0x0F, 0x10, 0x13);
pub const RAISED: Color32 = Color32::from_rgb(0x18, 0x1A, 0x1F);
/// Inset fill for editable values: darker than the surface it sits on.
pub const WELL: Color32 = Color32::from_rgb(0x08, 0x09, 0x0B);
/// Hairline: ~7% white.
pub const LINE: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
pub const LINE_HI: Color32 = Color32::from_rgba_premultiplied(40, 40, 40, 40);
pub const ACCENT: Color32 = Color32::from_rgb(0xE3, 0xB8, 0x61);
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xE4, 0xDA);
pub const MUTED: Color32 = Color32::from_rgb(0x8E, 0x8B, 0x83);
pub const FAINT: Color32 = Color32::from_rgb(0x5C, 0x5A, 0x55);
pub const GREEN: Color32 = Color32::from_rgb(0x6C, 0xC0, 0x84);
pub const RED: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x66);
pub const AMBER: Color32 = Color32::from_rgb(0xE6, 0x9E, 0x48);

const SEMIBOLD: &str = "semibold";

const ICON_BYTES: [(&str, &[u8]); 3] = [
    ("Exalted Orb", include_bytes!("../assets/currency/exalted.png")),
    ("Divine Orb", include_bytes!("../assets/currency/divine.png")),
    ("Chaos Orb", include_bytes!("../assets/currency/chaos.png")),
];
static ICONS: OnceLock<Vec<(&'static str, egui::TextureHandle)>> = OnceLock::new();

pub(crate) fn decode_png(bytes: &[u8]) -> Option<([usize; 2], Vec<u8>)> {
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    if info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    match info.color_type {
        png::ColorType::Rgba => {}
        png::ColorType::Rgb => buf = buf.as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect(),
        _ => return None,
    }
    Some(([info.width as usize, info.height as usize], buf))
}

fn load_icons(ctx: &egui::Context) -> Vec<(&'static str, egui::TextureHandle)> {
    ICON_BYTES
        .iter()
        .filter_map(|(name, bytes)| {
            let (size, buf) = decode_png(bytes)?;
            let img = egui::ColorImage::from_rgba_unmultiplied(size, &buf);
            Some((*name, ctx.load_texture(*name, img, egui::TextureOptions::LINEAR)))
        })
        .collect()
}

pub(crate) const LOGO_GOLD: &[u8] = include_bytes!("../assets/logo/poex2-symbol-gold.png");
pub(crate) const LOGO_HERO: &[u8] = include_bytes!("../assets/logo/poex2-symbol-hero.png");

/// Window icon from the 256 px logo render.
pub fn window_icon() -> Option<egui::IconData> {
    let (size, rgba) = decode_png(include_bytes!("../assets/logo/poex2-256.png"))?;
    Some(egui::IconData { rgba, width: size[0] as u32, height: size[1] as u32 })
}

/// Logo texture, loaded once per context; `id` keys the cache.
pub(crate) fn logo_tex(ui: &egui::Ui, id: &'static str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let key = Id::unique(("logo", id));
    if let Some(t) = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(t);
    }
    let (size, buf) = decode_png(bytes)?;
    let t = ui.ctx().load_texture(id, egui::ColorImage::from_rgba_unmultiplied(size, &buf), egui::TextureOptions::LINEAR);
    ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
    Some(t)
}

/// Canonical (full name, short label) for a currency name or trade id.
pub(crate) fn currency(name: &str) -> (&str, &str) {
    match name.to_lowercase().trim_end_matches(" orb") {
        "exalted" | "ex" => ("Exalted Orb", "ex"),
        "divine" | "div" => ("Divine Orb", "div"),
        "chaos" => ("Chaos Orb", "chaos"),
        _ => (name, name),
    }
}

/// Item icons live in `assets/items` next to the exe (or the source tree in dev); decoded on first use.
struct Items {
    ctx: egui::Context,
    dir: std::path::PathBuf,
    files: HashMap<String, String>,
    cache: Mutex<HashMap<String, Option<egui::TextureHandle>>>,
}
static ITEMS: OnceLock<Items> = OnceLock::new();

fn init_items(ctx: &egui::Context) {
    ITEMS.get_or_init(|| {
        let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("assets/items")));
        let dev = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/items");
        let dir = beside.filter(|d| d.join("index.tsv").is_file()).unwrap_or(dev);
        let files = std::fs::read_to_string(dir.join("index.tsv"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(n, f)| (n.trim().to_string(), f.trim().to_string()))
            .collect();
        Items { ctx: ctx.clone(), dir, files, cache: Mutex::new(HashMap::new()) }
    });
}

fn item_tex(name: &str) -> Option<egui::TextureHandle> {
    let it = ITEMS.get()?;
    let mut cache = it.cache.lock().ok()?;
    cache
        .entry(name.to_string())
        .or_insert_with(|| {
            let bytes = std::fs::read(it.dir.join(it.files.get(name)?)).ok()?;
            let (size, buf) = decode_png(&bytes)?;
            Some(it.ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &buf), egui::TextureOptions::LINEAR))
        })
        .clone()
}

/// Embedded currency icon, else the item icon from the assets folder.
pub(crate) fn icon_tex(full: &str) -> Option<egui::TextureHandle> {
    ICONS.get().and_then(|v| v.iter().find(|(n, _)| *n == full)).map(|(_, t)| t.clone()).or_else(|| item_tex(full))
}

pub(crate) fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub(crate) fn txt(s: impl Into<String>, size: f32, c: Color32) -> RichText {
    RichText::new(s).size(size).color(c)
}

pub(crate) fn bold(s: impl Into<String>, size: f32, c: Color32) -> RichText {
    RichText::new(s).font(semi(size)).color(c)
}

fn galley(ui: &egui::Ui, t: RichText) -> Arc<egui::Galley> {
    WidgetText::from(t).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, TextStyle::Body)
}

/// `number` followed by the currency icon (short name when there is no icon), as one widget so
/// it sits correctly in any layout. Icon is square, `px` high.
pub(crate) fn amount(ui: &mut egui::Ui, value: RichText, cur: &str, px: f32) -> egui::Response {
    let (full, short) = currency(cur);
    let tex = icon_tex(full);
    let g = galley(ui, value);
    let tail = if tex.is_some() { None } else { Some(galley(ui, txt(short, (px * 0.6).max(11.0), MUTED))) };
    let gap = 3.0;
    let tail_w = tail.as_ref().map_or(px, |t| t.size().x);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + gap + tail_w, g.size().y.max(px)), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    let gw = g.size().x;
    p.galley(pos2(rect.left(), y - g.size().y / 2.0), g, TEXT);
    let x = rect.left() + gw + gap;
    match (tex, tail) {
        (Some(t), _) => {
            p.image(t.id(), Rect::from_min_size(pos2(x, y - px / 2.0), vec2(px, px)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        (None, Some(t)) => p.galley(pos2(x, y - t.size().y / 2.0), t, MUTED),
        (None, None) => {}
    }
    resp.on_hover_text(full)
}

/// Fonts, dark theme and type scale; call once at startup.
pub fn apply_theme(ctx: &egui::Context) {
    ICONS.get_or_init(|| load_icons(ctx));
    init_items(ctx);
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf"))));
    fonts.font_data.insert("inter-semibold".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf"))));
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "inter".into());
    // Same fallbacks (symbols, emoji) as the regular face.
    let semibold: Vec<String> = std::iter::once("inter-semibold".to_string()).chain(prop.iter().skip(1).cloned()).collect();
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    let r = CornerRadius::same(5);
    v.panel_fill = BG;
    v.window_fill = BG;
    v.extreme_bg_color = WELL;
    v.faint_bg_color = RAISED;
    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, LINE_HI);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.25);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.text_cursor.stroke = Stroke::new(1.5, ACCENT);
    v.hyperlink_color = ACCENT;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = r;
    for (s, fill) in [(&mut w.inactive, RAISED), (&mut w.hovered, Color32::from_rgb(0x22, 0x25, 0x2B)), (&mut w.active, Color32::from_rgb(0x2A, 0x2D, 0x34))] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::NONE;
        s.fg_stroke = Stroke::new(1.0, TEXT);
        s.corner_radius = r;
        s.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, LINE_HI);
    w.open.corner_radius = r;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.button_padding = vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.window_margin = Margin::same(12);
        s.spacing.scroll.floating = true;
        s.interaction.selectable_labels = false;
        for (t, size) in [
            (TextStyle::Heading, 17.0),
            (TextStyle::Body, 13.0),
            (TextStyle::Button, 13.0),
            (TextStyle::Small, 11.0),
            (TextStyle::Monospace, 11.5),
        ] {
            if let Some(f) = s.text_styles.get_mut(&t) {
                f.size = size;
            }
        }
    });
}

pub use poex2_net::{ListedItem, ListedMod, ListedProperty, Listing};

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
    /// Tier and roll ranges, e.g. "T1 · range 26–39".
    pub info: String,
    pub min: String,
    pub max: String,
    stat: StatId,
    /// Option value for stats like "Allocates X"; searched as `id|option`.
    option: Option<f64>,
    has_roll: bool,
    show_max: bool,
    /// The roll can vary between copies (always true for rares; for uniques see `PanelState::new`).
    pub scalable: bool,
    /// Muted caption under the row, e.g. "T1 · 26–39 · 92%".
    caption: String,
    /// Where the roll sits in its range, 0..=1, when the range is known.
    quality: Option<f32>,
}

pub struct PanelState {
    pub raw: String,
    pub item: Result<ParsedItem, String>,
    pub filters: Vec<StatFilter>,
    ilvl_on: bool,
    ilvl_min: String,
    pub corrupted: Tri,
    pub search: Search,
    /// Listing row whose details are shown regardless of hover (screenshots).
    pub pinned_listing: Option<usize>,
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
                    let quality = s
                        .roll
                        .as_ref()
                        .filter(|r| scalable && r.max != r.min && r.option.is_none())
                        .map(|r| ((r.value - r.min) / (r.max - r.min)).clamp(0.0, 1.0) as f32);
                    let (min, has_roll) = match &s.roll {
                        // Uniques: the roll itself is the point.
                        Some(r) if unique => (if scalable { fmt(r.value, r.dp) } else { String::new() }, scalable),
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
                    let ranges = roll_ranges(&s.text);
                    let mut info = Vec::new();
                    let mut caption = Vec::new();
                    if let Some(t) = m.tier {
                        info.push(format!("T{t}"));
                        caption.push(format!("T{t}"));
                    }
                    if !ranges.is_empty() {
                        info.push(format!("range {ranges}"));
                        caption.push(ranges);
                    }
                    if let Some(q) = quality {
                        caption.push(format!("{:.0}%", q * 100.0));
                    }
                    filters.push(StatFilter {
                        enabled: m.kind.is_explicit_like() && (it.rarity != Rarity::Unique || scalable),
                        scalable,
                        caption: caption.join(" \u{b7} "),
                        quality,
                        text: strip_ranges(&s.text.replace('\n', " / ")),
                        kind: m.kind,
                        match_as: MatchAs::Kind(m.kind),
                        options,
                        info: info.join(" \u{b7} "),
                        min,
                        max: String::new(),
                        stat: s.stat,
                        option: s.roll.as_ref().and_then(|r| r.option),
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
            pinned_listing: None,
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

pub(crate) fn now() -> u64 {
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

/// Exalted value of every trade currency id the snapshot prices, e.g. "divine" -> 380.
pub fn exalted_rates(snap: Option<&PriceSnapshot>, data: &Data) -> HashMap<String, f64> {
    let mut rates = HashMap::from([("exalted".to_string(), 1.0)]);
    let Some(s) = snap else { return rates };
    if let Some(r) = s.divine_in_exalted {
        rates.insert("divine".into(), r);
    }
    for e in s.entries.iter().filter(|e| e.kind == Kind::Currency) {
        let value = e.value_exalted.or(s.divine_in_exalted.map(|r| e.value_divine * r));
        let tag = data.item(Ns::Item, &e.name).and_then(|i| i.trade_tag.as_deref());
        if let (Some(v), Some(t)) = (value, tag) {
            rates.entry(t.into()).or_insert(v);
        }
    }
    rates
}

impl PanelState {
    /// The trade query for the current filters.
    pub fn trade_query(&self, data: &Data) -> Result<Query, String> {
        let it = self.item.as_ref().map_err(|e| format!("Cannot search: {e}"))?;
        let mut q = Query::default();
        match it.rarity {
            Rarity::Unique => {
                q.name = Some(it.info.as_ref().map_or(it.name.clone(), |i| i.name.to_string()));
                q.base = it.base.as_ref().map(|b| b.name.to_string()).or(it.base_line.clone());
            }
            Rarity::Normal | Rarity::Magic | Rarity::Rare => {
                q.base = it.info.as_ref().map(|b| b.name.to_string()).or(it.base_line.clone());
                q.non_unique = true;
                q.ilvl_min = self.ilvl_on.then(|| self.ilvl_min.trim().parse().ok()).flatten();
            }
            _ => return Err("Trade search covers gear only.".into()),
        }
        let num = |s: &str| s.trim().parse::<f64>().ok();
        for f in self.filters.iter().filter(|f| f.enabled) {
            let stat = data.stat(f.stat);
            let mut ids: Vec<String> = match f.match_as {
                MatchAs::Kind(k) => stat.trade_ids(k).iter().map(|i| i.to_string()).collect(),
                MatchAs::Any => [ModKind::Explicit, f.kind].iter().flat_map(|k| stat.trade_ids(*k)).map(|i| i.to_string()).collect(),
            };
            ids.dedup();
            if ids.is_empty() {
                return Err(format!("\u{201c}{}\u{201d} has no trade stat; turn it off to search.", f.text));
            }
            let (mut min, mut max) = (num(&f.min), num(&f.max));
            if let Some(o) = f.option {
                ids.iter_mut().for_each(|i| *i = format!("{i}|{o}"));
                (min, max) = (None, None);
            } else if stat.inverted {
                (min, max) = (max.map(|v| -v), min.map(|v| -v));
            }
            q.stats.push(StatQuery { ids, min, max });
        }
        q.corrupted = match self.corrupted {
            Tri::Any => None,
            Tri::Yes => Some(true),
            Tri::No => Some(false),
        };
        Ok(q)
    }
}

pub(crate) fn ago(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86400),
    }
}

pub(crate) fn num(v: f64) -> String {
    let s = if v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// One tinted line for search status and errors.
pub(crate) fn status(ui: &mut egui::Ui, color: Color32, text: &str) {
    egui::Frame::new().fill(color.gamma_multiply(0.09)).corner_radius(6).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 3.0, color);
            ui.add(egui::Label::new(txt(text, 12.5, color)).wrap());
        });
    });
}

/// A line that fades out at both ends, like the rule under an in-game tooltip header.
pub(crate) fn glow_rule(ui: &egui::Ui, left: f32, right: f32, y: f32, color: Color32) {
    let mut m = egui::Mesh::default();
    let mid = (left + right) / 2.0;
    for (i, x) in [left, mid, right].into_iter().enumerate() {
        let c = if i == 1 { color } else { Color32::TRANSPARENT };
        m.colored_vertex(pos2(x, y), c);
        m.colored_vertex(pos2(x, y + 1.5), c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    m.add_triangle(2, 3, 4);
    m.add_triangle(3, 4, 5);
    ui.painter().add(Shape::mesh(m));
}

/// Item identity and, for priced items, what it is worth: one block, read in one glance.
fn hero(ui: &mut egui::Ui, it: &ParsedItem, snap: Option<&PriceSnapshot>, search: &Search) {
    let color = rarity_color(it.rarity);
    let priced = matches!(it.rarity, Rarity::Currency | Rarity::Unique | Rarity::Gem);
    let entry = snap.and_then(|s| find_price(s, it));
    let plate = RAISED.lerp_to_gamma(color, 0.035);
    let r = egui::Frame::new().fill(plate).corner_radius(8).inner_margin(Margin { left: 14, right: 14, top: 13, bottom: 12 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if priced {
                    price_block(ui, it, snap, entry);
                    ui.add_space(10.0);
                } else if let Some((first, mid)) = spread(search) {
                    // No reference price for rares: the trade result is the price.
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        amount(ui, bold(num(mid), 26.0, ACCENT), "ex", 24.0).on_hover_text("Median of the cheapest listings");
                        amount(ui, txt(format!("from {}", num(first)), 12.0, MUTED), "ex", 15.0);
                    });
                    ui.add_space(10.0);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(t) = icon_tex(currency(&it.name).0) {
                        ui.add(egui::Image::new((t.id(), vec2(30.0, 30.0))));
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add(egui::Label::new(bold(&it.name, 17.0, color)).wrap());
                        subline(ui, it);
                    });
                });
            });
        });
        if let (Some(s), Some(e)) = (snap, entry) {
            ui.add_space(6.0);
            market(ui, s, e);
        }
    });
    let rc = r.response.rect;
    glow_rule(ui, rc.left() + 8.0, rc.right() - 8.0, rc.top(), color.gamma_multiply(0.9));
}

/// "Crystal Focus · iLvl 81 · Corrupted", with flags in their own colors.
fn subline(ui: &mut egui::Ui, it: &ParsedItem) {
    let mut parts: Vec<(String, Color32)> = Vec::new();
    if let Some(b) = &it.base_line {
        parts.push((b.clone(), MUTED));
    }
    if let Some(l) = it.item_level {
        parts.push((format!("iLvl {l}"), MUTED));
    }
    if let Some(s) = it.stack_size {
        parts.push((format!("Stack {} / {}", s.value, s.max), MUTED));
    }
    if it.corrupted {
        parts.push(("Corrupted".into(), RED));
    }
    if it.unidentified {
        parts.push(("Unidentified".into(), AMBER));
    }
    if it.mirrored {
        parts.push(("Mirrored".into(), Color32::from_rgb(120, 200, 230)));
    }
    if parts.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (i, (t, c)) in parts.into_iter().enumerate() {
            if i > 0 {
                ui.label(txt("  \u{b7}  ", 12.0, FAINT));
            }
            ui.label(txt(t, 12.0, c));
        }
    });
}

fn price_block(ui: &mut egui::Ui, it: &ParsedItem, snap: Option<&PriceSnapshot>, entry: Option<&PriceEntry>) {
    ui.with_layout(Layout::top_down(Align::Max), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let Some(e) = entry else {
            ui.label(bold("\u{2014}", 22.0, FAINT));
            ui.label(txt(if snap.is_some() { "no price" } else { "prices not loaded" }, 11.0, FAINT));
            return;
        };
        let exalted = e.value_exalted.or(snap.and_then(|s| s.divine_in_exalted).map(|r| e.value_divine * r));
        match exalted {
            Some(x) => {
                amount(ui, bold(num(x), 26.0, ACCENT), "ex", 24.0);
                if currency(&it.name).0 != "Divine Orb" {
                    amount(ui, txt(num(e.value_divine), 12.0, MUTED), "div", 15.0);
                }
            }
            None => {
                amount(ui, bold(num(e.value_divine), 26.0, ACCENT), "div", 24.0);
            }
        }
        if let Some(n) = it.stack_size.filter(|s| s.value > 1).map(|s| s.value as f64) {
            let (v, cur) = exalted.map_or((e.value_divine * n, "div"), |x| (x * n, "ex"));
            amount(ui, txt(format!("stack {}", num(v)), 12.0, MUTED), cur, 15.0);
        }
    });
}

/// 7-day change bars, change %, depth, source and freshness on one quiet line.
fn market(ui: &mut egui::Ui, snap: &PriceSnapshot, e: &PriceEntry) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let days: Vec<f64> = e.sparkline.iter().map(|v| v.unwrap_or(0.0)).collect();
        if !days.is_empty() {
            let total: f64 = days.iter().sum();
            let (rect, _) = ui.allocate_exact_size(vec2(days.len() as f32 * 5.0 - 2.0, 18.0), Sense::hover());
            let max = days.iter().fold(0.1_f64, |m, v| m.max(v.abs()));
            let mid = rect.center().y;
            ui.painter().hline(rect.x_range(), mid, Stroke::new(1.0, LINE));
            for (i, v) in days.iter().enumerate() {
                let h = ((v.abs() / max) as f32 * 8.0).max(1.0);
                let x = rect.left() + i as f32 * 5.0;
                let (top, bot) = if *v >= 0.0 { (mid - h, mid) } else { (mid, mid + h) };
                ui.painter().rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + 3.0, bot)), 1, if *v >= 0.0 { GREEN } else { RED });
            }
            ui.label(bold(format!("{total:+.1}%"), 11.5, if total >= 0.0 { GREEN } else { RED }));
            ui.label(txt("7d", 11.0, FAINT));
        }
        let depth = match (e.listings, e.volume) {
            (Some(n), _) => Some(format!("{n} listed")),
            (None, Some(v)) => Some(format!("vol {v:.0}")),
            _ => None,
        };
        if let Some(d) = depth {
            ui.label(txt("\u{b7}", 11.0, FAINT));
            ui.label(txt(d, 11.0, MUTED));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let age = now().saturating_sub(snap.fetched_at);
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            if age > STALE_SECS {
                ui.label(txt(format!("{} old", ago(age)), 11.0, AMBER))
                    .on_hover_text(format!("{} prices are stale and may be out of date", snap.source));
                let (r, _) = ui.allocate_exact_size(vec2(5.0, 5.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 2.5, AMBER);
            } else {
                ui.label(txt(format!("{source} \u{b7} {}", ago(age)), 11.0, FAINT)).on_hover_text(&snap.source);
            }
        });
    });
}

/// Inline editable number: an inset chip that only shows an edge on hover or focus.
pub(crate) fn value_chip(ui: &mut egui::Ui, s: &mut String, id: Id, hint: &str, on: f32) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let stroke = if focused {
        ACCENT.gamma_multiply(0.7)
    } else if hovered {
        LINE_HI
    } else {
        Color32::TRANSPARENT
    };
    let frame = egui::Frame::new()
        .fill(WELL.gamma_multiply(0.55 + 0.45 * on.max(focused as u8 as f32)))
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(6, 2));
    ui.add(
        egui::TextEdit::singleline(s)
            .id(id)
            .frame(frame)
            .font(semi(13.0))
            .text_color(FAINT.lerp_to_gamma(TEXT, on))
            .hint_text(txt(hint, 12.0, FAINT))
            .desired_width(34.0)
            .align(Align2::RIGHT_CENTER),
    )
    .on_hover_cursor(egui::CursorIcon::Text)
}

/// Small uppercase tag; clickable when `cycle` (cycles how the mod is matched).
pub(crate) fn tag(ui: &mut egui::Ui, text: &str, color: Color32, dim: f32, cycle: bool) -> egui::Response {
    let c = color.gamma_multiply(0.45 + 0.55 * dim);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(5.0, 1.0);
        let b = egui::Button::new(bold(text.to_uppercase(), 9.5, c))
            .fill(c.gamma_multiply(0.14))
            .stroke(Stroke::NONE)
            .corner_radius(3)
            .min_size(vec2(0.0, 17.0))
            .sense(if cycle { Sense::click() } else { Sense::hover() });
        let r = ui.add(b);
        if cycle { r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Click to change how this mod is matched") } else { r }
    })
    .inner
}

fn match_label(m: MatchAs) -> (&'static str, Color32) {
    match m {
        MatchAs::Any => ("any", ACCENT),
        MatchAs::Kind(ModKind::Explicit) => ("explicit", MUTED),
        MatchAs::Kind(k) => kind_tag(k).unwrap_or(("explicit", MUTED)),
    }
}

/// Hover fade for a row whose rect is remembered from the previous frame.
pub(crate) fn row_hover(ui: &egui::Ui, id: Id) -> f32 {
    let prev: Option<Rect> = ui.ctx().data(|d| d.get_temp(id));
    let hov = prev.is_some_and(|r| ui.rect_contains_pointer(r));
    ui.ctx().animate_bool_with_time(id.with("hover"), hov, 0.1)
}

/// One mod. The whole row toggles it; the value chip edits the minimum.
fn mod_row(ui: &mut egui::Ui, f: &mut StatFilter, id: Id) {
    let ctx = ui.ctx().clone();
    let on = ctx.animate_bool_with_time(id.with("on"), f.enabled, 0.12);
    let hov = row_hover(ui, id);
    let bg = ui.painter().add(Shape::Noop);
    let resp = ui
        .scope_builder(UiBuilder::new().id_salt(id).sense(Sense::click()), |ui| {
            egui::Frame::new().inner_margin(Margin { left: 12, right: 6, top: 4, bottom: 4 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if f.has_roll {
                            values(ui, f, id, on, hov);
                        }
                        if f.options.len() > 1 || f.kind != ModKind::Explicit {
                            let (t, c) = match_label(f.match_as);
                            if tag(ui, t, c, on, f.options.len() > 1).clicked() {
                                let i = f.options.iter().position(|o| *o == f.match_as).unwrap_or(0);
                                f.match_as = f.options[(i + 1) % f.options.len()];
                            }
                            ui.add_space(2.0);
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(txt(&f.text, 13.0, FAINT.lerp_to_gamma(TEXT, on))).wrap().selectable(false));
                            if !f.caption.is_empty() {
                                caption(ui, f, on);
                            }
                        });
                    });
                });
            });
        })
        .response
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        f.enabled = !f.enabled;
    }
    let rect = resp.rect;
    ctx.data_mut(|d| d.insert_temp(id, rect));
    let bar = Rect::from_min_max(pos2(rect.left() + 3.0, rect.top() + 7.0), pos2(rect.left() + 5.0, rect.bottom() - 7.0));
    ui.painter().set(
        bg,
        Shape::Vec(vec![
            Shape::rect_filled(rect, 6, Color32::from_white_alpha((hov * 9.0) as u8)),
            Shape::rect_filled(bar, 1, ACCENT.gamma_multiply(0.6 * on)),
        ]),
    );
}

fn values(ui: &mut egui::Ui, f: &mut StatFilter, id: Id, on: f32, hov: f32) {
    let min_id = id.with("min");
    if f.show_max || !f.max.is_empty() {
        f.show_max = true;
        let r = value_chip(ui, &mut f.max, id.with("max"), "max", on);
        if r.gained_focus() || r.changed() {
            f.enabled = true;
        }
        ui.label(txt("\u{2013}", 12.0, FAINT));
    }
    let r = value_chip(ui, &mut f.min, min_id, "min", on);
    if r.gained_focus() || r.changed() {
        f.enabled = true;
    }
    if !f.show_max {
        ui.label(txt("\u{2265}", 12.0, FAINT.lerp_to_gamma(MUTED, on)));
        // "max" is there when needed: it fades in while the row is hovered.
        let ghost = egui::Button::new(txt("max", 10.5, FAINT.gamma_multiply(hov))).frame(false).sense(if hov > 0.5 { Sense::click() } else { Sense::hover() });
        if ui.add(ghost).on_hover_text("Add a maximum").clicked() {
            f.show_max = true;
            f.enabled = true;
            ui.memory_mut(|m| m.request_focus(id.with("max")));
        }
    }
}

/// Tier · range · roll %, with a tiny bar showing where the roll sits in its range.
fn caption(ui: &mut egui::Ui, f: &StatFilter, on: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if let Some(q) = f.quality {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 10.0), Sense::hover());
            let track = Rect::from_center_size(r.center(), vec2(r.width(), 3.0));
            let p = ui.painter();
            p.rect_filled(track, 2, LINE_HI);
            let fill = if q >= 0.85 { ACCENT } else { MUTED };
            p.rect_filled(Rect::from_min_size(track.min, vec2((track.width() * q).max(2.0), 3.0)), 2, fill.gamma_multiply(0.4 + 0.6 * on));
        }
        let r = ui.label(txt(&f.caption, 11.0, FAINT));
        if !f.info.is_empty() {
            r.on_hover_text(&f.info);
        }
    });
}

/// A quiet text toggle with a disclosure caret, for secondary groups.
fn disclosure(ui: &mut egui::Ui, id: Id, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    let mut cs = CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let open = cs.openness(ui.ctx());
    let b = egui::Button::new(txt(format!("     {label}"), 11.5, MUTED)).frame(false);
    let r = ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand);
    // Caret rotates from right-pointing to down-pointing as the group opens.
    let c = pos2(r.rect.left() + 9.0, r.rect.center().y);
    let rot = egui::emath::Rot2::from_angle(open * std::f32::consts::FRAC_PI_2);
    let pts = [vec2(-1.5, -3.5), vec2(2.0, 0.0), vec2(-1.5, 3.5)].map(|v| c + rot * v);
    ui.painter().add(Shape::line(pts.to_vec(), Stroke::new(1.3, if r.hovered() { TEXT } else { MUTED })));
    if r.clicked() {
        cs.toggle(ui);
    }
    cs.show_body_unindented(ui, add);
}

/// Mods, item-level / corruption filters and the search action. Returns true on Search.
fn mods(ui: &mut egui::Ui, st: &mut PanelState, searchable: bool, unique: bool) -> bool {
    let base = ui.make_persistent_id("mods");
    ui.spacing_mut().item_spacing.y = 0.0;
    if st.filters.is_empty() {
        ui.add_space(4.0);
        ui.label(txt("No modifiers recognised.", 12.5, MUTED));
    }
    let fixed = if unique { st.filters.iter().filter(|f| !f.scalable).count() } else { 0 };
    if unique && fixed == st.filters.len() && fixed > 0 {
        ui.add_space(4.0);
        ui.label(txt("No variable rolls on this item.", 12.5, MUTED));
    }
    for (i, f) in st.filters.iter_mut().enumerate().filter(|(_, f)| !unique || f.scalable) {
        mod_row(ui, f, base.with(i));
    }
    ui.spacing_mut().item_spacing.y = 6.0;
    if fixed > 0 {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                disclosure(ui, base.with("fixed"), &format!("{fixed} fixed mod{}", plural(fixed)), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, f) in st.filters.iter_mut().enumerate().filter(|(_, f)| !f.scalable) {
                        mod_row(ui, f, base.with(i));
                    }
                });
            });
        });
    }
    unknown_lines(ui, st);
    ui.add_space(6.0);
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if !unique {
            let c = if st.ilvl_on { TEXT } else { FAINT };
            let b = egui::Button::new(txt("iLvl", 12.0, c)).frame(false);
            if ui.add(b).on_hover_text("Filter by item level").clicked() {
                st.ilvl_on = !st.ilvl_on;
            }
            ui.label(txt("\u{2265}", 12.0, FAINT));
            let on = ui.ctx().animate_bool_with_time(base.with("ilvl_on"), st.ilvl_on, 0.12);
            let r = value_chip(ui, &mut st.ilvl_min, base.with("ilvl"), "", on);
            if r.gained_focus() || r.changed() {
                st.ilvl_on = true;
            }
            ui.add_space(6.0);
        }
        let (t, c, next) = match st.corrupted {
            Tri::Any => ("any corruption", FAINT, Tri::Yes),
            Tri::Yes => ("corrupted", RED, Tri::No),
            Tri::No => ("not corrupted", GREEN, Tri::Any),
        };
        let b = egui::Button::new(txt(t, 12.0, c)).fill(if st.corrupted == Tri::Any { Color32::TRANSPARENT } else { c.gamma_multiply(0.12) }).corner_radius(4);
        if ui.add(b).on_hover_text("Click to cycle: any / corrupted / not corrupted").clicked() {
            st.corrupted = next;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let busy = matches!(st.search, Search::Searching);
            let n = st.filters.iter().filter(|f| f.enabled).count();
            let id = ui.next_auto_id();
            let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
            let fill = if hovered { ACCENT.lerp_to_gamma(Color32::WHITE, 0.12) } else { ACCENT };
            let label = if busy { "Searching\u{2026}".to_string() } else { format!("Search \u{b7} {n}") };
            let b = egui::Button::new(bold(label, 13.0, BG)).fill(fill).corner_radius(6).min_size(vec2(104.0, 28.0));
            clicked = ui
                .add_enabled(searchable && !busy, b)
                .on_hover_text(format!("Search trade with {n} mod{}", plural(n)))
                .clicked();
        });
    });
    clicked
}

fn unknown_lines(ui: &mut egui::Ui, st: &PanelState) {
    let Ok(it) = &st.item else { return };
    let n = it.unknown.len();
    if n == 0 {
        return;
    }
    let id = ui.make_persistent_id("unknown");
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.vertical(|ui| {
            disclosure(ui, id, &format!("{n} unrecognized line{}", plural(n)), |ui| {
                for u in &it.unknown {
                    ui.label(txt(&u.text, 11.5, FAINT));
                }
            });
        });
    });
}

/// Cheapest and median listing value, in exalted.
fn spread(search: &Search) -> Option<(f64, f64)> {
    let Search::Done { rows, .. } = search else { return None };
    let mut vals: Vec<f64> = rows.iter().filter_map(|r| r.value_exalted).collect();
    vals.sort_by(f64::total_cmp);
    Some((*vals.first()?, vals[vals.len() / 2]))
}

fn results(ui: &mut egui::Ui, st: &PanelState, summary: bool) {
    let search = &st.search;
    let wanted: Vec<(ModKind, String)> = st.filters.iter().filter(|f| f.enabled).map(|f| (f.kind, shape(&f.text))).collect();
    match search {
        Search::Idle => {}
        Search::Searching => {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.add(egui::Spinner::new().size(12.0).color(MUTED));
                ui.label(txt("Searching trade\u{2026}", 12.5, MUTED));
            });
        }
        Search::RateLimited(n) => status(ui, AMBER, &format!("Rate limited \u{2014} retry in {n}s")),
        Search::Failed(e) => status(ui, RED, e),
        Search::Done { total, rows } => {
            ui.add_space(2.0);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if let Some((first, mid)) = spread(search) {
                    ui.label(bold(format!("{total} listed"), 13.0, TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !summary {
                            ui.add_space(6.0);
                            ui.label(txt("cheapest first", 11.5, FAINT));
                            return;
                        }
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(6.0);
                        amount(ui, bold(num(mid), 13.0, TEXT), "ex", 16.0).on_hover_text(format!("Median of the first {}", rows.len()));
                        ui.label(txt("median", 11.5, FAINT));
                        ui.add_space(8.0);
                        amount(ui, bold(num(first), 13.0, ACCENT), "ex", 16.0);
                        ui.label(txt("from", 11.5, FAINT));
                    });
                } else {
                    ui.label(bold("No listings found", 13.0, MUTED));
                }
            });
            ui.add_space(2.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            let base = ui.make_persistent_id("listings");
            for (i, r) in rows.iter().enumerate() {
                listing(ui, r, base.with(i), st.pinned_listing == Some(i), &wanted);
            }
        }
    }
}

/// One listing: price right-aligned in its own column so amounts line up.
fn listing(ui: &mut egui::Ui, r: &Listing, id: Id, pinned: bool, wanted: &[(ModKind, String)]) {
    let hov = row_hover(ui, id);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    ui.ctx().data_mut(|d| d.insert_temp(id, rect));
    let hov = if pinned { 1.0 } else { hov };
    // A pinned row is brought into view once, so its card sits beside it.
    if pinned && !ui.ctx().data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(id.with("shown")), true)) {
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
    if resp.hovered() || pinned {
        match &r.item {
            Some(it) => item_card(ui, rect, id, r, it, wanted),
            None => {
                resp.on_hover_text(format!("Item level {}", r.item_level));
            }
        }
    }
    let p = ui.painter();
    if hov > 0.0 {
        p.rect_filled(rect, 5, Color32::from_white_alpha((hov * 9.0) as u8));
    }
    let y = rect.center().y;
    let col = rect.left() + 46.0;
    p.text(pos2(col, y), Align2::RIGHT_CENTER, num(r.amount), semi(13.0), TEXT);
    let (full, short) = currency(&r.currency);
    match icon_tex(full) {
        Some(t) => {
            let ir = Rect::from_center_size(pos2(col + 12.0, y), vec2(18.0, 18.0));
            p.image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.text(pos2(col + 4.0, y), Align2::LEFT_CENTER, short, FontId::proportional(11.5), MUTED);
        }
    }
    p.text(pos2(col + 34.0, y), Align2::LEFT_CENTER, &r.account, FontId::proportional(12.0), MUTED);
    p.text(pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, ago(r.listed_secs_ago), FontId::proportional(11.5), FAINT);
}

/// Mod text with every number replaced by `#`, to match a listed line against a filter.
fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut in_num = false;
    for c in text.chars() {
        if c.is_ascii_digit() || (in_num && c == '.') {
            if !in_num {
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

// The hover card follows the in-game tooltip's colour language (drawn with plain primitives).
const POE_GREY: Color32 = Color32::from_rgb(0x7F, 0x7F, 0x7F);
const POE_BLUE: Color32 = Color32::from_rgb(0x88, 0x88, 0xFF);
const POE_RED: Color32 = Color32::from_rgb(0xD2, 0x00, 0x00);
const POE_RULE: Color32 = Color32::from_rgb(0x9C, 0x84, 0x52);
const PREFIX: Color32 = Color32::from_rgb(0xE0, 0x6C, 0x60);
const SUFFIX: Color32 = Color32::from_rgb(0x6F, 0xA8, 0xDC);
const CARD_W: f32 = 320.0;

fn poe_rarity(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_rgb(0xC8, 0xC8, 0xC8),
        Rarity::Magic => POE_BLUE,
        Rarity::Rare => Color32::from_rgb(0xFF, 0xFF, 0x77),
        Rarity::Unique => Color32::from_rgb(0xAF, 0x60, 0x25),
        Rarity::Currency => Color32::from_rgb(0xAA, 0x9E, 0x82),
        Rarity::Gem => Color32::from_rgb(0x1B, 0xA2, 0x9B),
    }
}

fn poe_mod_color(k: ModKind) -> Color32 {
    match k {
        ModKind::Fractured => Color32::from_rgb(0xA2, 0x91, 0x62),
        ModKind::Crafted => Color32::from_rgb(0xB4, 0xB4, 0xFF),
        ModKind::Desecrated | ModKind::Veiled => Color32::from_rgb(0x7C, 0xC8, 0x8C),
        ModKind::Scourge | ModKind::Sanctum => Color32::from_rgb(0xFF, 0x6E, 0x25),
        _ => POE_BLUE,
    }
}

/// Hover card with the listed item's full details, placed beside the panel when there is room,
/// else just below the row.
fn item_card(ui: &egui::Ui, row: Rect, id: Id, l: &Listing, it: &ListedItem, wanted: &[(ModKind, String)]) {
    let screen = ui.ctx().content_rect();
    let panel = ui.max_rect();
    let (pos, pivot) = if panel.left() - 10.0 - CARD_W >= screen.left() {
        (pos2(panel.left() - 10.0, row.top()), Align2::RIGHT_TOP)
    } else if panel.right() + 10.0 + CARD_W <= screen.right() {
        (pos2(panel.right() + 10.0, row.top()), Align2::LEFT_TOP)
    } else {
        (pos2(row.right(), row.bottom() + 4.0), Align2::RIGHT_TOP)
    };
    egui::Area::new(id.with("card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .pivot(pivot)
        .constrain(true)
        .interactable(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgb(6, 6, 8))
                .stroke(Stroke::new(1.0, Color32::from_rgb(0x2E, 0x2A, 0x24)))
                .corner_radius(3)
                .shadow(egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(140) })
                .show(ui, |ui| {
                    ui.set_width(CARD_W);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    card_body(ui, l, it, wanted);
                });
        });
}

/// One centered line built from coloured parts; optional tier tag at the left edge and a
/// "matches your filter" dot at the right edge.
fn poe_line(ui: &mut egui::Ui, parts: &[(&str, Color32)], font: FontId, tier: Option<&str>, hit: bool) {
    let w = ui.available_width();
    let mut job = egui::text::LayoutJob { halign: Align::Center, ..Default::default() };
    job.wrap.max_width = w - 64.0;
    for (t, c) in parts {
        job.append(t, 0.0, egui::TextFormat::simple(font.clone(), *c));
    }
    let g = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(w, g.size().y + 3.0), Sense::hover());
    let first = rect.top() + font.size * 0.62;
    let p = ui.painter();
    p.galley(pos2(rect.center().x, rect.top()), g, TEXT);
    if let Some(t) = tier {
        let c = match t.chars().next() {
            Some('P') => PREFIX,
            Some('S') => SUFFIX,
            _ => POE_GREY,
        };
        p.text(pos2(rect.left() + 10.0, first), Align2::LEFT_CENTER, t, semi(10.0), c);
    }
    if hit {
        p.circle_filled(pos2(rect.right() - 12.0, first), 2.5, ACCENT);
    }
}

fn poe_rule(ui: &mut egui::Ui) {
    ui.add_space(5.0);
    let r = ui.available_rect_before_wrap();
    glow_rule(ui, r.left() + 24.0, r.right() - 24.0, r.top(), POE_RULE);
    ui.add_space(7.0);
}

fn card_body(ui: &mut egui::Ui, l: &Listing, it: &ListedItem, wanted: &[(ModKind, String)]) {
    // Header band in the rarity colour family: name and base on two centered lines.
    let color = poe_rarity(it.rarity);
    let title = if it.name.is_empty() { it.type_line.as_str() } else { it.name.as_str() };
    let lines: Vec<&str> = if it.name.is_empty() { vec![title] } else { vec![title, &it.type_line] };
    let fmt = |c| egui::TextFormat { font_id: semi(15.0), color: c, extra_letter_spacing: 0.4, ..Default::default() };
    let galleys: Vec<_> = lines
        .iter()
        .map(|t| {
            let mut job = egui::text::LayoutJob::single_section(t.to_string(), fmt(color));
            job.halign = Align::Center;
            ui.painter().layout_job(job)
        })
        .collect();
    let h = 14.0 + galleys.iter().map(|g| g.size().y).sum::<f32>();
    let (band, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    let shade = |f: f32| Color32::from_rgb((color.r() as f32 * f) as u8, (color.g() as f32 * f) as u8, (color.b() as f32 * f) as u8);
    let (top, bot) = (shade(0.22), shade(0.08));
    let mut m = egui::Mesh::default();
    for (pt, c) in [(band.left_top(), top), (band.right_top(), top), (band.right_bottom(), bot), (band.left_bottom(), bot)] {
        m.colored_vertex(pt, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
    for y in [band.top() + 0.5, band.bottom() - 0.5] {
        p.hline(band.x_range(), y, Stroke::new(1.0, color.gamma_multiply(0.45)));
    }
    let mut y = band.top() + 7.0;
    for g in galleys {
        let gh = g.size().y;
        p.galley(pos2(band.center().x, y), g, color);
        y += gh;
    }

    ui.add_space(8.0);
    let label = |t: &str| format!("{t}: ");
    if !it.item_class.is_empty() {
        poe_line(ui, &[(&it.item_class, POE_GREY)], FontId::proportional(12.5), None, false);
    }
    for pr in &it.properties {
        let name = label(&pr.name);
        poe_line(ui, &[(&name, POE_GREY), (&pr.value, if pr.augmented { POE_BLUE } else { TEXT })], FontId::proportional(12.5), None, false);
    }
    let ilvl = it.item_level.map(|v| v.to_string());
    let req = (!it.requirements.is_empty()).then(|| {
        it.requirements.iter().map(|(n, v)| if n == "Level" { format!("Level {v}") } else { format!("{v} {n}") }).collect::<Vec<_>>().join(", ")
    });
    if ilvl.is_some() || req.is_some() {
        poe_rule(ui);
        if let Some(v) = &ilvl {
            poe_line(ui, &[("Item Level: ", POE_GREY), (v, TEXT)], FontId::proportional(12.5), None, false);
        }
        if let Some(r) = &req {
            poe_line(ui, &[("Requires: ", POE_GREY), (r, TEXT)], FontId::proportional(12.5), None, false);
        }
    }
    let group = |k: ModKind| match k {
        ModKind::Enchant | ModKind::Rune | ModKind::AddedRune => 0,
        ModKind::Implicit => 1,
        _ => 2,
    };
    let mut last = None;
    for m in &it.mods {
        let g = group(m.kind);
        if last != Some(g) {
            poe_rule(ui);
        }
        last = Some(g);
        let sh = shape(&m.text);
        let hit = wanted.iter().any(|(k, w)| *w == sh && (*k == m.kind || (k.is_explicit_like() && m.kind.is_explicit_like())));
        poe_line(ui, &[(&m.text, poe_mod_color(m.kind))], FontId::proportional(12.5), m.tier.as_deref(), hit);
    }
    let flags: Vec<(&str, Color32)> = [
        (it.corrupted, "Corrupted", POE_RED),
        (it.unidentified, "Unidentified", POE_RED),
        (it.mirrored, "Mirrored", POE_BLUE),
    ]
    .into_iter()
    .filter(|f| f.0)
    .map(|f| (f.1, f.2))
    .collect();
    if !flags.is_empty() {
        poe_rule(ui);
        for (t, c) in flags {
            poe_line(ui, &[(t, c)], FontId::proportional(12.5), None, false);
        }
    }
    ui.add_space(9.0);

    // Listing footer, in the panel's own style.
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, LINE_HI));
    egui::Frame::new().fill(BG).corner_radius(CornerRadius { nw: 0, ne: 0, sw: 3, se: 3 }).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            amount(ui, bold(num(l.amount), 13.0, ACCENT), &l.currency, 16.0);
            ui.add_space(4.0);
            ui.label(txt(&l.account, 11.5, MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(txt(format!("{} ago", ago(l.listed_secs_ago)), 11.0, FAINT));
            });
        });
        if let Some(n) = &it.note {
            ui.label(txt(n, 11.0, FAINT));
        }
    });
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
    ui.spacing_mut().item_spacing.y = 6.0;
    let rarity = st.item.as_ref().ok().map(|it| it.rarity);
    match &st.item {
        Err(e) => status(ui, RED, &format!("Cannot read item: {e}")),
        Ok(it) => hero(ui, it, snap, &st.search),
    }
    if let Some(r) = rarity
        && matches!(r, Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique)
    {
        ui.add_space(2.0);
        search = mods(ui, st, searchable, r == Rarity::Unique);
        results(ui, st, r == Rarity::Unique);
    } else {
        unknown_lines(ui, st);
    }
    ui.add_space(8.0);
    let rr = ui.available_rect_before_wrap();
    ui.painter().hline(rr.x_range(), rr.top(), Stroke::new(1.0, LINE));
    ui.add_space(4.0);
    let raw_id = ui.make_persistent_id("raw");
    let mut cs = CollapsingState::load_with_default_open(ui.ctx(), raw_id, false);
    ui.horizontal(|ui| {
        ui.label(txt(league, 11.0, MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = egui::Button::new(txt(if cs.is_open() { "hide raw" } else { "raw text" }, 11.0, FAINT)).frame(false);
            if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                cs.toggle(ui);
            }
        });
    });
    cs.show_body_unindented(ui, |ui| {
        egui::Frame::new().fill(WELL).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&st.raw).monospace().color(MUTED)).wrap());
        });
    });
    ui.add(egui::Label::new(txt(ABOUT, 9.5, FAINT)).wrap());
    search
}

/// The panel as the overlay shows it: a popup at `pos` with its own scroll limit. Returns the
/// popup's rect and whether the user asked for a trade search.
pub fn overlay(
    ctx: &egui::Context,
    pos: egui::Pos2,
    st: &mut PanelState,
    snap: Option<&PriceSnapshot>,
    league: &str,
    advanced: bool,
) -> (Rect, bool) {
    let mut search = false;
    let shown = egui::Area::new(Id::unique("price_panel")).fixed_pos(pos).constrain(true).fade_in(false).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).fill(BG).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_width(372.0);
            if advanced {
                ui.label(txt("advanced", 10.5, FAINT));
            }
            // The scroll region gets its own max rect: the area's would be last frame's size,
            // which would keep a short panel short after its content grows.
            let h = (ctx.content_rect().bottom() - ui.cursor().top() - 24.0).clamp(160.0, 520.0);
            let r = Rect::from_min_size(ui.cursor().min, vec2(372.0, h));
            ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                egui::ScrollArea::vertical().max_height(h).show(ui, |ui| {
                    search = show(ui, st, snap, league, true);
                });
            });
        });
    });
    (shown.response.rect, search)
}

#[cfg(test)]
mod tests {
    #[allow(dead_code)]
    mod fixtures {
        include!("../parser/tests/fixtures/mod.rs");
    }

    fn query(text: &str, edit: impl FnOnce(&mut super::PanelState)) -> String {
        let data = poex2_parser::Data::load(crate::data_dir()).unwrap();
        let mut st = super::PanelState::from_text(text.into(), &data);
        edit(&mut st);
        st.trade_query(&data).unwrap().to_json().to_string()
    }

    #[test]
    fn rare_query() {
        let q = query(fixtures::RARE_ITEM, |st| {
            st.ilvl_on = true;
            st.corrupted = super::Tri::No;
        });
        // Accuracy has a local and a global id, so it becomes a "count >= 1" group (as EE2).
        assert_eq!(q, r#"{"query":{"filters":{"misc_filters":{"filters":{"corrupted":{"option":"false"},"mirrored":{"option":"false"},"sanctified":{"option":"false"}}},"type_filters":{"filters":{"ilvl":{"min":80},"rarity":{"option":"nonunique"}}}},"stats":[{"filters":[{"id":"explicit.stat_3336890334","value":{"min":39.0}},{"id":"explicit.stat_709508406","value":{"min":28.0}},{"id":"explicit.stat_1037193709","value":{"min":10.0}},{"id":"explicit.stat_1263695895","value":{"min":14.0}}],"type":"and"},{"filters":[{"id":"explicit.stat_691932474","value":{"min":51.0}},{"id":"explicit.stat_803737631","value":{"min":51.0}}],"type":"count","value":{"min":1}}],"status":{"option":"online"},"type":"Rider Bow"},"sort":{"price":"asc"}}"#);
    }

    #[test]
    fn unique_query() {
        // Only the variable rolls are on by default; fixed unique mods add nothing to a search.
        let q = query(fixtures::UNIQUE_ITEM, |_| {});
        assert_eq!(q, r#"{"query":{"filters":{},"name":"The Eternal Spark","stats":[{"filters":[{"id":"explicit.stat_4015621042","value":{"min":56.0}},{"id":"explicit.stat_1671376347","value":{"min":26.0}}],"type":"and"}],"status":{"option":"online"},"type":"Crystal Focus"},"sort":{"price":"asc"}}"#);
    }

    #[test]
    fn shape_ignores_numbers() {
        assert_eq!(super::shape("+4.4% to Critical Hit Chance"), "+#% to Critical Hit Chance");
        assert_eq!(super::shape("Adds 32 to 59 Physical Damage"), super::shape("Adds 1 to 2 Physical Damage"));
    }
}

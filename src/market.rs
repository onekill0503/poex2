//! Prices page: the price snapshot as a sortable table, split into Currency (exchange kinds) and
//! Uniques, with category chips, and a detail pane with a 7-day chart for the selected row. The
//! Flip tab (`crate::flip`) shows the exchange's hourly ranges instead.
use crate::panel;
use crate::theme::{
    self, ACCENT, AMBER, BG, Btn, FAINT, GREEN, LINE, LINE_HI, MUTED, RAISED, RED, SP_L, SP_M, TEXT, ago, amount, bold,
    caps, caps_galley, cinzel_b, currency, div_rule, div_step, icon_tex, num, row_hover, semi, spark, txt,
};
use eframe::egui::{self, Align, Align2, Color32, FontId, Id, Key, Layout, Margin, Rect, Sense, Shape, Stroke, pos2, vec2};
use poex2_types::{ExchangeSnapshot, Kind, PriceEntry, PriceSnapshot};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

pub(crate) const ROW_H: f32 = 34.0;
pub(crate) const HEAD_H: f32 = 34.0;
pub(crate) const FOOT_H: f32 = 34.0;
pub(crate) const PAD: f32 = 10.0;
/// Detail pane width: this, down to `DETAIL_MIN` in narrow windows.
pub(crate) const DETAIL_W: f32 = 340.0;
pub(crate) const DETAIL_MIN: f32 = 300.0;
pub(crate) const GAP: f32 = 16.0;
// Column widths, laid out from the right edge of the table.
const VOL_W: f32 = 64.0;
const CHANGE_W: f32 = 118.0;
/// The change column without its sparkline.
const CHANGE_NARROW: f32 = 64.0;
/// The price column: number and unit icon.
const PRICE_W: f32 = 112.0;
/// Below this name width the sparklines give their room to the name.
const NAME_MIN: f32 = 230.0;
/// Hairline between rows: between the plate and `LINE`.
const ROW_RULE: Color32 = Color32::from_rgb(0x22, 0x1A, 0x14);

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Name,
    Value,
    Change,
    Volume,
}

pub struct Market {
    pub query: String,
    /// Currency (the exchange) or Unique.
    pub tab: Kind,
    /// The Flip tab is open instead of `tab`.
    pub flip: bool,
    pub flips: crate::flip::Flip,
    category: Option<String>,
    sort: Col,
    desc: bool,
    /// Index into the snapshot's entries.
    pub selected: Option<usize>,
    /// Row index to bring into view (keyboard moves).
    reveal: Option<usize>,
    /// Table scroll offset and visible height, from the last frame.
    scroll: (f32, f32),
    /// The last `rows` result and what it was computed from: filtering and sorting thousands of
    /// entries every frame would show while hovering.
    rows_cache: Option<(RowsKey, Vec<usize>)>,
}

/// Snapshot (address, fetched_at, entries), lowercased query, tab, category, sort, descending.
type RowsKey = (usize, u64, usize, String, Kind, Option<String>, Col, bool);

impl Default for Market {
    fn default() -> Self {
        Self { query: String::new(), tab: Kind::Currency, flip: false, flips: Default::default(), category: None, sort: Col::Value, desc: true, selected: None, reveal: None, scroll: (0.0, 0.0), rows_cache: None }
    }
}

/// Friendly name for a poe.ninja category: known ones by hand, else "Unique" dropped (the tab
/// says it) and CamelCase split.
pub fn category_label(c: &str) -> String {
    match c {
        "Ritual" => "Omens & Ritual".into(),
        "LineageSupportGems" => "Lineage Gems".into(),
        "UniqueSanctumRelics" => "Relics".into(),
        "Verisium" => "Alloys & Verisium".into(),
        _ => {
            let c = c.strip_prefix("Unique").filter(|s| !s.is_empty()).unwrap_or(c);
            let mut out = String::new();
            for (i, ch) in c.chars().enumerate() {
                if i > 0 && ch.is_uppercase() {
                    out.push(' ');
                }
                out.push(ch);
            }
            out
        }
    }
}

// poe.ninja's sparkline is cumulative: each day's percent change against 7 days ago, so
// [-0.3, -0.95, ..., 8.26] for a currency up 8.26% this week. Gaps (null) keep the day before.

pub(crate) fn cumulative(e: &PriceEntry) -> Vec<f64> {
    let mut last = 0.0;
    e.sparkline
        .iter()
        .map(|v| {
            last = v.unwrap_or(last);
            last
        })
        .collect()
}

/// The week's change: the last reported point.
fn change(e: &PriceEntry) -> Option<f64> {
    e.sparkline.iter().rev().find_map(|v| *v)
}

/// Each day's own change, from consecutive cumulative points; `None` where the day is a gap.
fn daily(e: &PriceEntry) -> Vec<Option<f64>> {
    let c = cumulative(e);
    e.sparkline.iter().enumerate().map(|(k, raw)| raw.map(|_| ((1.0 + c[k] / 100.0) / (1.0 + k.checked_sub(1).map_or(0.0, |j| c[j]) / 100.0).max(1e-9) - 1.0) * 100.0)).collect()
}

pub(crate) fn exalted(snap: &PriceSnapshot, e: &PriceEntry) -> Option<f64> {
    e.value_exalted.or(snap.divine_in_exalted.map(|r| e.value_divine * r))
}

/// The price as shown: divines from 1 div up, else exalted. The Divine Orb itself reads in exalted
/// and the Exalted Orb in divines; divines when the exalted rate is unknown.
pub(crate) fn shown_price(snap: &PriceSnapshot, e: &PriceEntry) -> (f64, &'static str) {
    let name = currency(&e.name).0;
    match exalted(snap, e) {
        Some(x) if name == "Divine Orb" || (e.value_divine < 1.0 && name != "Exalted Orb") => (x, "ex"),
        _ => (e.value_divine, "div"),
    }
}

/// Worth one divine or more (the Divine Orb included, though it reads in exalted): the side of the
/// step a sorted table marks.
fn big(e: &PriceEntry) -> bool {
    e.value_divine >= 1.0
}

/// Short text unit of the base currencies (ex, div, chaos); None for other items.
pub(crate) fn unit_short(cur: &str) -> Option<&'static str> {
    match currency(cur).0 {
        "Exalted Orb" => Some("ex"),
        "Divine Orb" => Some("div"),
        "Chaos Orb" => Some("chaos"),
        _ => None,
    }
}

/// A price right-aligned at `x`: the amount, then the unit icon (the short unit name when there is
/// no icon). Returns the icon's rect, for a hover with the currency's full name.
pub(crate) fn price_cell(p: &egui::Painter, x: f32, y: f32, (v, unit): (f64, &str), font: FontId, c: Color32) -> Rect {
    match icon_tex(currency(unit).0) {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let ir = theme::icon_rect(&t, pos2(x - 8.0, y), 16.0);
            p.image(t.id(), ir, uv, Color32::WHITE);
            p.text(pos2(x - 19.0, y), Align2::RIGHT_CENTER, compact(v), font, c);
            ir
        }
        None => p.text(pos2(x, y), Align2::RIGHT_CENTER, format!("{} {}", compact(v), unit_short(unit).unwrap_or(unit)), font, c),
    }
}

pub(crate) fn compact(v: f64) -> String {
    let trim = |s: String| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if v >= 1e6 {
        trim(format!("{:.1}", v / 1e6)) + "M"
    } else if v >= 1e4 {
        format!("{:.0}k", v / 1e3)
    } else if v >= 1e3 {
        trim(format!("{:.2}", v / 1e3)) + "k"
    } else {
        num(v)
    }
}

/// Signed percent; whole numbers from 100% up so wild swings keep the column narrow.
pub(crate) fn pct(c: f64) -> String {
    if c.abs() >= 100.0 { format!("{c:+.0}%") } else { format!("{c:+.1}%") }
}

pub(crate) fn change_color(c: f64) -> Color32 {
    if c > 0.05 {
        GREEN
    } else if c < -0.05 {
        RED
    } else {
        MUTED
    }
}

/// Implied value for each of the last 8 days (oldest first: 7 days ago), ending at `now`.
fn history(e: &PriceEntry, now: f64) -> Vec<f64> {
    let c = cumulative(e);
    let end = (1.0 + c.last().copied().unwrap_or(0.0) / 100.0).max(1e-9);
    std::iter::once(0.0).chain(c).map(|p| now * (1.0 + p / 100.0) / end).collect()
}

/// Item icon when we have one, else a quiet disc with the initial (large) or nothing (small).
pub(crate) fn icon(p: &egui::Painter, center: egui::Pos2, px: f32, name: &str) {
    match icon_tex(currency(name).0) {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(t.id(), theme::icon_rect(&t, center, px), uv, Color32::WHITE);
        }
        None if px >= 28.0 => {
            theme::socket(p, center, px / 2.0);
            let initial = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_string();
            p.text(center, Align2::CENTER_CENTER, initial, semi(px * 0.42), MUTED);
        }
        None => {}
    }
}

pub(crate) fn caption(s: &str) -> egui::RichText {
    caps(s, theme::T_CAPTION - 0.5)
}

impl Market {
    /// Categories of the current tab with their row counts: "Currency" first, then by size.
    fn categories<'a>(&self, snap: &'a PriceSnapshot) -> Vec<(&'a str, usize)> {
        let mut cats: Vec<(&str, usize)> = Vec::new();
        for e in snap.entries.iter().filter(|e| e.kind == self.tab) {
            match cats.iter_mut().find(|(c, _)| *c == e.category) {
                Some((_, n)) => *n += 1,
                None => cats.push((&e.category, 1)),
            }
        }
        cats.sort_by_key(|(c, n)| (*c != "Currency", std::cmp::Reverse(*n)));
        cats
    }

    /// Rows of the current filter, sorted, as entry indices.
    fn rows(&mut self, snap: &PriceSnapshot) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let id = (std::ptr::from_ref(snap) as usize, snap.fetched_at, snap.entries.len(), q, self.tab, self.category.clone(), self.sort, self.desc);
        if let Some((k, rows)) = &self.rows_cache
            && *k == id
        {
            return rows.clone();
        }
        let q = &id.3;
        let mut rows: Vec<usize> = (0..snap.entries.len())
            .filter(|&i| {
                let e = &snap.entries[i];
                e.kind == self.tab
                    && self.category.as_ref().is_none_or(|c| *c == e.category)
                    && (q.is_empty()
                        || e.name.to_lowercase().contains(q)
                        || e.base_type.as_ref().is_some_and(|b| b.to_lowercase().contains(q)))
            })
            .collect();
        let key = |i: &usize| {
            let e = &snap.entries[*i];
            match self.sort {
                Col::Value => e.value_divine,
                Col::Change => change(e).unwrap_or(f64::MIN),
                Col::Volume => e.volume.or(e.listings.map(f64::from)).unwrap_or(-1.0),
                Col::Name => 0.0,
            }
        };
        if self.sort == Col::Name {
            rows.sort_by_cached_key(|i| snap.entries[*i].name.to_lowercase());
        } else {
            rows.sort_by(|a, b| key(a).total_cmp(&key(b)));
        }
        if self.desc {
            rows.reverse();
        }
        self.rows_cache = Some((id, rows.clone()));
        rows
    }

    pub fn show(&mut self, ui: &mut egui::Ui, snap: Option<&PriceSnapshot>, ex: Option<&ExchangeSnapshot>) {
        if snap.is_none() && ex.is_none() {
            empty(ui, "No prices yet", "Prices appear here once the price service is connected.");
            return;
        }
        let full = ui.max_rect();
        // Keeps "updated Xm ago" honest without a render loop.
        ui.ctx().request_repaint_after(Duration::from_secs(30));
        self.toolbar(ui, snap, ex);
        ui.add_space(SP_M);
        if self.flip {
            self.flips.show(ui, ex, &self.query);
            return;
        }
        let Some(snap) = snap else {
            empty(ui, "No prices yet", "Prices appear here once the price service has them.");
            return;
        };
        self.chips(ui, snap);
        ui.add_space(SP_M);
        let rows = self.rows(snap);
        if self.selected.is_none_or(|s| !rows.contains(&s)) {
            self.selected = rows.first().copied();
        }
        // First show: bring a preselected row into view.
        if self.scroll.1 == 0.0 && self.reveal.is_none() {
            self.reveal = self.selected.and_then(|s| rows.iter().position(|r| *r == s));
        }
        self.keys(ui, &rows);
        let avail = Rect::from_min_max(ui.cursor().min, full.max);
        let detail_w = (avail.width() * 0.4).clamp(DETAIL_MIN, DETAIL_W);
        let table = Rect::from_min_max(avail.min, pos2(avail.right() - detail_w - GAP, avail.bottom()));
        let detail = Rect::from_min_max(pos2(table.right() + GAP, avail.top()), avail.max);
        theme::plate(ui.painter(), table);
        theme::plate(ui.painter(), detail);
        ui.scope_builder(egui::UiBuilder::new().max_rect(table.shrink2(vec2(PAD, 1.0))), |ui| self.table(ui, snap, &rows));
        if self.selected.is_none() {
            let c = detail.center();
            theme::socket(ui.painter(), c - vec2(0.0, 26.0), 22.0);
            theme::diamond(ui.painter(), c - vec2(0.0, 26.0), 4.0, theme::FRAME);
            ui.painter().text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Nothing selected", FontId::proportional(12.5), FAINT);
        }
        if let Some(i) = self.selected {
            ui.scope_builder(egui::UiBuilder::new().max_rect(detail.shrink(2.0)), |ui| {
                ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: 4.0, ..egui::style::ScrollStyle::solid() };
                egui::ScrollArea::vertical().id_salt("detail").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new().inner_margin(Margin { left: 18, right: 18, top: 18, bottom: 16 }).show(ui, |ui| detail_pane(ui, snap, &snap.entries[i]));
                });
            });
        }
        ui.advance_cursor_after_rect(avail);
    }

    fn keys(&mut self, ui: &egui::Ui, rows: &[usize]) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let step = ui.input(|i| i.key_pressed(Key::ArrowDown) as i32 - i.key_pressed(Key::ArrowUp) as i32);
        if step == 0 || rows.is_empty() {
            return;
        }
        let at = self.selected.and_then(|s| rows.iter().position(|r| *r == s)).unwrap_or(0) as i32;
        let to = (at + step).clamp(0, rows.len() as i32 - 1) as usize;
        self.selected = Some(rows[to]);
        self.reveal = Some(to);
    }

    /// Currency / Uniques / Flip tabs on the left, search on the right.
    fn toolbar(&mut self, ui: &mut egui::Ui, snap: Option<&PriceSnapshot>, ex: Option<&ExchangeSnapshot>) {
        let count = |k: Kind| snap.map(|s| s.entries.iter().filter(|e| e.kind == k).count());
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            ui.spacing_mut().item_spacing.x = 18.0;
            for (k, label) in [(Kind::Currency, "Currency"), (Kind::Unique, "Uniques")] {
                if theme::tab(ui, label, count(k), !self.flip && self.tab == k, 18.0).clicked() && (self.flip || self.tab != k) {
                    self.flip = false;
                    self.tab = k;
                    self.category = None;
                    self.selected = None;
                    self.reveal = Some(0);
                }
            }
            if theme::tab(ui, "Flip", ex.map(|e| e.pairs.len()), self.flip, 18.0).on_hover_text("Hourly buy and sell ranges from the in-game Currency Exchange").clicked() {
                self.flip = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = if self.flip {
                    "Search pairs"
                } else if self.tab == Kind::Unique {
                    "Search uniques or base types"
                } else {
                    "Search currency"
                };
                let r = theme::input(ui, &mut self.query, Id::unique("market_search"), hint, 230.0);
                if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.query.clear();
                }
            });
        });
    }

    /// One row of category chips; those that don't fit wait behind "More".
    fn chips(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot) {
        let cats = self.categories(snap);
        let total = cats.iter().map(|(_, n)| n).sum();
        let gap = 4.0;
        let width = |ui: &egui::Ui, label: &str, n: usize| {
            let mut job = egui::text::LayoutJob::default();
            job.append(label, 0.0, egui::TextFormat::simple(FontId::proportional(12.5), TEXT));
            job.append(&n.to_string(), 6.0, egui::TextFormat::simple(FontId::proportional(11.0), TEXT));
            ui.fonts_mut(|f| f.layout_job(job)).size().x + 20.0 + gap
        };
        let more_w = 86.0;
        let mut room = ui.available_width() - width(ui, "All", total) - more_w;
        let labels: Vec<String> = cats.iter().map(|(c, _)| category_label(c)).collect();
        let mut shown: Vec<usize> = Vec::new();
        for (i, (_, n)) in cats.iter().enumerate() {
            let w = width(ui, &labels[i], *n);
            if w > room {
                break;
            }
            room -= w;
            shown.push(i);
        }
        // The active category stays visible: it takes the last slot when it lives behind "More".
        if let Some(a) = cats.iter().position(|(c, _)| self.category.as_deref() == Some(*c))
            && !shown.contains(&a)
        {
            let w = width(ui, &labels[a], cats[a].1);
            while room < w && shown.pop().map(|j| room += width(ui, &labels[j], cats[j].1)).is_some() {}
            shown.push(a);
        }
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if theme::chip(ui, "All", Some(total), self.category.is_none()).clicked() {
                pick = Some(None);
            }
            for &i in &shown {
                let (c, n) = cats[i];
                if theme::chip(ui, &labels[i], Some(n), self.category.as_deref() == Some(c)).clicked() {
                    pick = Some(Some(c.to_string()));
                }
            }
            let rest: Vec<usize> = (0..cats.len()).filter(|i| !shown.contains(i)).collect();
            if !rest.is_empty() {
                let r = theme::chip(ui, "More      ", None, false).on_hover_text(format!("{} more categories", rest.len()));
                let c = pos2(r.rect.right() - 16.0, r.rect.center().y);
                ui.painter().add(Shape::convex_polygon(vec![c + vec2(-3.5, -1.5), c + vec2(3.5, -1.5), c + vec2(0.0, 2.5)], MUTED, Stroke::NONE));
                egui::Popup::menu(&r).width(200.0).show(|ui| {
                    for i in rest {
                        let (c, n) = cats[i];
                        let mut job = egui::text::LayoutJob::default();
                        job.append(&labels[i], 0.0, egui::TextFormat::simple(FontId::proportional(12.5), TEXT));
                        job.append(&n.to_string(), 8.0, egui::TextFormat::simple(FontId::proportional(11.0), FAINT));
                        if ui.add(egui::Button::new(job).frame(false).min_size(vec2(188.0, 24.0))).clicked() {
                            pick = Some(Some(c.to_string()));
                        }
                    }
                });
            }
        });
        if let Some(c) = pick {
            self.category = c;
            self.reveal = Some(0);
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot, rows: &[usize]) {
        let w = ui.available_width();
        let full = ui.max_rect();
        let (head, _) = ui.allocate_exact_size(vec2(w, HEAD_H), Sense::hover());
        let x_vol = head.right() - 10.0;
        let x_change = x_vol - VOL_W;
        let name_x = head.left() + 42.0;
        // Narrow table: the sparklines give way first.
        let show_spark = x_change - CHANGE_W - PRICE_W - name_x >= NAME_MIN;
        let change_w = if show_spark { CHANGE_W } else { CHANGE_NARROW };
        let x_price = x_change - change_w;
        let name_w = x_price - PRICE_W - name_x;
        let unique = self.tab == Kind::Unique;
        let mut sort = None;
        let cols: [(Col, &str, f32, f32); 4] = [
            (Col::Name, "Name", name_x, name_w),
            (Col::Value, "Price", x_price, PRICE_W),
            (Col::Change, "7 days", x_change, change_w),
            (Col::Volume, if unique { "Listed" } else { "Volume" }, x_vol, VOL_W),
        ];
        for (k, (col, label, x, width)) in cols.into_iter().enumerate() {
            let on = self.sort == col;
            if sort_head(ui, head, Id::unique(("market_sort", k)), (label, x, width, col == Col::Name), on, on.then_some(self.desc)) {
                sort = Some(col);
            }
        }
        if let Some(col) = sort {
            if self.sort == col {
                self.desc = !self.desc;
            } else {
                self.sort = col;
                self.desc = col != Col::Name;
            }
        }
        ui.painter().hline(head.x_range().expand(PAD - 2.0), head.bottom() - 0.5, Stroke::new(1.0, LINE_HI));
        let body = Rect::from_min_max(pos2(full.left(), head.bottom()), pos2(full.right(), full.bottom() - FOOT_H));
        let foot = Rect::from_min_max(pos2(full.left(), body.bottom()), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            if rows.is_empty() {
                self.no_rows(ui);
                return;
            }
            let selected = self.selected;
            let mut clicked = None;
            // Sorted by price, a marked rule sits where values cross one divine; it takes a row slot.
            let step = (self.sort == Col::Value).then(|| div_step(&rows.iter().map(|&i| big(&snap.entries[i])).collect::<Vec<_>>())).flatten();
            let mut slots: Vec<Option<usize>> = rows.iter().copied().map(Some).collect();
            if let Some(k) = step {
                slots.insert(k, None);
            }
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(i) = self.reveal.take() {
                let i = if step.is_some_and(|k| i >= k) { i + 1 } else { i };
                let (off, view) = self.scroll;
                let top = i as f32 * ROW_H;
                if view == 0.0 {
                    // Height not known yet (first frame): a few rows of context above.
                    area = area.vertical_scroll_offset((top - 4.0 * ROW_H).max(0.0));
                } else if top < off {
                    area = area.vertical_scroll_offset(top);
                } else if top + ROW_H > off + view {
                    area = area.vertical_scroll_offset(top + ROW_H - view);
                }
            }
            // show_rows spaces rows by the outer item spacing: none, so row i sits at i * ROW_H.
            ui.spacing_mut().item_spacing.y = 0.0;
            let out = area.show_rows(ui, ROW_H, slots.len(), |ui, range| {
                for &slot in &slots[range] {
                    let Some(i) = slot else {
                        let k = step.unwrap_or(0);
                        div_rule(ui, ROW_H, x_price - 20.0, big(&snap.entries[rows[k]]));
                        continue;
                    };
                    let e = &snap.entries[i];
                    let id = Id::unique(("market_row", i));
                    let hov = row_hover(ui, id);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                    ui.ctx().data_mut(|d| d.insert_temp(id, r));
                    let p = ui.painter();
                    let on = selected == Some(i);
                    row_bg(p, r, on, hov);
                    let y = r.center().y;
                    icon(p, pos2(r.left() + 24.0, y), 22.0, &e.name);
                    let mut job = egui::text::LayoutJob::default();
                    let name_c = match (unique, on) {
                        (true, _) => theme::UNIQUE,
                        (false, true) => theme::GOLD_LIGHT,
                        _ => TEXT,
                    };
                    job.append(&e.name, 0.0, egui::TextFormat::simple(FontId::proportional(13.0), name_c));
                    if let Some(b) = e.base_type.as_ref().filter(|b| unique && **b != e.name) {
                        job.append(b, 8.0, egui::TextFormat::simple(FontId::proportional(12.0), FAINT));
                    }
                    job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 10.0);
                    let name = ui.fonts_mut(|f| f.layout_job(job));
                    let truncated = name.rows.first().is_some_and(|r| r.ends_with_newline) || name.size().x >= name_w - 11.0;
                    p.galley(pos2(name_x, y - name.size().y / 2.0), name, TEXT);
                    let price = shown_price(snap, e);
                    let ir = price_cell(p, x_price, y, price, semi(13.0), TEXT);
                    ui.interact(ir, id.with("unit"), Sense::hover()).on_hover_text(currency(price.1).0);
                    if let Some(c) = change(e) {
                        let col = change_color(c);
                        p.text(pos2(x_change, y), Align2::RIGHT_CENTER, pct(c), FontId::proportional(12.0), col);
                        if show_spark {
                            let sr = Rect::from_min_size(pos2(x_change - CHANGE_W + 18.0, y - 7.0), vec2(42.0, 14.0));
                            spark(p, sr, &history(e, e.value_divine), col.gamma_multiply(0.8));
                        }
                    }
                    let vol = match (unique, e.volume, e.listings) {
                        (false, Some(v), _) => compact(v),
                        (true, _, Some(n)) => compact(n as f64),
                        _ => "\u{2014}".into(),
                    };
                    p.text(pos2(x_vol, y), Align2::RIGHT_CENTER, vol, FontId::proportional(12.0), MUTED);
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let resp = if truncated { resp.on_hover_text(&e.name) } else { resp };
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
            self.scroll = (out.state.clamped_offset().y, out.inner_rect.height());
            if clicked.is_some() {
                self.selected = clicked;
            }
        });
        let total = self.categories(snap).iter().filter(|(c, _)| self.category.as_deref().is_none_or(|k| k == *c)).map(|(_, n)| n).sum();
        footer(ui, foot, snap, rows.len(), total);
    }

    /// Search (or category) has no rows: say so and offer the way back.
    fn no_rows(&mut self, ui: &mut egui::Ui) {
        ui.add_space(ui.available_height() * 0.22);
        ui.vertical_centered(|ui| {
            let q = self.query.trim().to_string();
            let within = self.category.as_deref().map(category_label);
            let title = match (&within, q.is_empty()) {
                (Some(c), false) => format!("Nothing in {c} matches \u{201C}{q}\u{201D}"),
                (None, false) => format!("Nothing matches \u{201C}{q}\u{201D}"),
                (_, true) => "Nothing here".to_string(),
            };
            ui.label(theme::disp(title, 14.0, TEXT));
            ui.add_space(4.0);
            ui.label(txt("Names and base types are searched. Try fewer letters.", 12.0, MUTED));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let clear = !q.is_empty();
                let all = within.is_some();
                let w = [clear, all].iter().filter(|b| **b).count() as f32 * 132.0;
                ui.add_space((ui.available_width() - w).max(0.0) / 2.0);
                if clear && theme::button(ui, "Clear search", Btn::Secondary, true, 124.0).clicked() {
                    self.query.clear();
                }
                if all && theme::button(ui, "All categories", Btn::Secondary, true, 124.0).clicked() {
                    self.category = None;
                }
            });
        });
    }
}

/// A sortable column head: `(label, anchor x, hit width, left-aligned)`; a currency name shows its
/// icon. `caret` is `Some(descending)` on the column that shows the sort direction. True when clicked.
pub(crate) fn sort_head(ui: &mut egui::Ui, head: Rect, id: Id, (label, x, width, left): (&str, f32, f32, bool), on: bool, caret: Option<bool>) -> bool {
    let y = head.center().y;
    let r = if left {
        Rect::from_min_size(pos2(x, head.top()), vec2(width, head.height()))
    } else {
        Rect::from_min_max(pos2(x - width + 8.0, head.top()), pos2(x, head.bottom()))
    };
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let hot = on || resp.hovered();
    let edge = match icon_tex(label) {
        Some(t) => {
            let ir = Rect::from_min_max(pos2(x - 16.0, y - 8.0), pos2(x, y + 8.0));
            let tint = if hot { Color32::WHITE } else { Color32::from_gray(160) };
            ui.painter().image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            resp.clone().on_hover_text(format!("Value in {label}s"));
            ir.left()
        }
        None => {
            let g = caps_galley(ui.painter(), label, 10.0, if hot { theme::ENGRAVE } else { theme::ENGRAVE.gamma_multiply(0.7) });
            let gx = if left { x } else { x - g.size().x };
            let (gw, gh) = (g.size().x, g.size().y);
            ui.painter().galley(pos2(gx, y - gh / 2.0), g, MUTED);
            if left { gx + gw } else { gx }
        }
    };
    if let Some(desc) = caret {
        let cx = if left { edge + 8.0 } else { edge - 8.0 };
        let d = if desc { 1.0 } else { -1.0 };
        let tri = vec![pos2(cx - 3.5, y - 1.75 * d), pos2(cx + 3.5, y - 1.75 * d), pos2(cx, y + 2.25 * d)];
        ui.painter().add(Shape::convex_polygon(tri, ACCENT, Stroke::NONE));
    }
    resp.clicked()
}

/// Table row plate: selected (raised, washed, accent edge) or hover tint, and the hairline under it.
pub(crate) fn row_bg(p: &egui::Painter, r: Rect, on: bool, hov: f32) {
    if on {
        p.rect_filled(r, 0, RAISED);
        theme::wash(p, r, ACCENT.gamma_multiply(0.10));
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.top() + 5.0), pos2(r.left() + 2.0, r.bottom() - 5.0)), 0, ACCENT);
    } else if hov > 0.0 {
        p.rect_filled(r, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 6.0) as u8));
    }
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, ROW_RULE));
}

fn footer(ui: &mut egui::Ui, r: Rect, snap: &PriceSnapshot, shown: usize, total: usize) {
    ui.painter().hline(r.x_range().expand(PAD - 2.0), r.top() + 0.5, Stroke::new(1.0, LINE_HI));
    let inner = Rect::from_min_max(pos2(r.left() + 4.0, r.top() + 1.0), pos2(r.right() - 4.0, r.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let n = if shown == total { format!("{total} items") } else { format!("{shown} of {total}") };
        ui.label(txt(n, 11.5, FAINT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let f = panel::freshness(snap);
            let (age, stale) = (f.changed_age, f.stale);
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            if stale {
                ui.label(txt(format!("{} old", ago(age)), 11.5, AMBER)).on_hover_text(format!("These prices may be out of date (checked {} ago)", ago(f.checked_age)));
                let (d, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(d.center(), 3.0, AMBER);
            } else {
                ui.label(txt(format!("updated {} ago", ago(age)), 11.5, FAINT)).on_hover_text(format!("Prices last changed {} ago; checked {} ago", ago(age), ago(f.checked_age)));
            }
            ui.label(txt(format!("{source} \u{b7}"), 11.5, FAINT)).on_hover_text(&snap.source);
        });
    });
}

pub(crate) fn empty(ui: &mut egui::Ui, title: &str, body: &str) {
    ui.add_space(ui.available_height() * 0.3);
    ui.vertical_centered(|ui| {
        ui.label(theme::disp(title, 16.0, TEXT));
        ui.add_space(4.0);
        ui.label(txt(body, 12.5, MUTED));
    });
}

/// Name and kind, the value (in divines from 1 div up, else exalted), the week's chart, then a
/// grid of facts.
fn detail_pane(ui: &mut egui::Ui, snap: &PriceSnapshot, e: &PriceEntry) {
    let w = ui.available_width();
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (r, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        theme::socket(ui.painter(), r.center(), 26.0);
        icon(ui.painter(), r.center(), 38.0, &e.name);
        ui.vertical(|ui| {
            ui.set_width(w - 66.0);
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            let c = if e.kind == Kind::Unique { theme::UNIQUE } else { TEXT };
            ui.add(egui::Label::new(egui::RichText::new(&e.name).font(cinzel_b(18.0)).color(c).extra_letter_spacing(0.4)).wrap());
            let kind = category_label(&e.category);
            let sub = match &e.base_type {
                Some(b) if e.kind == Kind::Unique && *b != e.name => format!("{b} \u{b7} {kind}"),
                _ => kind,
            };
            ui.label(txt(sub, 12.0, MUTED));
        });
    });
    ui.add_space(SP_M);
    let r = ui.available_rect_before_wrap();
    theme::ornament_rule(ui.painter(), r.x_range(), r.top() + 4.0, theme::BRONZE.gamma_multiply(0.8));
    ui.add_space(SP_L + 6.0);

    let (hero, unit) = shown_price(snap, e);
    let other = if unit == "div" { exalted(snap, e).map(|x| (x, "ex")) } else { (currency(&e.name).0 != "Divine Orb").then_some((e.value_divine, "div")) };
    let c = change(e);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        amount(ui, bold(compact(hero), theme::T_HERO, ACCENT), unit, 26.0);
        if let Some(c) = c {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::Frame::new().fill(change_color(c).gamma_multiply(0.10)).stroke(Stroke::new(1.0, change_color(c).gamma_multiply(0.3))).corner_radius(2).inner_margin(Margin::symmetric(7, 3)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(bold(pct(c), 12.5, change_color(c)));
                        ui.label(txt("7d", 11.0, change_color(c).gamma_multiply(0.7)));
                    });
                });
            });
        }
    });
    ui.add_space(4.0);
    if let Some((v, u)) = other {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(txt("\u{2248}", 12.5, FAINT));
            amount(ui, txt(compact(v), 12.5, MUTED), u, 16.0);
        });
    }
    ui.add_space(22.0);

    if !e.sparkline.is_empty() {
        ui.label(caption("Last 7 days"));
        ui.add_space(10.0);
        chart(ui, e, hero, unit);
        ui.add_space(20.0);
    }

    let (lo, hi) = history(e, hero).iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let day = daily(e).last().copied().flatten();
    let f = panel::freshness(snap);
    let (age, stale) = (f.changed_age, f.stale);
    let dash = || txt("\u{2014}", 13.0, FAINT);
    let cells: [(&str, egui::RichText, Option<&str>); 4] = [
        ("Last 24h", day.map_or_else(dash, |d| bold(format!("{d:+.1}%"), 13.0, change_color(d))), None),
        if e.sparkline.is_empty() { ("7-day range", dash(), None) } else { ("7-day range", bold(format!("{} \u{2013} {}", compact(lo), compact(hi)), 13.0, TEXT), Some(unit)) },
        match (e.kind, e.volume) {
            (Kind::Unique, _) => ("Listed", e.listings.map_or_else(dash, |n| bold(compact(n as f64), 13.0, TEXT)), None),
            (_, Some(v)) => ("Volume", bold(compact(v), 13.0, TEXT), Some("div")),
            _ => ("Volume", dash(), None),
        },
        ("Updated", bold(format!("{} ago", ago(age)), 13.0, if stale { AMBER } else { TEXT }), None),
    ];
    let r = ui.available_rect_before_wrap();
    theme::ornament_rule(ui.painter(), r.x_range(), r.top(), theme::BRONZE.gamma_multiply(0.55));
    ui.add_space(SP_L);
    egui::Grid::new("detail_stats").num_columns(2).min_col_width((w - 16.0) / 2.0).spacing(vec2(16.0, 14.0)).show(ui, |ui| {
        for (k, (label, value, cur)) in cells.into_iter().enumerate() {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.label(caption(label));
                match cur {
                    Some(c) => amount(ui, value, c, 15.0),
                    None => ui.label(value),
                };
            });
            if k % 2 == 1 {
                ui.end_row();
            }
        }
    });
    item_text(ui, e);
    ui.add_space(16.0);
    let source = snap.source.split(" (").next().unwrap_or(&snap.source);
    ui.label(txt(format!("Source: {source}"), 11.5, FAINT)).on_hover_text(&snap.source);
    if stale {
        ui.add_space(10.0);
        crate::theme::status(ui, AMBER, "Prices may be out of date.");
    }
}

/// In-game text for a currency-like item by name: `[description]` or `[description, directions]`,
/// description lines separated by "\n". From data/descriptions.json, parsed on first use.
pub(crate) fn describe(name: &str) -> Option<&'static [String]> {
    static DB: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    let db = DB.get_or_init(|| {
        let raw = crate::data_file("descriptions.json", include_bytes!("../data/descriptions.json"));
        serde_json::from_slice(&raw).inspect_err(|e| eprintln!("descriptions.json: {e}")).unwrap_or_default()
    });
    db.get(name).map(Vec::as_slice)
}

/// The item's own text under the stats, as the game's tooltip shows it: modifiers or description
/// in the magic blue, flavour text in italic amber, directions in grey. Nothing when there is none.
fn item_text(ui: &mut egui::Ui, e: &PriceEntry) {
    let desc = if e.kind == Kind::Currency { describe(&e.name).unwrap_or_default() } else { &[] };
    let text = desc.first().map_or("", String::as_str);
    let directions = desc.get(1).map_or("", String::as_str);
    let blocks: [(Vec<&str>, Color32, bool); 4] = [
        (e.implicits.iter().map(String::as_str).collect(), panel::POE_BLUE, false),
        (e.mods.iter().map(String::as_str).chain(Some(text)).filter(|t| !t.is_empty()).collect(), panel::POE_BLUE, false),
        (e.flavour.as_deref().into_iter().collect(), panel::POE_UNIQUE, true),
        (Some(directions).filter(|d| !d.is_empty()).into_iter().collect(), panel::POE_GREY, false),
    ];
    if blocks.iter().all(|b| b.0.is_empty()) {
        return;
    }
    ui.add_space(SP_L + 4.0);
    egui::Frame::new().fill(Color32::from_rgb(9, 7, 6)).stroke(Stroke::new(1.0, LINE)).inner_margin(Margin::symmetric(0, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for (k, (lines, c, italics)) in blocks.iter().filter(|b| !b.0.is_empty()).enumerate() {
            if k > 0 {
                panel::poe_rule(ui);
            }
            for l in lines {
                let w = ui.available_width();
                let mut job = egui::text::LayoutJob { halign: Align::Center, ..Default::default() };
                job.wrap.max_width = w - 28.0;
                job.append(l, 0.0, egui::TextFormat { font_id: FontId::proportional(12.5), color: *c, italics: *italics, ..Default::default() });
                let g = ui.painter().layout_job(job);
                let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 3.0), Sense::hover());
                ui.painter().galley(pos2(r.center().x, r.top()), g, *c);
            }
        }
    });
}

/// Implied value over the last 7 days, value axis on the right, daily change bars underneath and
/// day labels at the foot. Hover reads a day.
pub(crate) fn chart(ui: &mut egui::Ui, e: &PriceEntry, now_value: f64, unit: &str) {
    let vals = history(e, now_value);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 168.0), Sense::hover());
    let line_r = Rect::from_min_max(pos2(r.left() + 4.0, r.top() + 6.0), pos2(r.right() - 48.0, r.top() + 112.0));
    let bars_r = Rect::from_min_max(pos2(line_r.left(), line_r.bottom() + 12.0), pos2(line_r.right(), line_r.bottom() + 36.0));
    let p = ui.painter();
    let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let pad = ((hi - lo) * 0.12).max(hi.abs() * 0.005).max(1e-9);
    let (lo, hi) = (lo - pad, hi + pad);
    let n = vals.len();
    let at = |i: usize, v: f64| {
        let x = line_r.left() + line_r.width() * i as f32 / (n - 1).max(1) as f32;
        pos2(x, line_r.bottom() - line_r.height() * ((v - lo) / (hi - lo)) as f32)
    };
    let small = FontId::proportional(10.5);
    for v in [hi - pad, (hi + lo) / 2.0, lo + pad] {
        let y = at(0, v).y;
        p.hline(line_r.x_range(), y, Stroke::new(1.0, LINE));
        p.text(pos2(r.right(), y), Align2::RIGHT_CENTER, compact(v), small.clone(), FAINT);
    }
    let pts: Vec<_> = vals.iter().enumerate().map(|(i, v)| at(i, *v)).collect();
    let mut mesh = egui::Mesh::default();
    for (k, pt) in pts.iter().enumerate() {
        mesh.colored_vertex(*pt, ACCENT.gamma_multiply(0.16));
        mesh.colored_vertex(pos2(pt.x, line_r.bottom()), Color32::TRANSPARENT);
        if k > 0 {
            let b = (k as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(pts.clone(), Stroke::new(1.75, ACCENT)));
    if let Some(last) = pts.last() {
        theme::diamond(p, *last, 5.5, BG);
        theme::diamond(p, *last, 3.8, ACCENT);
    }
    // Daily change bars sit between the two points each day connects.
    let raw_days = daily(e);
    let days: Vec<f64> = raw_days.iter().map(|v| v.unwrap_or(0.0)).collect();
    let max = days.iter().fold(0.1_f64, |m, v| m.max(v.abs()));
    let mid = bars_r.center().y;
    p.hline(line_r.x_range(), mid, Stroke::new(1.0, LINE));
    p.text(pos2(r.right(), mid), Align2::RIGHT_CENTER, "daily", small.clone(), FAINT);
    for (i, (d, raw)) in days.iter().zip(&raw_days).enumerate() {
        let x = (pts[i].x + pts[i + 1].x) / 2.0;
        let h = ((d.abs() / max) as f32 * 11.0).max(1.0);
        let (top, bot) = if *d >= 0.0 { (mid - h, mid) } else { (mid, mid + h) };
        let c = if raw.is_none() { FAINT } else if *d >= 0.0 { GREEN } else { RED };
        p.rect_filled(Rect::from_min_max(pos2(x - 4.0, top), pos2(x + 4.0, bot)), 1, c.gamma_multiply(0.85));
    }
    let foot = bars_r.bottom() + 12.0;
    for (i, pt) in pts.iter().enumerate() {
        let back = n - 1 - i;
        let label = if back == 0 { "now".to_string() } else { format!("{back}d") };
        let align = if i == 0 { Align2::LEFT_CENTER } else if back == 0 { Align2::RIGHT_CENTER } else { Align2::CENTER_CENTER };
        p.text(pos2(pt.x, foot), align, label, small.clone(), FAINT);
    }
    if let Some(h) = resp.hover_pos() {
        let i = (((h.x - line_r.left()) / line_r.width()) * (n - 1) as f32).round().clamp(0.0, (n - 1) as f32) as usize;
        p.vline(pts[i].x, line_r.y_range(), Stroke::new(1.0, LINE_HI));
        theme::diamond(p, pts[i], 3.5, theme::GOLD_LIGHT);
        let day = n - 1 - i;
        let when = if day == 0 { "now".to_string() } else { format!("{day}d ago") };
        let delta = i.checked_sub(1).and_then(|k| raw_days.get(k).copied().flatten()).map(|d| format!(" ({d:+.1}% that day)")).unwrap_or_default();
        resp.on_hover_text_at_pointer(format!("{} {unit} \u{b7} {when}{delta}", num(vals[i])));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn div_step_marks_the_crossing_both_ways() {
        use crate::theme::div_step;
        assert_eq!(div_step(&[false, false, true, true]), Some(2));
        assert_eq!(div_step(&[true, true, false]), Some(2));
        assert_eq!(div_step(&[true, true]), None);
        assert_eq!(div_step(&[]), None);
    }

    use super::*;

    #[test]
    fn history_ends_at_current_value() {
        let e = PriceEntry {
            kind: Kind::Currency,
            category: "Currency".into(),
            id: "x".into(),
            name: "X".into(),
            base_type: None,
            value_divine: 2.0,
            value_exalted: None,
            volume: None,
            listings: None,
            sparkline: vec![Some(10.0), None, Some(-50.0)],
            icon: None,
            implicits: vec![],
            mods: vec![],
            flavour: None,
            fallback: false,
        };
        // Cumulative: +10% vs a week ago, a gap, then -50% vs a week ago.
        let h = history(&e, 2.0);
        assert_eq!(h.len(), 4);
        assert!((h[0] - 4.0).abs() < 1e-9);
        assert!((h[1] - 4.4).abs() < 1e-9);
        assert!((h[2] - 4.4).abs() < 1e-9);
        assert!((h[3] - 2.0).abs() < 1e-9);
        assert_eq!(change(&e), Some(-50.0));
        let d = daily(&e);
        assert!((d[0].unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(d[1], None);
        assert!((d[2].unwrap() - (0.5 / 1.1 - 1.0) * 100.0).abs() < 1e-9);
        assert_eq!(compact(1840.0), "1.84k");
        assert_eq!(compact(384_000.0), "384k");
    }

    #[test]
    fn rows_follow_query_and_sort() {
        let snap = crate::mock::snapshot(false);
        let mut m = Market::default();
        let all = m.rows(&snap);
        m.query = "Rune".into();
        let runes = m.rows(&snap);
        assert!(runes.len() < all.len() && runes.iter().all(|i| snap.entries[*i].name.to_lowercase().contains("rune")));
        (m.sort, m.desc) = (Col::Name, false);
        let named = m.rows(&snap);
        assert_eq!(named.len(), runes.len());
        assert!(named.windows(2).all(|w| snap.entries[w[0]].name.to_lowercase() <= snap.entries[w[1]].name.to_lowercase()));
    }

    #[test]
    fn price_unit() {
        let snap = crate::mock::snapshot(false);
        let unit = |name: &str| shown_price(&snap, snap.entries.iter().find(|e| e.name == name).unwrap());
        assert_eq!(unit("Mirror of Kalandra"), (2350.0, "div"));
        assert_eq!(unit("Omen of Whittling"), (1.6, "div"));
        let (v, u) = unit("Orb of Annulment");
        assert!(u == "ex" && (v - 0.6 * 160.0).abs() < 1e-9);
        assert_eq!(unit("Divine Orb"), (160.0, "ex"));
        assert_eq!(unit("Exalted Orb").1, "div");
        let mut e = snap.entries[3].clone();
        e.value_exalted = None;
        let no_rate = PriceSnapshot { divine_in_exalted: None, entries: vec![], ..snap.clone() };
        e.value_divine = 0.5;
        assert_eq!(shown_price(&no_rate, &e), (0.5, "div"));
    }

    #[test]
    fn descriptions() {
        let chaos = describe("Chaos Orb").unwrap();
        assert!(chaos[0].contains("Rare item") && chaos[1].starts_with("Right click"));
        assert!(describe("Greater Iron Rune").unwrap()[0].lines().count() >= 2);
        assert!(!describe("Rakiata's Flow").unwrap()[0].is_empty());
        assert!(describe("Headhunter").is_none());
    }

    #[test]
    fn category_labels() {
        assert_eq!(category_label("Ritual"), "Omens & Ritual");
        assert_eq!(category_label("UncutGems"), "Uncut Gems");
        assert_eq!(category_label("SoulCores"), "Soul Cores");
        assert_eq!(category_label("UniqueArmours"), "Armours");
        assert_eq!(category_label("Currency"), "Currency");
        assert_eq!(category_label("Unique"), "Unique");
    }
}

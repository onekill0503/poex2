//! Prices page: the price snapshot as a sortable table, split into Currency (exchange kinds) and
//! Uniques, with category chips, and a detail pane with a 7-day chart for the selected row.
use crate::panel::{
    ACCENT, AMBER, BG, FAINT, GREEN, LINE, LINE_HI, MUTED, RAISED, RED, STALE_SECS, TEXT, WELL, ago, amount, bold,
    currency, icon_tex, now, num, row_hover, semi, txt,
};
use eframe::egui::{self, Align, Align2, Color32, FontId, Id, Key, Layout, Margin, Rect, Sense, Shape, Stroke, pos2, vec2};
use poex2_types::{Kind, PriceEntry, PriceSnapshot};
use std::time::Duration;

const ROW_H: f32 = 32.0;
const HEAD_H: f32 = 28.0;
const FOOT_H: f32 = 30.0;
/// Detail pane width: this, down to `DETAIL_MIN` in narrow windows.
const DETAIL_W: f32 = 340.0;
const DETAIL_MIN: f32 = 300.0;
const GAP: f32 = 28.0;
// Column widths, laid out from the right edge of the table.
const VOL_W: f32 = 64.0;
const CHANGE_W: f32 = 118.0;
/// The change column without its sparkline.
const CHANGE_NARROW: f32 = 64.0;
const DIV_W: f32 = 64.0;
const EX_W: f32 = 76.0;
/// Below this name width the divine column, then the sparklines, give their room to the name.
const NAME_MIN: f32 = 230.0;
/// Hairline between rows: about half of `LINE`.
const ROW_RULE: Color32 = Color32::from_rgba_premultiplied(9, 9, 9, 9);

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
    category: Option<String>,
    sort: Col,
    desc: bool,
    /// Index into the snapshot's entries.
    pub selected: Option<usize>,
    /// Row index to bring into view (keyboard moves).
    reveal: Option<usize>,
    /// Table scroll offset and visible height, from the last frame.
    scroll: (f32, f32),
}

impl Default for Market {
    fn default() -> Self {
        Self { query: String::new(), tab: Kind::Currency, category: None, sort: Col::Value, desc: true, selected: None, reveal: None, scroll: (0.0, 0.0) }
    }
}

/// Friendly name for a poe.ninja category: known ones by hand, else "Unique" dropped (the tab
/// says it) and CamelCase split.
pub fn category_label(c: &str) -> String {
    match c {
        "Ritual" => "Omens & Ritual".into(),
        "LineageSupportGems" => "Lineage Gems".into(),
        "UniqueSanctumRelics" => "Relics".into(),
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

fn cumulative(e: &PriceEntry) -> Vec<f64> {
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

fn exalted(snap: &PriceSnapshot, e: &PriceEntry) -> Option<f64> {
    e.value_exalted.or(snap.divine_in_exalted.map(|r| e.value_divine * r))
}

fn compact(v: f64) -> String {
    let trim = |s: String| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if v >= 1e6 {
        trim(format!("{:.1}", v / 1e6)) + "M"
    } else if v >= 1e4 {
        format!("{:.0}k", v / 1e3)
    } else if v >= 1e3 {
        trim(format!("{:.1}", v / 1e3)) + "k"
    } else {
        num(v)
    }
}

/// Large values with thousands separators: 376,000.
fn grouped(v: f64) -> String {
    if v < 1e4 {
        return num(v);
    }
    let digits = format!("{:.0}", v);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Signed percent; whole numbers from 100% up so wild swings keep the column narrow.
fn pct(c: f64) -> String {
    if c.abs() >= 100.0 { format!("{c:+.0}%") } else { format!("{c:+.1}%") }
}

fn change_color(c: f64) -> Color32 {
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
fn icon(p: &egui::Painter, center: egui::Pos2, px: f32, name: &str) {
    match icon_tex(currency(name).0) {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(t.id(), Rect::from_center_size(center, vec2(px, px)), uv, Color32::WHITE);
        }
        None if px >= 28.0 => {
            p.circle_filled(center, px / 2.0, RAISED);
            let initial = name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_string();
            p.text(center, Align2::CENTER_CENTER, initial, semi(px * 0.42), MUTED);
        }
        None => {}
    }
}

fn spark(p: &egui::Painter, r: Rect, vals: &[f64], color: Color32) {
    if vals.len() < 2 {
        return;
    }
    let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let span = (hi - lo).max(hi.abs() * 0.01).max(1e-9);
    let pts: Vec<_> = vals
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = r.left() + r.width() * i as f32 / (vals.len() - 1) as f32;
            let y = r.bottom() - r.height() * ((v - lo) / span) as f32;
            pos2(x, y)
        })
        .collect();
    p.add(Shape::line(pts, Stroke::new(1.25, color)));
}

/// Uppercase caption, slightly tracked.
fn caption(s: &str) -> egui::RichText {
    txt(s.to_uppercase(), 10.5, FAINT).extra_letter_spacing(0.6)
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
    fn rows(&self, snap: &PriceSnapshot) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut rows: Vec<usize> = (0..snap.entries.len())
            .filter(|&i| {
                let e = &snap.entries[i];
                e.kind == self.tab
                    && self.category.as_ref().is_none_or(|c| *c == e.category)
                    && (q.is_empty()
                        || e.name.to_lowercase().contains(&q)
                        || e.base_type.as_ref().is_some_and(|b| b.to_lowercase().contains(&q)))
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
            rows.sort_by_key(|i| snap.entries[*i].name.to_lowercase());
        } else {
            rows.sort_by(|a, b| key(a).total_cmp(&key(b)));
        }
        if self.desc {
            rows.reverse();
        }
        rows
    }

    pub fn show(&mut self, ui: &mut egui::Ui, snap: Option<&PriceSnapshot>) {
        let Some(snap) = snap else {
            empty(ui, "No prices yet", "Prices appear here once the price service is connected.");
            return;
        };
        let full = ui.max_rect();
        // Keeps "updated Xm ago" honest without a render loop.
        ui.ctx().request_repaint_after(Duration::from_secs(30));
        self.toolbar(ui, snap);
        ui.add_space(12.0);
        self.chips(ui, snap);
        ui.add_space(16.0);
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
        ui.painter().vline(table.right() + GAP / 2.0, avail.y_range(), Stroke::new(1.0, LINE));
        ui.scope_builder(egui::UiBuilder::new().max_rect(table), |ui| self.table(ui, snap, &rows));
        if let Some(i) = self.selected {
            ui.scope_builder(egui::UiBuilder::new().max_rect(detail), |ui| {
                egui::ScrollArea::vertical().id_salt("detail").auto_shrink([false, false]).show(ui, |ui| detail_pane(ui, snap, &snap.entries[i]));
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

    /// Currency / Uniques switch on the left, search on the right.
    fn toolbar(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot) {
        let count = |k: Kind| snap.entries.iter().filter(|e| e.kind == k).count();
        ui.horizontal(|ui| {
            ui.set_min_height(32.0);
            let mut tab = self.tab;
            segmented(ui, &mut tab, &[(Kind::Currency, "Currency", count(Kind::Currency)), (Kind::Unique, "Uniques", count(Kind::Unique))]);
            if tab != self.tab {
                self.tab = tab;
                self.category = None;
                self.selected = None;
                self.reveal = Some(0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let frame = egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(6).inner_margin(Margin::symmetric(10, 7));
                let hint = if self.tab == Kind::Unique { "Search uniques or base types" } else { "Search currency" };
                let r = ui.add(egui::TextEdit::singleline(&mut self.query).frame(frame).hint_text(txt(hint, 12.5, FAINT)).font(FontId::proportional(12.5)).desired_width(230.0));
                if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.query.clear();
                }
            });
        });
    }

    fn chips(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot) {
        let cats = self.categories(snap);
        let total = cats.iter().map(|(_, n)| n).sum();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
            ui.spacing_mut().button_padding = vec2(9.0, 3.0);
            let mut pick = None;
            if chip(ui, "All", total, self.category.is_none()) {
                pick = Some(None);
            }
            for (c, n) in &cats {
                if chip(ui, &category_label(c), *n, self.category.as_deref() == Some(*c)) {
                    pick = Some(Some(c.to_string()));
                }
            }
            if let Some(c) = pick {
                self.category = c;
                self.reveal = Some(0);
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot, rows: &[usize]) {
        let w = ui.available_width();
        let full = ui.max_rect();
        let (head, _) = ui.allocate_exact_size(vec2(w, HEAD_H), Sense::hover());
        let x_vol = head.right() - 10.0;
        let x_change = x_vol - VOL_W;
        let name_x = head.left() + 42.0;
        // Narrow table: the divine column goes first, then the sparklines.
        let show_div = x_change - CHANGE_W - DIV_W - EX_W - name_x >= NAME_MIN;
        let show_spark = x_change - CHANGE_W - EX_W - name_x >= NAME_MIN;
        let change_w = if show_spark { CHANGE_W } else { CHANGE_NARROW };
        let x_div = x_change - change_w;
        let x_ex = if show_div { x_div - DIV_W } else { x_div };
        let name_w = x_ex - EX_W - name_x;
        let unique = self.tab == Kind::Unique;
        let mut sort = None;
        let font = FontId::proportional(10.5);
        // (column, label or currency icon, anchor x, hit width); value columns show their unit as an icon.
        let mut cols: Vec<(Col, &str, f32, f32)> = vec![(Col::Name, "Name", name_x, name_w), (Col::Value, "Exalted Orb", x_ex, EX_W)];
        if show_div {
            cols.push((Col::Value, "Divine Orb", x_div, DIV_W));
        }
        cols.push((Col::Change, "7 days", x_change, change_w));
        cols.push((Col::Volume, if unique { "Listed" } else { "Volume" }, x_vol, VOL_W));
        let y = head.center().y;
        for (k, (col, label, x, width)) in cols.into_iter().enumerate() {
            let left = col == Col::Name;
            let r = if left {
                Rect::from_min_size(pos2(x, head.top()), vec2(width, head.height()))
            } else {
                Rect::from_min_max(pos2(x - width + 8.0, head.top()), pos2(x, head.bottom()))
            };
            let resp = ui.interact(r, Id::unique(("market_sort", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.sort == col;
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
                    let align = if left { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
                    let t = ui.painter().text(pos2(x, y), align, label.to_uppercase(), font.clone(), if hot { MUTED } else { FAINT });
                    if left { t.right() } else { t.left() }
                }
            };
            // One caret per sort: the exalted column carries it for value.
            if on && !(col == Col::Value && label == "Divine Orb") {
                let cx = if left { edge + 8.0 } else { edge - 8.0 };
                let d = if self.desc { 1.0 } else { -1.0 };
                let tri = vec![pos2(cx - 3.5, y - 1.75 * d), pos2(cx + 3.5, y - 1.75 * d), pos2(cx, y + 2.25 * d)];
                ui.painter().add(Shape::convex_polygon(tri, ACCENT, Stroke::NONE));
            }
            if resp.clicked() {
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
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0, LINE));
        let body = Rect::from_min_max(pos2(full.left(), head.bottom()), pos2(full.right(), full.bottom() - FOOT_H));
        let foot = Rect::from_min_max(pos2(full.left(), body.bottom()), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            if rows.is_empty() {
                self.no_rows(ui);
                return;
            }
            let selected = self.selected;
            let mut clicked = None;
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(i) = self.reveal.take() {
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
            let out = area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for &i in &rows[range] {
                    let e = &snap.entries[i];
                    let id = Id::unique(("market_row", i));
                    let hov = row_hover(ui, id);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                    ui.ctx().data_mut(|d| d.insert_temp(id, r));
                    let p = ui.painter();
                    let on = selected == Some(i);
                    if on {
                        p.rect_filled(r.shrink2(vec2(0.0, 1.0)), 6, RAISED);
                        p.rect_filled(Rect::from_min_max(pos2(r.left() + 3.0, r.top() + 9.0), pos2(r.left() + 5.0, r.bottom() - 9.0)), 1, ACCENT);
                    } else {
                        if hov > 0.0 {
                            p.rect_filled(r.shrink2(vec2(0.0, 1.0)), 6, Color32::from_white_alpha((hov * 7.0) as u8));
                        }
                        p.hline(name_x..=r.right(), r.bottom() - 0.5, Stroke::new(1.0, ROW_RULE));
                    }
                    let y = r.center().y;
                    icon(p, pos2(r.left() + 24.0, y), 22.0, &e.name);
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&e.name, 0.0, egui::TextFormat::simple(FontId::proportional(13.0), TEXT));
                    if let Some(b) = e.base_type.as_ref().filter(|b| unique && **b != e.name) {
                        job.append(b, 8.0, egui::TextFormat::simple(FontId::proportional(12.0), FAINT));
                    }
                    job.wrap = egui::text::TextWrapping::truncate_at_width(name_w - 10.0);
                    let name = ui.fonts_mut(|f| f.layout_job(job));
                    let truncated = name.rows.first().is_some_and(|r| r.ends_with_newline) || name.size().x >= name_w - 11.0;
                    p.galley(pos2(name_x, y - name.size().y / 2.0), name, TEXT);
                    if let Some(x) = exalted(snap, e) {
                        p.text(pos2(x_ex, y), Align2::RIGHT_CENTER, compact(x), semi(13.0), TEXT);
                    }
                    if show_div {
                        p.text(pos2(x_div, y), Align2::RIGHT_CENTER, compact(e.value_divine), FontId::proportional(12.0), MUTED);
                    }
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
            ui.label(bold(title, 14.0, TEXT));
            ui.add_space(4.0);
            ui.label(txt("Names and base types are searched. Try fewer letters.", 12.0, MUTED));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let clear = !q.is_empty();
                let all = within.is_some();
                let w = [clear, all].iter().filter(|b| **b).count() as f32 * 132.0;
                ui.add_space((ui.available_width() - w).max(0.0) / 2.0);
                let b = |s: &str| egui::Button::new(txt(s, 12.5, TEXT)).fill(RAISED).stroke(Stroke::new(1.0, LINE_HI)).corner_radius(6).min_size(vec2(124.0, 28.0));
                if clear && ui.add(b("Clear search")).clicked() {
                    self.query.clear();
                }
                if all && ui.add(b("All categories")).clicked() {
                    self.category = None;
                }
            });
        });
    }
}

/// Count, divine rate and freshness under the table.
fn footer(ui: &mut egui::Ui, r: Rect, snap: &PriceSnapshot, shown: usize, total: usize) {
    ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, LINE));
    let inner = Rect::from_min_max(pos2(r.left() + 4.0, r.top() + 1.0), pos2(r.right() - 4.0, r.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let n = if shown == total { format!("{total} items") } else { format!("{shown} of {total}") };
        ui.label(txt(n, 11.5, FAINT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (age, stale) = stale_age(snap);
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            if stale {
                ui.label(txt(format!("{} old", ago(age)), 11.5, AMBER)).on_hover_text("These prices may be out of date");
                let (d, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(d.center(), 3.0, AMBER);
            } else {
                ui.label(txt(format!("updated {} ago", ago(age)), 11.5, FAINT));
            }
            ui.label(txt(format!("{source} \u{b7}"), 11.5, FAINT)).on_hover_text(&snap.source);
            if let Some(rate) = snap.divine_in_exalted {
                ui.add_space(14.0);
                amount(ui, txt(num(rate), 12.0, MUTED), "ex", 15.0);
                ui.label(txt("=", 11.5, FAINT));
                amount(ui, txt("1", 12.0, MUTED), "div", 15.0);
            }
        });
    });
}

/// Two-option switch; `opts` is (value, label, count).
fn segmented(ui: &mut egui::Ui, value: &mut Kind, opts: &[(Kind, &str, usize)]) {
    egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(8).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (k, label, n) in opts {
            let on = *value == *k;
            let mut job = egui::text::LayoutJob::default();
            job.append(label, 0.0, egui::TextFormat::simple(if on { semi(13.0) } else { FontId::proportional(13.0) }, if on { TEXT } else { MUTED }));
            job.append(&n.to_string(), 7.0, egui::TextFormat::simple(FontId::proportional(11.5), FAINT));
            let b = egui::Button::new(job)
                .fill(if on { RAISED } else { Color32::TRANSPARENT })
                .stroke(if on { Stroke::new(1.0, LINE_HI) } else { Stroke::NONE })
                .corner_radius(5)
                .min_size(vec2(112.0, 26.0));
            if ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *value = *k;
            }
        }
    });
}

fn chip(ui: &mut egui::Ui, label: &str, n: usize, on: bool) -> bool {
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, egui::TextFormat::simple(FontId::proportional(12.0), if on { TEXT } else { MUTED }));
    job.append(&n.to_string(), 6.0, egui::TextFormat::simple(FontId::proportional(11.0), FAINT));
    let b = egui::Button::new(job)
        .fill(if on { RAISED } else { Color32::TRANSPARENT })
        .stroke(if on { Stroke::new(1.0, LINE_HI) } else { Stroke::NONE })
        .corner_radius(6)
        .min_size(vec2(0.0, 26.0));
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn empty(ui: &mut egui::Ui, title: &str, body: &str) {
    ui.add_space(ui.available_height() * 0.3);
    ui.vertical_centered(|ui| {
        ui.label(bold(title, 15.0, TEXT));
        ui.add_space(2.0);
        ui.label(txt(body, 12.0, MUTED));
    });
}

fn stale_age(snap: &PriceSnapshot) -> (u64, bool) {
    let age = now().saturating_sub(snap.fetched_at);
    (age, age > STALE_SECS)
}

/// Name and kind, the value (in divines from 1 div up, else exalted), the week's chart, then a
/// grid of facts.
fn detail_pane(ui: &mut egui::Ui, snap: &PriceSnapshot, e: &PriceEntry) {
    let w = ui.available_width();
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        icon(ui.painter(), r.center(), 40.0, &e.name);
        ui.vertical(|ui| {
            ui.set_width(w - 52.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(bold(&e.name, 16.0, TEXT)).wrap());
            let kind = category_label(&e.category);
            let sub = match &e.base_type {
                Some(b) if e.kind == Kind::Unique && *b != e.name => format!("{b} \u{b7} {kind}"),
                _ => kind,
            };
            ui.label(txt(sub, 12.0, FAINT));
        });
    });
    ui.add_space(20.0);

    let ex = exalted(snap, e);
    let is_div = currency(&e.name).0 == "Divine Orb";
    let in_div = ex.is_none() || (e.value_divine >= 1.0 && !is_div) || currency(&e.name).0 == "Exalted Orb";
    let (hero, unit, other) = if in_div { (e.value_divine, "div", ex.map(|x| (x, "ex"))) } else { (ex.unwrap_or_default(), "ex", (!is_div).then_some((e.value_divine, "div"))) };
    let c = change(e);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        amount(ui, bold(grouped(hero), 30.0, ACCENT), unit, 26.0);
        if let Some(c) = c {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::Frame::new().fill(change_color(c).gamma_multiply(0.12)).corner_radius(5).inner_margin(Margin::symmetric(7, 3)).show(ui, |ui| {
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
            amount(ui, txt(grouped(v), 12.5, MUTED), u, 16.0);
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
    let (age, stale) = stale_age(snap);
    let dash = || txt("\u{2014}", 13.0, FAINT);
    let cells: [(&str, egui::RichText); 4] = [
        ("Last 24h", day.map_or_else(dash, |d| bold(format!("{d:+.1}%"), 13.0, change_color(d)))),
        ("7-day range", if e.sparkline.is_empty() { dash() } else { bold(format!("{} \u{2013} {} {unit}", compact(lo), compact(hi)), 13.0, TEXT) }),
        if e.kind == Kind::Unique {
            ("Listed", e.listings.map_or_else(dash, |n| bold(compact(n as f64), 13.0, TEXT)))
        } else {
            ("Volume", e.volume.map_or_else(dash, |v| bold(format!("{} div", compact(v)), 13.0, TEXT)))
        },
        ("Updated", bold(format!("{} ago", ago(age)), 13.0, if stale { AMBER } else { TEXT })),
    ];
    ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, LINE));
    ui.add_space(14.0);
    egui::Grid::new("detail_stats").num_columns(2).min_col_width((w - 16.0) / 2.0).spacing(vec2(16.0, 14.0)).show(ui, |ui| {
        for (k, (label, value)) in cells.into_iter().enumerate() {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(caption(label));
                ui.label(value);
            });
            if k % 2 == 1 {
                ui.end_row();
            }
        }
    });
    ui.add_space(16.0);
    let source = snap.source.split(" (").next().unwrap_or(&snap.source);
    ui.label(txt(format!("Source: {source}"), 11.5, FAINT)).on_hover_text(&snap.source);
    if stale {
        ui.add_space(10.0);
        crate::panel::status(ui, AMBER, "Prices are more than 3 hours old.");
    }
}

/// Implied value over the last 7 days, value axis on the right, daily change bars underneath and
/// day labels at the foot. Hover reads a day.
fn chart(ui: &mut egui::Ui, e: &PriceEntry, now_value: f64, unit: &str) {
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
    // Three value ticks: top, middle, bottom of the data.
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
        p.circle_filled(*last, 4.0, BG);
        p.circle_filled(*last, 2.75, ACCENT);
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
        p.circle_filled(pts[i], 2.75, TEXT);
        let day = n - 1 - i;
        let when = if day == 0 { "now".to_string() } else { format!("{day}d ago") };
        let delta = i.checked_sub(1).and_then(|k| raw_days.get(k).copied().flatten()).map(|d| format!(" ({d:+.1}% that day)")).unwrap_or_default();
        resp.on_hover_text_at_pointer(format!("{} {unit} \u{b7} {when}{delta}", num(vals[i])));
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(compact(1840.0), "1.8k");
        assert_eq!(compact(384_000.0), "384k");
        assert_eq!(grouped(376_000.0), "376,000");
        assert_eq!(grouped(67.2), "67.2");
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

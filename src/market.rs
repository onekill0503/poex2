//! Currency page: the exchange part of a price snapshot as a sortable table, with a 7-day
//! chart for the selected row.
use crate::panel::{
    ACCENT, AMBER, BG, FAINT, GREEN, LINE, LINE_HI, MUTED, RAISED, RED, STALE_SECS, TEXT, WELL, ago, amount, bold,
    currency, icon_tex, now, num, row_hover, semi, txt,
};
use eframe::egui::{self, Align, Align2, Color32, FontId, Id, Key, Layout, Margin, Rect, Sense, Shape, Stroke, pos2, vec2};
use poex2_types::{Kind, PriceEntry, PriceSnapshot};
use std::time::Duration;

const ROW_H: f32 = 30.0;
const DETAIL_W: f32 = 236.0;
// Column widths from the right edge of the table.
const VOL_W: f32 = 52.0;
const CHANGE_W: f32 = 100.0;
const DIV_W: f32 = 52.0;
const EX_W: f32 = 62.0;

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Name,
    Value,
    Change,
    Volume,
}

pub struct Market {
    query: String,
    category: Option<String>,
    sort: Col,
    desc: bool,
    /// Index into the snapshot's entries.
    pub selected: Option<usize>,
}

impl Default for Market {
    fn default() -> Self {
        Self { query: String::new(), category: None, sort: Col::Value, desc: true, selected: None }
    }
}

/// Sum of the daily changes, as the price panel shows it.
fn change(e: &PriceEntry) -> Option<f64> {
    (!e.sparkline.is_empty()).then(|| e.sparkline.iter().flatten().sum())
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

fn change_color(c: f64) -> Color32 {
    if c > 0.05 {
        GREEN
    } else if c < -0.05 {
        RED
    } else {
        MUTED
    }
}

/// Implied value for each of the last 8 days (oldest first), ending at `now`.
fn history(e: &PriceEntry, now: f64) -> Vec<f64> {
    let mut v = vec![1.0];
    for d in &e.sparkline {
        let last = *v.last().unwrap_or(&1.0);
        v.push(last * (1.0 + d.unwrap_or(0.0) / 100.0));
    }
    let end = *v.last().unwrap_or(&1.0);
    v.iter().map(|p| p / end * now).collect()
}

/// Currency icon when we have one, else a quiet ring of the same size.
fn icon(p: &egui::Painter, center: egui::Pos2, px: f32, name: &str) {
    match icon_tex(currency(name).0) {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(t.id(), Rect::from_center_size(center, vec2(px, px)), uv, Color32::WHITE);
        }
        // Large: a neutral disc with the initial; small: a quiet dot.
        None if px >= 28.0 => {
            p.circle_filled(center, px / 2.0, RAISED);
            let initial = name.chars().next().unwrap_or('?').to_string();
            p.text(center, Align2::CENTER_CENTER, initial, semi(px * 0.42), MUTED);
        }
        None => {
            p.circle_filled(center, 3.0, FAINT.gamma_multiply(0.7));
        }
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

impl Market {
    /// Rows of the current filter, sorted, as entry indices.
    fn rows(&self, snap: &PriceSnapshot) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut rows: Vec<usize> = (0..snap.entries.len())
            .filter(|&i| {
                let e = &snap.entries[i];
                e.kind == Kind::Currency
                    && self.category.as_ref().is_none_or(|c| *c == e.category)
                    && (q.is_empty() || e.name.to_lowercase().contains(&q))
            })
            .collect();
        let key = |i: &usize| {
            let e = &snap.entries[*i];
            match self.sort {
                Col::Value => e.value_divine,
                Col::Change => change(e).unwrap_or(f64::MIN),
                Col::Volume => e.volume.unwrap_or(-1.0),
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
            empty(ui, "No market data yet", "Prices appear here once the price service is connected.");
            return;
        };
        let full = ui.max_rect();
        // Keeps "updated Xm ago" honest without a render loop.
        ui.ctx().request_repaint_after(Duration::from_secs(30));
        header(ui, snap);
        ui.add_space(14.0);
        self.toolbar(ui, snap);
        ui.add_space(10.0);
        let rows = self.rows(snap);
        if self.selected.is_none_or(|s| !rows.contains(&s)) {
            self.selected = rows.first().copied();
        }
        self.keys(ui, &rows);
        let avail = Rect::from_min_max(ui.cursor().min, full.max);
        let table = Rect::from_min_max(avail.min, pos2(avail.right() - DETAIL_W - 20.0, avail.bottom()));
        let detail = Rect::from_min_max(pos2(table.right() + 20.0, avail.top()), avail.max);
        ui.painter().vline(table.right() + 10.0, avail.y_range(), Stroke::new(1.0, LINE));
        ui.scope_builder(egui::UiBuilder::new().max_rect(table), |ui| self.table(ui, snap, &rows));
        ui.scope_builder(egui::UiBuilder::new().max_rect(detail), |ui| match self.selected {
            Some(i) => detail_pane(ui, snap, &snap.entries[i]),
            None => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.label(txt("Select a row", 12.0, FAINT)));
            }
        });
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
        self.selected = Some(rows[(at + step).clamp(0, rows.len() as i32 - 1) as usize]);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot) {
        let mut cats: Vec<(&str, usize)> = Vec::new();
        for e in snap.entries.iter().filter(|e| e.kind == Kind::Currency) {
            match cats.iter_mut().find(|(c, _)| *c == e.category) {
                Some((_, n)) => *n += 1,
                None => cats.push((&e.category, 1)),
            }
        }
        let total = cats.iter().map(|(_, n)| n).sum();
        ui.horizontal_wrapped(|ui| {
            let frame = egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(5).inner_margin(Margin::symmetric(8, 5));
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .frame(frame)
                    .hint_text(txt("Search currency", 12.5, FAINT))
                    .font(FontId::proportional(12.5))
                    .desired_width(150.0),
            );
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().button_padding = vec2(7.0, 3.0);
            let mut pick = None;
            if chip(ui, "All", total, self.category.is_none()) {
                pick = Some(None);
            }
            for (c, n) in &cats {
                if chip(ui, c, *n, self.category.as_deref() == Some(*c)) {
                    pick = Some(Some(c.to_string()));
                }
            }
            if let Some(c) = pick {
                self.category = c;
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot, rows: &[usize]) {
        let w = ui.available_width();
        let (head, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        let x_vol = head.right() - 8.0;
        let x_change = x_vol - VOL_W;
        let x_div = x_change - CHANGE_W;
        let x_ex = x_div - DIV_W;
        let mut sort = None;
        let font = FontId::proportional(10.0);
        // (column, label or currency icon, anchor x, hit width); value columns show their unit as an icon.
        let cols: [(Col, &str, f32, f32); 5] = [
            (Col::Name, "NAME", head.left() + 38.0, x_ex - EX_W - head.left() - 38.0),
            (Col::Value, "Exalted Orb", x_ex, EX_W),
            (Col::Value, "Divine Orb", x_div, DIV_W),
            (Col::Change, "7 DAYS", x_change, CHANGE_W),
            (Col::Volume, "VOLUME", x_vol, VOL_W),
        ];
        for (k, (col, label, x, width)) in cols.into_iter().enumerate() {
            let left = col == Col::Name;
            let r = if left {
                Rect::from_min_size(pos2(x, head.top()), vec2(width, head.height()))
            } else {
                Rect::from_min_max(pos2(x - width + 8.0, head.top()), pos2(x, head.bottom()))
            };
            let resp = ui.interact(r, Id::unique(("market_sort", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.sort == col;
            let c = if on || resp.hovered() { MUTED } else { FAINT };
            let y = head.center().y;
            let edge = match icon_tex(label) {
                Some(t) => {
                    let ir = Rect::from_min_max(pos2(x - 15.0, y - 7.5), pos2(x, y + 7.5));
                    let tint = if on || resp.hovered() { Color32::WHITE } else { Color32::from_gray(170) };
                    ui.painter().image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
                    resp.clone().on_hover_text(format!("Value in {label}s"));
                    ir.left()
                }
                None => {
                    let align = if left { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
                    let t = ui.painter().text(pos2(x, y), align, label, font.clone(), c);
                    if left { t.right() } else { t.left() }
                }
            };
            // One caret per sorted column (the first value column carries it).
            if on && !(col == Col::Value && k == 2) {
                let cx = if left { edge + 7.0 } else { edge - 7.0 };
                let d = if self.desc { 1.0 } else { -1.0 };
                let tri = vec![pos2(cx - 3.0, y - 1.5 * d), pos2(cx + 3.0, y - 1.5 * d), pos2(cx, y + 2.0 * d)];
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
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, LINE));
        if rows.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(txt(format!("No currency matches \u{201C}{}\u{201D}.", self.query.trim()), 12.0, MUTED)));
            return;
        }
        let selected = self.selected;
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW_H, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for &i in &rows[range] {
                let e = &snap.entries[i];
                let id = Id::unique(("market_row", i));
                let hov = row_hover(ui, id);
                let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                ui.ctx().data_mut(|d| d.insert_temp(id, r));
                let p = ui.painter();
                let on = selected == Some(i);
                if on {
                    p.rect_filled(r, 5, RAISED);
                    p.rect_filled(Rect::from_min_max(pos2(r.left() + 3.0, r.top() + 8.0), pos2(r.left() + 5.0, r.bottom() - 8.0)), 1, ACCENT);
                } else if hov > 0.0 {
                    p.rect_filled(r, 5, Color32::from_white_alpha((hov * 7.0) as u8));
                }
                let y = r.center().y;
                icon(p, pos2(r.left() + 24.0, y), 20.0, &e.name);
                let name_w = x_ex - EX_W - r.left() - 44.0;
                let mut job = egui::text::LayoutJob::simple_singleline(e.name.clone(), FontId::proportional(13.0), TEXT);
                job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
                let name = ui.fonts_mut(|f| f.layout_job(job));
                p.galley(pos2(r.left() + 38.0, y - name.size().y / 2.0), name, TEXT);
                if let Some(x) = exalted(snap, e) {
                    p.text(pos2(x_ex, y), Align2::RIGHT_CENTER, compact(x), semi(13.0), TEXT);
                }
                p.text(pos2(x_div, y), Align2::RIGHT_CENTER, compact(e.value_divine), FontId::proportional(12.0), MUTED);
                if let Some(c) = change(e) {
                    let col = change_color(c);
                    p.text(pos2(x_change, y), Align2::RIGHT_CENTER, format!("{c:+.1}%"), FontId::proportional(12.0), col);
                    let sr = Rect::from_min_size(pos2(x_change - CHANGE_W + 10.0, y - 7.0), vec2(40.0, 14.0));
                    spark(p, sr, &history(e, e.value_divine), col.gamma_multiply(0.85));
                }
                let vol = e.volume.map_or("\u{2014}".to_string(), compact);
                p.text(pos2(x_vol, y), Align2::RIGHT_CENTER, vol, FontId::proportional(12.0), MUTED);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    clicked = Some(i);
                }
            }
        });
        if clicked.is_some() {
            self.selected = clicked;
        }
    }
}

fn chip(ui: &mut egui::Ui, label: &str, n: usize, on: bool) -> bool {
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, egui::TextFormat::simple(FontId::proportional(12.0), if on { TEXT } else { MUTED }));
    job.append(&n.to_string(), 5.0, egui::TextFormat::simple(FontId::proportional(11.0), FAINT));
    let b = egui::Button::new(job)
        .fill(if on { RAISED } else { Color32::TRANSPARENT })
        .stroke(if on { Stroke::new(1.0, LINE_HI) } else { Stroke::NONE })
        .corner_radius(5)
        .min_size(vec2(0.0, 24.0));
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

/// Title, league, divine rate and freshness on one line.
fn header(ui: &mut egui::Ui, snap: &PriceSnapshot) {
    ui.horizontal(|ui| {
        ui.label(bold("Currency", 20.0, TEXT));
        ui.add_space(4.0);
        egui::Frame::new().fill(RAISED).corner_radius(4).inner_margin(Margin::symmetric(7, 2)).show(ui, |ui| {
            ui.label(txt(&snap.league, 11.5, MUTED));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (age, stale) = stale_age(snap);
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            if stale {
                ui.label(txt(format!("{} old", ago(age)), 12.0, AMBER)).on_hover_text("These prices may be out of date");
                let (r, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.0, AMBER);
            } else {
                ui.label(txt(format!("updated {} ago", ago(age)), 12.0, FAINT));
            }
            ui.label(txt("\u{b7}", 12.0, FAINT));
            ui.label(txt(source, 12.0, FAINT)).on_hover_text(&snap.source);
            if let Some(r) = snap.divine_in_exalted {
                ui.add_space(10.0);
                amount(ui, bold(num(r), 13.0, TEXT), "ex", 18.0);
                ui.label(txt("=", 12.0, FAINT));
                amount(ui, bold("1", 13.0, TEXT), "div", 18.0);
            }
        });
    });
}

fn stat(ui: &mut egui::Ui, label: &str, value: impl Into<egui::WidgetText>) {
    ui.horizontal(|ui| {
        ui.label(txt(label, 12.0, FAINT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(value));
    });
}

fn detail_pane(ui: &mut egui::Ui, snap: &PriceSnapshot, e: &PriceEntry) {
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        icon(ui.painter(), r.center(), 32.0, &e.name);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(bold(&e.name, 15.0, TEXT)).truncate());
            ui.label(txt(&e.category, 11.5, FAINT));
        });
    });
    ui.add_space(10.0);
    let ex = exalted(snap, e);
    let c = change(e);
    ui.horizontal(|ui| {
        match ex {
            Some(x) => amount(ui, bold(grouped(x), 26.0, ACCENT), "ex", 24.0),
            None => amount(ui, bold(num(e.value_divine), 26.0, ACCENT), "div", 24.0),
        };
        if let Some(c) = c {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(txt("7d", 11.0, FAINT));
                ui.label(bold(format!("{c:+.1}%"), 13.0, change_color(c)));
            });
        }
    });
    if ex.is_some() && currency(&e.name).0 != "Divine Orb" {
        amount(ui, txt(num(e.value_divine), 12.0, MUTED), "div", 15.0);
    }
    ui.add_space(12.0);
    if !e.sparkline.is_empty() {
        chart(ui, e, ex.unwrap_or(e.value_divine), if ex.is_some() { "ex" } else { "div" });
        ui.add_space(14.0);
    }
    let (age, stale) = stale_age(snap);
    stat(ui, "Volume", txt(e.volume.map_or("\u{2014}".into(), |v| format!("{} div", compact(v))), 12.0, TEXT));
    if let Some(n) = e.listings {
        stat(ui, "Listed", txt(n.to_string(), 12.0, TEXT));
    }
    stat(ui, "Source", txt(snap.source.split(" (").next().unwrap_or(&snap.source), 12.0, TEXT));
    stat(ui, "Updated", txt(format!("{} ago", ago(age)), 12.0, if stale { AMBER } else { TEXT }));
    if stale {
        ui.add_space(6.0);
        crate::panel::status(ui, AMBER, "Prices are more than 3 hours old.");
    }
}

/// Implied value over the last 7 days with the daily change bars underneath.
fn chart(ui: &mut egui::Ui, e: &PriceEntry, now_value: f64, unit: &str) {
    let vals = history(e, now_value);
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 132.0), Sense::hover());
    let line_r = Rect::from_min_max(pos2(r.left(), r.top() + 8.0), pos2(r.right() - 40.0, r.top() + 92.0));
    let bars_r = Rect::from_min_max(pos2(line_r.left(), line_r.bottom() + 10.0), pos2(line_r.right(), line_r.bottom() + 30.0));
    let p = ui.painter();
    let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let pad = ((hi - lo) * 0.12).max(hi.abs() * 0.005).max(1e-9);
    let (lo, hi) = (lo - pad, hi + pad);
    let at = |i: usize, v: f64| {
        let x = line_r.left() + line_r.width() * i as f32 / (vals.len() - 1).max(1) as f32;
        pos2(x, line_r.bottom() - line_r.height() * ((v - lo) / (hi - lo)) as f32)
    };
    for (v, y) in [(hi - pad, at(0, hi - pad).y), (lo + pad, at(0, lo + pad).y)] {
        p.hline(line_r.x_range(), y, Stroke::new(1.0, LINE));
        p.text(pos2(r.right(), y), Align2::RIGHT_CENTER, compact(v), FontId::proportional(10.5), FAINT);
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
    // Daily change bars share the x positions of the line's segments.
    let days: Vec<f64> = e.sparkline.iter().map(|v| v.unwrap_or(0.0)).collect();
    let max = days.iter().fold(0.1_f64, |m, v| m.max(v.abs()));
    let mid = bars_r.center().y;
    p.hline(line_r.x_range(), mid, Stroke::new(1.0, LINE));
    for (i, (d, raw)) in days.iter().zip(&e.sparkline).enumerate() {
        let x = (pts[i].x + pts[i + 1].x) / 2.0;
        let h = ((d.abs() / max) as f32 * 9.0).max(1.0);
        let (top, bot) = if *d >= 0.0 { (mid - h, mid) } else { (mid, mid + h) };
        let c = if raw.is_none() { FAINT } else if *d >= 0.0 { GREEN } else { RED };
        p.rect_filled(Rect::from_min_max(pos2(x - 3.0, top), pos2(x + 3.0, bot)), 1, c.gamma_multiply(0.85));
    }
    let foot = bars_r.bottom() + 12.0;
    p.text(pos2(line_r.left(), foot), Align2::LEFT_CENTER, "7 days ago", FontId::proportional(10.5), FAINT);
    p.text(pos2(line_r.right(), foot), Align2::RIGHT_CENTER, "now", FontId::proportional(10.5), FAINT);
    // Hover reads a day off the chart.
    if let Some(h) = resp.hover_pos() {
        let i = (((h.x - line_r.left()) / line_r.width()) * (vals.len() - 1) as f32).round().clamp(0.0, (vals.len() - 1) as f32) as usize;
        p.vline(pts[i].x, line_r.y_range(), Stroke::new(1.0, LINE_HI));
        p.circle_filled(pts[i], 2.5, TEXT);
        let day = vals.len() - 1 - i;
        let when = if day == 0 { "now".to_string() } else { format!("{day}d ago") };
        resp.on_hover_text_at_pointer(format!("{} {unit} \u{b7} {when}", num(vals[i])));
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
        let h = history(&e, 2.0);
        assert_eq!(h.len(), 4);
        assert!((h[3] - 2.0).abs() < 1e-9);
        assert!((h[2] - 4.0).abs() < 1e-9);
        assert!((h[0] - 4.0 / 1.1).abs() < 1e-9);
        assert_eq!(compact(1840.0), "1.8k");
        assert_eq!(compact(384_000.0), "384k");
        assert_eq!(grouped(376_000.0), "376,000");
        assert_eq!(grouped(67.2), "67.2");
    }
}

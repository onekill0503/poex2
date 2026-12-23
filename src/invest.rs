//! Invest page: which items held or gained value over the last 7 days, to park currency in
//! against inflation. Everything comes from the price snapshot's daily sparkline.
use crate::market::{DETAIL_MIN, DETAIL_W, FOOT_H, GAP, HEAD_H, PAD, ROW_H, caption, category_label, change_color, chart, compact, cumulative, empty, exalted, icon, pct, price_cell, row_bg, sort_head};
use crate::theme::{self, ACCENT, AMBER, Btn, ENGRAVE, FAINT, LINE_HI, MUTED, SP_L, SP_M, TEXT, amount, bold, caps_galley, cinzel_b, row_hover, semi, spark, txt, value_chip};
use eframe::egui::{self, Align, Align2, Color32, FontId, Id, Key, Layout, Margin, Rect, Sense, Stroke, pos2, vec2};
use poex2_types::{Kind, PriceEntry, PriceSnapshot};

const CARD_H: f32 = 78.0;
const NAME_MIN: f32 = 170.0;
/// Below this an item is too cheap to hold wealth in (divines).
const PRICE_FLOOR: f64 = 0.05;
const SCORE_HELP: &str = "Score = 7-day return % \u{2212} max drawdown %.\nDrawdown is the deepest fall from a running high over the week, so a spike that faded scores low and a steady climb scores high.\nIn Exalted mode every day is converted: (1 + item change) / (1 + Exalted Orb change) \u{2212} 1.";

#[derive(Clone, Copy, PartialEq)]
enum Measure {
    Exalted,
    Divine,
}

impl Measure {
    fn unit(self) -> &'static str {
        if self == Self::Exalted { "ex" } else { "div" }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Name,
    Price,
    Ret,
    Drawdown,
    Up,
    Liquidity,
    Score,
    Spark,
}

/// Value relative to 7 days ago (1.0), oldest first, 8 points; the sparkline is cumulative %.
fn levels(cum: &[f64]) -> Vec<f64> {
    std::iter::once(1.0).chain(cum.iter().map(|c| (1.0 + c / 100.0).max(1e-9))).collect()
}

/// An item's levels priced in another asset: day by day, (1 + item) / (1 + asset) - 1.
fn priced_in(item: &[f64], asset: &[f64]) -> Vec<f64> {
    item.iter().zip(asset).map(|(i, a)| i / a).collect()
}

#[derive(Debug, PartialEq)]
struct Stats {
    /// Percent.
    ret: f64,
    /// Deepest fall from a running high, percent, as a positive number.
    drawdown: f64,
    up: usize,
    days: usize,
    score: f64,
}

fn stats(levels: &[f64]) -> Stats {
    let ret = (levels[levels.len() - 1] / levels[0] - 1.0) * 100.0;
    let mut peak = f64::MIN;
    let mut drawdown = 0.0_f64;
    for l in levels {
        peak = peak.max(*l);
        drawdown = drawdown.max(1.0 - l / peak);
    }
    let drawdown = drawdown * 100.0;
    Stats { ret, drawdown, up: levels.windows(2).filter(|w| w[1] > w[0]).count(), days: levels.len() - 1, score: ret - drawdown }
}

struct Row {
    /// Index into the snapshot's entries.
    idx: usize,
    s: Stats,
    levels: Vec<f64>,
}

/// Every entry with a usable week: no Divine (the yardstick), no Exalted in Exalted mode, at most
/// two missing days.
fn rows(snap: &PriceSnapshot, m: Measure) -> Vec<Row> {
    let ex = snap.entries.iter().find(|e| e.kind == Kind::Currency && e.name == "Exalted Orb").map(|e| levels(&cumulative(e)));
    if m == Measure::Exalted && ex.is_none() {
        return Vec::new();
    }
    snap.entries
        .iter()
        .enumerate()
        .filter_map(|(idx, e)| {
            let skip = e.name == "Divine Orb" || (m == Measure::Exalted && e.name == "Exalted Orb");
            if skip || e.sparkline.len() < 7 || e.sparkline.iter().filter(|v| v.is_none()).count() > 2 {
                return None;
            }
            let mut lv = levels(&cumulative(e));
            if m == Measure::Exalted {
                let ex = ex.as_ref().filter(|x| x.len() == lv.len())?;
                lv = priced_in(&lv, ex);
            }
            Some(Row { idx, s: stats(&lv), levels: lv })
        })
        .collect()
}

fn price(snap: &PriceSnapshot, e: &PriceEntry, m: Measure) -> f64 {
    if m == Measure::Divine { e.value_divine } else { exalted(snap, e).unwrap_or(0.0) }
}

fn liquidity(e: &PriceEntry) -> f64 {
    e.volume.or(e.listings.map(f64::from)).unwrap_or(0.0)
}

pub struct Invest {
    measure: Measure,
    kind: Option<Kind>,
    query: String,
    /// Divines per day, for currency.
    min_volume: String,
    /// Listings, for uniques.
    min_listings: String,
    floor: bool,
    sort: Col,
    desc: bool,
    /// Index into the snapshot's entries.
    selected: Option<usize>,
    reveal: Option<usize>,
    scroll: (f32, f32),
}

impl Default for Invest {
    fn default() -> Self {
        Self { measure: Measure::Exalted, kind: None, query: String::new(), min_volume: "25".into(), min_listings: "5".into(), floor: true, sort: Col::Score, desc: true, selected: None, reveal: None, scroll: (0.0, 0.0) }
    }
}

impl Invest {
    /// Rows that pass the liquidity and price filters.
    fn eligible(&self, snap: &PriceSnapshot) -> Vec<Row> {
        let min_vol: f64 = self.min_volume.trim().parse().unwrap_or(0.0);
        let min_list: f64 = self.min_listings.trim().parse().unwrap_or(0.0);
        rows(snap, self.measure)
            .into_iter()
            .filter(|r| {
                let e = &snap.entries[r.idx];
                (!self.floor || e.value_divine >= PRICE_FLOOR) && liquidity(e) >= if e.kind == Kind::Unique { min_list } else { min_vol }
            })
            .collect()
    }

    /// Positions in `rows` that match the kind chip and search, sorted.
    fn order(&self, snap: &PriceSnapshot, rows: &[Row]) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut out: Vec<usize> = (0..rows.len())
            .filter(|&i| {
                let e = &snap.entries[rows[i].idx];
                self.kind.is_none_or(|k| k == e.kind) && (q.is_empty() || e.name.to_lowercase().contains(&q) || e.base_type.as_ref().is_some_and(|b| b.to_lowercase().contains(&q)))
            })
            .collect();
        let key = |i: &usize| {
            let r = &rows[*i];
            match self.sort {
                Col::Price => price(snap, &snap.entries[r.idx], self.measure),
                Col::Ret => r.s.ret,
                Col::Drawdown => r.s.drawdown,
                Col::Up => r.s.up as f64,
                Col::Liquidity => liquidity(&snap.entries[r.idx]),
                Col::Score | Col::Spark | Col::Name => r.s.score,
            }
        };
        if self.sort == Col::Name {
            out.sort_by_cached_key(|i| snap.entries[rows[*i].idx].name.to_lowercase());
        } else {
            out.sort_by(|a, b| key(a).total_cmp(&key(b)));
        }
        if self.desc {
            out.reverse();
        }
        out
    }

    pub fn show(&mut self, ui: &mut egui::Ui, snap: Option<&PriceSnapshot>) {
        let Some(snap) = snap else {
            empty(ui, "No prices yet", "Prices appear here once the price service has them.");
            return;
        };
        let full = ui.max_rect();
        self.toolbar(ui);
        ui.add_space(SP_M);
        let all = self.eligible(snap);
        self.picks(ui, snap, &all);
        ui.add_space(SP_M);
        self.filters(ui, snap, &all);
        ui.add_space(SP_M);
        let order = self.order(snap, &all);
        if self.selected.is_none_or(|s| !order.iter().any(|&i| all[i].idx == s)) {
            self.selected = order.first().map(|&i| all[i].idx);
        }
        self.keys(ui, &all, &order);
        let avail = Rect::from_min_max(ui.cursor().min, full.max);
        let detail_w = (avail.width() * 0.4).clamp(DETAIL_MIN, DETAIL_W);
        let table = Rect::from_min_max(avail.min, pos2(avail.right() - detail_w - GAP, avail.bottom()));
        let detail = Rect::from_min_max(pos2(table.right() + GAP, avail.top()), avail.max);
        theme::plate(ui.painter(), table);
        theme::plate(ui.painter(), detail);
        ui.scope_builder(egui::UiBuilder::new().max_rect(table.shrink2(vec2(PAD, 1.0))), |ui| self.table(ui, snap, &all, &order));
        match all.iter().find(|r| Some(r.idx) == self.selected) {
            Some(r) => {
                ui.scope_builder(egui::UiBuilder::new().max_rect(detail.shrink(2.0)), |ui| {
                    ui.spacing_mut().scroll = egui::style::ScrollStyle { bar_width: 4.0, ..egui::style::ScrollStyle::solid() };
                    egui::ScrollArea::vertical().id_salt("invest_detail").auto_shrink([false, false]).show(ui, |ui| {
                        egui::Frame::new().inner_margin(Margin { left: 18, right: 18, top: 18, bottom: 16 }).show(ui, |ui| self.detail_pane(ui, snap, r));
                    });
                });
            }
            None => {
                let c = detail.center();
                theme::socket(ui.painter(), c - vec2(0.0, 26.0), 22.0);
                theme::diamond(ui.painter(), c - vec2(0.0, 26.0), 4.0, theme::FRAME);
                ui.painter().text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Nothing selected", FontId::proportional(12.5), FAINT);
            }
        }
        ui.advance_cursor_after_rect(avail);
    }

    fn keys(&mut self, ui: &egui::Ui, all: &[Row], order: &[usize]) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let step = ui.input(|i| i.key_pressed(Key::ArrowDown) as i32 - i.key_pressed(Key::ArrowUp) as i32);
        if step == 0 || order.is_empty() {
            return;
        }
        let at = order.iter().position(|&i| Some(all[i].idx) == self.selected).unwrap_or(0) as i32;
        let to = (at + step).clamp(0, order.len() as i32 - 1) as usize;
        self.selected = Some(all[order[to]].idx);
        self.reveal = Some(to);
    }

    /// The measure toggle and the scoring help on the left, search on the right.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(caption("Measure"));
            ui.add_space(6.0);
            for (m, label, tip) in [
                (Measure::Exalted, "in Exalted", "Changes against the Exalted Orb: what most players hold, so this is the inflation hedge"),
                (Measure::Divine, "in Divine", "Changes against the Divine Orb"),
            ] {
                if theme::chip(ui, label, None, self.measure == m).on_hover_text(tip).clicked() {
                    self.measure = m;
                }
            }
            ui.add_space(10.0);
            ui.label(txt("How items are scored", 12.0, FAINT)).on_hover_text(SCORE_HELP);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = theme::input(ui, &mut self.query, Id::unique("invest_search"), "Search items", 230.0);
                if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    self.query.clear();
                }
            });
        });
    }

    /// Kind chips on the left, liquidity and price filters on the right.
    fn filters(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot, all: &[Row]) {
        let n = |k: Kind| all.iter().filter(|r| snap.entries[r.idx].kind == k).count();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (k, label) in [(None, "All"), (Some(Kind::Currency), "Currency"), (Some(Kind::Unique), "Uniques")] {
                let count = k.map_or(all.len(), n);
                if theme::chip(ui, label, Some(count), self.kind == k).clicked() && self.kind != k {
                    self.kind = k;
                    self.reveal = Some(0);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let tip = format!("Hides items worth less than {PRICE_FLOOR} Divine Orb: too cheap to store wealth in");
                theme::switch(ui, &mut self.floor).on_hover_text(&tip);
                theme::unit_icon(ui, "div", 15.0);
                ui.label(txt(format!("Hide under {PRICE_FLOOR}"), 12.0, MUTED)).on_hover_text(&tip);
                ui.add_space(10.0);
                value_chip(ui, &mut self.min_listings, Id::unique("invest_min_listings"), "0", 1.0).on_hover_text("Uniques with fewer listings than this are hidden: you may not find a buyer");
                ui.label(txt("Min listed", 12.0, MUTED));
                ui.add_space(10.0);
                ui.label(txt("/ day", 12.0, FAINT));
                theme::unit_icon(ui, "div", 14.0);
                value_chip(ui, &mut self.min_volume, Id::unique("invest_min_volume"), "0", 1.0).on_hover_text("Currency that trades less than this per day, in Divine Orbs, is hidden: it is hard to get out of");
                ui.label(txt("Min volume", 12.0, MUTED));
            });
        });
    }

    /// Three cards: best score in Currency, best in Uniques, and the steadiest holder.
    fn picks(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot, all: &[Row]) {
        let best = |k: Kind| all.iter().filter(|r| snap.entries[r.idx].kind == k).max_by(|a, b| a.s.score.total_cmp(&b.s.score));
        let steady = all.iter().filter(|r| r.s.ret >= 0.0).min_by(|a, b| a.s.drawdown.total_cmp(&b.s.drawdown).then(b.s.ret.total_cmp(&a.s.ret)));
        let cards = [("Best currency", best(Kind::Currency)), ("Best unique", best(Kind::Unique)), ("Steadiest store of value", steady)];
        let gap = 12.0;
        let w = ui.available_width();
        let cw = (w - 2.0 * gap) / 3.0;
        let (strip, _) = ui.allocate_exact_size(vec2(w, CARD_H), Sense::hover());
        let p = ui.painter().clone();
        for (k, (label, pick)) in cards.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(strip.left() + k as f32 * (cw + gap), strip.top()), vec2(cw, CARD_H));
            theme::plate(&p, r);
            let g = caps_galley(&p, label, 10.0, ENGRAVE);
            p.galley(pos2(r.left() + 14.0, r.top() + 10.0), g, MUTED);
            let Some(row) = pick else {
                p.text(pos2(r.left() + 14.0, r.top() + 48.0), Align2::LEFT_CENTER, "Nothing qualifies", FontId::proportional(12.5), FAINT);
                continue;
            };
            let e = &snap.entries[row.idx];
            let resp = ui.interact(r, Id::unique(("invest_pick", k)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, 6));
            }
            icon(&p, pos2(r.left() + 28.0, r.top() + 50.0), 28.0, &e.name);
            let x = r.left() + 52.0;
            let name_c = if e.kind == Kind::Unique { theme::UNIQUE } else { TEXT };
            let name = name_galley(ui, &e.name, semi(13.0), name_c, r.right() - x - 14.0);
            p.galley(pos2(x, r.top() + 34.0 - name.size().y / 2.0), name, name_c);
            let y = r.top() + 56.0;
            let (v, unit) = (price(snap, e, self.measure), self.measure.unit());
            let end = p.text(pos2(x, y), Align2::LEFT_CENTER, compact(v), FontId::proportional(12.0), MUTED);
            let ir = Rect::from_center_size(pos2(end.right() + 10.0, y), vec2(14.0, 14.0));
            icon(&p, ir.center(), 14.0, unit);
            ui.interact(ir, Id::unique(("invest_pick_unit", k)), Sense::hover()).on_hover_text(theme::currency(unit).0);
            let c = change_color(row.s.ret);
            p.text(pos2(ir.right() + 8.0, y), Align2::LEFT_CENTER, pct(row.s.ret), semi(12.0), c);
            spark(&p, Rect::from_min_size(pos2(r.right() - 14.0 - 56.0, y - 8.0), vec2(56.0, 16.0)), &row.levels, c.gamma_multiply(0.8));
            if resp.clicked() {
                self.kind = self.kind.is_some().then_some(e.kind);
                self.query.clear();
                self.selected = Some(row.idx);
                self.reveal = Some(usize::MAX);
            }
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, snap: &PriceSnapshot, all: &[Row], order: &[usize]) {
        let w = ui.available_width();
        let full = ui.max_rect();
        let (head, _) = ui.allocate_exact_size(vec2(w, HEAD_H), Sense::hover());
        let name_x = head.left() + 42.0;
        // Display order; narrow tables drop the first of these until the name has room.
        let mut cols: Vec<(Col, f32)> = vec![(Col::Price, 112.0), (Col::Ret, 64.0), (Col::Drawdown, 76.0), (Col::Up, 68.0), (Col::Liquidity, 76.0), (Col::Score, 58.0), (Col::Spark, 58.0)];
        for drop in [Col::Spark, Col::Up, Col::Liquidity, Col::Drawdown] {
            if head.right() - 10.0 - cols.iter().map(|c| c.1).sum::<f32>() - name_x >= NAME_MIN {
                break;
            }
            cols.retain(|c| c.0 != drop);
        }
        let mut x = head.right() - 10.0;
        let mut at: Vec<(Col, f32, f32)> = Vec::new();
        for (col, cw) in cols.iter().rev() {
            at.push((*col, x, *cw));
            x -= cw;
        }
        at.reverse();
        let name_w = at[0].1 - at[0].2 - name_x;
        let place = |col: Col| at.iter().find(|a| a.0 == col).map(|a| a.1);
        let liq_label = match self.kind {
            Some(Kind::Unique) => "Listed",
            Some(Kind::Currency) => "Volume",
            None => "Liquidity",
        };
        let mut sort = None;
        let heads = std::iter::once((Col::Name, "Item", name_x, name_w)).chain(at.iter().filter(|a| a.0 != Col::Spark).map(|&(col, x, cw)| {
            let label = match col {
                Col::Price => "Price",
                Col::Ret => "7 days",
                Col::Drawdown => "Max drop",
                Col::Up => "Up days",
                Col::Liquidity => liq_label,
                _ => "Score",
            };
            (col, label, x, cw)
        }));
        for (k, (col, label, x, cw)) in heads.enumerate() {
            let on = self.sort == col;
            if sort_head(ui, head, Id::unique(("invest_sort", k)), (label, x, cw, col == Col::Name), on, on.then_some(self.desc)) {
                sort = Some(col);
            }
        }
        if let Some(col) = sort {
            if self.sort == col {
                self.desc = !self.desc;
            } else {
                self.sort = col;
                // Drawdown reads best when small: lowest first.
                self.desc = !matches!(col, Col::Name | Col::Drawdown);
            }
        }
        ui.painter().hline(head.x_range().expand(PAD - 2.0), head.bottom() - 0.5, Stroke::new(1.0, LINE_HI));
        let body = Rect::from_min_max(pos2(full.left(), head.bottom()), pos2(full.right(), full.bottom() - FOOT_H));
        let foot = Rect::from_min_max(pos2(full.left(), body.bottom()), full.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            if order.is_empty() {
                self.no_rows(ui);
                return;
            }
            let mut clicked = None;
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(i) = self.reveal.take() {
                let i = if i == usize::MAX { order.iter().position(|&o| Some(all[o].idx) == self.selected).unwrap_or(0) } else { i };
                let (off, view) = self.scroll;
                let top = i as f32 * ROW_H;
                if view == 0.0 {
                    area = area.vertical_scroll_offset((top - 4.0 * ROW_H).max(0.0));
                } else if top < off {
                    area = area.vertical_scroll_offset(top);
                } else if top + ROW_H > off + view {
                    area = area.vertical_scroll_offset(top + ROW_H - view);
                }
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let m = self.measure;
            let out = area.show_rows(ui, ROW_H, order.len(), |ui, range| {
                for &o in &order[range] {
                    let row = &all[o];
                    let e = &snap.entries[row.idx];
                    let id = Id::unique(("invest_row", row.idx));
                    let hov = row_hover(ui, id);
                    let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                    ui.ctx().data_mut(|d| d.insert_temp(id, r));
                    let p = ui.painter().clone();
                    let on = self.selected == Some(row.idx);
                    row_bg(&p, r, on, hov);
                    let y = r.center().y;
                    icon(&p, pos2(r.left() + 24.0, y), 22.0, &e.name);
                    let name_c = match (e.kind == Kind::Unique, on) {
                        (true, _) => theme::UNIQUE,
                        (false, true) => theme::GOLD_LIGHT,
                        _ => TEXT,
                    };
                    let name = name_galley(ui, &e.name, FontId::proportional(13.0), name_c, name_w - 10.0);
                    let truncated = name.size().x >= name_w - 11.0;
                    p.galley(pos2(name_x, y - name.size().y / 2.0), name, name_c);
                    let small = FontId::proportional(12.0);
                    let right = |col: Col, s: String, font: FontId, c: Color32| {
                        if let Some(x) = place(col) {
                            p.text(pos2(x, y), Align2::RIGHT_CENTER, s, font, c);
                        }
                    };
                    if let Some(x) = place(Col::Price) {
                        let price = (price(snap, e, m), m.unit());
                        let ir = price_cell(&p, x, y, price, semi(13.0), TEXT);
                        ui.interact(ir, id.with("unit"), Sense::hover()).on_hover_text(theme::currency(price.1).0);
                    }
                    right(Col::Ret, pct(row.s.ret), small.clone(), change_color(row.s.ret));
                    right(Col::Drawdown, drop_text(row.s.drawdown), small.clone(), if row.s.drawdown > 5.0 { AMBER } else { MUTED });
                    right(Col::Up, format!("{} of {}", row.s.up, row.s.days), small.clone(), MUTED);
                    right(Col::Liquidity, compact(liquidity(e)), small.clone(), MUTED);
                    right(Col::Score, format!("{:+.1}", row.s.score), semi(12.5), change_color(row.s.score));
                    if let Some(x) = place(Col::Spark) {
                        spark(&p, Rect::from_min_size(pos2(x - 46.0, y - 7.0), vec2(42.0, 14.0)), &row.levels, change_color(row.s.ret).gamma_multiply(0.8));
                    }
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let resp = if truncated { resp.on_hover_text(&e.name) } else { resp };
                    if resp.clicked() {
                        clicked = Some(row.idx);
                    }
                }
            });
            self.scroll = (out.state.clamped_offset().y, out.inner_rect.height());
            if clicked.is_some() {
                self.selected = clicked;
            }
        });
        self.footer(ui, foot, order.len(), all.len());
    }

    fn footer(&self, ui: &mut egui::Ui, r: Rect, shown: usize, total: usize) {
        ui.painter().hline(r.x_range().expand(PAD - 2.0), r.top() + 0.5, Stroke::new(1.0, LINE_HI));
        let inner = Rect::from_min_max(pos2(r.left() + 4.0, r.top() + 1.0), pos2(r.right() - 4.0, r.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.label(txt(if shown == total { format!("{total} items") } else { format!("{shown} of {total}") }, 11.5, FAINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(txt("Based on the last 7 days of poe.ninja prices. Past moves don't guarantee future value.", 11.5, FAINT)).truncate());
            });
        });
    }

    fn no_rows(&mut self, ui: &mut egui::Ui) {
        ui.add_space(ui.available_height() * 0.22);
        ui.vertical_centered(|ui| {
            ui.label(theme::disp("Nothing to show", 14.0, TEXT));
            ui.add_space(4.0);
            ui.label(txt("No item passes these filters. Lower the minimum volume or listings, or clear the search.", 12.0, MUTED));
            ui.add_space(12.0);
            if theme::button(ui, "Reset filters", Btn::Secondary, true, 124.0).clicked() {
                *self = Self { measure: self.measure, sort: self.sort, desc: self.desc, ..Self::default() };
            }
        });
    }

    fn detail_pane(&self, ui: &mut egui::Ui, snap: &PriceSnapshot, row: &Row) {
        let e = &snap.entries[row.idx];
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

        let (unit, c) = (self.measure.unit(), change_color(row.s.ret));
        let now = price(snap, e, self.measure);
        ui.horizontal(|ui| {
            amount(ui, bold(compact(now), theme::T_HERO, ACCENT), unit, 26.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::Frame::new().fill(c.gamma_multiply(0.10)).stroke(Stroke::new(1.0, c.gamma_multiply(0.3))).corner_radius(2).inner_margin(Margin::symmetric(7, 3)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(bold(pct(row.s.ret), 12.5, c));
                        ui.label(txt("7d", 11.0, c.gamma_multiply(0.7)));
                    });
                });
            });
        });
        ui.add_space(22.0);

        ui.label(caption(if self.measure == Measure::Exalted { "Last 7 days, in Exalted" } else { "Last 7 days, in Divine" }));
        ui.add_space(10.0);
        // The chart reads a cumulative sparkline: hand it the converted series.
        let mut shown = e.clone();
        shown.sparkline = row.levels[1..].iter().map(|l| Some((l - 1.0) * 100.0)).collect();
        chart(ui, &shown, now, unit);
        ui.add_space(20.0);

        let dash = || txt("\u{2014}", 13.0, FAINT);
        let liq = if e.kind == Kind::Unique { ("Listed", e.listings.map_or_else(dash, |n| bold(compact(f64::from(n)), 13.0, TEXT))) } else { ("Volume", e.volume.map_or_else(dash, |v| bold(compact(v), 13.0, TEXT))) };
        let per_day = e.kind != Kind::Unique && e.volume.is_some();
        let cells = [
            ("Max drawdown", bold(drop_text(row.s.drawdown), 13.0, if row.s.drawdown > 5.0 { AMBER } else { TEXT })),
            ("Up days", bold(format!("{} of {}", row.s.up, row.s.days), 13.0, TEXT)),
            ("Score", bold(format!("{:+.1}", row.s.score), 13.0, change_color(row.s.score))),
            liq,
        ];
        let r = ui.available_rect_before_wrap();
        theme::ornament_rule(ui.painter(), r.x_range(), r.top(), theme::BRONZE.gamma_multiply(0.55));
        ui.add_space(SP_L);
        egui::Grid::new("invest_stats").num_columns(2).min_col_width((w - 16.0) / 2.0).spacing(vec2(16.0, 14.0)).show(ui, |ui| {
            for (k, (label, value)) in cells.into_iter().enumerate() {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.label(caption(label));
                    if k == 3 && per_day {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            amount(ui, value, "div", 15.0);
                            ui.label(txt("/ day", 12.0, FAINT));
                        });
                    } else {
                        ui.label(value);
                    }
                });
                if k % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(16.0);
        let (note, warn) = park_note(e);
        theme::status(ui, if warn { AMBER } else { MUTED }, &note);
    }
}

/// How much can be parked: a rule of thumb from the day's volume, or a warning for one-off items.
fn park_note(e: &PriceEntry) -> (String, bool) {
    match (e.kind, e.volume, e.listings) {
        (Kind::Currency, Some(v), _) => (format!("About {v:.0} Divine Orbs change hands a day. Parking up to ~{:.0} Divine Orbs (a tenth of that) should be easy to sell back without moving the price.", v / 10.0), v < 100.0),
        (_, _, Some(n)) => (format!("{n} listed: one buyer at a time, so selling can take days. Park only what you can leave alone."), n < 10),
        _ => ("No liquidity data for this item.".to_string(), true),
    }
}

fn name_galley(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(text, 0.0, egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.fonts_mut(|f| f.layout_job(job))
}

fn drop_text(d: f64) -> String {
    if d < 0.05 { "0.0%".into() } else { format!("\u{2212}{d:.1}%") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exalted_terms_and_score() {
        // Item +10% in divines on the last day while the Exalted Orb lost 5%: +15.8% in exalted.
        let item = levels(&[0.0, 10.0]);
        let ex = levels(&[0.0, -5.0]);
        let r = priced_in(&item, &ex);
        assert!((r[2] - 1.1 / 0.95).abs() < 1e-12 && (r[0] - 1.0).abs() < 1e-12);
        assert!((stats(&r).ret - (1.1 / 0.95 - 1.0) * 100.0).abs() < 1e-9);
        // 1.0 -> 1.10 -> 0.99 -> 1.05: ends +5%, fell 10% from the 1.10 high, two up days of three.
        let s = stats(&[1.0, 1.10, 0.99, 1.05]);
        assert_eq!((s.up, s.days), (2, 3));
        assert!((s.ret - 5.0).abs() < 1e-9 && (s.drawdown - 10.0).abs() < 1e-9 && (s.score + 5.0).abs() < 1e-9);
        // A steady climb has no drawdown: score is the return.
        let s = stats(&[1.0, 1.01, 1.02, 1.04]);
        assert!(s.drawdown.abs() < 1e-12 && (s.score - 4.0).abs() < 1e-9);
    }
}

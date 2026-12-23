//! Flip tab of the Prices page: the exchange's latest hourly digest, one row per traded pair,
//! with the hour's lowest and highest rate as buy and sell prices.
use crate::market::{DETAIL_MIN, DETAIL_W, FOOT_H, GAP, HEAD_H, PAD, ROW_H, caption, compact, empty, icon, unit_short, row_bg, sort_head};
use crate::panel;
use crate::theme::{self, ACCENT, AMBER, Btn, FAINT, GREEN, LINE_HI, MUTED, SP_L, SP_M, TEXT, ago, amount, bold, cinzel_b, icon_tex, row_hover, txt, value_chip};
use eframe::egui::{self, Align, Align2, Color32, FontId, Id, Key, Layout, Margin, Rect, Sense, Stroke, pos2, vec2};
use poex2_types::{ExchangePair, ExchangeSnapshot};
use std::collections::HashMap;

/// Base currencies, commonest first: the commoner one of a pair is what you pay with.
const BASES: [&str; 3] = ["Exalted Orb", "Chaos Orb", "Divine Orb"];
const RATE_W: f32 = 92.0;
const MARGIN_W: f32 = 72.0;
const VOL_W: f32 = 84.0;
const STOCK_W: f32 = 64.0;
/// Below this many divines traded in the hour a spread is mostly noise.
const LOW_VOLUME_DIV: f64 = 25.0;
/// An hourly spread above this is almost always a stale or outlier listing, not a real flip.
const WILD_MARGIN: f64 = 0.5;
/// Fewer than this on offer on either side and the rate can't be traded in size.
const THIN_STOCK: u64 = 5;
/// GGG publishes an hour 1-2 hours late; older than this the digest is stale.
pub(crate) const STALE_SECS: u64 = 4 * 3600;

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Pair,
    Buy,
    Sell,
    Margin,
    Volume,
    Stock,
}

/// A pair oriented so `pay` is the commoner base currency; rates are `pay` per one `item`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    key: String,
    pub(crate) item: String,
    pub(crate) pay: String,
    pub(crate) buy: f64,
    pub(crate) sell: f64,
    /// Traded during the hour, in `pay` and in `item`.
    pub(crate) volume: u64,
    item_volume: u64,
    stock: u64,
    pay_stock: u64,
    /// `volume` in divines, when the digest prices `pay` against Divine Orbs.
    volume_div: Option<f64>,
}

impl Row {
    fn margin(&self) -> f64 {
        self.sell / self.buy - 1.0
    }

    /// Why the pair's spread probably can't be traded, one reason per line; `None` when it looks healthy.
    fn risk(&self) -> Option<String> {
        let mut why = Vec::new();
        if let Some(v) = self.volume_div.filter(|v| *v < LOW_VOLUME_DIV) {
            why.push(format!("Low volume: {} Divine Orb traded this hour", compact(v)));
        }
        if self.margin() > WILD_MARGIN {
            why.push("Margin looks unrealistic: likely a stale or outlier listing".to_string());
        }
        if self.stock.min(self.pay_stock) < THIN_STOCK {
            why.push(format!("Thin stock: {} {} and {} {} on offer", self.stock, self.item, self.pay_stock, self.pay));
        }
        (!why.is_empty()).then(|| why.join("\n"))
    }
}

fn rank(name: &str) -> usize {
    BASES.iter().position(|b| *b == name).unwrap_or(BASES.len())
}

pub(crate) fn orient(p: &ExchangePair) -> Row {
    oriented(p, rank(&p.a) >= rank(&p.b))
}

fn oriented(p: &ExchangePair, a_is_item: bool) -> Row {
    let key = format!("{}|{}", p.a_id, p.b_id);
    // Rates come as b per a; paying with a inverts them (and swaps low and high).
    if !a_is_item {
        Row { key, item: p.b.clone(), pay: p.a.clone(), buy: 1.0 / p.high, sell: 1.0 / p.low, volume: p.volume_a, item_volume: p.volume_b, stock: p.stock_b, pay_stock: p.stock_a, volume_div: None }
    } else {
        Row { key, item: p.a.clone(), pay: p.b.clone(), buy: p.low, sell: p.high, volume: p.volume_b, item_volume: p.volume_a, stock: p.stock_a, pay_stock: p.stock_b, volume_div: None }
    }
}

/// `item`'s pairs against the base currencies, oriented so `item` is what is bought and sold; base order.
pub(crate) fn rates_for(ex: &ExchangeSnapshot, item: &str) -> Vec<Row> {
    let base = |n: &str| BASES.contains(&n);
    let mut v: Vec<Row> = ex.pairs.iter().filter(|p| (p.a == item && base(&p.b)) || (p.b == item && base(&p.a))).map(|p| oriented(p, p.a == item)).collect();
    v.sort_by_key(|r| rank(&r.pay));
    v
}

/// Every pair oriented, with volume in divines from the digest's own Divine Orb pairs (geometric mid).
pub(crate) fn rows(ex: &ExchangeSnapshot) -> Vec<Row> {
    let mut rows: Vec<Row> = ex.pairs.iter().map(orient).collect();
    let mut div: HashMap<String, f64> = HashMap::from([("Divine Orb".to_string(), 1.0)]);
    for r in &rows {
        let mid = (r.buy * r.sell).sqrt();
        if r.pay == "Divine Orb" {
            div.insert(r.item.clone(), mid);
        } else if r.item == "Divine Orb" {
            div.insert(r.pay.clone(), 1.0 / mid);
        }
    }
    for r in &mut rows {
        r.volume_div = div.get(&r.pay).map(|d| r.volume as f64 * d).filter(|v| v.is_finite());
    }
    rows
}

/// Rates span 0.001 to 100k: three significant digits below 0.1.
pub(crate) fn rate(v: f64) -> String {
    if v >= 0.1 {
        return compact(v);
    }
    let s = format!("{v:.prec$}", prec = (2 - v.log10().floor() as i32).clamp(2, 8) as usize);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn hour_label(hour: u64) -> String {
    format!("{:02}:00 UTC", hour % 86400 / 3600)
}

pub struct Flip {
    /// Index into `BASES`; `None` is any pair.
    base: Option<usize>,
    /// Divines; rows below are hidden so thin, outlier-driven spreads don't top the list.
    min_volume: String,
    /// Percent.
    min_margin: String,
    sort: Col,
    desc: bool,
    /// `Row::key` of the selected pair.
    selected: Option<String>,
    reveal: Option<usize>,
    scroll: (f32, f32),
}

impl Default for Flip {
    fn default() -> Self {
        Self { base: None, min_volume: "10".into(), min_margin: String::new(), sort: Col::Margin, desc: true, selected: None, reveal: None, scroll: (0.0, 0.0) }
    }
}

impl Flip {
    fn filtered(&self, ex: &ExchangeSnapshot, query: &str) -> Vec<Row> {
        let q = query.trim().to_lowercase();
        let min_vol: f64 = self.min_volume.trim().parse().unwrap_or(0.0);
        let min_margin: f64 = self.min_margin.trim().parse().unwrap_or(f64::MIN);
        let mut rows: Vec<Row> = rows(ex)
            .into_iter()
            .filter(|r| {
                self.base.is_none_or(|b| r.pay == BASES[b])
                    && (min_vol <= 0.0 || r.volume_div.is_some_and(|v| v >= min_vol))
                    && r.margin() * 100.0 >= min_margin
                    && (q.is_empty() || r.item.to_lowercase().contains(&q) || r.pay.to_lowercase().contains(&q))
            })
            .collect();
        let key = |r: &Row| match self.sort {
            Col::Buy => r.buy,
            Col::Sell => r.sell,
            Col::Margin => r.margin(),
            Col::Volume => r.volume_div.unwrap_or(-1.0),
            Col::Stock => r.stock as f64,
            Col::Pair => 0.0,
        };
        if self.sort == Col::Pair {
            rows.sort_by_cached_key(|r| r.item.to_lowercase());
        } else {
            rows.sort_by(|a, b| key(a).total_cmp(&key(b)));
        }
        if self.desc {
            rows.reverse();
        }
        // Healthy pairs first: a wild spread on a thin pair shouldn't top the list.
        if self.sort != Col::Pair {
            rows.sort_by_cached_key(|r| r.risk().is_some());
        }
        rows
    }

    pub fn show(&mut self, ui: &mut egui::Ui, ex: Option<&ExchangeSnapshot>, query: &str) {
        let Some(ex) = ex else {
            empty(ui, "No exchange data yet", "The price service publishes the Currency Exchange's hourly digest once it has one.");
            return;
        };
        let full = ui.max_rect();
        self.filters(ui, ex);
        ui.add_space(SP_M);
        let rows = self.filtered(ex, query);
        if self.selected.as_ref().is_none_or(|s| !rows.iter().any(|r| r.key == *s)) {
            self.selected = rows.first().map(|r| r.key.clone());
        }
        self.keys(ui, &rows);
        let avail = Rect::from_min_max(ui.cursor().min, full.max);
        let detail_w = (avail.width() * 0.4).clamp(DETAIL_MIN, DETAIL_W);
        let table = Rect::from_min_max(avail.min, pos2(avail.right() - detail_w - GAP, avail.bottom()));
        let detail = Rect::from_min_max(pos2(table.right() + GAP, avail.top()), avail.max);
        theme::plate(ui.painter(), table);
        theme::plate(ui.painter(), detail);
        ui.scope_builder(egui::UiBuilder::new().max_rect(table.shrink2(vec2(PAD, 1.0))), |ui| self.table(ui, ex, &rows));
        match rows.iter().find(|r| Some(&r.key) == self.selected.as_ref()) {
            Some(r) => {
                ui.scope_builder(egui::UiBuilder::new().max_rect(detail.shrink(2.0)), |ui| {
                    egui::ScrollArea::vertical().id_salt("flip_detail").auto_shrink([false, false]).show(ui, |ui| {
                        egui::Frame::new().inner_margin(Margin { left: 18, right: 18, top: 18, bottom: 16 }).show(ui, |ui| detail_pane(ui, ex, r));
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

    fn keys(&mut self, ui: &egui::Ui, rows: &[Row]) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let step = ui.input(|i| i.key_pressed(Key::ArrowDown) as i32 - i.key_pressed(Key::ArrowUp) as i32);
        if step == 0 || rows.is_empty() {
            return;
        }
        let at = rows.iter().position(|r| Some(&r.key) == self.selected.as_ref()).unwrap_or(0) as i32;
        let to = (at + step).clamp(0, rows.len() as i32 - 1) as usize;
        self.selected = Some(rows[to].key.clone());
        self.reveal = Some(to);
    }

    /// Base currency chips on the left, minimum volume and margin on the right.
    fn filters(&mut self, ui: &mut egui::Ui, ex: &ExchangeSnapshot) {
        let all = rows(ex);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if theme::chip(ui, "Any", Some(all.len()), self.base.is_none()).clicked() {
                self.base = None;
            }
            for (i, b) in BASES.iter().enumerate() {
                let n = all.iter().filter(|r| r.pay == *b).count();
                if theme::chip(ui, b.trim_end_matches(" Orb"), Some(n), self.base == Some(i)).on_hover_text(format!("Pairs paid in {b}s")).clicked() {
                    self.base = Some(i);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(txt("%", 12.0, FAINT));
                value_chip(ui, &mut self.min_margin, Id::unique("flip_min_margin"), "0", 1.0);
                ui.label(txt("Min margin", 12.0, MUTED));
                ui.add_space(14.0);
                theme::unit_icon(ui, "div", 14.0);
                value_chip(ui, &mut self.min_volume, Id::unique("flip_min_volume"), "0", 1.0)
                    .on_hover_text("Hides pairs that traded less than this, in Divine Orbs, during the hour: thin pairs have wild spreads");
                ui.label(txt("Min volume", 12.0, MUTED));
            });
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, ex: &ExchangeSnapshot, rows: &[Row]) {
        let w = ui.available_width();
        let full = ui.max_rect();
        let (head, _) = ui.allocate_exact_size(vec2(w, HEAD_H), Sense::hover());
        let x_stock = head.right() - 10.0;
        let x_vol = x_stock - STOCK_W;
        let x_margin = x_vol - VOL_W;
        let x_sell = x_margin - MARGIN_W;
        let x_buy = x_sell - RATE_W;
        let name_x = head.left() + 42.0;
        let name_w = x_buy - RATE_W - name_x;
        let cols = [
            (Col::Pair, "Pair", name_x, name_w),
            (Col::Buy, "Buy at", x_buy, RATE_W),
            (Col::Sell, "Sell at", x_sell, RATE_W),
            (Col::Margin, "Margin", x_margin, MARGIN_W),
            (Col::Volume, "Volume", x_vol, VOL_W),
            (Col::Stock, "Stock", x_stock, STOCK_W),
        ];
        let mut sort = None;
        for (k, (col, label, x, width)) in cols.into_iter().enumerate() {
            let on = self.sort == col;
            if sort_head(ui, head, Id::unique(("flip_sort", k)), (label, x, width, col == Col::Pair), on, on.then_some(self.desc)) {
                sort = Some(col);
            }
        }
        if let Some(col) = sort {
            if self.sort == col {
                self.desc = !self.desc;
            } else {
                self.sort = col;
                self.desc = col != Col::Pair;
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
            let mut clicked = None;
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(i) = self.reveal.take() {
                let (off, view) = self.scroll;
                let top = i as f32 * ROW_H;
                if top < off {
                    area = area.vertical_scroll_offset(top);
                } else if view > 0.0 && top + ROW_H > off + view {
                    area = area.vertical_scroll_offset(top + ROW_H - view);
                }
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            // Items listed against more than one currency name the one each row is in.
            let twice = |item: &str| rows.iter().filter(|o| o.item == item).count() > 1;
            let out = area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for r in &rows[range] {
                    let id = Id::unique(("flip_row", &r.key));
                    let hov = row_hover(ui, id);
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
                    ui.ctx().data_mut(|d| d.insert_temp(id, rect));
                    let p = ui.painter();
                    let on = self.selected.as_ref() == Some(&r.key);
                    row_bg(p, rect, on, hov);
                    let y = rect.center().y;
                    icon(p, pos2(rect.left() + 24.0, y), 22.0, &r.item);
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&r.item, 0.0, egui::TextFormat::simple(FontId::proportional(13.0), if on { theme::GOLD_LIGHT } else { TEXT }));
                    let pay_icon = icon_tex(&r.pay);
                    // The quote currency, so pairs of one item in two currencies read apart.
                    // The quote currency, as its icon after an arrow when there is one.
                    let quote_icon = pay_icon.as_ref().filter(|_| unit_short(&r.pay).is_some() && twice(&r.item));
                    let quote = match unit_short(&r.pay) {
                        Some(_) if quote_icon.is_some() => Some("\u{2192}".to_string()),
                        Some(u) if twice(&r.item) => Some(format!("\u{2192} {u}")),
                        Some(_) => None,
                        None => Some(format!("for {}", r.pay)),
                    };
                    if let Some(q) = quote {
                        job.append(&q, 8.0, egui::TextFormat::simple(FontId::proportional(12.0), FAINT));
                    }
                    let room = name_w - if quote_icon.is_some() { 28.0 } else { 10.0 };
                    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                    let name = ui.fonts_mut(|f| f.layout_job(job));
                    let truncated = name.rows.first().is_some_and(|r| r.ends_with_newline) || name.size().x >= room - 1.0;
                    let name_end = name_x + name.size().x;
                    p.galley(pos2(name_x, y - name.size().y / 2.0), name, TEXT);
                    if let Some(t) = quote_icon.filter(|_| !truncated) {
                        let ir = Rect::from_center_size(pos2(name_end + 10.0, y), vec2(14.0, 14.0));
                        p.image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        ui.interact(ir, id.with("quote"), Sense::hover()).on_hover_text(format!("Paid in {}", r.pay));
                    }
                    // Rates and volume are in the pay currency: its icon follows each number.
                    let priced = |x: f32, s: String, font: FontId, c: Color32| {
                        let x = match &pay_icon {
                            Some(t) => {
                                p.image(t.id(), Rect::from_center_size(pos2(x - 7.0, y), vec2(14.0, 14.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                x - 17.0
                            }
                            None => x,
                        };
                        p.text(pos2(x, y), Align2::RIGHT_CENTER, s, font, c);
                    };
                    priced(x_buy, rate(r.buy), theme::semi(13.0), TEXT);
                    priced(x_sell, rate(r.sell), FontId::proportional(12.0), MUTED);
                    let m = r.margin() * 100.0;
                    let risk = r.risk();
                    let c = if risk.is_some() { AMBER } else if m > 0.05 { GREEN } else { MUTED };
                    let mt = p.text(pos2(x_margin, y), Align2::RIGHT_CENTER, pct(m), FontId::proportional(12.0), c);
                    if let Some(why) = &risk {
                        let at = pos2(mt.left() - 9.0, y);
                        p.circle_stroke(at, 6.0, Stroke::new(1.0, AMBER));
                        p.text(at, Align2::CENTER_CENTER, "!", theme::semi(10.0), AMBER);
                        ui.interact(Rect::from_center_size(at, vec2(16.0, 16.0)), id.with("risk"), Sense::hover()).on_hover_text(why);
                    }
                    priced(x_vol, compact(r.volume as f64), FontId::proportional(12.0), MUTED);
                    p.text(pos2(x_stock, y), Align2::RIGHT_CENTER, compact(r.stock as f64), FontId::proportional(12.0), MUTED);
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let resp = if truncated { resp.on_hover_text(format!("{} for {}", r.item, r.pay)) } else { resp };
                    if resp.clicked() {
                        clicked = Some(r.key.clone());
                    }
                }
            });
            self.scroll = (out.state.clamped_offset().y, out.inner_rect.height());
            if clicked.is_some() {
                self.selected = clicked;
            }
        });
        footer(ui, foot, ex, rows.len());
    }

    fn no_rows(&mut self, ui: &mut egui::Ui) {
        ui.add_space(ui.available_height() * 0.22);
        ui.vertical_centered(|ui| {
            ui.label(theme::disp("No pairs match these filters", 14.0, TEXT));
            ui.add_space(4.0);
            ui.label(txt("Lower the minimum volume or margin, or pick another base currency.", 12.0, MUTED));
            ui.add_space(12.0);
            if theme::button(ui, "Reset filters", Btn::Secondary, true, 124.0).clicked() {
                *self = Self { sort: self.sort, desc: self.desc, ..Self::default() };
            }
        });
    }
}

fn pct(m: f64) -> String {
    if m >= 100.0 { format!("{m:.0}%") } else { format!("{m:.1}%") }
}

fn when(ex: &ExchangeSnapshot) -> (String, bool) {
    let age = panel::now().saturating_sub(ex.hour);
    (format!("data from {}, ~{} old", hour_label(ex.hour), ago(age)), age > STALE_SECS)
}

fn footer(ui: &mut egui::Ui, r: Rect, ex: &ExchangeSnapshot, shown: usize) {
    ui.painter().hline(r.x_range().expand(PAD - 2.0), r.top() + 0.5, Stroke::new(1.0, LINE_HI));
    let inner = Rect::from_min_max(pos2(r.left() + 4.0, r.top() + 1.0), pos2(r.right() - 4.0, r.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
        let total = ex.pairs.len();
        let n = if shown == total { format!("{total} pairs") } else { format!("{shown} of {total} pairs") };
        ui.label(txt(n, 11.5, FAINT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (s, stale) = when(ex);
            ui.label(txt(format!("Currency Exchange \u{b7} {s}"), 11.5, if stale { AMBER } else { FAINT }));
        });
    });
}

fn detail_pane(ui: &mut egui::Ui, ex: &ExchangeSnapshot, r: &Row) {
    let w = ui.available_width();
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        theme::socket(ui.painter(), rect.center(), 26.0);
        icon(ui.painter(), rect.center(), 38.0, &r.item);
        ui.vertical(|ui| {
            ui.set_width(w - 66.0);
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(egui::Label::new(egui::RichText::new(&r.item).font(cinzel_b(18.0)).color(TEXT).extra_letter_spacing(0.4)).wrap());
            ui.label(txt(format!("for {} \u{b7} Currency Exchange", r.pay), 12.0, MUTED));
        });
    });
    ui.add_space(SP_M);
    let rr = ui.available_rect_before_wrap();
    theme::ornament_rule(ui.painter(), rr.x_range(), rr.top() + 4.0, theme::BRONZE.gamma_multiply(0.8));
    ui.add_space(SP_L + 6.0);

    let m = r.margin() * 100.0;
    ui.horizontal(|ui| {
        ui.label(bold(pct(m), theme::T_HERO, ACCENT));
        ui.label(txt("hourly spread", 12.0, FAINT));
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        amount(ui, txt(rate(r.buy), 12.5, MUTED), &r.pay, 16.0);
        ui.label(txt("\u{2192}", 12.5, FAINT));
        amount(ui, txt(rate(r.sell), 12.5, MUTED), &r.pay, 16.0);
        ui.label(txt(format!("per {}", r.item), 12.5, FAINT));
    });
    ui.add_space(22.0);

    let (age, stale) = when(ex);
    let money = |ui: &mut egui::Ui, v: String, cur: &str| {
        amount(ui, bold(v, 13.0, TEXT), cur, 16.0);
    };
    let rr = ui.available_rect_before_wrap();
    theme::ornament_rule(ui.painter(), rr.x_range(), rr.top(), theme::BRONZE.gamma_multiply(0.55));
    ui.add_space(SP_L);
    egui::Grid::new("flip_stats").num_columns(2).min_col_width((w - 16.0) / 2.0).spacing(vec2(16.0, 14.0)).show(ui, |ui| {
        let cell = |ui: &mut egui::Ui, label: &str, add: &dyn Fn(&mut egui::Ui)| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.label(caption(label));
                add(ui);
            });
        };
        cell(ui, "Buy at", &|ui| money(ui, rate(r.buy), &r.pay));
        cell(ui, "Sell at", &|ui| money(ui, rate(r.sell), &r.pay));
        ui.end_row();
        cell(ui, "Volume", &|ui| money(ui, compact(r.volume as f64), &r.pay));
        cell(ui, "Volume", &|ui| money(ui, compact(r.item_volume as f64), &r.item));
        ui.end_row();
        cell(ui, "Stock", &|ui| money(ui, compact(r.stock as f64), &r.item));
        cell(ui, "Stock", &|ui| money(ui, compact(r.pay_stock as f64), &r.pay));
        ui.end_row();
        cell(ui, "In divines", &|ui| {
            match r.volume_div {
                Some(v) => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        amount(ui, bold(compact(v), 13.0, TEXT), "div", 16.0);
                        ui.label(txt("traded", 12.0, FAINT));
                    });
                }
                None => {
                    ui.label(txt("\u{2014}", 13.0, FAINT));
                }
            }
        });
        cell(ui, "Hour", &|ui| {
            ui.label(bold(hour_label(ex.hour), 13.0, if stale { AMBER } else { TEXT }));
        });
        ui.end_row();
    });
    ui.add_space(16.0);
    if let Some(why) = r.risk() {
        theme::status(ui, AMBER, &why);
        ui.add_space(10.0);
    }
    ui.label(txt(format!("Source: Currency Exchange, {age}"), 11.5, FAINT));
    ui.add_space(10.0);
    theme::status(ui, if stale { AMBER } else { MUTED }, "Hourly range from the exchange, not live quotes.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(a: &str, b: &str, low: f64, high: f64) -> ExchangePair {
        ExchangePair { a: a.into(), b: b.into(), a_id: a.into(), b_id: b.into(), volume_a: 10, volume_b: 5000, low, high, stock_a: 1, stock_b: 2 }
    }

    #[test]
    fn orients_to_commoner_base() {
        // GGG lists Divine|Exalted as exalted per divine: exalted pays, rates kept.
        let r = orient(&pair("Divine Orb", "Exalted Orb", 471.0, 649.0));
        assert_eq!((r.item.as_str(), r.pay.as_str(), r.buy, r.sell, r.volume, r.stock), ("Divine Orb", "Exalted Orb", 471.0, 649.0, 5000, 1));
        // Exalted first: inverted, low and high swap.
        let r = orient(&pair("Exalted Orb", "Vaal Orb", 0.25, 0.5));
        assert_eq!((r.item.as_str(), r.pay.as_str(), r.buy, r.sell, r.volume, r.stock), ("Vaal Orb", "Exalted Orb", 2.0, 4.0, 10, 2));
        assert!((r.margin() - 1.0).abs() < 1e-9);
        // Chaos is commoner than Divine.
        assert_eq!(orient(&pair("Divine Orb", "Chaos Orb", 6.0, 8.0)).pay, "Chaos Orb");
    }

    #[test]
    fn rates_for_item_side() {
        let ex = ExchangeSnapshot {
            league: "L".into(),
            hour: 0,
            pairs: vec![pair("Divine Orb", "Exalted Orb", 400.0, 500.0), pair("Exalted Orb", "Chaos Orb", 0.025, 0.05), pair("Chaos Orb", "Vaal Orb", 1.0, 2.0)],
        };
        // Exalted is the item: Divine|Exalted inverted to divines per exalted, Exalted|Chaos kept.
        let r = rates_for(&ex, "Exalted Orb");
        assert_eq!(r.iter().map(|r| r.pay.as_str()).collect::<Vec<_>>(), ["Chaos Orb", "Divine Orb"]);
        assert_eq!((r[0].buy, r[0].sell, r[0].volume), (0.025, 0.05, 5000));
        assert_eq!((r[1].buy, r[1].sell, r[1].volume), (1.0 / 500.0, 1.0 / 400.0, 10));
        let v = &rates_for(&ex, "Vaal Orb")[0];
        assert_eq!((v.pay.as_str(), v.buy, v.sell), ("Chaos Orb", 0.5, 1.0));
        assert!(rates_for(&ex, "Mirror of Kalandra").is_empty());
    }

    #[test]
    fn volume_in_divines_and_filters() {
        let ex = ExchangeSnapshot {
            league: "L".into(),
            hour: 0,
            pairs: vec![pair("Divine Orb", "Exalted Orb", 400.0, 400.0), pair("Exalted Orb", "Vaal Orb", 0.25, 0.5), pair("X", "Y", 1.0, 1.5)],
        };
        let rows = rows(&ex);
        assert_eq!(rows[1].volume_div, Some(10.0 / 400.0));
        assert_eq!(rows[2].volume_div, None);
        let mut f = Flip::default();
        let liquid = f.filtered(&ex, "");
        assert_eq!((liquid.len(), liquid[0].item.as_str()), (1, "Divine Orb"), "default minimum volume hides thin pairs");
        f.min_volume.clear();
        let all = f.filtered(&ex, "");
        assert_eq!(all.iter().map(|r| r.item.as_str()).collect::<Vec<_>>(), ["Vaal Orb", "X", "Divine Orb"], "margin descending");
        assert_eq!(f.filtered(&ex, "vaal").len(), 1);
        f.base = Some(0);
        assert_eq!(f.filtered(&ex, "").len(), 2);
        assert_eq!(rate(0.001234), "0.00123");
        assert_eq!(hour_label(1796504400), "21:00 UTC");
    }

    #[test]
    fn flags_untradeable_spreads() {
        let healthy = Row { key: String::new(), item: "Divine Orb".into(), pay: "Exalted Orb".into(), buy: 400.0, sell: 440.0, volume: 50_000, item_volume: 120, stock: 300, pay_stock: 90_000, volume_div: Some(120.0) };
        assert_eq!(healthy.risk(), None);
        let thin = Row { volume_div: Some(3.0), ..healthy.clone() };
        assert!(thin.risk().unwrap().starts_with("Low volume"));
        let wild = Row { sell: 800.0, ..healthy.clone() };
        assert!(wild.risk().unwrap().contains("unrealistic"));
        let short = Row { stock: 2, ..healthy.clone() };
        assert!(short.risk().unwrap().starts_with("Thin stock"));
        assert_eq!(Row { volume_div: Some(1.0), sell: 900.0, ..healthy }.risk().unwrap().lines().count(), 2);
    }
}

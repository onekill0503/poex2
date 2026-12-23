//! Screen price check: on one key press, capture the game's client area once, read it with the
//! Windows OCR engine, and put a price chip beside each line that names a priced item. The image
//! stays in memory for the OCR call only; it is never saved or sent anywhere.
use crate::theme::{self, ACCENT, AMBER, BG, RED};
use crate::reveal;
use eframe::egui::{self, Align2, Color32, Id, Margin, Pos2, Rect, Sense, Stroke, pos2, vec2};
use poex2_types::{PriceEntry, PriceSnapshot};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Mutex;
use std::sync::mpsc::Sender;

/// One recognised text line; `rect` is in capture pixels (game client area).
#[derive(Clone)]
pub struct OcrLine {
    pub text: String,
    pub rect: Rect,
}

pub type Outcome = Result<Found, String>;

pub enum Found {
    /// Sent when a check starts, before the capture is read.
    Reading,
    Lines(Vec<OcrLine>),
    Ritual(Vec<Hit>, Favours),
}

/// Ritual Favours: the grid (capture pixels), footprints not recognised and the total.
pub struct Favours {
    pub grid: Rect,
    pub missed: usize,
    pub total: (f64, &'static str),
}

/// The last Favours grid: the next check shows its card there while reading.
static LAST_GRID: Mutex<Option<Rect>> = Mutex::new(None);

/// A line that named a priced item. `value` is in `cur` ("ex" or "div") for the whole quantity;
/// 0 for a recognised unique with no price.
pub struct Hit {
    pub rect: Rect,
    pub name: String,
    pub qty: u32,
    pub value: f64,
    pub cur: &'static str,
    /// Priced from the fallback source: shown as approximate.
    pub fallback: bool,
    pub is_unique: bool,
}

pub const FALLBACK_TIP: &str = "poe.ninja has no price for this item; this one is from poe2scout and rests on few trades, so it may be far off.";

pub struct View {
    pub hits: Vec<Hit>,
    pub status: (Color32, String),
    /// Set instead of prices when the screen is a desecrated reveal.
    pub reveal: Option<reveal::Reveal>,
    pub favours: Option<Favours>,
}

impl View {
    /// `item` is the last price-checked item, for reveal chances.
    pub fn new(outcome: Outcome, snap: Option<&PriceSnapshot>, item: Option<reveal::Item>) -> Self {
        let mut last = LAST_GRID.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(Found::Ritual(hits, f)) = outcome {
            *last = Some(f.grid);
            return Self { hits, status: (ACCENT, String::new()), reveal: None, favours: Some(f) };
        }
        if let Ok(Found::Reading) = outcome {
            let favours = last.map(|grid| Favours { grid, missed: 0, total: (0.0, "ex") });
            let text = if favours.is_some() { "Reading Favours\u{2026}" } else { "Reading screen\u{2026}" };
            return Self { hits: Vec::new(), status: (theme::MUTED, text.into()), reveal: None, favours };
        }
        if outcome.is_ok() {
            *last = None;
        }
        drop(last);
        let outcome = outcome.map(|f| match f {
            Found::Lines(l) => l,
            Found::Reading | Found::Ritual(..) => unreachable!(),
        });
        if let Ok(lines) = &outcome
            && let Ok(db) = reveal::db()
            && let Some(cards) = reveal::detect(db, lines, item.as_ref(), &reveal::Omens::default())
        {
            let reveal = reveal::Reveal { cards, item, omens: Default::default() };
            return Self { hits: Vec::new(), status: (ACCENT, String::new()), reveal: Some(reveal), favours: None };
        }
        let (hits, status) = match (outcome, snap) {
            (Err(e), _) => (Vec::new(), (RED, e)),
            (Ok(_), None) => (Vec::new(), (AMBER, "Prices are not loaded yet".into())),
            (Ok(lines), Some(s)) => {
                let hits = price_lines(&rune_panel(lines), s);
                let status = match hits.len() {
                    0 => (AMBER, "No priced items found on screen".into()),
                    1 => (ACCENT, "1 price".into()),
                    n => (ACCENT, format!("{n} prices")),
                };
                (hits, status)
            }
        };
        Self { hits, status, reveal: None, favours: None }
    }
}

/// "6x Armourer's Scrap" -> (6, "Armourer's Scrap"); a line without a quantity counts once.
/// OCR often reads the "1" as l, I or |.
pub fn parse_line(text: &str) -> (u32, &str) {
    let t = text.trim();
    let n = t.find(|c: char| !(c.is_ascii_digit() || "lI|Oo".contains(c))).unwrap_or(t.len());
    let (num, rest) = t.split_at(n);
    let mut rest = rest.trim_start().chars();
    if n > 0 && matches!(rest.next(), Some('x' | 'X' | '\u{d7}')) {
        let name = rest.as_str();
        let digits: String = num.chars().map(|c| match c {
            'l' | 'I' | '|' => '1',
            'O' | 'o' => '0',
            c => c,
        }).collect();
        if name.starts_with(char::is_whitespace)
            && let Ok(q) = digits.parse::<u32>()
            && (1..=9999).contains(&q)
        {
            return (q, name.trim());
        }
    }
    (1, t)
}

/// Lowercase, no punctuation (apostrophes go either way in OCR), and the usual OCR confusions
/// folded together: 1/l/i/|, 0/o, rn/m.
pub fn normalise(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            '1' | 'i' | '|' | '!' => 'l',
            '0' => 'o',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if c.is_whitespace() && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim_end().replace("rn", "m")
}

fn distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + (ca != cb) as usize).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The candidate `text` names: exact after `normalise`, else the single closest one within about
/// one edit per eight characters. Ties between different names are rejected.
pub fn best_match<'a, T>(text: &str, names: &'a [(String, T)]) -> Option<&'a T> {
    closest(&normalise(text), names)
}

/// `best_match` for text already in the same normal form as `names`.
pub fn closest<'a, T>(want: &str, names: &'a [(String, T)]) -> Option<&'a T> {
    if want.is_empty() {
        return None;
    }
    if let Some((_, t)) = names.iter().find(|(n, _)| *n == want) {
        return Some(t);
    }
    let a: Vec<char> = want.chars().collect();
    let limit = a.len() / 8;
    let mut best: Option<(usize, &str, &T)> = None;
    let mut tied = false;
    for (n, t) in names {
        let b: Vec<char> = n.chars().collect();
        if limit == 0 || a.len().abs_diff(b.len()) > limit {
            continue;
        }
        let d = distance(&a, &b);
        match best {
            _ if d > limit => {}
            Some((bd, bn, _)) if d > bd || (d == bd && bn == n) => {}
            Some((bd, _, _)) if d == bd => tied = true,
            _ => {
                best = Some((d, n, t));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, _, t)| t)
}

/// With the Runeshape Combinations panel on screen, only the lines inside it: item labels on the
/// ground or elsewhere would otherwise be priced too. The panel is found by its title and spans
/// about two title widths either side of it, below it.
pub fn rune_panel(lines: Vec<OcrLine>) -> Vec<OcrLine> {
    let Some(t) = lines.iter().find(|l| normalise(&l.text).contains("runeshape")).map(|l| l.rect) else { return lines };
    let (w, h) = (t.width(), t.height());
    let area = Rect::from_min_max(pos2(t.center().x - 2.2 * w, t.bottom()), pos2(t.center().x + 2.2 * w, t.bottom() + 40.0 * h));
    lines.into_iter().filter(|l| area.contains(l.rect.center())).collect()
}

/// Windows OCR straightens text it thinks is tilted (`TextAngle`, degrees clockwise about the
/// image centre) and reports boxes in that straightened image. Busy game scenes can make it see a
/// tilt that isn't there, which moved every chip; this maps a box back onto the screen.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn unrotate(r: Rect, angle: f64, size: egui::Vec2) -> Rect {
    if angle.abs() < 0.01 {
        return r;
    }
    let c = size / 2.0;
    let (sin, cos) = (angle.to_radians() as f32).sin_cos();
    let turn = |p: Pos2| {
        let d = p.to_vec2() - c;
        pos2(c.x + d.x * cos - d.y * sin, c.y + d.x * sin + d.y * cos)
    };
    let mut out = Rect::NOTHING;
    for p in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
        out.extend_with(turn(p));
    }
    out
}

/// One OCR line as separate lines wherever the words are far apart: Windows OCR joins text that
/// shares a row across columns (two stacks side by side), which would match neither name and put
/// the chip after the far column.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn split_words(words: &[(String, Rect)]) -> Vec<OcrLine> {
    let mut out: Vec<OcrLine> = Vec::new();
    let mut prev: Option<Rect> = None;
    for (text, r) in words.iter().filter(|(_, r)| r.is_positive()) {
        let gap = prev.map(|p| r.left() - p.right());
        match out.last_mut() {
            Some(l) if gap.is_some_and(|g| g <= r.height().max(l.rect.height()) * 1.5) => {
                l.text.push(' ');
                l.text.push_str(text);
                l.rect = l.rect.union(*r);
            }
            _ => out.push(OcrLine { text: text.clone(), rect: *r }),
        }
        prev = Some(*r);
    }
    out
}

pub fn price_lines(lines: &[OcrLine], snap: &PriceSnapshot) -> Vec<Hit> {
    let names: Vec<(String, &PriceEntry)> = snap.entries.iter().map(|e| (normalise(&e.name), e)).collect();
    lines
        .iter()
        .filter_map(|l| {
            let (qty, name) = parse_line(&l.text);
            let e = *best_match(name, &names)?;
            let (value, cur) = priced(e, qty, snap);
            Some(Hit { rect: l.rect, name: e.name.clone(), qty, value, cur, fallback: e.fallback, is_unique: false })
        })
        .collect()
}

/// Exalted value under which a price fades back.
const CHEAP_EX: f64 = 1.0;

/// Price colour by worth: a divine or more stands out, under one exalted fades back.
/// At most this many chips get the "best on screen" mark, and never more than a third of them.
const TOP_N: usize = 3;

/// Rank among the most valuable hits (0 = best; divines above exalted, then by amount),
/// skipping cheap and fallback ones.
fn top_hits(hits: &[Hit]) -> Vec<Option<usize>> {
    let mut order: Vec<usize> = (0..hits.len()).filter(|&i| !hits[i].fallback && (hits[i].cur == "div" || hits[i].value >= CHEAP_EX)).collect();
    order.sort_by(|&a, &b| (hits[b].cur == "div").cmp(&(hits[a].cur == "div")).then(hits[b].value.total_cmp(&hits[a].value)));
    let n = if hits.len() < 2 { 0 } else { TOP_N.min((hits.len() / 3).max(1)) };
    let mut top = vec![None; hits.len()];
    for (rank, &i) in order.iter().take(n).enumerate() {
        top[i] = Some(rank);
    }
    top
}

fn worth(h: &Hit) -> Color32 {
    if h.fallback {
        AMBER
    } else if h.cur == "div" {
        theme::GOLD_LIGHT
    } else if h.value < CHEAP_EX {
        theme::FAINT
    } else {
        theme::TEXT
    }
}

pub fn priced(e: &PriceEntry, qty: u32, snap: &PriceSnapshot) -> (f64, &'static str) {
    let n = qty as f64;
    let rate = snap.divine_in_exalted;
    match e.value_exalted.or(rate.map(|r| e.value_divine * r)) {
        Some(x) if rate.is_some_and(|r| x * n >= r) => (e.value_divine * n, "div"),
        Some(x) => (x * n, "ex"),
        None => (e.value_divine * n, "div"),
    }
}

/// Capture pixels to screen points: pixel (0, 0) lands on `origin`, one pixel is `scale` points.
pub fn to_points(r: Rect, origin: Pos2, scale: f32) -> Rect {
    Rect::from_min_max(origin + r.min.to_vec2() * scale, origin + r.max.to_vec2() * scale)
}

/// Where a chip's left-centre goes for a line drawn at `line` (points).
pub fn chip_anchor(line: Rect) -> Pos2 {
    pos2(line.right() + 10.0, line.center().y)
}

/// Chips beside each hit (or the reveal cards, or the Favours card) and the status pill at the top of `screen`.
/// Returns the rects that take the mouse (chips and pill); a click elsewhere closes the overlay.
pub fn draw(ctx: &egui::Context, view: &mut View, screen: Rect, origin: Pos2, scale: f32) -> Vec<Rect> {
    if let Some(r) = &mut view.reveal {
        return reveal::draw(ctx, r, screen, origin, scale);
    }
    if view.favours.is_some() {
        return favours(ctx, view, screen, origin, scale);
    }
    let mut hot = Vec::new();
    let top = top_hits(&view.hits);
    for (i, h) in view.hits.iter().enumerate() {
        let r = to_points(h.rect, origin, scale);
        let rank = top[i];
        let chip = egui::Area::new(Id::unique(("screen_chip", i)))
            .order(egui::Order::Tooltip)
            .fixed_pos(chip_anchor(r))
            .pivot(Align2::LEFT_CENTER)
            .constrain_to(screen)
            .fade_in(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(match rank {
                        Some(0) => BG.lerp_to_gamma(ACCENT, 0.42),
                        Some(_) => BG.lerp_to_gamma(ACCENT, 0.28),
                        None => BG.gamma_multiply(0.94),
                    })
                    .stroke(match () {
                        _ if rank == Some(0) => Stroke::new(2.0, theme::GOLD_LIGHT),
                        _ if rank.is_some() => Stroke::new(1.5, theme::GOLD_LIGHT.gamma_multiply(0.85)),
                        _ if h.cur == "div" && !h.fallback => Stroke::new(1.0, ACCENT),
                        _ => Stroke::new(1.0, theme::FRAME.lerp_to_gamma(theme::BRONZE, 0.4)),
                    })
                    .corner_radius(2)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        let mut tip = if h.qty > 1 { format!("{} \u{d7} {}", h.qty, h.name) } else { h.name.clone() };
                        let text = if h.fallback { format!("~{}", theme::num(h.value)) } else { theme::num(h.value) };
                        if h.fallback {
                            tip = format!("{tip}\n{FALLBACK_TIP}");
                        }
                        match rank {
                            Some(0) => tip = format!("{tip}\nThe most valuable on screen"),
                            Some(_) => tip = format!("{tip}\nAmong the most valuable on screen"),
                            None => {}
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            match rank {
                                Some(0) => {
                                    egui::Frame::new().fill(theme::GOLD_LIGHT).corner_radius(2).inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| ui.label(theme::bold("BEST", 9.5, BG)));
                                }
                                Some(r) => {
                                    egui::Frame::new().fill(theme::GOLD_LIGHT.gamma_multiply(0.55)).corner_radius(2).inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| ui.label(theme::bold((r + 1).to_string(), 9.5, BG)));
                                }
                                None => {}
                            }
                            let color = match rank {
                                Some(0) => theme::GOLD_LIGHT.lerp_to_gamma(Color32::WHITE, 0.35),
                                Some(_) => theme::GOLD_LIGHT,
                                None => worth(h),
                            };
                            theme::amount(ui, theme::bold(text, 13.5, color), h.cur, 16.0).on_hover_text(tip);
                        });
                    });
            });
        hot.push(chip.response.rect);
    }
    let (color, text) = &view.status;
    let pill = egui::Area::new(Id::unique("screen_status"))
        .order(egui::Order::Tooltip)
        .fixed_pos(screen.center_top() + vec2(0.0, 10.0))
        .pivot(Align2::CENTER_TOP)
        .constrain_to(screen)
        .fade_in(false)
        .show(ctx, |ui| {
            banner(ui, "Screen check", |ui| {
                if BUSY.load(SeqCst) {
                    ui.add(egui::Spinner::new().size(12.0).color(theme::MUTED));
                }
                ui.add(egui::Label::new(theme::txt(text, 12.5, *color)).wrap());
                if art_loading() {
                    sep(ui);
                    ui.label(theme::txt("Loading item pictures\u{2026}", 12.5, theme::MUTED));
                }
                sep(ui);
                ui.label(theme::txt("Esc to close", 12.5, theme::MUTED));
            });
        });
    hot.push(pill.response.rect);
    hot
}

/// One card beside the Favours window, dearest first; hovering a row outlines its item on the grid.
fn favours(ctx: &egui::Context, view: &View, screen: Rect, origin: Pos2, scale: f32) -> Vec<Rect> {
    use crate::market::{icon, price_cell, row_bg};
    const ROW_H: f32 = 34.0;
    let Some(f) = &view.favours else { return Vec::new() };
    let grid = to_points(f.grid, origin, scale);
    // The window reaches about a cell past the grid.
    let (w, gap) = (316.0, grid.width() / 12.0 * 1.2);
    let (x, pivot) = if grid.right() + gap + w + 24.0 <= screen.right() { (grid.right() + gap, Align2::LEFT_TOP) } else { (grid.left() - gap, Align2::RIGHT_TOP) };
    let mut lit = None;
    let card = egui::Area::new(Id::unique("favours_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos2(x, grid.top()))
        .pivot(pivot)
        .constrain_to(screen)
        .fade_in(false)
        .show(ctx, |ui| {
            let shadow = ui.painter().add(egui::Shape::Noop);
            let r = theme::plated(ui, Margin { left: 12, right: 12, top: 10, bottom: 10 }, |ui| {
                ui.set_width(w);
                ui.style_mut().interaction.selectable_labels = false;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(theme::disp("Favours", 15.0, ACCENT));
                        let n = view.hits.len();
                        let sub = match f.missed {
                            _ if !view.status.1.is_empty() => String::new(),
                            0 => format!("{n} item{}", if n == 1 { "" } else { "s" }),
                            m => format!("{n} of {} items recognised", n + m),
                        };
                        ui.label(theme::txt(sub, 12.0, theme::MUTED));
                    });
                    if f.total.0 > 0.0 {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| theme::amount(ui, theme::bold(crate::market::compact(f.total.0), 24.0, ACCENT), f.total.1, 22.0).on_hover_text("Total of the priced items"));
                    }
                });
                ui.add_space(4.0);
                let y = ui.cursor().top();
                theme::ornament_rule(ui.painter(), ui.max_rect().x_range(), y, theme::LINE_HI);
                ui.add_space(6.0);
                if !view.status.1.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(theme::MUTED));
                        ui.label(theme::txt(&view.status.1, 12.5, view.status.0));
                    });
                } else if view.hits.is_empty() {
                    ui.label(theme::txt("No items recognised", 12.5, theme::MUTED));
                }
                // The Area offers only last frame's height; without the floor the list stays as short as the reading card.
                let max_h = (screen.height() * 0.6).min(ROW_H * 12.0);
                egui::ScrollArea::vertical().max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, h) in view.hits.iter().enumerate() {
                        let id = Id::unique(("favours_row", i));
                        let hov = theme::row_hover(ui, id);
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                        ui.ctx().data_mut(|d| d.insert_temp(id, r));
                        let p = ui.painter();
                        if i % 2 == 1 {
                            p.rect_filled(r, 0, Color32::from_white_alpha(3));
                        }
                        row_bg(p, r, false, hov);
                        let y = r.center().y;
                        icon(p, pos2(r.left() + 16.0, y), 28.0, &h.name);
                        let price_w = 84.0;
                        let mut job = egui::text::LayoutJob::default();
                        job.append(&h.name, 0.0, egui::TextFormat::simple(egui::FontId::proportional(13.0), if h.is_unique { theme::UNIQUE } else { theme::TEXT }));
                        if h.qty > 1 {
                            job.append(&format!("\u{d7}{}", h.qty), 6.0, egui::TextFormat::simple(egui::FontId::proportional(12.0), theme::MUTED));
                        }
                        let name_w = r.width() - 38.0 - price_w;
                        job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
                        let name = ui.fonts_mut(|f| f.layout_job(job));
                        let p = ui.painter();
                        p.galley(pos2(r.left() + 38.0, y - name.size().y / 2.0), name, theme::TEXT);
                        let right = r.right() - 4.0;
                        if h.value > 0.0 {
                            price_cell(p, right, y, (h.value, h.cur), theme::semi(13.5), worth(h));
                        } else {
                            p.text(pos2(right - 8.0, y), Align2::CENTER_CENTER, "\u{2014}", egui::FontId::proportional(13.0), theme::FAINT);
                        }
                        let tip = if h.value <= 0.0 { format!("{}\nNo poe.ninja price", h.name) } else if h.fallback { format!("{}\n{FALLBACK_TIP}", h.name) } else { h.name.clone() };
                        resp.on_hover_text(tip);
                        if hov > 0.5 {
                            lit = Some(h.rect);
                        }
                    }
                });
                if !view.hits.is_empty() && art_loading() {
                    ui.add_space(6.0);
                    ui.label(theme::txt("Loading item pictures\u{2026}", 11.5, theme::FAINT)).on_hover_text("Some uniques can't be recognised until their pictures arrive");
                }
            });
            ui.painter().set(shadow, egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(r.response.rect, 2));
        });
    if let Some(r) = lit {
        ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("favours_lit"))).rect_stroke(to_points(r, origin, scale), 2, Stroke::new(1.5, ACCENT), egui::StrokeKind::Inside);
    }
    vec![card.response.rect]
}

fn art_loading() -> bool {
    let p = crate::icons::progress();
    p.finished.is_none() && p.total > 0
}

pub(crate) fn banner(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let shadow = ui.painter().add(egui::Shape::Noop);
    let r = theme::plated(ui, Margin::symmetric(14, 7), |ui| {
        ui.set_max_width(720.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(theme::disp(title, 13.0, ACCENT));
            sep(ui);
            add(ui);
        });
    });
    ui.painter().set(shadow, egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: egui::Color32::from_black_alpha(150) }.as_shape(r.response.rect, 2));
}

pub(crate) fn sep(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(6.0, 12.0), Sense::hover());
    theme::diamond(ui.painter(), r.center(), 2.0, theme::FAINT);
}

static BUSY: AtomicBool = AtomicBool::new(false);

/// Called per hotkey press: one capture and one OCR pass on a worker thread. Nothing is sent to
/// the game. Ignored unless the game is in front, and while a previous press is still running.
/// Current prices; the hotkey handler outlives a restarted price feed.
static PRICES: std::sync::Mutex<Option<std::sync::Arc<PriceSnapshot>>> = std::sync::Mutex::new(None);

pub fn set_prices(snap: Option<std::sync::Arc<PriceSnapshot>>) {
    *PRICES.lock().unwrap_or_else(|e| e.into_inner()) = snap;
}

pub fn on_hotkey(tx: Sender<Outcome>, ctx: egui::Context) {
    if !crate::win::game_foreground() || BUSY.swap(true, SeqCst) {
        return;
    }
    let snap = PRICES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let _ = tx.send(Ok(Found::Reading));
    ctx.request_repaint_of(egui::ViewportId::ROOT);
    std::thread::spawn(move || {
        let _busy = crate::copy::Busy(&BUSY);
        let found = ocr::read().and_then(|(lines, shot)| match crate::ritual::ENABLED.then(|| crate::ritual::check(&lines, &shot, snap.as_ref())).flatten() {
            Some(r) => r.map(|(hits, f)| Found::Ritual(hits, f)),
            None => Ok(Found::Lines(lines)),
        });
        let _ = tx.send(found);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    });
}

#[cfg(windows)]
mod ocr {
    use super::OcrLine;
    use crate::ritual::Shot;
    use eframe::egui::{Rect, pos2};
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, PW_RENDERFULLCONTENT};
    use windows::core::h;

    const NO_OCR: &str = "Windows text recognition is not installed. Add it in Windows Settings > Time & language > Language & region: add English (United States), or open its Language options and install Optical character recognition. Then press the key again.";

    /// One BGRA copy of the client area, top-down. `screen` copies that area of the desktop
    /// instead of asking the window to draw itself.
    fn grab(hwnd: HWND, w: i32, h: i32, screen: bool) -> Option<Vec<u8>> {
        let owner = if screen { None } else { Some(hwnd) };
        unsafe {
            let src = GetDC(owner);
            let mem = CreateCompatibleDC(Some(src));
            let bmp = CreateCompatibleBitmap(src, w, h);
            let old = SelectObject(mem, bmp.into());
            let ok = if screen {
                let mut p = POINT::default();
                ClientToScreen(hwnd, &mut p).as_bool() && BitBlt(mem, 0, 0, w, h, Some(src), p.x, p.y, SRCCOPY).is_ok()
            } else {
                PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT)).as_bool()
            };
            SelectObject(mem, old);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut px = vec![0u8; w as usize * h as usize * 4];
            let rows = if ok { GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS) } else { 0 };
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(owner, src);
            (rows == h).then_some(px)
        }
    }

    /// The game's client area. PrintWindow reads the game's own surface, so the overlay is not in
    /// it; when that comes back black (some GPU paths), the same area is copied from the screen.
    fn capture(hwnd: HWND) -> Option<(i32, i32, Vec<u8>)> {
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd, &mut r).ok()? };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let lit = |p: &Vec<u8>| p.as_chunks::<4>().0.iter().any(|c| c[..3] != [0, 0, 0]);
        let mut px = grab(hwnd, w, h, false).filter(lit).or_else(|| grab(hwnd, w, h, true))?;
        // GDI leaves alpha undefined; the OCR bitmap wants it opaque.
        px.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c[3] = 255);
        Some((w, h, px))
    }

    fn engine() -> Option<OcrEngine> {
        Language::CreateLanguage(h!("en-US"))
            .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
            .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
            .ok()
    }

    fn recognise(engine: &OcrEngine, w: i32, h: i32, px: &[u8]) -> windows::core::Result<Vec<OcrLine>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(px)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let angle = result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0);
        let size = eframe::egui::vec2(w as f32, h as f32);
        let mut out = Vec::new();
        for line in result.Lines()? {
            let mut words = Vec::new();
            for word in line.Words()? {
                let b = word.BoundingRect()?;
                let r = Rect::from_min_size(pos2(b.X, b.Y), eframe::egui::vec2(b.Width, b.Height));
                words.push((word.Text()?.to_string_lossy(), super::unrotate(r, angle, size)));
            }
            out.extend(super::split_words(&words));
        }
        Ok(out)
    }

    pub fn read() -> Result<(Vec<OcrLine>, Shot), String> {
        let engine = engine().ok_or(NO_OCR)?;
        let hwnd = crate::win::game_window().ok_or("The game window was not found.")?;
        let (w, h, px) = capture(hwnd).ok_or("Could not capture the game window.")?;
        let max = OcrEngine::MaxImageDimension().unwrap_or(10_000) as i32;
        if w > max || h > max {
            return Err(format!("The game window is larger than Windows OCR accepts ({max} px)."));
        }
        let lines = recognise(&engine, w, h, &px).map_err(|e| format!("Text recognition failed: {}", e.message()))?;
        Ok((lines, Shot { w: w as usize, h: h as usize, bgra: px }))
    }
}

#[cfg(not(windows))]
mod ocr {
    pub fn read() -> Result<(Vec<super::OcrLine>, crate::ritual::Shot), String> {
        Err("Screen check needs Windows text recognition.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_hits_marks_the_best_few() {
        let h = |v: f64, cur: &'static str, fallback: bool| Hit { rect: Rect::NOTHING, name: String::new(), qty: 1, value: v, cur, fallback, is_unique: false };
        let hits = [h(37.0, "ex", false), h(0.4, "ex", false), h(2.0, "div", false), h(50.0, "ex", true), h(5.0, "ex", false), h(12.0, "ex", false)];
        assert_eq!(top_hits(&hits), [Some(1), None, Some(0), None, None, None]);
        assert_eq!(top_hits(&hits[..1]), [None]);
    }

    #[test]
    fn prices_stand_out_by_worth() {
        let h = |value: f64, cur: &'static str, fallback: bool| Hit { rect: Rect::NOTHING, name: String::new(), qty: 1, value, cur, fallback, is_unique: false };
        assert_eq!(worth(&h(2.0, "div", false)), theme::GOLD_LIGHT);
        assert_eq!(worth(&h(37.0, "ex", false)), theme::TEXT);
        assert_eq!(worth(&h(0.31, "ex", false)), theme::FAINT);
        assert_eq!(worth(&h(2.0, "div", true)), AMBER);
    }

    #[test]
    fn unrotate_undoes_the_straightening() {
        let size = vec2(1920.0, 1080.0);
        let r = Rect::from_min_size(pos2(400.0, 160.0), vec2(130.0, 20.0));
        // As OCR reports it after straightening a tilt of -15.9 degrees: turned the other way.
        let reported = unrotate(r, 15.9, size);
        let back = unrotate(reported, -15.9, size);
        assert!((back.center() - r.center()).length() < 0.5, "{back:?}");
        assert_eq!(unrotate(r, 0.0, size), r);
    }

    #[test]
    fn keeps_only_the_rune_panel() {
        let l = |t: &str, x: f32, y: f32| OcrLine { text: t.into(), rect: Rect::from_min_size(pos2(x, y), vec2(170.0, 20.0)) };
        let lines = vec![l("Runeshape Combinations", 205.0, 120.0), l("1x Rune of Reach", 370.0, 210.0), l("Divine Orb", 900.0, 400.0), l("Exalted Orb", 300.0, 60.0)];
        let texts: Vec<String> = rune_panel(lines).into_iter().map(|l| l.text).collect();
        assert_eq!(texts, ["1x Rune of Reach"]);
        let ground = vec![l("Divine Orb", 900.0, 400.0)];
        assert_eq!(rune_panel(ground).len(), 1);
    }

    #[test]
    fn splits_columns_on_one_row() {
        let w = |t: &str, x: f32| (t.to_string(), Rect::from_min_size(pos2(x, 100.0), vec2(t.len() as f32 * 8.0, 16.0)));
        let words = [w("2x", 0.0), w("Iron", 24.0), w("Rune", 64.0), w("3x", 400.0), w("Swift", 424.0), w("Alloy", 472.0)];
        let lines = split_words(&words);
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["2x Iron Rune", "3x Swift Alloy"]);
        assert_eq!(lines[0].rect.right(), 96.0);
        assert_eq!(lines[1].rect.left(), 400.0);
    }

    #[test]
    fn quantities() {
        assert_eq!(parse_line("1x Ancient Rune of Splinters"), (1, "Ancient Rune of Splinters"));
        assert_eq!(parse_line(" 6X  Armourer's Scrap "), (6, "Armourer's Scrap"));
        assert_eq!(parse_line("12 x Glacial Rune"), (12, "Glacial Rune"));
        assert_eq!(parse_line("4\u{d7} Rune of Vitality"), (4, "Rune of Vitality"));
        assert_eq!(parse_line("lx Adept Rune"), (1, "Adept Rune"));
        assert_eq!(parse_line("Ix Glacial Rune"), (1, "Glacial Rune"));
        assert_eq!(parse_line("1O x Iron Rune"), (10, "Iron Rune"));
        // No quantity: the whole line is the name.
        assert_eq!(parse_line("Iron Rune"), (1, "Iron Rune"));
        assert_eq!(parse_line("Orb of Annulment"), (1, "Orb of Annulment"));
        assert_eq!(parse_line("1xAdept Rune"), (1, "1xAdept Rune"));
        assert_eq!(parse_line("0x Adept Rune"), (1, "0x Adept Rune"));
    }

    fn names(list: &[&'static str]) -> Vec<(String, &'static str)> {
        list.iter().map(|n| (normalise(n), *n)).collect()
    }

    #[test]
    fn matching() {
        let n = names(&["Armourer's Scrap", "Rune of Culmination", "Glacial Rune", "Greater Glacial Rune", "Adept Rune", "Iron Rune", "Storm Rune"]);
        let m = |t: &str| best_match(t, &n).copied();
        assert_eq!(m("Armourer\u{2019}s Scrap"), Some("Armourer's Scrap"));
        assert_eq!(m("Armourers Scrap"), Some("Armourer's Scrap"));
        assert_eq!(m("ARMOURER'S SCRAP"), Some("Armourer's Scrap"));
        assert_eq!(m("Rune of Cu1mination"), Some("Rune of Culmination"));
        assert_eq!(m("Rune of Culrnination"), Some("Rune of Culmination"));
        assert_eq!(m("Rune of Culmlnatlon"), Some("Rune of Culmination"));
        assert_eq!(m("Rune ot Culmination"), Some("Rune of Culmination"));
        assert_eq!(m("Greater Glacial Rune"), Some("Greater Glacial Rune"));
        assert_eq!(m("Glaclal Rune"), Some("Glacial Rune"));
        // Unrelated or too far off.
        assert_eq!(m("Runeshape Combinations"), None);
        assert_eq!(m("Rune of Vitality"), None);
        assert_eq!(m("Adept"), None);
        assert_eq!(m("Storm Rme"), None);
        assert_eq!(m(""), None);
    }

    #[test]
    fn prices_lines() {
        let snap = crate::mock::snapshot(false);
        let line = |t: &str| OcrLine { text: t.into(), rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0)) };
        let hits = price_lines(&[line("Runeshape Combinations"), line("6x Armourer\u{2019}s Scrap"), line("1x Mirror of Kalandra")], &snap);
        assert_eq!(hits.len(), 2);
        let scrap = snap.entries.iter().find(|e| e.name == "Armourer's Scrap").unwrap();
        assert_eq!((hits[0].qty, hits[0].cur), (6, "ex"));
        assert!((hits[0].value - scrap.value_exalted.unwrap() * 6.0).abs() < 1e-9);
        assert_eq!((hits[1].name.as_str(), hits[1].cur), ("Mirror of Kalandra", "div"));
    }

    #[test]
    fn favours_card_beside_the_grid() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        let hit = || Hit { rect: Rect::from_min_size(pos2(300.0, 270.0), vec2(105.0, 105.0)), name: "Divine Orb".into(), qty: 2, value: 2.0, cur: "div", fallback: false, is_unique: false };
        for (x, right) in [(300.0, true), (1300.0, false)] {
            let grid = Rect::from_min_size(pos2(x, 266.0), vec2(632.0, 527.0));
            let f = Favours { grid, missed: 3, total: (2.0, "div") };
            let mut v = View { hits: vec![hit()], status: (ACCENT, String::new()), reveal: None, favours: Some(f) };
            let mut hot = Vec::new();
            for _ in 0..3 {
                ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| hot = draw(ui.ctx(), &mut v, screen, Pos2::ZERO, 1.0)).textures_delta.clear();
            }
            let card = hot[0];
            assert!(screen.contains_rect(card), "{card:?}");
            assert!(if right { card.left() > grid.right() } else { card.right() < grid.left() }, "{card:?}");
        }
    }

    #[test]
    fn favours_card_lists_every_hit() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        let grid = Rect::from_min_size(pos2(306.0, 266.0), vec2(632.0, 527.0));
        let hit = |n: &str, v: f64| Hit { rect: Rect::from_min_size(pos2(306.0, 266.0), vec2(105.0, 105.0)), name: n.into(), qty: 1, value: v, cur: "ex", fallback: false, is_unique: v == 0.0 };
        let run = |v: &mut View| {
            let mut hot = Vec::new();
            for _ in 0..3 {
                ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| hot = draw(ui.ctx(), v, screen, Pos2::ZERO, 1.0)).textures_delta.clear();
            }
            hot[0]
        };
        // As in game: the card shows while reading, then fills in.
        run(&mut View { hits: Vec::new(), status: (theme::MUTED, "Reading Favours\u{2026}".into()), reveal: None, favours: Some(Favours { grid, missed: 0, total: (0.0, "ex") }) });
        let hits = vec![hit("Omen of Bartering", 884.0), hit("Divine Orb", 300.0), hit("Rondel de Ezo", 0.0), hit("Blood Price", 0.0)];
        let n = hits.len();
        let mut v = View { hits, status: (ACCENT, String::new()), reveal: None, favours: Some(Favours { grid, missed: 3, total: (1184.0, "ex") }) };
        let card = run(&mut v);
        let rows: Vec<Rect> = (0..n).filter_map(|i| ctx.data(|d| d.get_temp(Id::unique(("favours_row", i))))).collect();
        assert_eq!(rows.len(), n);
        assert!(rows.iter().all(|r| card.contains_rect(*r)), "{card:?} {rows:?}");
    }

    #[test]
    fn layout() {
        let line = Rect::from_min_max(pos2(600.0, 160.0), pos2(1000.0, 200.0));
        // 200% scaling: 2 px per point, overlay at the client origin.
        let r = to_points(line, Pos2::ZERO, 1.0 / 2.0);
        assert_eq!(r, Rect::from_min_max(pos2(300.0, 80.0), pos2(500.0, 100.0)));
        assert_eq!(chip_anchor(r), pos2(510.0, 90.0));
        // 125% scaling: within a hair of the exact quotient.
        let a = chip_anchor(to_points(line, Pos2::ZERO, 1.0 / 1.25));
        assert!((a.x - 810.0).abs() < 1e-3 && (a.y - 144.0).abs() < 1e-3);
        // Mock: image drawn at (176, 0), half size.
        let m = to_points(line, pos2(176.0, 0.0), 0.5);
        assert_eq!(m.min, pos2(476.0, 80.0));
        assert_eq!(chip_anchor(m), pos2(686.0, 90.0));
    }
}

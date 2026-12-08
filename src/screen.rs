//! Screen price check: on one key press, capture the game's client area once, read it with the
//! Windows OCR engine, and put a price chip beside each line that names a priced item. The image
//! stays in memory for the OCR call only; it is never saved or sent anywhere.
use crate::theme::{self, ACCENT, AMBER, BG, RED};
use crate::reveal;
use eframe::egui::{self, Align2, Color32, Id, Margin, Pos2, Rect, Sense, Stroke, pos2, vec2};
use poex2_types::{PriceEntry, PriceSnapshot};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::Sender;

/// One recognised text line; `rect` is in capture pixels (game client area).
#[derive(Clone)]
pub struct OcrLine {
    pub text: String,
    pub rect: Rect,
}

/// What one key press produced, or why nothing.
pub type Outcome = Result<Found, String>;

pub enum Found {
    /// OCR lines, priced by name on the UI thread.
    Lines(Vec<OcrLine>),
    /// The Ritual Favours grid, priced by picture on the worker.
    /// With a note on what was searched, for when nothing is recognised.
    Ritual(Vec<Hit>, String),
}

/// A line that named a priced item. `value` is in `cur` ("ex" or "div") for the whole quantity.
pub struct Hit {
    pub rect: Rect,
    pub name: String,
    pub qty: u32,
    pub value: f64,
    pub cur: &'static str,
    /// Priced from the fallback source: shown as approximate.
    pub fallback: bool,
    /// `rect` is the item itself (a grid spot), so the chip goes on it rather than beside it.
    pub on_item: bool,
}

pub const FALLBACK_TIP: &str = "poe.ninja has no price for this item; this one is from poe2scout and rests on few trades, so it may be far off.";

pub struct View {
    pub hits: Vec<Hit>,
    pub status: (Color32, String),
    /// Set instead of prices when the screen is a desecrated reveal.
    pub reveal: Option<reveal::Reveal>,
}

impl View {
    /// `item` is the last price-checked item, for reveal chances.
    pub fn new(outcome: Outcome, snap: Option<&PriceSnapshot>, item: Option<reveal::Item>) -> Self {
        if let Ok(Found::Ritual(hits, note)) = outcome {
            let status = match hits.len() {
                0 => (AMBER, format!("Ritual: nothing recognised; hover gear and press the price check key ({note})")),
                n => (ACCENT, format!("Ritual: {n} priced \u{b7} hover gear and press the price check key")),
            };
            return Self { hits, status, reveal: None };
        }
        let outcome = outcome.map(|f| match f {
            Found::Lines(l) => l,
            Found::Ritual(..) => unreachable!(),
        });
        if let Ok(lines) = &outcome
            && let Ok(db) = reveal::db()
            && let Some(cards) = reveal::detect(db, lines, item.as_ref(), &reveal::Omens::default())
        {
            let reveal = reveal::Reveal { cards, item, omens: Default::default() };
            return Self { hits: Vec::new(), status: (ACCENT, String::new()), reveal: Some(reveal) };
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
        Self { hits, status, reveal: None }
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
            Some(Hit { rect: l.rect, name: e.name.clone(), qty, value, cur, fallback: e.fallback, on_item: false })
        })
        .collect()
}

/// `qty` of `e`, in divines from one divine up, else in exalts.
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

/// Chips beside each hit (or the reveal cards) and the status pill at the top of `screen`.
/// Returns the rects that take the mouse (chips and pill); a click elsewhere closes the overlay.
pub fn draw(ctx: &egui::Context, view: &mut View, screen: Rect, origin: Pos2, scale: f32) -> Vec<Rect> {
    if let Some(r) = &mut view.reveal {
        return reveal::draw(ctx, r, screen, origin, scale);
    }
    let mut hot = Vec::new();
    for (i, h) in view.hits.iter().enumerate() {
        let r = to_points(h.rect, origin, scale);
        let (at, pivot) = if h.on_item { (r.center_bottom() - vec2(0.0, 3.0), Align2::CENTER_BOTTOM) } else { (chip_anchor(r), Align2::LEFT_CENTER) };
        let chip = egui::Area::new(Id::unique(("screen_chip", i)))
            .order(egui::Order::Tooltip)
            .fixed_pos(at)
            .pivot(pivot)
            .constrain_to(screen)
            .fade_in(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(BG.gamma_multiply(0.94))
                    .stroke(Stroke::new(1.0, theme::FRAME.lerp_to_gamma(theme::BRONZE, 0.4)))
                    .corner_radius(2)
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        let mut tip = if h.qty > 1 { format!("{} \u{d7} {}", h.qty, h.name) } else { h.name.clone() };
                        let (text, color) = if h.fallback { (format!("~{}", theme::num(h.value)), AMBER) } else { (theme::num(h.value), ACCENT) };
                        if h.fallback {
                            tip = format!("{tip}\n{FALLBACK_TIP}");
                        }
                        theme::amount(ui, theme::bold(text, 13.5, color), h.cur, 16.0).on_hover_text(tip);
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
                ui.add(egui::Label::new(theme::txt(text, 12.5, *color)).wrap());
                sep(ui);
                ui.label(theme::txt("Esc to close", 12.5, theme::MUTED));
            });
        });
    hot.push(pill.response.rect);
    hot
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
/// The current prices, for the worker (the hotkey handler outlives a restarted price feed).
static PRICES: std::sync::Mutex<Option<std::sync::Arc<PriceSnapshot>>> = std::sync::Mutex::new(None);

pub fn set_prices(snap: Option<std::sync::Arc<PriceSnapshot>>) {
    *PRICES.lock().unwrap_or_else(|e| e.into_inner()) = snap;
}

pub fn on_hotkey(tx: Sender<Outcome>, ctx: egui::Context) {
    if !crate::win::game_foreground() || BUSY.swap(true, SeqCst) {
        return;
    }
    let snap = PRICES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    std::thread::spawn(move || {
        let _busy = crate::copy::Busy(&BUSY);
        let found = ocr::read().and_then(|(lines, shot)| match crate::ritual::ENABLED.then(|| crate::ritual::check(&lines, &shot, snap.as_ref())).flatten() {
            Some(r) => r.map(|(hits, note)| Found::Ritual(hits, note)),
            None => Ok(Found::Lines(lines)),
        });
        // The capture is dropped here: it is never kept or sent anywhere.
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

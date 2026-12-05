//! Price-check panel UI. Takes a parsed item plus price / listing state; knows nothing about
//! where either comes from.
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Layout, Margin, Rect, RichText, Sense, Shape,
    Stroke, TextStyle, TextWrapMode, UiBuilder, WidgetText, collapsing_header::CollapsingState, pos2, vec2,
};
use poex2_net::{Query, StatQuery};
use poex2_parser::{Data, ModKind, Ns, ParsedItem, Properties, Rarity, StatId};
use poex2_types::{Kind, PriceEntry, PriceSnapshot};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const ABOUT: &str =
    "This product isn't affiliated with or endorsed by Grinding Gear Games in any way.";
const STALE_SECS: u64 = 3 * 3600;

/// Latest price-client state for the stale decision: (upstream checked at, last fetch failed).
static UPSTREAM: Mutex<(Option<u64>, bool)> = Mutex::new((None, false));

pub(crate) fn set_upstream(st: &poex2_net::Status) {
    *UPSTREAM.lock().unwrap_or_else(|e| e.into_inner()) = (st.upstream_checked_at, st.error.is_some());
}

/// How fresh a snapshot is. `fetched_at` is when prices last changed, `checked_at` when the
/// service last confirmed them (falls back to `fetched_at` when the service does not say).
#[derive(Clone, Copy)]
pub(crate) struct Freshness {
    pub changed_age: u64,
    pub checked_age: u64,
    pub stale: bool,
}

pub(crate) fn freshness_at(now: u64, fetched_at: u64, checked_at: Option<u64>, failed: bool) -> Freshness {
    let checked_age = now.saturating_sub(checked_at.unwrap_or(fetched_at));
    Freshness { changed_age: now.saturating_sub(fetched_at), checked_age, stale: failed || checked_age > STALE_SECS }
}

pub(crate) fn freshness(snap: &PriceSnapshot) -> Freshness {
    let (checked, failed) = *UPSTREAM.lock().unwrap_or_else(|e| e.into_inner());
    freshness_at(now(), snap.fetched_at, checked, failed)
}

// ── Design system ────────────────────────────────────────────────────────────────────────
// Ink and aged metal, after the logo kit: warm near-black surfaces, parchment text, aged gold
// for what matters, bronze for structure. Blood red only for danger, closing and corruption.

/// Ink: the canvas.
pub const BG: Color32 = Color32::from_rgb(0x0F, 0x0C, 0x0A);
/// Panels (plates) sit on the canvas.
pub const SURFACE: Color32 = Color32::from_rgb(0x17, 0x12, 0x0E);
/// Raised: selected rows, pressed plates, the top of a plate's gradient.
pub const RAISED: Color32 = Color32::from_rgb(0x1F, 0x18, 0x13);
/// Inset fill for editable values: darker than the surface it sits on.
pub const WELL: Color32 = Color32::from_rgb(0x0A, 0x08, 0x06);
/// Soft hairline: row rules and dividers inside a plate.
pub const LINE: Color32 = Color32::from_rgb(0x26, 0x1E, 0x17);
/// Hairline for edges: inputs, chips, plates.
pub const LINE_HI: Color32 = Color32::from_rgb(0x3A, 0x2E, 0x22);
/// Bronze edge of a plate (bronze worn into the ink).
pub const FRAME: Color32 = Color32::from_rgb(0x4A, 0x38, 0x1F);
/// Aged Gold: the one accent.
pub const ACCENT: Color32 = Color32::from_rgb(0xD4, 0xAE, 0x62);
/// Light gold for text set on gold-edged controls.
pub const GOLD_LIGHT: Color32 = Color32::from_rgb(0xF0, 0xD9, 0xA2);
/// Bronze: secondary edges, heading ornaments.
pub const BRONZE: Color32 = Color32::from_rgb(0x9A, 0x75, 0x36);
/// Parchment text, then three quieter steps.
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xDF, 0xC9);
pub const MUTED: Color32 = Color32::from_rgb(0xA3, 0x97, 0x82);
pub const FAINT: Color32 = Color32::from_rgb(0x6E, 0x64, 0x55);
pub const GREEN: Color32 = Color32::from_rgb(0x8F, 0xBE, 0x6E);
/// Falling prices and errors: Blood Red lifted for legibility as text.
pub const RED: Color32 = Color32::from_rgb(0xD4, 0x5E, 0x4A);
/// Blood Red itself: close button, destructive actions, corruption.
pub const BLOOD: Color32 = Color32::from_rgb(0xC4, 0x38, 0x2A);
pub const AMBER: Color32 = Color32::from_rgb(0xE0, 0x9A, 0x45);
/// Unique item names (the app's take on the in-game unique colour).
pub const UNIQUE: Color32 = Color32::from_rgb(222, 138, 66);
/// Engraved caption colour: bronze lifted toward parchment, for Cinzel labels.
pub const ENGRAVE: Color32 = Color32::from_rgb(0xB3, 0x97, 0x63);

// Type scale (ratio ~1.25 from a 13 px body). Cinzel is for display only: page titles, section
// headings, item names, navigation, buttons. Inter carries body text, data and every number.
pub const T_HERO: f32 = 28.0;
pub const T_DISPLAY: f32 = 22.0;
pub const T_TITLE: f32 = 17.0;
pub const T_BODY: f32 = 13.0;
pub const T_SMALL: f32 = 11.5;
pub const T_CAPTION: f32 = 10.5;

// Spacing scale (4 px base).
pub const SP_XS: f32 = 4.0;
pub const SP_S: f32 = 8.0;
pub const SP_M: f32 = 12.0;
pub const SP_L: f32 = 16.0;
pub const SP_XL: f32 = 24.0;

const SEMIBOLD: &str = "semibold";
const DISPLAY: &str = "display";
const DISPLAY_BOLD: &str = "display-bold";

/// Fine grain laid over plates; generated at startup.
static GRAIN: OnceLock<egui::TextureHandle> = OnceLock::new();
const GRAIN_PX: usize = 96;

fn make_grain(ctx: &egui::Context) -> egui::TextureHandle {
    let mut seed: u32 = 0x9E37_79B9;
    let mut px = Vec::with_capacity(GRAIN_PX * GRAIN_PX * 4);
    for _ in 0..GRAIN_PX * GRAIN_PX {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let n = (seed >> 24) as u8;
        // Half the speckles lift toward parchment, half sink toward black.
        if n & 1 == 0 { px.extend([255, 236, 200, n % 9]) } else { px.extend([0, 0, 0, n % 22]) }
    }
    ctx.load_texture("grain", egui::ColorImage::from_rgba_unmultiplied([GRAIN_PX, GRAIN_PX], &px), egui::TextureOptions::NEAREST_REPEAT)
}

/// Cinzel, regular (large titles).
pub(crate) fn cinzel(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Cinzel, bold (headings, labels, buttons: reads better small).
pub(crate) fn cinzel_b(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_BOLD.into()))
}

/// Display text: Cinzel bold, tracked a little.
pub(crate) fn disp(s: impl Into<String>, size: f32, c: Color32) -> RichText {
    RichText::new(s).font(cinzel_b(size)).color(c).extra_letter_spacing(size * 0.05)
}

fn hfade(p: &egui::Painter, x0: f32, x1: f32, y: f32, c0: Color32, c1: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(pos2(x0, y - 0.5), c0);
    m.colored_vertex(pos2(x1, y - 0.5), c1);
    m.colored_vertex(pos2(x1, y + 0.5), c1);
    m.colored_vertex(pos2(x0, y + 0.5), c0);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// A small filled lozenge.
pub(crate) fn diamond(p: &egui::Painter, c: egui::Pos2, r: f32, fill: Color32) {
    p.add(Shape::convex_polygon(vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)], fill, Stroke::NONE));
}

/// The ornamental rule: a line fading out at both ends with a lozenge at its centre.
pub(crate) fn ornament_rule(p: &egui::Painter, x: egui::Rangef, y: f32, color: Color32) {
    let mid = x.center();
    hfade(p, x.min, mid - 7.0, y, Color32::TRANSPARENT, color);
    hfade(p, mid + 7.0, x.max, y, color, Color32::TRANSPARENT);
    diamond(p, pos2(mid, y), 3.0, color);
}

/// The plate everything sits on: a vertical gradient, faint grain, a bronze edge with a dark
/// inner line, and gold ticks at the corners.
pub(crate) fn plate_shapes(r: Rect, top: Color32, bottom: Color32) -> Vec<Shape> {
    let mut out = Vec::with_capacity(8);
    let mut m = egui::Mesh::default();
    for (pt, c) in [(r.left_top(), top), (r.right_top(), top), (r.right_bottom(), bottom), (r.left_bottom(), bottom)] {
        m.colored_vertex(pt, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    out.push(Shape::mesh(m));
    if let Some(g) = GRAIN.get() {
        let uv = Rect::from_min_size(pos2(0.0, 0.0), r.size() / GRAIN_PX as f32);
        out.push(Shape::image(g.id(), r.shrink(1.0), uv, Color32::WHITE));
    }
    out.push(Shape::rect_stroke(r.shrink(1.0), 1, Stroke::new(1.0, Color32::from_black_alpha(150)), egui::StrokeKind::Inside));
    out.push(Shape::rect_stroke(r, 1, Stroke::new(1.0, FRAME), egui::StrokeKind::Inside));
    let (t, k) = (7.0, Stroke::new(1.0, ACCENT.gamma_multiply(0.75)));
    let i = 0.5;
    for (c, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.right_bottom(), -1.0, -1.0), (r.left_bottom(), 1.0, -1.0)] {
        let c = c + vec2(i * dx, i * dy);
        out.push(Shape::line(vec![c + vec2(t * dx, 0.0), c, c + vec2(0.0, t * dy)], k));
    }
    out
}

/// Paints a plate behind `rect`.
pub(crate) fn plate(p: &egui::Painter, r: Rect) {
    p.extend(plate_shapes(r, RAISED, SURFACE));
}

/// Content on a plate with the given inner margin.
pub(crate) fn plated<R>(ui: &mut egui::Ui, margin: impl Into<Margin>, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    plated_in(ui, margin, (RAISED, SURFACE), add)
}

/// `plated` with its own gradient (top, bottom).
pub(crate) fn plated_in<R>(ui: &mut egui::Ui, margin: impl Into<Margin>, fill: (Color32, Color32), add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let bg = ui.painter().add(Shape::Noop);
    let r = egui::Frame::new().inner_margin(margin).show(ui, add);
    ui.painter().set(bg, Shape::Vec(plate_shapes(r.response.rect, fill.0, fill.1)));
    egui::InnerResponse::new(r.inner, r.response)
}

/// Section heading: Cinzel caps, flanked by short ornamental rules, centred in the width.
pub(crate) fn heading(ui: &mut egui::Ui, text: &str) {
    let w = ui.available_width();
    let g = ui.painter().layout_no_wrap(text.to_uppercase(), cinzel_b(12.0), MUTED);
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let gw = tracked_width(&g, 1.6);
    paint_tracked(p, pos2(c.x - gw / 2.0, c.y - g.size().y / 2.0), text.to_uppercase(), 12.0, ENGRAVE, 1.6);
    let len = 44.0_f32.min((w - gw) / 2.0 - 14.0);
    if len > 8.0 {
        let gap = gw / 2.0 + 12.0;
        let col = BRONZE.gamma_multiply(0.85);
        hfade(p, c.x - gap - len, c.x - gap, c.y, Color32::TRANSPARENT, col);
        hfade(p, c.x + gap, c.x + gap + len, c.y, col, Color32::TRANSPARENT);
        diamond(p, pos2(c.x - gap + 3.0, c.y), 2.0, col);
        diamond(p, pos2(c.x + gap - 3.0, c.y), 2.0, col);
    }
}

/// Left-aligned list heading: Cinzel caps with a rule fading out to the right.
pub(crate) fn subheading(ui: &mut egui::Ui, text: &str, indent: f32) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    let p = ui.painter();
    let x = r.left() + indent;
    let end = paint_tracked(p, pos2(x, r.center().y - 6.0), text.to_uppercase(), 10.5, ENGRAVE, 1.4);
    hfade(p, end + 10.0, r.right() - 4.0, r.center().y, LINE_HI, Color32::TRANSPARENT);
}

/// Small engraved caption: Cinzel bold caps, tracked.
pub(crate) fn caps(s: &str, size: f32) -> RichText {
    RichText::new(s.to_uppercase()).font(cinzel_b(size)).color(ENGRAVE).extra_letter_spacing(size * 0.12)
}

/// The same caption as a galley, for painting.
pub(crate) fn caps_galley(p: &egui::Painter, s: &str, size: f32, color: Color32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(&s.to_uppercase(), 0.0, egui::TextFormat { font_id: cinzel_b(size), color, extra_letter_spacing: size * 0.12, ..Default::default() });
    p.layout_job(job)
}

/// Horizontal wash of `color` from the left edge, fading out to the right.
pub(crate) fn wash(p: &egui::Painter, r: Rect, color: Color32) {
    let mut m = egui::Mesh::default();
    let z = Color32::TRANSPARENT;
    for (pt, c) in [(r.left_top(), color), (r.right_top(), z), (r.right_bottom(), z), (r.left_bottom(), color)] {
        m.colored_vertex(pt, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

fn tracked_width(g: &egui::Galley, track: f32) -> f32 {
    g.size().x + track * g.job.text.chars().count().saturating_sub(1) as f32
}

/// Cinzel bold caps with letter spacing; returns the right edge.
fn paint_tracked(p: &egui::Painter, at: egui::Pos2, text: String, size: f32, color: Color32, track: f32) -> f32 {
    let mut job = egui::text::LayoutJob::default();
    job.append(&text, 0.0, egui::TextFormat { font_id: cinzel_b(size), color, extra_letter_spacing: track, ..Default::default() });
    let g = p.layout_job(job);
    let right = at.x + g.size().x;
    p.galley(at, g, color);
    right
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Btn {
    /// Gold on dark, engraved: one per view.
    Primary,
    /// Bronze outline.
    Secondary,
    /// Text only.
    Ghost,
}

/// The one button. `min_w` widens it; the height follows the kind.
pub(crate) fn button(ui: &mut egui::Ui, label: &str, kind: Btn, enabled: bool, min_w: f32) -> egui::Response {
    let (font, h, pad) = match kind {
        Btn::Ghost => (FontId::proportional(12.0), 24.0, 4.0),
        _ => (cinzel_b(12.5), 30.0, 14.0),
    };
    let track = if kind == Btn::Ghost { 0.0 } else { 0.6 };
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, egui::TextFormat { font_id: font, color: Color32::PLACEHOLDER, extra_letter_spacing: track, ..Default::default() });
    let g = ui.painter().layout_job(job);
    let size = vec2((g.size().x + pad * 2.0).max(min_w), h);
    let (r, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), enabled && resp.hovered(), 0.12);
    let down = enabled && resp.is_pointer_button_down_on();
    let p = ui.painter();
    let text_c = match (kind, enabled) {
        (_, false) => FAINT,
        (Btn::Primary, _) => GOLD_LIGHT.lerp_to_gamma(Color32::WHITE, 0.25 * hov),
        (Btn::Secondary, _) => MUTED.lerp_to_gamma(TEXT, 0.4 + 0.6 * hov),
        (Btn::Ghost, _) => MUTED.lerp_to_gamma(TEXT, hov),
    };
    match kind {
        Btn::Primary if enabled => {
            if hov > 0.0 {
                p.add(egui::Shadow { offset: [0, 0], blur: 10, spread: 0, color: ACCENT.gamma_multiply(0.22 * hov) }.as_shape(r, 2));
            }
            let lift = if down { -0.04 } else { 0.1 * hov };
            let top = Color32::from_rgb(0x55, 0x40, 0x1E).lerp_to_gamma(ACCENT, lift.max(0.0));
            let bot = Color32::from_rgb(0x2A, 0x1E, 0x0F);
            p.extend(plate_shapes(r, if down { bot } else { top }, if down { top } else { bot }).into_iter().take(2));
            p.hline(r.x_range().shrink(2.0), r.top() + 1.5, Stroke::new(1.0, GOLD_LIGHT.gamma_multiply(0.3)));
            p.rect_stroke(r, 2, Stroke::new(1.0, ACCENT.gamma_multiply(0.75 + 0.25 * hov)), egui::StrokeKind::Inside);
        }
        Btn::Primary | Btn::Secondary => {
            if hov > 0.0 || down {
                p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, if down { 4 } else { (hov * 8.0) as u8 }));
            }
            let edge = if enabled { FRAME.lerp_to_gamma(BRONZE, 0.35 + 0.65 * hov) } else { LINE_HI };
            p.rect_stroke(r, 2, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
        }
        Btn::Ghost => {}
    }
    let at = r.center() - g.size() / 2.0 + vec2(0.0, if down { 0.5 } else { 0.0 });
    p.galley(at, g, text_c);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Single-line text field: an inset well with a bronze ring on focus.
pub(crate) fn input(ui: &mut egui::Ui, s: &mut String, id: Id, hint: &str, width: f32) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let edge = if focused { BRONZE } else if hovered { FRAME } else { LINE_HI };
    let frame = egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, edge)).corner_radius(2).inner_margin(Margin::symmetric(10, 7));
    ui.add(egui::TextEdit::singleline(s).id(id).frame(frame).hint_text(txt(hint, 12.5, FAINT)).font(FontId::proportional(12.5)).desired_width(width).clip_text(true))
}

/// Filter chip: label and count; the active one sits on a raised plate with a bronze edge.
pub(crate) fn chip(ui: &mut egui::Ui, label: &str, n: Option<usize>, on: bool) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, egui::TextFormat::simple(FontId::proportional(12.5), TEXT));
    if let Some(n) = n {
        job.append(&n.to_string(), 6.0, egui::TextFormat::simple(FontId::proportional(11.0), FAINT));
    }
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 26.0), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
    let p = ui.painter();
    if on {
        p.rect_filled(r, 2, RAISED);
        p.rect_stroke(r, 2, Stroke::new(1.0, FRAME), egui::StrokeKind::Inside);
        p.hline(r.x_range().shrink(6.0), r.bottom() - 1.5, Stroke::new(1.0, ACCENT.gamma_multiply(0.7)));
    } else if hov > 0.0 {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    let c = if on { GOLD_LIGHT } else { MUTED.lerp_to_gamma(TEXT, hov) };
    p.galley(r.center() - g.size() / 2.0, g, c);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Page tab: Cinzel label and a count; the active tab is gold over an ornamental rule.
pub(crate) fn tab(ui: &mut egui::Ui, label: &str, n: Option<usize>, on: bool, size: f32) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(label, 0.0, egui::TextFormat { font_id: cinzel_b(size), color: TEXT, extra_letter_spacing: 0.8, ..Default::default() });
    if let Some(n) = n {
        job.append(&n.to_string(), 7.0, egui::TextFormat::simple(FontId::proportional(11.0), FAINT));
    }
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 8.0, g.size().y + 12.0), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
    let p = ui.painter();
    let c = if on { ACCENT } else { FAINT.lerp_to_gamma(TEXT, 0.35 + 0.5 * hov) };
    p.galley(pos2(r.left() + 4.0, r.top() + 2.0), g, c);
    if on {
        ornament_rule(p, r.x_range(), r.bottom() - 3.0, ACCENT.gamma_multiply(0.85));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A socket: the dark ring item icons sit in (the logo's socket, as a frame).
pub(crate) fn socket(p: &egui::Painter, c: egui::Pos2, r: f32) {
    p.circle_filled(c, r, WELL);
    p.circle_stroke(c, r, Stroke::new(1.0, FRAME));
    p.circle_stroke(c, r - 2.0, Stroke::new(1.0, Color32::from_black_alpha(160)));
}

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

/// Trade tag (e.g. "annul") to item name, for every item that has an embedded icon.
static TAGS: OnceLock<HashMap<String, String>> = OnceLock::new();

/// Builds the tag table from the parser data; call once at startup.
pub fn init_tags(data: &Data) {
    TAGS.get_or_init(|| {
        let names = ITEM_ICONS.iter().map(|(n, _)| *n).chain(ICON_BYTES.iter().map(|(n, _)| *n));
        names.filter_map(|n| Some((data.item(Ns::Item, n)?.trade_tag.as_deref()?.to_string(), n.to_string()))).collect()
    });
}

/// Canonical (full name, short label) for a currency name or trade id.
pub(crate) fn currency(name: &str) -> (&str, &str) {
    let lower = name.to_lowercase();
    match lower.trim_end_matches(" orb") {
        "exalted" | "ex" => ("Exalted Orb", "ex"),
        "divine" | "div" => ("Divine Orb", "div"),
        "chaos" => ("Chaos Orb", "chaos"),
        _ => match TAGS.get().and_then(|t| t.get(name)) {
            Some(full) => (full, name),
            None => (name, name),
        },
    }
}

include!(concat!(env!("OUT_DIR"), "/item_icons.rs"));

/// Item icons are embedded (see `build.rs`); decoded on first use.
struct Items {
    ctx: egui::Context,
    files: HashMap<&'static str, &'static [u8]>,
    cache: Mutex<HashMap<String, Option<egui::TextureHandle>>>,
}
static ITEMS: OnceLock<Items> = OnceLock::new();

fn init_items(ctx: &egui::Context) {
    ITEMS.get_or_init(|| Items { ctx: ctx.clone(), files: ITEM_ICONS.iter().copied().collect(), cache: Mutex::new(HashMap::new()) });
}

fn item_tex(name: &str) -> Option<egui::TextureHandle> {
    let it = ITEMS.get()?;
    let mut cache = it.cache.lock().ok()?;
    cache
        .entry(name.to_string())
        .or_insert_with(|| {
            let (size, buf) = decode_png(it.files.get(name)?)?;
            Some(it.ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &buf), egui::TextureOptions::LINEAR))
        })
        .clone()
}

/// Embedded currency icon, else the embedded item icon.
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
    GRAIN.get_or_init(|| make_grain(ctx));
    init_items(ctx);
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..]),
        ("inter-semibold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        ("cinzel", include_bytes!("../assets/fonts/Cinzel-Regular.ttf")),
        ("cinzel-bold", include_bytes!("../assets/fonts/Cinzel-Bold.ttf")),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "inter".into());
    // Same fallbacks (symbols, emoji) as the regular face.
    let rest: Vec<String> = prop.iter().skip(1).cloned().collect();
    for (family, face) in [(SEMIBOLD, "inter-semibold"), (DISPLAY, "cinzel"), (DISPLAY_BOLD, "cinzel-bold")] {
        let list = std::iter::once(face.to_string()).chain(rest.iter().cloned()).collect();
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    let r = CornerRadius::same(2);
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.extreme_bg_color = WELL;
    v.faint_bg_color = RAISED;
    v.window_corner_radius = CornerRadius::same(2);
    v.menu_corner_radius = CornerRadius::same(2);
    v.window_stroke = Stroke::new(1.0, FRAME);
    v.window_shadow = egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(150) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(140) };
    v.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.text_cursor.stroke = Stroke::new(1.5, ACCENT);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = AMBER;
    v.error_fg_color = RED;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = r;
    for (s, fill, edge) in [(&mut w.inactive, WELL, LINE_HI), (&mut w.hovered, RAISED, BRONZE), (&mut w.active, RAISED, ACCENT), (&mut w.open, RAISED, BRONZE)] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::new(1.0, edge);
        s.fg_stroke = Stroke::new(1.0, TEXT);
        s.corner_radius = r;
        s.expansion = 0.0;
    }
    w.inactive.fg_stroke = Stroke::new(1.0, MUTED);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.button_padding = vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.window_margin = Margin::same(12);
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.scroll.floating = true;
        s.interaction.selectable_labels = false;
        for (t, size) in [
            (TextStyle::Heading, T_TITLE),
            (TextStyle::Body, T_BODY),
            (TextStyle::Button, T_BODY),
            (TextStyle::Small, T_SMALL),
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
        Rarity::Unique => UNIQUE,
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

/// Notice for a snapshot of another league than the configured one (kept while the new one loads).
pub fn other_league(snap: Option<&PriceSnapshot>, league: &str) -> Option<String> {
    let s = snap.filter(|s| !league.is_empty() && s.league != league)?;
    Some(format!("Showing {} prices while {league} loads", s.league))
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
    egui::Frame::new().fill(color.gamma_multiply(0.08)).stroke(Stroke::new(1.0, color.gamma_multiply(0.25))).corner_radius(2).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
            diamond(ui.painter(), r.center(), 3.0, color);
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
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    socket(ui.painter(), r.center(), 20.0);
                    ui.painter().image(t.id(), Rect::from_center_size(r.center(), vec2(30.0, 30.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    ui.add_space(4.0);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(egui::Label::new(RichText::new(&it.name).font(cinzel_b(17.0)).color(color).extra_letter_spacing(0.4)).wrap());
                    subline(ui, it);
                });
            });
        });
    });
    if let (Some(s), Some(e)) = (snap, entry) {
        ui.add_space(6.0);
        market(ui, s, e);
    }
    ui.add_space(8.0);
    let r = ui.available_rect_before_wrap();
    ornament_rule(ui.painter(), r.x_range(), r.top(), color.lerp_to_gamma(BRONZE, 0.5).gamma_multiply(0.85));
    ui.add_space(6.0);
}

/// Polyline of `vals` scaled into `r`.
pub(crate) fn spark(p: &egui::Painter, r: Rect, vals: &[f64], color: Color32) {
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

/// (physical, elemental, total) damage per second from average hits and attack speed.
fn dps(p: &Properties) -> Option<(f64, f64, f64)> {
    let aps = p.attack_speed?;
    let avg = |d: Option<(f64, f64)>| d.map_or(0.0, |(lo, hi)| (lo + hi) / 2.0 * aps);
    let (phys, ele, chaos) = (avg(p.physical_damage), avg(p.elemental_damage), avg(p.chaos_damage));
    (phys + ele + chaos > 0.0).then_some((phys, ele, phys + ele + chaos))
}

/// Weapon DPS or armour totals, and links to the item's wiki pages.
fn info(ui: &mut egui::Ui, it: &ParsedItem) {
    let p = &it.properties;
    let mut stats: Vec<(&str, String)> = Vec::new();
    if let Some((phys, ele, total)) = dps(p) {
        for (k, v) in [("pDPS", phys), ("eDPS", ele)] {
            if v > 0.0 {
                stats.push((k, format!("{v:.0}")));
            }
        }
        stats.push(("DPS", format!("{total:.0}")));
        stats.push(("APS", format!("{:.2}", p.attack_speed.unwrap_or(0.0))));
        if let Some(c) = p.crit_chance {
            stats.push(("Crit", format!("{c:.1}%")));
        }
    }
    for (k, v) in [("Armour", p.armour), ("Evasion", p.evasion), ("ES", p.energy_shield)] {
        if let Some(v) = v {
            stats.push((k, v.to_string()));
        }
    }
    let name = match it.rarity {
        Rarity::Unique | Rarity::Currency | Rarity::Gem => Some(it.name.as_str()),
        _ => it.base.as_ref().map(|b| &*b.name).or(it.base_line.as_deref()).or(Some(it.name.as_str())),
    }
    .map(|n| n.replace(' ', "_"));
    if stats.is_empty() && name.is_none() {
        return;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (k, v) in stats {
            ui.label(txt(k, 11.0, FAINT));
            ui.add_space(-6.0);
            ui.label(bold(v, 12.5, if k == "DPS" { ACCENT } else { TEXT }));
        }
        if let Some(n) = name {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if button(ui, "Wiki", Btn::Ghost, true, 0.0).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://www.poe2wiki.net/wiki/{n}")));
                }
                if button(ui, "poe2db", Btn::Ghost, true, 0.0).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://poe2db.tw/us/{n}")));
                }
            });
        }
    });
    ui.add_space(4.0);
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
        if let Some(total) = e.sparkline.iter().rev().find_map(|v| *v) {
            // Cumulative change against 7 days ago: the week's change is the last point.
            let col = if total >= 1.0 { GREEN } else if total <= -1.0 { RED } else { MUTED };
            let vals: Vec<f64> = std::iter::once(0.0).chain(crate::market::cumulative(e)).collect();
            let (rect, _) = ui.allocate_exact_size(vec2(44.0, 16.0), Sense::hover());
            spark(ui.painter(), rect.shrink2(vec2(0.0, 1.0)), &vals, col.gamma_multiply(0.9));
            ui.label(bold(format!("{total:+.1}%"), 11.5, col));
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
            let f = freshness(snap);
            let age = f.changed_age;
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            if f.stale {
                ui.label(txt(format!("{} old", ago(age)), 11.0, AMBER))
                    .on_hover_text(format!("{} prices are stale and may be out of date (checked {} ago)", snap.source, ago(f.checked_age)));
                let (r, _) = ui.allocate_exact_size(vec2(5.0, 5.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 2.5, AMBER);
            } else {
                ui.label(txt(format!("{source} \u{b7} {}", ago(age)), 11.0, FAINT)).on_hover_text(format!("{}\nchecked {} ago", snap.source, ago(f.checked_age)));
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
        .corner_radius(2)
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
            .corner_radius(2)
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
    let bar = Rect::from_min_max(pos2(rect.left() + 3.0, rect.top() + 6.0), pos2(rect.left() + 5.0, rect.bottom() - 6.0));
    ui.painter().set(
        bg,
        Shape::Vec(vec![
            Shape::rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8)),
            Shape::rect_filled(bar, 0, ACCENT.gamma_multiply(0.75 * on)),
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
        let b = egui::Button::new(txt(t, 12.0, c))
            .fill(if st.corrupted == Tri::Any { Color32::TRANSPARENT } else { c.gamma_multiply(0.10) })
            .stroke(if st.corrupted == Tri::Any { Stroke::NONE } else { Stroke::new(1.0, c.gamma_multiply(0.35)) })
            .corner_radius(2);
        if ui.add(b).on_hover_text("Click to cycle: any / corrupted / not corrupted").clicked() {
            st.corrupted = next;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let busy = matches!(st.search, Search::Searching);
            let n = st.filters.iter().filter(|f| f.enabled).count();
            let label = if busy { "Searching\u{2026}".to_string() } else { format!("Search  {n}") };
            clicked = button(ui, &label, Btn::Primary, searchable && !busy, 112.0)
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
            ui.add_space(6.0);
            let r = ui.available_rect_before_wrap();
            ornament_rule(ui.painter(), r.x_range(), r.top(), BRONZE.gamma_multiply(0.6));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if let Some((first, mid)) = spread(search) {
                    ui.label(caps(&format!("{total} listed"), 11.5));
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
                    ui.label(caps("No listings found", 11.5));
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
    if pinned {
        wash(p, rect, ACCENT.gamma_multiply(0.10));
    } else if hov > 0.0 {
        p.rect_filled(rect, 0, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    let y = rect.center().y;
    let col = rect.left() + 46.0;
    p.text(pos2(col, y), Align2::RIGHT_CENTER, num(r.amount), semi(13.0), TEXT);
    let (full, short) = currency(&r.currency);
    match icon_tex(full) {
        Some(t) => {
            let ir = Rect::from_center_size(pos2(col + 12.0, y), vec2(18.0, 18.0));
            p.image(t.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            ui.interact(ir, id.with("cur"), Sense::hover()).on_hover_text(full);
        }
        None => {
            p.text(pos2(col + 4.0, y), Align2::LEFT_CENTER, short, FontId::proportional(11.5), MUTED);
        }
    }
    let p = ui.painter();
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
            let shadow = ui.painter().add(Shape::Noop);
            let r = plated_in(ui, Margin::same(1), (Color32::from_rgb(9, 7, 6), Color32::from_rgb(5, 4, 3)), |ui| {
                ui.set_width(CARD_W);
                ui.spacing_mut().item_spacing.y = 0.0;
                card_body(ui, l, it, wanted);
            });
            ui.painter().set(shadow, egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(150) }.as_shape(r.response.rect, 2));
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
    let fmt = |c| egui::TextFormat { font_id: cinzel_b(15.0), color: c, extra_letter_spacing: 0.5, ..Default::default() };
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
    egui::Frame::new().fill(SURFACE).inner_margin(Margin::symmetric(10, 7)).show(ui, |ui| {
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
        Ok(it) => {
            hero(ui, it, snap, &st.search);
            info(ui, it);
        }
    }
    if let Some(n) = other_league(snap, league) {
        status(ui, AMBER, &n);
    }
    let gear = rarity.is_some_and(|r| matches!(r, Rarity::Normal | Rarity::Magic | Rarity::Rare | Rarity::Unique));
    if let Some(r) = rarity
        && gear
    {
        ui.add_space(2.0);
        search = mods(ui, st, searchable, r == Rarity::Unique);
        results(ui, st, r == Rarity::Unique);
    } else {
        unknown_lines(ui, st);
    }
    ui.add_space(if gear { 10.0 } else { 2.0 });
    if gear {
        let rr = ui.available_rect_before_wrap();
        ui.painter().hline(rr.x_range(), rr.top(), Stroke::new(1.0, LINE));
        ui.add_space(6.0);
    }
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
        egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(Margin::same(8)).show(ui, |ui| {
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
        let shadow = ui.painter().add(Shape::Noop);
        let r = plated(ui, Margin { left: 12, right: 12, top: 14, bottom: 10 }, |ui| {
            ui.set_width(372.0);
            if advanced {
                ui.label(caps("Advanced", 9.5));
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
        ui.painter().set(shadow, egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(160) }.as_shape(r.response.rect, 2));
    });
    (shown.response.rect, search)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dps_sums_hits_times_speed() {
        let p = poex2_parser::Properties { physical_damage: Some((36.0, 61.0)), elemental_damage: Some((10.0, 30.0)), attack_speed: Some(1.2), ..Default::default() };
        let (ph, el, tot) = super::dps(&p).unwrap();
        assert!((ph - 58.2).abs() < 1e-9 && (el - 24.0).abs() < 1e-9 && (tot - 82.2).abs() < 1e-9);
        assert!(super::dps(&poex2_parser::Properties::default()).is_none());
    }

    use super::freshness_at;
    #[test]
    fn freshness_rules() {
        let (now, h) = (1_000_000, 3600);
        assert!(!freshness_at(now, now - 5 * h, Some(now - 60), false).stale, "quiet league, recently checked");
        assert!(freshness_at(now, now - 5 * h, None, false).stale, "no header: falls back to fetched_at");
        assert!(freshness_at(now, now - h, Some(now - 4 * h), false).stale, "checked long ago");
        assert!(freshness_at(now, now - h, Some(now - 60), true).stale, "last fetch failed");
        let f = freshness_at(now, now - 5 * h, Some(now - 240), false);
        assert_eq!((f.changed_age, f.checked_age), (5 * h, 240));
    }

    #[allow(dead_code)]
    mod fixtures {
        include!("../parser/tests/fixtures/mod.rs");
    }

    fn query(text: &str, edit: impl FnOnce(&mut super::PanelState)) -> String {
        let data = crate::load_data().unwrap();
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

#[cfg(test)]
mod other_league_tests {
    use super::*;

    #[test]
    fn notice_only_for_other_league() {
        let snap = PriceSnapshot { league: "Standard".into(), source: String::new(), fetched_at: 0, divine_in_exalted: None, entries: vec![] };
        assert_eq!(other_league(Some(&snap), "Fate"), Some("Showing Standard prices while Fate loads".into()));
        assert_eq!(other_league(Some(&snap), "Standard"), None);
        assert_eq!(other_league(None, "Fate"), None);
    }
}

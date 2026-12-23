//! Design system shared by every window: palette, type and spacing scales, fonts, the plate and
//! its ornaments, the common widgets, and the embedded icons.
//!
//! Ink and aged metal, after the logo kit: warm near-black surfaces, parchment text, aged gold
//! for what matters, bronze for structure. Blood red only for danger, closing and corruption.
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Margin, Rect, RichText, Sense, Shape, Stroke, TextStyle,
    TextWrapMode, WidgetText, pos2, vec2,
};
use poex2_parser::{Data, Ns};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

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
pub const ACCENT: Color32 = Color32::from_rgb(0xD4, 0xAE, 0x62);
/// Light gold for text set on gold-edged controls.
pub const GOLD_LIGHT: Color32 = Color32::from_rgb(0xF0, 0xD9, 0xA2);
/// Bronze: secondary edges, heading ornaments.
pub const BRONZE: Color32 = Color32::from_rgb(0x9A, 0x75, 0x36);
/// Parchment text, then three quieter steps.
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xDF, 0xC9);
pub const MUTED: Color32 = Color32::from_rgb(0xA3, 0x97, 0x82);
pub const FAINT: Color32 = Color32::from_rgb(0x8E, 0x82, 0x70);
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

pub(crate) fn cinzel(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Cinzel, bold (headings, labels, buttons: reads better small).
pub(crate) fn cinzel_b(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_BOLD.into()))
}

pub(crate) fn disp(s: impl Into<String>, size: f32, c: Color32) -> RichText {
    RichText::new(s).font(cinzel_b(size)).color(c).extra_letter_spacing(size * 0.05)
}

/// `r` filled with one colour per corner: top-left, top-right, bottom-right, bottom-left.
pub(crate) fn gradient(r: Rect, colors: [Color32; 4]) -> Shape {
    let mut m = egui::Mesh::default();
    for (pt, c) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(colors) {
        m.colored_vertex(pt, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    Shape::mesh(m)
}

fn hfade(p: &egui::Painter, x0: f32, x1: f32, y: f32, c0: Color32, c1: Color32) {
    p.add(gradient(Rect::from_min_max(pos2(x0, y - 0.5), pos2(x1, y + 0.5)), [c0, c1, c1, c0]));
}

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
    out.push(gradient(r, [top, top, bottom, bottom]));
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

pub(crate) fn plate(p: &egui::Painter, r: Rect) {
    p.extend(plate_shapes(r, RAISED, SURFACE));
}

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

pub(crate) fn caps(s: &str, size: f32) -> RichText {
    RichText::new(s.to_uppercase()).font(cinzel_b(size)).color(ENGRAVE).extra_letter_spacing(size * 0.12)
}

pub(crate) fn caps_galley(p: &egui::Painter, s: &str, size: f32, color: Color32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(&s.to_uppercase(), 0.0, egui::TextFormat { font_id: cinzel_b(size), color, extra_letter_spacing: size * 0.12, ..Default::default() });
    p.layout_job(job)
}

/// Horizontal wash of `color` from the left edge, fading out to the right.
pub(crate) fn wash(p: &egui::Painter, r: Rect, color: Color32) {
    let z = Color32::TRANSPARENT;
    p.add(gradient(r, [color, z, z, color]));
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

pub(crate) fn switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let p = ui.painter();
    p.rect_filled(r, 11, WELL.lerp_to_gamma(ACCENT.gamma_multiply(0.45), t));
    p.rect_stroke(r, 11, Stroke::new(1.0, LINE_HI.lerp_to_gamma(ACCENT, t)), egui::StrokeKind::Inside);
    let x = egui::lerp((r.left() + 11.0)..=(r.right() - 11.0), t);
    p.circle_filled(egui::pos2(x, r.center().y), 7.0, MUTED.lerp_to_gamma(GOLD_LIGHT, t));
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

/// Currency icons that take precedence over the item icons of the same name.
const ICON_BYTES: [(&str, &[u8]); 3] = [
    ("Exalted Orb", include_bytes!("../assets/currency/exalted.png")),
    ("Divine Orb", include_bytes!("../assets/currency/divine.png")),
    ("Chaos Orb", include_bytes!("../assets/currency/chaos.png")),
];

pub(crate) fn decode_png(bytes: &[u8]) -> Option<([usize; 2], Vec<u8>)> {
    let mut r = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    if r.info().width > 2048 || r.info().height > 2048 {
        return None;
    }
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

pub(crate) const LOGO_GOLD: &[u8] = include_bytes!("../assets/logo/poex2-symbol-gold.png");
pub(crate) const LOGO_HERO: &[u8] = include_bytes!("../assets/logo/poex2-symbol-hero.png");

/// Window icon from the 256 px logo render, decoded once. The main window's builder is rebuilt
/// every frame, and egui re-sends the icon to the OS whenever the `Arc` is a new one.
pub fn window_icon() -> Arc<egui::IconData> {
    static ICON: OnceLock<Arc<egui::IconData>> = OnceLock::new();
    ICON.get_or_init(|| {
        let icon = decode_png(include_bytes!("../assets/logo/poex2-256.png")).map(|(size, rgba)| egui::IconData { rgba, width: size[0] as u32, height: size[1] as u32 });
        Arc::new(icon.unwrap_or_default())
    })
    .clone()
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

/// Item and currency icons: embedded (see `build.rs`), else downloaded (`icons`). Textures are
/// made on first draw, shrunk to `ICON_PX`, and dropped when not drawn for `TEX_IDLE` or when
/// more than `TEX_MAX` are held.
struct Items {
    ctx: egui::Context,
    files: HashMap<&'static str, &'static [u8]>,
    cache: Mutex<TexCache>,
}

struct TexCache {
    map: HashMap<String, (Option<egui::TextureHandle>, Instant)>,
    swept: Instant,
}

static ITEMS: OnceLock<Items> = OnceLock::new();
pub(crate) const ICON_PX: usize = 64;
const TEX_MAX: usize = 256;
const TEX_IDLE: Duration = Duration::from_secs(60);
const SWEEP_EVERY: Duration = Duration::from_secs(5);

fn init_items(ctx: &egui::Context) {
    ITEMS.get_or_init(|| Items {
        ctx: ctx.clone(),
        files: ITEM_ICONS.iter().chain(&ICON_BYTES).copied().collect(),
        cache: Mutex::new(TexCache { map: HashMap::new(), swept: Instant::now() }),
    });
}

pub(crate) fn icon_bytes(name: &str) -> Option<&'static [u8]> {
    ICON_BYTES.iter().chain(ITEM_ICONS).find(|(n, _)| *n == name).map(|(_, b)| *b)
}

pub(crate) fn embedded(name: &str) -> bool {
    ITEMS.get().is_some_and(|it| it.files.contains_key(name))
}

pub(crate) fn icon_tex(name: &str) -> Option<egui::TextureHandle> {
    let it = ITEMS.get()?;
    let mut c = it.cache.lock().ok()?;
    let now = Instant::now();
    if now - c.swept > SWEEP_EVERY {
        c.swept = now;
        c.map.retain(|_, (_, used)| now - *used < TEX_IDLE);
        if c.map.len() > TEX_MAX {
            let mut used: Vec<Instant> = c.map.values().map(|v| v.1).collect();
            used.sort_unstable();
            let cut = used[used.len() - TEX_MAX];
            c.map.retain(|_, (_, u)| *u >= cut);
        }
    }
    if let Some((t, used)) = c.map.get_mut(name) {
        *used = now;
        return t.clone();
    }
    let disk;
    let bytes = match it.files.get(name) {
        Some(b) => *b,
        // Not cached until the file exists: a download may still bring it.
        None => {
            disk = std::fs::read(crate::icons::cached(name)?).ok()?;
            &disk[..]
        }
    };
    let t = decode_png(bytes).map(|(size, buf)| {
        let (size, buf) = shrink(size, buf, ICON_PX);
        it.ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &buf), egui::TextureOptions::LINEAR)
    });
    c.map.insert(name.to_string(), (t.clone(), now));
    t
}

/// Box filter down to at most `max` px on the long edge, keeping the aspect; alpha-weighted so
/// transparent pixels do not darken the edges.
pub(crate) fn shrink(size: [usize; 2], rgba: Vec<u8>, max: usize) -> ([usize; 2], Vec<u8>) {
    let [w, h] = size;
    let long = w.max(h);
    if long <= max {
        return (size, rgba);
    }
    let (nw, nh) = ((w * max).div_ceil(long).max(1), (h * max).div_ceil(long).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
            let mut acc = [0u64; 4];
            for sy in y0..y1 {
                for p in rgba[(sy * w + x0) * 4..(sy * w + x1) * 4].as_chunks::<4>().0 {
                    let a = u64::from(p[3]);
                    for k in 0..3 {
                        acc[k] += u64::from(p[k]) * a;
                    }
                    acc[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let rgb = |k: usize| acc[k].checked_div(acc[3]).unwrap_or(0) as u8;
            out.extend([rgb(0), rgb(1), rgb(2), (acc[3] / n) as u8]);
        }
    }
    ([nw, nh], out)
}

/// Where to draw `t` inside a `px` square at `center`, keeping its aspect (unique art is often 2x3).
pub(crate) fn icon_rect(t: &egui::TextureHandle, center: egui::Pos2, px: f32) -> Rect {
    let s = t.resolution_vec2();
    Rect::from_center_size(center, s * (px / s.x.max(s.y).max(1.0)))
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
    let tail = tex.is_none().then(|| galley(ui, txt(short, (px * 0.6).max(11.0), MUTED)));
    let gap = 3.0;
    let tail_w = tail.as_ref().map_or(0.0, |t| t.size().x + gap);
    let icon_w = if tex.is_some() { px + gap } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + tail_w + icon_w, g.size().y.max(px)), Sense::hover());
    let p = ui.painter();
    let y = rect.center().y;
    let mut x = rect.left() + g.size().x + gap;
    p.galley(pos2(rect.left(), y - g.size().y / 2.0), g, TEXT);
    if let Some(t) = tail {
        let w = t.size().x;
        p.galley(pos2(x, y - t.size().y / 2.0), t, MUTED);
        x += w + gap;
    }
    if let Some(t) = tex {
        p.image(t.id(), Rect::from_min_size(pos2(x, y - px / 2.0), vec2(px, px)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    resp.on_hover_text(full)
}

/// A currency icon alone, `px` square, its full name on hover (short name when there is no icon).
pub(crate) fn unit_icon(ui: &mut egui::Ui, cur: &str, px: f32) -> egui::Response {
    let (full, short) = currency(cur);
    match icon_tex(full) {
        Some(t) => ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(px, px)).sense(Sense::hover())),
        None => ui.label(txt(short, (px * 0.7).max(11.0), MUTED)),
    }
    .on_hover_text(full)
}

pub fn apply_theme(ctx: &egui::Context) {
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

/// Width of a value chip: room for five digits.
pub const CHIP_W: f32 = 52.0;

/// Inline editable number: an inset chip that only shows an edge on hover or focus.
pub(crate) fn value_chip(ui: &mut egui::Ui, s: &mut String, id: Id, hint: &str, on: f32) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let stroke = if focused {
        ACCENT.gamma_multiply(0.7)
    } else if hovered {
        LINE_HI
    } else {
        // Off: outlined, so it still reads as an input to type in, not a disabled one.
        LINE.lerp_to_gamma(Color32::TRANSPARENT, on)
    };
    let frame = egui::Frame::new()
        .fill(WELL.gamma_multiply(0.55 + 0.45 * on.max(focused as u8 as f32)))
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(2)
        .inner_margin(Margin::symmetric(6, 2));
    let mut r = ui.add(
        egui::TextEdit::singleline(s)
            .id(id)
            .frame(frame)
            .font(semi(13.0))
            .text_color(MUTED.lerp_to_gamma(TEXT, on))
            .hint_text(txt(hint, 12.0, FAINT))
            .desired_width(CHIP_W)
            .align(Align2::RIGHT_CENTER),
    )
    .on_hover_cursor(egui::CursorIcon::Text);
    // The wheel steps the value: the mouse always reaches the overlay, typed keys may not.
    if r.hovered() {
        let (dy, big) = ui.input_mut(|i| {
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            let dy: f32 = i.events.iter().filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None }).sum();
            (dy, i.modifiers.shift)
        });
        if dy != 0.0
            && let Some(v) = nudge(s, dy > 0.0, big)
        {
            *s = v;
            r.mark_changed();
        }
    }
    r
}

/// `s` one step up or down: 1, or 0.1 for decimals; ten times that with `big`. Empty counts as 0.
fn nudge(s: &str, up: bool, big: bool) -> Option<String> {
    let t = s.trim();
    let v: f64 = if t.is_empty() { 0.0 } else { t.parse().ok()? };
    let dec = t.contains('.');
    let step = if dec { 0.1 } else { 1.0 } * if big { 10.0 } else { 1.0 } * if up { 1.0 } else { -1.0 };
    let n = v + step;
    Some(if dec { format!("{n:.1}") } else { format!("{}", n.round() as i64) })
}

#[cfg(test)]
mod nudge_tests {
    #[test]
    fn steps() {
        use super::nudge;
        assert_eq!(nudge("39", true, false).as_deref(), Some("40"));
        assert_eq!(nudge("39", false, true).as_deref(), Some("29"));
        assert_eq!(nudge("1.5", true, false).as_deref(), Some("1.6"));
        assert_eq!(nudge("", true, false).as_deref(), Some("1"));
        assert_eq!(nudge("abc", true, false), None);
    }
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

/// Hover fade for a row whose rect is remembered from the previous frame.
pub(crate) fn row_hover(ui: &egui::Ui, id: Id) -> f32 {
    let prev: Option<Rect> = ui.ctx().data(|d| d.get_temp(id));
    let hov = prev.is_some_and(|r| ui.rect_contains_pointer(r));
    ui.ctx().animate_bool_with_time(id.with("hover"), hov, 0.1)
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn shrinks_keeping_aspect() {
        let (size, buf) = super::shrink([94, 141], vec![200; 94 * 141 * 4], 64);
        assert_eq!(size, [43, 64]);
        assert_eq!(buf.len(), 43 * 64 * 4);
        assert!(buf.iter().all(|v| *v == 200));
        let (size, _) = super::shrink([64, 64], vec![0; 64 * 64 * 4], 64);
        assert_eq!(size, [64, 64]);
    }
}

/// Where a price-sorted list crosses one Divine Orb: the first index whose side differs from the
/// row before, given each row's "worth a divine or more" flag.
pub(crate) fn div_step(big: &[bool]) -> Option<usize> {
    (1..big.len()).find(|&i| big[i] != big[i - 1])
}

/// A labelled rule marking that step: "1+ [div]" above rows worth a divine or more, "<1 [div]"
/// above rows worth less. `num_right` lines the label up with the price numbers above it.
pub(crate) fn div_rule(ui: &mut egui::Ui, h: f32, num_right: f32, big: bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    let y = r.center().y;
    let t = p.text(pos2(num_right, y), Align2::RIGHT_CENTER, if big { "1+" } else { "<1" }, semi(11.5), MUTED);
    let end = match icon_tex("Divine Orb") {
        Some(tex) => {
            let ir = Rect::from_center_size(pos2(t.right() + 12.0, y), vec2(16.0, 16.0));
            p.image(tex.id(), ir, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            ir.right()
        }
        None => p.text(pos2(t.right() + 4.0, y), Align2::LEFT_CENTER, "div", FontId::proportional(11.5), MUTED).right(),
    };
    p.hline(r.left() + 10.0..=t.left() - 8.0, y, Stroke::new(1.0, LINE_HI));
    p.hline(end + 8.0..=r.right() - 10.0, y, Stroke::new(1.0, LINE_HI));
    resp.on_hover_text(if big { "From here on: worth one Divine Orb or more" } else { "From here on: worth less than one Divine Orb" });
}

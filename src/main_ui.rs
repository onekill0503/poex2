//! The main window: our own title bar, sidebar navigation with the Prices, Regex and Settings
//! pages, and resize edges (the window has no OS decorations).
use crate::config::{self, Config};
use crate::market::Market;
use crate::panel::{ABOUT, ACCENT, BG, FAINT, LINE, LINE_HI, MUTED, RAISED, RED, TEXT, WELL, bold, logo_tex, row_hover, semi, txt, LOGO_GOLD, LOGO_HERO};
use crate::regex_ui::RegexUi;
use eframe::egui::{self, Align, Align2, Color32, CursorIcon, Id, Key, Layout, Margin, Rect, ResizeDirection, Sense, Stroke, ViewportCommand, pos2, vec2};
use global_hotkey::hotkey::HotKey;
use poex2_types::PriceSnapshot;
use std::sync::{Arc, Mutex};

pub const SIDEBAR_W: f32 = 176.0;
pub const TITLE_H: f32 = 38.0;
/// Window button width, as Windows sizes them.
const BUTTON_W: f32 = 46.0;
/// The logo's Blood Red: close-button hover.
const CLOSE_RED: Color32 = Color32::from_rgb(0xC4, 0x38, 0x2A);

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Currency,
    Regex,
    Settings,
}

pub struct MainUi {
    pub page: Page,
    pub market: Market,
    pub regex: RegexUi,
    pub snapshot: Option<Arc<PriceSnapshot>>,
    /// The saved configuration; Settings edits a copy.
    pub config: Config,
    /// One line about the overlay at the foot of the sidebar: dot colour, text, hover detail.
    pub status: (Color32, String, String),
    /// Mock mode: league names for the dropdown instead of asking the price service.
    pub mock_leagues: Option<Vec<String>>,
    /// A tray icon exists: closing hides the window instead of quitting.
    pub tray: bool,
    /// Set by the UI; the owner of the viewport hides the window / quits the app and clears it.
    pub hide: bool,
    pub quit: bool,
    /// The one-time "keeps running in the tray" note is open.
    pub hint: bool,
    /// Screenshots: draw this window button (0 close, 1 maximize, 2 minimize) as hovered.
    pub hover_button: Option<usize>,
    settings: Settings,
}

/// League names from the price service, filled by a worker thread.
type Leagues = Arc<Mutex<Option<Result<Vec<String>, String>>>>;

struct Settings {
    draft: Config,
    /// Hotkey row waiting for a key press.
    capturing: Option<usize>,
    /// Result of the last save or capture, and whether it is an error.
    note: Option<(String, bool)>,
    leagues: Leagues,
    /// A league list request was started since Settings was opened.
    asked: bool,
}

/// "ctrl+shift+r" as "Ctrl + Shift + R".
pub fn pretty(hotkey: &str) -> String {
    hotkey
        .split('+')
        .map(|p| {
            let mut c = p.trim().chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

impl MainUi {
    pub fn new(config: Config, regex: RegexUi) -> Self {
        Self {
            page: Page::Currency,
            market: Market::default(),
            regex,
            snapshot: None,
            settings: Settings { draft: config.clone(), capturing: None, note: None, leagues: Leagues::default(), asked: false },
            mock_leagues: None,
            tray: false,
            hide: false,
            quit: false,
            hint: false,
            hover_button: None,
            status: (FAINT, String::new(), String::new()),
            config,
        }
    }

    /// Close was asked for: hide now, or first show the one-time tray note.
    pub fn request_hide(&mut self) {
        if self.config.tray_hint_shown {
            self.hide = true;
        } else {
            self.hint = true;
        }
    }

    /// Draws the whole window. `dev` adds a section at the foot of the sidebar.
    pub fn show(&mut self, ui: &mut egui::Ui, dev: Option<&mut dyn FnMut(&mut egui::Ui)>) {
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(BG).stroke(Stroke::NONE))
            .show(ui, |ui| self.title_bar(ui));
        egui::Panel::left("nav")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 10, right: 10, top: 14, bottom: 12 }))
            .show(ui, |ui| self.sidebar(ui, dev));
        if self.page != Page::Settings {
            self.settings.asked = false;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 24, right: 24, top: 18, bottom: 16 }))
            .show(ui, |ui| match self.page {
                Page::Currency => self.market.show(ui, self.snapshot.as_deref()),
                Page::Regex => {
                    title(ui, "Regex", "Search strings for the stash and vendor windows. Copy, then paste into the game's search box.");
                    self.regex.show(ui);
                }
                Page::Settings => self.settings(ui),
            });
        if self.hint {
            self.tray_hint(ui.ctx());
        }
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        if !maximized {
            resize_edges(ui);
            let r = ui.ctx().content_rect();
            ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("window_edge"))).rect_stroke(r, 0, Stroke::new(1.0, LINE_HI), egui::StrokeKind::Inside);
        }
    }

    /// Logo and name, the league, then minimize / maximize / close. Drag moves the window,
    /// double-click maximizes.
    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        let ctx = ui.ctx().clone();
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let bar = ui.interact(r, Id::unique("titlebar_drag"), Sense::click_and_drag());
        if bar.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE));
        let y = r.center().y;
        // Symbol, then the name as plain text; clear space is a quarter of the symbol height.
        let mut x = r.left() + 16.0;
        if let Some(t) = logo_tex(ui, "poex2-symbol-gold", LOGO_GOLD) {
            let h = 18.0;
            let w = h * t.resolution_vec2().x / t.resolution_vec2().y;
            p.image(t.id(), Rect::from_min_size(pos2(x, y - h / 2.0), vec2(w, h)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            x += w + h / 4.0 + 3.0;
        }
        x = p.text(pos2(x, y), Align2::LEFT_CENTER, "PoEx2", semi(13.0), TEXT).right() + 14.0;
        if !self.config.league.is_empty() {
            let g = p.layout_no_wrap(self.config.league.clone(), egui::FontId::proportional(11.5), MUTED);
            let pill = Rect::from_min_size(pos2(x, y - 10.0), vec2(g.size().x + 16.0, 20.0));
            p.rect_filled(pill, 4, RAISED);
            p.galley(pos2(pill.left() + 8.0, y - g.size().y / 2.0), g, MUTED);
            ui.interact(pill, Id::unique("titlebar_league"), Sense::hover()).on_hover_text("League for prices and trade searches (Settings)");
        }
        let close_tip = if self.tray { "Hide to tray (PoEx2 keeps running)" } else { "Close" };
        let buttons: [(&str, ViewportCommand); 3] = [
            (close_tip, ViewportCommand::Close),
            (if maximized { "Restore" } else { "Maximize" }, ViewportCommand::Maximized(!maximized)),
            ("Minimize", ViewportCommand::Minimized(true)),
        ];
        for (k, (tip, cmd)) in buttons.into_iter().enumerate() {
            let right = r.right() - BUTTON_W * k as f32;
            let br = Rect::from_min_max(pos2(right - BUTTON_W, r.top()), pos2(right, r.bottom() - 1.0));
            let resp = ui.interact(br, Id::unique(("titlebar_button", k)), Sense::click());
            let hot = resp.hovered() || resp.has_focus() || self.hover_button == Some(k);
            let p = ui.painter();
            let fg = match (k, hot) {
                (0, true) => {
                    p.rect_filled(br, 0, if resp.is_pointer_button_down_on() { CLOSE_RED.gamma_multiply(0.8) } else { CLOSE_RED });
                    Color32::WHITE
                }
                (_, true) => {
                    p.rect_filled(br, 0, Color32::from_white_alpha(if resp.is_pointer_button_down_on() { 6 } else { 11 }));
                    TEXT
                }
                _ => MUTED,
            };
            let c = br.center();
            let s = Stroke::new(1.0, fg);
            match k {
                0 => {
                    let d = 5.0;
                    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], s);
                    p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], s);
                }
                1 if maximized => {
                    p.rect_stroke(Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0)), 1, s, egui::StrokeKind::Middle);
                    p.line_segment([c + vec2(-3.0, -5.0), c + vec2(5.0, -5.0)], s);
                    p.line_segment([c + vec2(5.0, -5.0), c + vec2(5.0, 3.0)], s);
                }
                1 => {
                    p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1, s, egui::StrokeKind::Middle);
                }
                _ => {
                    p.hline(c.x - 5.0..=c.x + 5.0, c.y, s);
                }
            }
            if resp.on_hover_text(tip).clicked() {
                ctx.send_viewport_cmd(cmd);
            }
        }
    }

    /// The one-time note shown the first time the window is closed with a tray icon.
    fn tray_hint(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::new().fill(RAISED).stroke(Stroke::new(1.0, LINE_HI)).corner_radius(10).inner_margin(Margin::same(20));
        let mut done = None;
        let m = egui::Modal::new(Id::unique("tray_hint")).frame(frame).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(bold("PoEx2 keeps running in the tray", 15.0, TEXT));
            ui.add_space(6.0);
            ui.add(egui::Label::new(txt("The overlay and its hotkeys stay active while this window is hidden. Click the PoEx2 icon in the tray to bring it back, or choose Quit PoEx2 from its menu.", 12.5, MUTED)).wrap());
            ui.add_space(18.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = egui::Button::new(bold("Hide to tray", 13.0, BG)).fill(ACCENT).corner_radius(6).min_size(vec2(108.0, 30.0));
                if ui.add(b).clicked() {
                    done = Some(false);
                }
                if ui.add(egui::Button::new(txt("Quit PoEx2", 12.5, MUTED)).frame(false).min_size(vec2(0.0, 30.0))).clicked() {
                    done = Some(true);
                }
            });
        });
        if m.should_close() && done.is_none() {
            self.hint = false;
        }
        if let Some(quit) = done {
            self.hint = false;
            self.config.tray_hint_shown = true;
            self.settings.draft.tray_hint_shown = true;
            if let Err(e) = config::save(&self.config) {
                eprintln!("poex2: cannot save config: {e}");
            }
            if quit {
                self.quit = true;
            } else {
                self.hide = true;
            }
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, dev: Option<&mut dyn FnMut(&mut egui::Ui)>) {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (page, label) in [(Page::Currency, "Prices"), (Page::Regex, "Regex"), (Page::Settings, "Settings")] {
            if nav(ui, label, self.page == page) {
                self.page = page;
            }
        }
        // The foot sits at the bottom: its height is remembered from the previous frame.
        let foot_id = Id::unique("sidebar_foot");
        let last: f32 = ui.ctx().data(|d| d.get_temp(foot_id)).unwrap_or(0.0);
        ui.add_space((ui.available_height() - last).max(16.0));
        let top = ui.cursor().top();
        ui.spacing_mut().item_spacing.y = 4.0;
        let (dot, text, tip) = &self.status;
        if !text.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                let (r, _) = ui.allocate_exact_size(vec2(6.0, 14.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.0, *dot);
                ui.add(egui::Label::new(txt(text, 11.5, MUTED)).truncate()).on_hover_text(tip);
            });
        }
        if let Some(dev) = dev {
            ui.add_space(8.0);
            let y = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, LINE));
            ui.add_space(8.0);
            dev(ui);
        }
        let used = ui.cursor().top() - top;
        if (used - last).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(foot_id, used));
            ui.ctx().request_repaint();
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        title(ui, "Settings", "Saved to config.toml. Hotkey and price service changes apply the next time PoEx2 starts.");
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(520.0);
            let s = &mut self.settings;
            section(ui, "League");
            let frame = egui::Frame::new().fill(WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(5).inner_margin(Margin::symmetric(8, 5));
            if !s.asked {
                s.asked = true;
                match &self.mock_leagues {
                    Some(l) => *s.leagues.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(l.clone())),
                    None => {
                        *s.leagues.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        let (slot, ctx) = (s.leagues.clone(), ui.ctx().clone());
                        let (url, ua) = (s.draft.price_service_url.clone(), poex2_net::user_agent(env!("CARGO_PKG_VERSION"), &s.draft.contact));
                        std::thread::spawn(move || {
                            let r = poex2_net::fetch_leagues(&url, &ua).map(|l| l.into_iter().map(|l| l.name).collect());
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                            ctx.request_repaint();
                        });
                    }
                }
            }
            let loaded = s.leagues.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match loaded {
                Some(Ok(names)) => {
                    let before = s.draft.league.clone();
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("league")
                            .selected_text(txt(if before.is_empty() { "Choose a league" } else { &before }, 13.0, TEXT))
                            .width(240.0)
                            .show_ui(ui, |ui| {
                                let current = (!before.is_empty() && !names.contains(&before)).then(|| before.clone());
                                for n in current.iter().chain(&names) {
                                    ui.selectable_value(&mut s.draft.league, n.clone(), txt(n, 13.0, TEXT));
                                }
                            });
                        if ui.add(egui::Button::new(txt("Refresh", 11.5, FAINT)).frame(false)).clicked() {
                            s.asked = false;
                        }
                    });
                    if s.draft.league != before {
                        // Applies at once: the saved config carries the new league, other edits wait for Save.
                        self.config.league = s.draft.league.clone();
                        if let Err(e) = config::save(&self.config) {
                            s.note = Some((format!("Could not save: {e}"), true));
                        }
                    }
                }
                None => {
                    ui.add_enabled(false, egui::Button::new(txt(if s.draft.league.is_empty() { "Loading leagues\u{2026}" } else { &s.draft.league }, 13.0, MUTED)).min_size(vec2(240.0, 26.0)));
                }
                Some(Err(_)) => {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut s.draft.league).frame(frame).font(egui::FontId::proportional(13.0)).desired_width(240.0));
                        if ui.add(egui::Button::new(txt("Retry", 11.5, FAINT)).frame(false)).clicked() {
                            s.asked = false;
                        }
                    });
                    ui.label(txt("Couldn\u{2019}t load leagues \u{2014} check the price service URL.", 11.5, MUTED));
                }
            }
            ui.label(txt("Trade searches and prices use this league.", 11.5, FAINT));

            section(ui, "Hotkeys");
            let rows: [(&str, &str); 4] = [
                ("Price check", "Copies the item under the cursor and opens the price panel."),
                ("Advanced price check", "Same, with mod tiers and roll ranges."),
                ("Open regex", "Brings this window forward on the Regex page."),
                ("Screen price check", "Reads the game screen once and prices each listed item."),
            ];
            for (k, (name, help)) in rows.into_iter().enumerate() {
                hotkey_row(ui, s, k, name, help);
            }

            section(ui, "Price service");
            ui.add(egui::TextEdit::singleline(&mut s.draft.price_service_url).frame(frame).font(egui::FontId::proportional(13.0)).desired_width(320.0));
            ui.label(txt("PoEx2 Price Service address for currency and unique prices.", 11.5, FAINT));
            ui.add_space(8.0);
            ui.add(egui::TextEdit::singleline(&mut s.draft.contact).frame(frame).font(egui::FontId::proportional(13.0)).desired_width(320.0));
            ui.label(txt("Contact sent in the User-Agent to the price service and the trade site.", 11.5, FAINT));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let dirty = s.draft != self.config;
                let (fg, fill) = if dirty { (BG, ACCENT) } else { (FAINT, RAISED) };
                let b = egui::Button::new(bold("Save", 13.0, fg)).fill(fill).corner_radius(6).min_size(vec2(76.0, 28.0));
                if ui.add_enabled(dirty, b).clicked() {
                    for v in [&mut s.draft.league, &mut s.draft.price_service_url, &mut s.draft.contact] {
                        *v = v.trim().to_string();
                    }
                    match config::save(&s.draft) {
                        Ok(path) => {
                            self.config = s.draft.clone();
                            s.note = Some((format!("Saved to {}", path.display()), false));
                        }
                        Err(e) => s.note = Some((format!("Could not save: {e}"), true)),
                    }
                }
                if dirty && ui.add(egui::Button::new(txt("Revert", 12.0, FAINT)).frame(false)).clicked() {
                    s.draft = self.config.clone();
                    s.capturing = None;
                    s.note = None;
                }
                if let Some((n, err)) = &s.note {
                    ui.add(egui::Label::new(txt(n, 11.5, if *err { RED } else { MUTED })).truncate());
                }
            });

            section(ui, "About");
            ui.horizontal(|ui| {
                if let Some(t) = logo_tex(ui, "poex2-hero", LOGO_HERO) {
                    let h = 96.0;
                    ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(h * t.resolution_vec2().x / t.resolution_vec2().y, h)));
                    ui.add_space(12.0);
                }
                ui.vertical(|ui| {
                    ui.label(bold(format!("PoEx2 {}", env!("CARGO_PKG_VERSION")), 15.0, TEXT));
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(txt(ABOUT, 12.0, TEXT)).wrap());
                });
            });
            ui.add_space(4.0);
            for line in [
                "Window tracking and the copy-item flow are modelled on Exiled Exchange 2 (MIT). No source code was copied.",
                "Inter typeface, SIL Open Font License 1.1.",
                "Currency icons are Path of Exile 2 game art, \u{a9} Grinding Gear Games, via poe2wiki.net, used for identification only.",
                "Licensed under MIT or Apache-2.0.",
            ] {
                ui.add(egui::Label::new(txt(line, 11.5, MUTED)).wrap());
            }
            ui.add_space(12.0);
        });
    }
}

/// Invisible strips along the window's edges and corners that start an OS resize.
fn resize_edges(ui: &egui::Ui) {
    use CursorIcon as C;
    use ResizeDirection as D;
    let r = ui.ctx().content_rect();
    let (e, c) = (5.0, 12.0);
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let zones = [
        (D::NorthWest, Rect::from_min_max(pos2(l, t), pos2(l + c, t + c)), C::ResizeNorthWest),
        (D::NorthEast, Rect::from_min_max(pos2(rt - c, t), pos2(rt, t + c)), C::ResizeNorthEast),
        (D::SouthWest, Rect::from_min_max(pos2(l, b - c), pos2(l + c, b)), C::ResizeSouthWest),
        (D::SouthEast, Rect::from_min_max(pos2(rt - c, b - c), pos2(rt, b)), C::ResizeSouthEast),
        (D::North, Rect::from_min_max(pos2(l + c, t), pos2(rt - c, t + e)), C::ResizeNorth),
        (D::South, Rect::from_min_max(pos2(l + c, b - e), pos2(rt - c, b)), C::ResizeSouth),
        (D::West, Rect::from_min_max(pos2(l, t + c), pos2(l + e, b - c)), C::ResizeWest),
        (D::East, Rect::from_min_max(pos2(rt - e, t + c), pos2(rt, b - c)), C::ResizeEast),
    ];
    for (k, (dir, zone, cursor)) in zones.into_iter().enumerate() {
        let resp = ui.interact(zone, Id::unique(("resize_edge", k)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

fn title(ui: &mut egui::Ui, name: &str, sub: &str) {
    ui.label(bold(name, 20.0, TEXT));
    ui.add_space(2.0);
    ui.add(egui::Label::new(txt(sub, 12.0, MUTED)).wrap());
    ui.add_space(14.0);
}

fn section(ui: &mut egui::Ui, name: &str) {
    ui.add_space(18.0);
    ui.label(txt(name.to_uppercase(), 10.5, FAINT));
    ui.add_space(4.0);
}

fn nav(ui: &mut egui::Ui, label: &str, on: bool) -> bool {
    let id = Id::unique(("nav", label));
    let hov = row_hover(ui, id);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    ui.ctx().data_mut(|d| d.insert_temp(id, r));
    let p = ui.painter();
    if on {
        p.rect_filled(r, 6, RAISED);
        p.rect_filled(Rect::from_min_max(pos2(r.left() + 3.0, r.top() + 9.0), pos2(r.left() + 5.0, r.bottom() - 9.0)), 1, ACCENT);
    } else if hov > 0.0 {
        p.rect_filled(r, 6, Color32::from_white_alpha((hov * 7.0) as u8));
    }
    let (font, color) = if on { (semi(13.0), TEXT) } else { (egui::FontId::proportional(13.0), MUTED.lerp_to_gamma(TEXT, hov * 0.5)) };
    p.text(pos2(r.left() + 14.0, r.center().y), egui::Align2::LEFT_CENTER, label, font, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn hotkey_field(c: &mut Config, k: usize) -> &mut String {
    match k {
        0 => &mut c.price_check_hotkey,
        1 => &mut c.advanced_hotkey,
        2 => &mut c.regex_hotkey,
        _ => &mut c.screen_check_hotkey,
    }
}

/// The pressed combination as a hotkey string, e.g. "ctrl+alt+d".
fn captured(ui: &egui::Ui) -> Option<String> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } if *key != Key::Escape => {
                let mut parts = Vec::new();
                if modifiers.ctrl || modifiers.command && cfg!(not(target_os = "macos")) {
                    parts.push("ctrl");
                }
                if modifiers.alt {
                    parts.push("alt");
                }
                if modifiers.shift {
                    parts.push("shift");
                }
                let name = key.name().to_lowercase();
                Some(parts.into_iter().map(String::from).chain([name]).collect::<Vec<_>>().join("+"))
            }
            _ => None,
        })
    })
}

fn hotkey_row(ui: &mut egui::Ui, s: &mut Settings, k: usize, name: &str, help: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(40.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(txt(name, 13.0, TEXT));
            ui.label(txt(help, 11.5, FAINT));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let capturing = s.capturing == Some(k);
            let value = hotkey_field(&mut s.draft, k);
            let (text, color) = if capturing { ("Press keys\u{2026}".to_string(), ACCENT) } else { (pretty(value), TEXT) };
            let b = egui::Button::new(txt(text, 12.0, color).font(semi(12.0)))
                .fill(WELL)
                .stroke(Stroke::new(1.0, if capturing { ACCENT.gamma_multiply(0.7) } else { LINE_HI }))
                .corner_radius(5)
                .min_size(vec2(132.0, 26.0));
            let r = ui.add(b).on_hover_text(if capturing { "Press the new combination, or Esc to cancel" } else { "Click, then press a new combination" });
            if r.clicked() {
                s.capturing = if capturing { None } else { Some(k) };
                s.note = None;
            }
            if capturing {
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    s.capturing = None;
                } else if let Some(combo) = captured(ui) {
                    match combo.parse::<HotKey>() {
                        Ok(_) => {
                            *value = combo;
                            s.capturing = None;
                        }
                        Err(_) => s.note = Some((format!("{} can't be used as a hotkey.", pretty(&combo)), true)),
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn pretty_hotkeys() {
        assert_eq!(super::pretty("ctrl+shift+r"), "Ctrl + Shift + R");
        assert!("ctrl+alt+f5".parse::<global_hotkey::hotkey::HotKey>().is_ok());
    }
}

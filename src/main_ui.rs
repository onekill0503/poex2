//! The main window: our own title bar, sidebar navigation with the Prices, Regex and Settings
//! pages, and resize edges (the window has no OS decorations).
use crate::config::{self, ChatCommand, Config};
use crate::update::{self, Phase};
use crate::market::Market;
use crate::panel::{self, ABOUT};
use crate::regex_ui::RegexUi;
use crate::theme::{
    self, ACCENT, AMBER, BG, BLOOD, BRONZE, Btn, FAINT, FRAME, GREEN, LINE, LINE_HI, LOGO_GOLD, LOGO_HERO, MUTED, RED, SP_L,
    SP_M, SP_S, SURFACE, T_DISPLAY, TEXT, button, cinzel, cinzel_b, disp, heading, logo_tex, plated, row_hover, txt,
};
use eframe::egui::{self, Align, Align2, Color32, CursorIcon, Id, Key, Layout, Margin, Rect, ResizeDirection, Sense, Stroke, ViewportCommand, pos2, vec2};
use global_hotkey::hotkey::HotKey;
use poex2_types::{ExchangeSnapshot, PriceSnapshot};
use std::sync::{Arc, Mutex};

pub const SIDEBAR_W: f32 = 176.0;
pub const TITLE_H: f32 = 38.0;
/// Window width from which Settings lays its plates out in two columns.
const WIDE_AT: f32 = 1400.0;
/// Window button width, as Windows sizes them.
const BUTTON_W: f32 = 46.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Currency,
    Regex,
    Invest,
    Waystones,
    Craft,
    Equipped,
    Leveling,
    Settings,
}

pub struct MainUi {
    pub page: Page,
    pub market: Market,
    pub invest: crate::invest::Invest,
    pub regex: RegexUi,
    pub craft: crate::craft::Craft,
    pub leveling: crate::leveling::Guide,
    pub snapshot: Option<Arc<PriceSnapshot>>,
    pub exchange: Option<Arc<ExchangeSnapshot>>,
    /// The saved configuration; Settings edits a copy.
    pub config: Config,
    /// One line about the overlay at the foot of the sidebar: dot colour, text, hover detail.
    pub status: (Color32, String, String),
    /// Mock mode: league names for the dropdown instead of asking the price service.
    pub mock_leagues: Option<Vec<String>>,
    /// Shown in the status line for the rest of the session, e.g. after a league switch.
    pub notice: Option<String>,
    /// A tray icon exists: closing hides the window instead of quitting.
    pub tray: bool,
    /// Set by the UI; the owner of the viewport hides the window / quits the app and clears it.
    pub hide: bool,
    pub quit: bool,
    pub over_game: bool,
    had_focus: bool,
    /// The one-time "keeps running in the tray" note is open.
    pub hint: bool,
    /// Screenshots: draw this window button (0 close, 1 maximize, 2 minimize) as hovered.
    pub hover_button: Option<usize>,
    pub update: update::Shared,
    settings: Settings,
}

/// League names from the price service, filled by a worker thread.
type Leagues = Arc<Mutex<Option<Result<Vec<String>, String>>>>;

struct Settings {
    draft: Config,
    /// Hotkey row awaiting a key: `ROWS` index, then `ROWS.len()` + chat command index.
    capturing: Option<usize>,
    /// Result of the last save or capture, and whether it is an error.
    note: Option<(String, bool)>,
    leagues: Leagues,
    /// A league list request was started since Settings was opened.
    asked: bool,
    /// Filter of the waystone checker's mod list.
    waystone_query: String,
    /// When the draft first differed from the saved config (input time), for autosave.
    edited: Option<f64>,
    /// The draft as of the last frame, to restart the autosave wait on each edit.
    last_draft: Config,
}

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
    /// The configured league has ended: move to `to`, saved, and say so.
    pub fn switch_league(&mut self, to: String) {
        self.notice = Some(format!("{} is no longer listed (the league has ended); switched to {to}.", self.config.league));
        self.config.league = to.clone();
        self.settings.draft.league = to;
        if let Err(e) = crate::config::save(&self.config) {
            eprintln!("poex2: cannot save league: {e}");
        }
    }

    pub fn new(config: Config, regex: RegexUi) -> Self {
        Self {
            page: Page::Currency,
            market: Market::default(),
            invest: Default::default(),
            regex,
            craft: Default::default(),
            leveling: Default::default(),
            snapshot: None,
            exchange: None,
            settings: Settings { draft: config.clone(), capturing: None, note: None, leagues: Leagues::default(), asked: false, waystone_query: String::new(), edited: None, last_draft: config.clone() },
            mock_leagues: None,
            notice: None,
            tray: false,
            hide: false,
            over_game: false,
            had_focus: false,
            quit: false,
            hint: false,
            hover_button: None,
            update: Default::default(),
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
    pub fn open_over_game(&mut self) {
        (self.over_game, self.had_focus) = (true, false);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, dev: Option<&mut dyn FnMut(&mut egui::Ui)>) {
        if self.over_game {
            let typing = self.settings.capturing.is_some() || ui.ctx().egui_wants_keyboard_input();
            let key = !typing
                && (ui.input(|i| i.key_pressed(Key::Escape))
                    || captured(ui).is_some_and(|k| !self.config.app_hotkey.is_empty() && k == self.config.app_hotkey.to_lowercase()));
            let focused = ui.input(|i| i.viewport().focused);
            self.had_focus |= focused == Some(true);
            if key {
                self.hide = true;
                crate::win::focus_game();
            } else if cfg!(not(windows)) && self.had_focus && focused == Some(false) {
                self.hide = true;
            }
        }
        let frame = ui.max_rect();
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(BG).stroke(Stroke::NONE))
            .show(ui, |ui| self.title_bar(ui));
        egui::Panel::left("nav")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 10, right: 10, top: 16, bottom: 12 }))
            .show(ui, |ui| self.sidebar(ui, dev));
        if self.page != Page::Settings {
            self.settings.asked = false;
        }
        update::lock(&self.update).enabled = self.config.check_updates;
        crate::win::set_scroll_click(self.config.scroll_click);
        panel::set_tolerance(self.config.price_tolerance);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 24, right: 24, top: 20, bottom: 18 }))
            .show(ui, |ui| {
                self.update_banner(ui);
                self.page_content(ui);
            });
        if self.hint {
            self.tray_hint(ui.ctx());
        }
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        if self.over_game || !maximized {
            if !self.over_game {
                resize_edges(ui);
            }
            ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("window_edge"))).rect_stroke(frame, 0, Stroke::new(1.0, FRAME), egui::StrokeKind::Inside);
        }
    }

    fn page_content(&mut self, ui: &mut egui::Ui) {
        match self.page {
            Page::Currency => {
                if let Some(n) = panel::other_league(self.snapshot.as_deref(), &self.config.league) {
                    theme::status(ui, AMBER, &n);
                    ui.add_space(SP_S);
                }
                self.market.show(ui, self.snapshot.as_deref(), self.exchange.as_deref())
            }
            Page::Regex => {
                title(ui, "Regex", "Search strings for the stash and vendor windows. Copy, then paste into the game's search box.");
                self.regex.show(ui);
            }
            Page::Invest => {
                title(ui, "Invest", "Park currency in items that held or gained value this week, so inflation eats less of it.");
                self.invest.show(ui, self.snapshot.as_deref());
            }
            Page::Waystones => self.waystones(ui),
            Page::Craft => {
                title(ui, "Craft", "Every mod a base can get (regular, desecrated, essence, corruption, bloodmark) with tiers and pool shares, and the augments that fit it.");
                self.craft.prices = self.snapshot.clone();
                self.craft.show(ui);
            }
            Page::Equipped => {
                title(ui, "Equipped", "Your gear as saved from the price check, used to compare new items.");
                crate::compare::page(ui);
            }
            Page::Leveling => {
                title(ui, "Leveling", "Each act's zones in order and its permanent rewards. Zones you enter are ticked from the game's Client.txt; tick rewards as you take them.");
                self.leveling.show(ui);
            }
            Page::Settings => self.settings(ui),
        }
    }

    /// A newer release: update, read its notes, or dismiss this version.
    fn update_banner(&mut self, ui: &mut egui::Ui) {
        let shared = self.update.clone();
        let u = update::lock(&shared);
        let Some(rel) = u.release.clone() else { return };
        if !u.forced && rel.version == self.config.skipped_version {
            return;
        }
        let (color, text) = match &u.phase {
            Phase::Idle => (ACCENT, format!("PoEx2 v{} is available", rel.version)),
            Phase::Downloading(p) => (ACCENT, format!("Downloading PoEx2 v{}\u{2026} {:.0}%", rel.version, p * 100.0)),
            Phase::Restarting => (ACCENT, format!("Restarting into PoEx2 v{}\u{2026}", rel.version)),
            Phase::Failed(e) => (RED, format!("Update failed: {e}. Nothing was changed.")),
        };
        let busy = matches!(u.phase, Phase::Downloading(_) | Phase::Restarting);
        drop(u);
        let (mut skip, mut notes, mut apply) = (false, false, false);
        egui::Frame::new().fill(color.gamma_multiply(0.08)).stroke(Stroke::new(1.0, color.gamma_multiply(0.25))).corner_radius(2).inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
                if !busy {
                    skip = button(ui, "\u{d7}", Btn::Ghost, true, 24.0).on_hover_text("Don't show this version again").clicked();
                    notes = button(ui, "Release notes", Btn::Ghost, true, 0.0).clicked();
                    apply = button(ui, "Update & restart", Btn::Secondary, true, 0.0).clicked();
                    ui.add_space(SP_S);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                    theme::diamond(ui.painter(), r.center(), 3.0, color);
                    ui.add(egui::Label::new(txt(text, 12.5, color)).truncate());
                });
            });
        });
        ui.add_space(SP_M);
        if skip {
            update::lock(&shared).forced = false;
            self.config.skipped_version = rel.version.clone();
            self.settings.draft.skipped_version = rel.version;
            if let Err(e) = config::save(&self.config) {
                self.settings.note = Some((format!("Could not save: {e}"), true));
            }
        } else if notes || (apply && cfg!(not(windows))) {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&rel.page));
        } else if apply {
            #[cfg(windows)]
            update::apply(&shared, ui.ctx().clone(), poex2_net::user_agent(env!("CARGO_PKG_VERSION"), &self.config.contact));
        }
    }

    /// Logo and name, the league, then minimize / maximize / close. Drag moves the window,
    /// double-click maximizes.
    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        let ctx = ui.ctx().clone();
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let bar = ui.interact(r, Id::unique("titlebar_drag"), if self.over_game { Sense::hover() } else { Sense::click_and_drag() });
        if bar.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if bar.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        // Lit from above: a touch lighter at the top, the canvas at the foot.
        p.extend(theme::plate_shapes(r, SURFACE, BG).into_iter().take(2));
        p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, LINE_HI));
        let y = r.center().y;
        // Symbol, then the name as plain text; clear space is a quarter of the symbol height.
        let mut x = r.left() + 16.0;
        if let Some(t) = logo_tex(ui, "poex2-symbol-gold", LOGO_GOLD) {
            let h = 20.0;
            let w = h * t.resolution_vec2().x / t.resolution_vec2().y;
            p.image(t.id(), Rect::from_min_size(pos2(x, y - h / 2.0), vec2(w, h)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            x += w + h / 4.0 + 3.0;
        }
        x = p.text(pos2(x, y + 1.0), Align2::LEFT_CENTER, "PoEx2", cinzel_b(15.0), TEXT).right() + 16.0;
        if !self.config.league.is_empty() {
            let g = p.layout_no_wrap(self.config.league.clone(), egui::FontId::proportional(11.5), MUTED);
            let pill = Rect::from_min_size(pos2(x, y - 10.0), vec2(g.size().x + 26.0, 20.0));
            p.rect_stroke(pill, 2, Stroke::new(1.0, FRAME), egui::StrokeKind::Inside);
            theme::diamond(p, pos2(pill.left() + 9.0, y), 2.5, ACCENT.gamma_multiply(0.8));
            p.galley(pos2(pill.left() + 17.0, y - g.size().y / 2.0), g, MUTED);
            ui.interact(pill, Id::unique("titlebar_league"), Sense::hover()).on_hover_text("League for prices and trade searches (Settings)");
            x = pill.right() + 12.0;
        }
        icon_sync(ui, x, y);
        let close_tip = if self.tray { "Hide to tray (PoEx2 keeps running)" } else { "Close" };
        let buttons: [(&str, ViewportCommand); 3] = [
            (close_tip, ViewportCommand::Close),
            (if maximized { "Restore" } else { "Maximize" }, ViewportCommand::Maximized(!maximized)),
            ("Minimize", ViewportCommand::Minimized(true)),
        ];
        let shown = if self.over_game { 1 } else { buttons.len() };
        for (k, (tip, cmd)) in buttons.into_iter().take(shown).enumerate() {
            let right = r.right() - BUTTON_W * k as f32;
            let br = Rect::from_min_max(pos2(right - BUTTON_W, r.top()), pos2(right, r.bottom() - 1.0));
            let resp = ui.interact(br, Id::unique(("titlebar_button", k)), Sense::click());
            let hot = resp.hovered() || resp.has_focus() || self.hover_button == Some(k);
            let p = ui.painter();
            let fg = match (k, hot) {
                (0, true) => {
                    p.rect_filled(br, 0, if resp.is_pointer_button_down_on() { BLOOD.gamma_multiply(0.8) } else { BLOOD });
                    Color32::WHITE
                }
                (_, true) => {
                    p.rect_filled(br, 0, Color32::from_rgba_unmultiplied(255, 230, 180, if resp.is_pointer_button_down_on() { 6 } else { 12 }));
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
            if resp.on_hover_text(if self.over_game { "Back to the game (Esc)" } else { tip }).clicked() {
                if self.over_game {
                    self.hide = true;
                    crate::win::focus_game();
                } else {
                    ctx.send_viewport_cmd(cmd);
                }
            }
        }
    }

    /// The one-time note shown the first time the window is closed with a tray icon.
    fn tray_hint(&mut self, ctx: &egui::Context) {
        let mut done = None;
        let m = egui::Modal::new(Id::unique("tray_hint")).frame(egui::Frame::new()).show(ctx, |ui| {
            plated(ui, Margin::same(22), |ui| {
                ui.set_width(340.0);
                ui.label(disp("PoEx2 keeps running in the tray", 15.0, TEXT));
                ui.add_space(SP_S);
                ui.add(egui::Label::new(txt("The overlay and its hotkeys stay active while this window is hidden. Click the PoEx2 icon in the tray to bring it back, or choose Quit PoEx2 from its menu.", 12.5, MUTED)).wrap());
                ui.add_space(SP_L);
                let r = ui.available_rect_before_wrap();
                theme::ornament_rule(ui.painter(), r.x_range(), r.top(), BRONZE.gamma_multiply(0.6));
                ui.add_space(SP_L);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Hide to tray", Btn::Primary, true, 120.0).clicked() {
                        done = Some(false);
                    }
                    ui.add_space(SP_S);
                    if button(ui, "Quit PoEx2", Btn::Ghost, true, 0.0).clicked() {
                        done = Some(true);
                    }
                });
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
        let edge = ui.max_rect().right() + 10.0;
        ui.painter().vline(edge - 0.5, ui.max_rect().y_range().expand(16.0), Stroke::new(1.0, LINE));
        ui.spacing_mut().item_spacing.y = 2.0;
        for (page, label, glyph) in [(Page::Currency, "Prices", Glyph::Coins), (Page::Invest, "Invest", Glyph::Trend), (Page::Regex, "Regex", Glyph::Rune), (Page::Waystones, "Waystones", Glyph::Waystone), (Page::Craft, "Craft", Glyph::Anvil), (Page::Equipped, "Equipped", Glyph::Shield), (Page::Leveling, "Leveling", Glyph::Route), (Page::Settings, "Settings", Glyph::Gear)] {
            if nav(ui, label, glyph, self.page == page) {
                self.page = page;
            }
        }
        // The foot sits at the bottom: its height is remembered from the previous frame.
        let foot_id = Id::unique("sidebar_foot");
        let last: f32 = ui.ctx().data(|d| d.get_temp(foot_id)).unwrap_or(0.0);
        ui.add_space((ui.available_height() - last).max(16.0));
        let top = ui.cursor().top();
        self.ledger(ui);
        if let Some(dev) = dev {
            ui.add_space(SP_S);
            dev_section(ui, dev);
        }
        let used = ui.cursor().top() - top;
        if (used - last).abs() > 0.5 {
            ui.ctx().data_mut(|d| d.insert_temp(foot_id, used));
            ui.ctx().request_repaint();
        }
    }

    /// Foot of the sidebar: overlay status, the divine rate and how fresh the prices are.
    fn ledger(&self, ui: &mut egui::Ui) {
        plated(ui, Margin::symmetric(10, 9), |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            let (dot, text, tip) = &self.status;
            if !text.is_empty() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let (r, _) = ui.allocate_exact_size(vec2(6.0, 14.0), Sense::hover());
                    theme::diamond(ui.painter(), r.center(), 3.0, *dot);
                    ui.add(egui::Label::new(txt(text, 11.5, TEXT)).truncate()).on_hover_text(tip);
                });
            }
            let Some(snap) = self.snapshot.as_deref() else { return };
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top() + 1.0, Stroke::new(1.0, LINE));
            ui.add_space(4.0);
            if let Some(rate) = snap.divine_in_exalted {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    theme::amount(ui, txt("1", 12.0, MUTED), "div", 15.0);
                    ui.label(txt("=", 11.5, FAINT));
                    theme::amount(ui, theme::bold(theme::num(rate), 12.0, TEXT), "ex", 15.0);
                });
            }
            let f = panel::freshness(snap);
            let age = f.changed_age;
            let source = snap.source.split(" (").next().unwrap_or(&snap.source);
            let (t, c) = if f.stale { (format!("{} old \u{b7} {source}", theme::ago(age)), AMBER) } else { (format!("{} ago \u{b7} {source}", theme::ago(age)), FAINT) };
            ui.add(egui::Label::new(txt(t, 11.0, c)).truncate()).on_hover_text(format!("{}\nchecked {} ago", snap.source, theme::ago(f.checked_age)));
        });
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        title(ui, "Settings", "Changes save to config.toml and apply on their own.");
        egui::Panel::bottom("settings_bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 0, right: 0, top: 10, bottom: 0 }))
            .show(ui, |ui| self.settings_bar(ui));
        let wide = ui.ctx().content_rect().width() >= WIDE_AT;
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        let plain = ui.visuals().widgets.clone();
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_fill = FRAME;
        w.hovered.bg_fill = BRONZE;
        w.active.bg_fill = ACCENT;
        let out = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
            ui.visuals_mut().widgets = plain;
            ui.spacing_mut().item_spacing.y = 0.0;
            let s = &mut self.settings;
            if !s.asked {
                s.asked = true;
                match &self.mock_leagues {
                    Some(l) => *s.leagues.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(l.clone())),
                    None => {
                        *s.leagues.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        let (slot, ctx, viewport) = (s.leagues.clone(), ui.ctx().clone(), ui.ctx().viewport_id());
                        let (url, ua) = (s.draft.price_service_url.clone(), poex2_net::user_agent(env!("CARGO_PKG_VERSION"), &s.draft.contact));
                        std::thread::spawn(move || {
                            let r = poex2_net::fetch_leagues(&url, &ua).map(|l| l.into_iter().map(|l| l.name).collect());
                            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
                            // Off the UI thread, request_repaint() would wake the overlay, not this window.
                            ctx.request_repaint_of(viewport);
                        });
                    }
                }
            }
            if wide {
                ui.columns(2, |cols| {
                    league_section(&mut cols[0], s, &mut self.config);
                    service_section(&mut cols[0], s);
                    hotkeys_section(&mut cols[1], s);
                    chat_section(&mut cols[1], s);
                });
            } else {
                league_section(ui, s, &mut self.config);
                hotkeys_section(ui, s);
                chat_section(ui, s);
                service_section(ui, s);
            }
            about_section(ui, s, &self.update);
            ui.add_space(theme::SP_XL);
        });
        // A fade over whatever runs under the bar, so a cut row reads as more below, not clipped.
        let r = out.inner_rect;
        if out.state.clamped_offset().y + r.height() < out.content_size.y - 1.0 {
            let x = r.right() - ui.spacing().scroll.allocated_width();
            let f = Rect::from_min_max(pos2(r.left(), r.bottom() - 56.0), pos2(x, r.bottom() - 18.0));
            ui.painter().add(theme::gradient(f, [Color32::TRANSPARENT, Color32::TRANSPARENT, BG, BG]));
            ui.painter().rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 18.0), pos2(x, r.bottom())), 0.0, BG);
        }
    }

    /// Rule changes apply and save at once; there is nothing else on the page to hold back.
    fn waystones(&mut self, ui: &mut egui::Ui) {
        let hotkey = pretty(&self.config.waystone_hotkey);
        title(ui, "Waystones", &format!("Press {hotkey} on a waystone in game to see its mods rated. Pick how each mod is rated below."));
        if let Some((msg, _)) = self.settings.note.as_ref().filter(|(_, err)| *err) {
            ui.add_space(SP_S);
            theme::status(ui, theme::RED, msg);
        }
        ui.add_space(SP_M);
        let before = self.config.waystone_rules.clone();
        crate::waystone::rules_editor(ui, &mut self.config.waystone_rules, &mut self.settings.waystone_query);
        if self.config.waystone_rules != before {
            self.settings.draft.waystone_rules = self.config.waystone_rules.clone();
            self.settings.note = config::save(&self.config).err().map(|e| (e, true));
        }
    }

    /// Autosave: the draft is written a moment after the last edit (not while a hotkey is being
    /// captured); the bar shows the outcome.
    fn settings_bar(&mut self, ui: &mut egui::Ui) {
        const QUIET: f64 = 0.8;
        let s = &mut self.settings;
        let mut want = s.draft.clone();
        for v in [&mut want.league, &mut want.price_service_url, &mut want.contact] {
            *v = v.trim().to_string();
        }
        let now = ui.input(|i| i.time);
        let pending = want != self.config && s.capturing.is_none();
        if !pending {
            s.edited = None;
        } else {
            let since = *s.edited.get_or_insert(now);
            if s.draft != s.last_draft {
                s.edited = Some(now);
            }
            if now - since >= QUIET && s.draft == s.last_draft {
                match config::save(&want) {
                    Ok(path) => {
                        self.config = want;
                        s.note = Some((format!("Saved to {}", path.display()), false));
                    }
                    Err(e) => s.note = Some((format!("Could not save: {e}"), true)),
                }
                s.edited = None;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(QUIET / 2.0));
            }
        }
        s.last_draft = s.draft.clone();
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top() - 5.0, Stroke::new(1.0, LINE));
        ui.horizontal(|ui| {
            ui.set_min_height(26.0);
            match &s.note {
                Some((n, true)) => {
                    ui.add(egui::Label::new(txt(n, 11.5, RED)).truncate());
                }
                _ if s.edited.is_some() => {
                    ui.label(txt("Saving\u{2026}", 11.5, AMBER));
                }
                Some((n, false)) => {
                    ui.add(egui::Label::new(txt(n, 11.5, MUTED)).truncate());
                }
                None => {
                    ui.label(txt("All changes saved", 11.5, FAINT));
                }
            }
        });
    }

    /// A hotkey could not be registered: the live binding stays, the config goes back to it.
    pub fn hotkeys_rejected(&mut self, bound: &[String; 6], chat: &[ChatCommand], app: &str, msg: String) {
        let c = &mut self.config;
        [c.price_check_hotkey, c.advanced_hotkey, c.regex_hotkey, c.screen_check_hotkey, c.waystone_hotkey, c.timer_hotkey] = bound.clone();
        c.chat_commands = chat.to_vec();
        c.app_hotkey = app.to_string();
        if let Err(e) = config::save(&self.config) {
            eprintln!("poex2: cannot save config: {e}");
        }
        self.settings.note = Some((msg, true));
    }
}

/// League dropdown. Picking one applies at once: the saved config carries it, other edits wait for Save.
fn league_section(ui: &mut egui::Ui, s: &mut Settings, config: &mut Config) {
    let loaded = s.leagues.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut league_note = None;
    section(ui, "League", |ui| {
        form_row(ui, "League", "Trade searches and prices use this league.", |ui| match loaded {
            Some(Ok(names)) => {
                let before = s.draft.league.clone();
                if button(ui, "Refresh", Btn::Ghost, true, 0.0).on_hover_text("Ask the price service for the league list again").clicked() {
                    s.asked = false;
                }
                egui::ComboBox::from_id_salt("league")
                    .selected_text(txt(if before.is_empty() { "Choose a league" } else { &before }, 13.0, TEXT))
                    .width(220.0)
                    .height(240.0)
                    .show_ui(ui, |ui| {
                        let current = (!before.is_empty() && !names.contains(&before)).then(|| before.clone());
                        for n in current.iter().chain(&names) {
                            ui.selectable_value(&mut s.draft.league, n.clone(), txt(n, 13.0, TEXT));
                        }
                    });
                if s.draft.league != before {
                    config.league = s.draft.league.clone();
                    if let Err(e) = config::save(config) {
                        s.note = Some((format!("Could not save: {e}"), true));
                    }
                }
            }
            None => {
                ui.add_enabled(false, egui::Button::new(txt(if s.draft.league.is_empty() { "Loading leagues\u{2026}" } else { &s.draft.league }, 13.0, MUTED)).min_size(vec2(220.0, 28.0)));
            }
            Some(Err(_)) => {
                if button(ui, "Retry", Btn::Ghost, true, 0.0).clicked() {
                    s.asked = false;
                }
                theme::input(ui, &mut s.draft.league, Id::unique("league_text"), "League name", 200.0);
                league_note = Some("Couldn\u{2019}t load leagues \u{2014} check the price service address.");
            }
        });
        if let Some(n) = league_note {
            ui.label(txt(n, 11.5, AMBER));
        }
        rule(ui);
        form_row(ui, "Filter tolerance", "Price check fills each mod's minimum this far below your roll. 0% = exact value.", |ui| {
            let t = &mut s.draft.price_tolerance;
            ui.add(egui::Slider::new(t, 0..=50).suffix("%").step_by(5.0));
            if *t == 0 {
                ui.label(txt("Exact", 12.0, ACCENT));
            }
        });
    });
}

const ROWS: [(&str, &str); 7] = [
    ("Price check", "Copies the item under the cursor and opens the price panel."),
    ("Advanced price check", "Same, with mod tiers and roll ranges."),
    ("Open regex", "Brings this window forward on the Regex page."),
    ("Screen price check", "Reads the game screen once and prices each listed item."),
    ("Waystone check", "Copies the waystone under the cursor and rates its mods."),
    ("Timer", "Starts or pauses the stopwatch shown at the top of the game; click it to start/pause, right-click to reset."),
    ("Open PoEx2", "Brings this window up floating over the game; this key again, Esc or a click on the game closes it. Only active while the game is in front."),
];

const MAX_CHAT: usize = 12;

fn hotkeys_section(ui: &mut egui::Ui, s: &mut Settings) {
    section(ui, "Hotkeys", |ui| {
        for (k, (name, help)) in ROWS.into_iter().enumerate() {
            if k > 0 {
                rule(ui);
            }
            hotkey_row(ui, s, k, name, help);
        }
        rule(ui);
        form_row(ui, "Scroll click", "Ctrl + wheel = Ctrl + click, move items fast.", |ui| {
            theme::switch(ui, &mut s.draft.scroll_click);
        });
    });
}

fn chat_section(ui: &mut egui::Ui, s: &mut Settings) {
    section(ui, "Chat commands", |ui| {
        ui.add(egui::Label::new(txt("One key press sends one chat message. Use @last to reply to the last whisper.", 11.5, FAINT)).wrap());
        ui.add_space(SP_S);
        let mut remove = None;
        for i in 0..s.draft.chat_commands.len() {
            ui.horizontal(|ui| {
                ui.set_min_height(40.0);
                ui.spacing_mut().item_spacing.x = SP_S;
                hotkey_button(ui, s, ROWS.len() + i, 120.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "\u{d7}", Btn::Ghost, true, 24.0).on_hover_text("Remove").clicked() {
                        remove = Some(i);
                    }
                    let c = &mut s.draft.chat_commands[i];
                    let tip = if c.send { "Sends the message. Click to only fill the chat box." } else { "Fills the chat box without sending. Click to send." };
                    let chip = ui.allocate_ui_with_layout(vec2(52.0, 26.0), Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| theme::chip(ui, if c.send { "Send" } else { "Fill" }, None, c.send)).inner;
                    if chip.on_hover_text(tip).clicked() {
                        c.send = !c.send;
                    }
                    let w = ui.available_width() - 2.0;
                    theme::input(ui, &mut c.text, Id::unique(("chat_text", i)), "/hideout", w);
                });
            });
        }
        if let Some(i) = remove {
            s.draft.chat_commands.remove(i);
            s.capturing = None;
        }
        ui.add_space(SP_S);
        let n = s.draft.chat_commands.len();
        if button(ui, "+ Add command", Btn::Secondary, n < MAX_CHAT, 0.0).clicked() {
            s.draft.chat_commands.push(ChatCommand { hotkey: String::new(), text: String::new(), send: true });
        }
    });
}

fn service_section(ui: &mut egui::Ui, s: &mut Settings) {
    section(ui, "Price service", |ui| {
        form_row(ui, "Service address", "PoEx2 Price Service, for currency and unique prices.", |ui| {
            theme::input(ui, &mut s.draft.price_service_url, Id::unique("service_url"), "https://\u{2026}", 250.0);
        });
        rule(ui);
        form_row(ui, "Contact", "Sent in the User-Agent to the price service and the trade site.", |ui| {
            theme::input(ui, &mut s.draft.contact, Id::unique("contact"), "you@example.com", 250.0);
        });
    });
}

fn about_section(ui: &mut egui::Ui, s: &mut Settings, shared: &update::Shared) {
    section(ui, "About", |ui| {
        ui.horizontal(|ui| {
            if let Some(t) = logo_tex(ui, "poex2-hero", LOGO_HERO) {
                let h = 80.0;
                ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(h * t.resolution_vec2().x / t.resolution_vec2().y, h)));
                ui.add_space(SP_M);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(disp("PoEx2", 17.0, TEXT));
                    ui.label(txt(env!("CARGO_PKG_VERSION"), 12.0, FAINT));
                });
                ui.add(egui::Label::new(txt(ABOUT, 12.0, MUTED)).wrap());
            });
        });
        ui.add_space(SP_S);
        let note = update::lock(shared).note.clone();
        let help = if note.is_empty() { "Looks for a new release at start and every 6 hours." } else { &note };
        form_row(ui, "Check for updates", help, |ui| {
            if button(ui, "Check now", Btn::Secondary, true, 0.0).clicked() {
                update::check_now(shared);
            }
            let on = s.draft.check_updates;
            if theme::chip(ui, if on { "On" } else { "Off" }, None, on).on_hover_text("Check automatically").clicked() {
                s.draft.check_updates = !on;
            }
        });
        rule(ui);
        ui.add_space(SP_M);
        ui.spacing_mut().item_spacing.y = 4.0;
        for line in [
            "Window tracking and the copy-item flow are modelled on Exiled Exchange 2 (MIT). No source code was copied.",
            "Inter and Cinzel typefaces, SIL Open Font License 1.1.",
            "Item and currency icons are Path of Exile 2 game art, \u{a9} Grinding Gear Games, used for identification only.",
            "Licensed under MIT.",
        ] {
            ui.add(egui::Label::new(txt(line, 11.5, FAINT)).wrap());
        }
    });
}

/// Invisible strips along the window's edges and corners that start an OS resize.
/// Icon download state after the league badge: progress while syncing, a check that fades out
/// when done, a muted warning while some icons failed. Repaints only while something changes.
fn icon_sync(ui: &egui::Ui, x: f32, y: f32) {
    const SHOW: f32 = 3.0;
    const FADE: f32 = 1.0;
    let s = crate::icons::progress();
    let p = ui.painter();
    let font = egui::FontId::proportional(11.0);
    let where_ = crate::icons::dir().map(|d| format!("\n{}", d.display())).unwrap_or_default();
    let rect = match s.finished {
        None if s.total > 0 => {
            let g = p.layout_no_wrap(format!("Syncing icons {}/{}", s.done, s.total), font, FAINT);
            let bar = Rect::from_min_size(pos2(x + g.size().x + 8.0, y - 1.5), vec2(44.0, 3.0));
            p.galley(pos2(x, y - g.size().y / 2.0), g, FAINT);
            p.rect_filled(bar, 1.5, LINE_HI);
            let frac = s.done as f32 / s.total as f32;
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * frac, bar.height())), 1.5, ACCENT.gamma_multiply(0.75));
            let tip = format!("Downloading art for items without a built-in icon (new items, uniques).{where_}");
            Some((Rect::from_min_max(pos2(x, y - 8.0), pos2(bar.right(), y + 8.0)), tip))
        }
        Some(_) if s.failed > 0 => {
            let c = pos2(x + 6.0, y);
            let col = AMBER.gamma_multiply(0.55);
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -6.0), c + vec2(6.5, 5.0), c + vec2(-6.5, 5.0)], Color32::TRANSPARENT, Stroke::new(1.0, col)));
            p.vline(c.x, (c.y - 2.5)..=(c.y + 1.0), Stroke::new(1.2, col));
            p.circle_filled(c + vec2(0.0, 3.0), 0.7, col);
            let n = s.failed;
            let tip = format!("{n} icon{} could not be downloaded; they show a placeholder until the next start.", if n == 1 { "" } else { "s" });
            Some((Rect::from_center_size(c, vec2(14.0, 14.0)), tip))
        }
        Some(t) if s.total > 0 => {
            let age = t.elapsed().as_secs_f32();
            let a = 1.0 - ((age - SHOW) / FADE).clamp(0.0, 1.0);
            if a > 0.0 {
                ui.ctx().request_repaint_after(if age < SHOW { std::time::Duration::from_secs_f32(SHOW - age) } else { std::time::Duration::from_millis(33) });
                let col = GREEN.gamma_multiply(0.8 * a);
                let c = pos2(x + 5.0, y);
                p.line_segment([c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.0)], Stroke::new(1.4, col));
                p.line_segment([c + vec2(-1.0, 3.0), c + vec2(4.5, -3.5)], Stroke::new(1.4, col));
                let g = p.layout_no_wrap("Icons up to date".into(), font, FAINT.gamma_multiply(a));
                p.galley(pos2(x + 15.0, y - g.size().y / 2.0), g, FAINT);
            }
            None
        }
        _ => None,
    };
    if let Some((r, tip)) = rect {
        ui.interact(r, Id::unique("titlebar_icons"), Sense::hover()).on_hover_text(tip);
    }
}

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
    ui.label(egui::RichText::new(name).font(cinzel(T_DISPLAY + 2.0)).color(TEXT).extra_letter_spacing(1.0));
    ui.add_space(2.0);
    ui.add(egui::Label::new(txt(sub, 12.5, MUTED)).wrap());
    ui.add_space(SP_L);
}

fn section(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(SP_M);
    plated(ui, Margin { left: 18, right: 18, top: 12, bottom: 14 }, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        heading(ui, name);
        ui.add_space(SP_S);
        add(ui);
    });
}

fn rule(ui: &mut egui::Ui) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, LINE));
}

fn form_row(ui: &mut egui::Ui, name: &str, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    // A fixed-height row, so the control and the label block centre on the same line.
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(46.0);
        ui.spacing_mut().item_spacing.x = SP_S;
        control(ui);
        let w = ui.available_width().max(60.0);
        ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(txt(name, 13.0, TEXT)).wrap());
            ui.add(egui::Label::new(txt(help, 11.5, FAINT)).wrap());
        });
    });
}

#[derive(Clone, Copy)]
enum Glyph {
    Coins,
    Trend,
    Rune,
    Waystone,
    Anvil,
    Shield,
    Route,
    Gear,
}

fn glyph(p: &egui::Painter, c: egui::Pos2, g: Glyph, color: Color32) {
    let s = Stroke::new(1.3, color);
    match g {
        Glyph::Coins => {
            // Two coins; the front one carries the logo's socket.
            let back = c + vec2(3.0, -2.5);
            p.circle_stroke(back, 5.0, s);
            p.circle_filled(c + vec2(-1.5, 1.5), 5.6, BG);
            p.circle_stroke(c + vec2(-1.5, 1.5), 5.0, s);
            theme::diamond(p, c + vec2(-1.5, 1.5), 1.8, color);
        }
        Glyph::Trend => {
            let tip = c + vec2(7.0, -5.5);
            p.add(egui::Shape::line(vec![c + vec2(-7.0, 5.0), c + vec2(-2.0, -0.5), c + vec2(1.5, 2.5), tip], s));
            p.line_segment([tip, tip + vec2(-4.5, 0.0)], s);
            p.line_segment([tip, tip + vec2(0.0, 4.5)], s);
        }
        Glyph::Rune => {
            let d = 7.0;
            let pts = vec![c + vec2(0.0, -d), c + vec2(d * 0.78, 0.0), c + vec2(0.0, d), c + vec2(-d * 0.78, 0.0), c + vec2(0.0, -d)];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([c + vec2(-0.8, -3.6), c + vec2(-0.8, 3.6)], s);
            p.line_segment([c + vec2(-0.8, -0.6), c + vec2(2.0, -3.0)], s);
            p.line_segment([c + vec2(-0.8, 0.6), c + vec2(2.0, 3.0)], s);
        }
        Glyph::Waystone => {
            let (w, h) = (5.0, 7.5);
            let pts = vec![c + vec2(0.0, -h), c + vec2(w, -h * 0.45), c + vec2(w, h * 0.45), c + vec2(0.0, h), c + vec2(-w, h * 0.45), c + vec2(-w, -h * 0.45), c + vec2(0.0, -h)];
            p.add(egui::Shape::line(pts, s));
            theme::diamond(p, c, 2.0, color);
        }
        Glyph::Route => {
            p.add(egui::Shape::dashed_line(&[c + vec2(-7.0, 6.0), c + vec2(-2.0, 1.0), c + vec2(2.0, 3.0), c + vec2(4.0, -2.0)], s, 2.0, 1.6));
            p.line_segment([c + vec2(4.0, -2.0), c + vec2(4.0, -8.0)], s);
            p.add(egui::Shape::convex_polygon(vec![c + vec2(4.0, -8.0), c + vec2(8.5, -6.5), c + vec2(4.0, -5.0)], color, Stroke::NONE));
        }
        Glyph::Anvil => {
            let top = c.y - 3.0;
            let pts = vec![c + vec2(-8.0, -3.0), c + vec2(7.0, -3.0), c + vec2(7.0, -1.0), c + vec2(3.5, 1.5), c + vec2(3.5, 4.0), c + vec2(-3.5, 4.0), c + vec2(-3.5, 1.5), c + vec2(-6.0, -0.5), c + vec2(-8.0, -3.0)];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([pos2(c.x - 5.0, c.y + 6.5), pos2(c.x + 5.0, c.y + 6.5)], s);
            p.line_segment([pos2(c.x + 1.0, top - 2.0), pos2(c.x + 5.5, top - 6.5)], s);
        }
        Glyph::Shield => {
            let pts = vec![c + vec2(-5.5, -6.0), c + vec2(5.5, -6.0), c + vec2(5.5, 0.5), c + vec2(0.0, 6.5), c + vec2(-5.5, 0.5), c + vec2(-5.5, -6.0)];
            p.add(egui::Shape::line(pts, s));
            p.line_segment([c + vec2(0.0, -6.0), c + vec2(0.0, 6.5)], s);
        }
        Glyph::Gear => {
            p.circle_stroke(c, 4.2, s);
            p.circle_filled(c, 1.4, color);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let v = vec2(a.cos(), a.sin());
                p.line_segment([c + v * 5.2, c + v * 7.2], Stroke::new(1.8, color));
            }
        }
    }
}

fn nav(ui: &mut egui::Ui, label: &str, g: Glyph, on: bool) -> bool {
    let id = Id::unique(("nav", label));
    let hov = row_hover(ui, id);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    ui.ctx().data_mut(|d| d.insert_temp(id, r));
    let p = ui.painter();
    if on {
        theme::wash(p, r, ACCENT.gamma_multiply(0.13));
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.top() + 6.0), pos2(r.left() + 2.0, r.bottom() - 6.0)), 0, ACCENT);
    } else if hov > 0.0 {
        p.rect_filled(r, 2, Color32::from_rgba_unmultiplied(255, 230, 180, (hov * 7.0) as u8));
    }
    let color = if on { ACCENT } else { MUTED.lerp_to_gamma(TEXT, hov * 0.7) };
    glyph(p, pos2(r.left() + 20.0, r.center().y), g, if on { ACCENT } else { FAINT.lerp_to_gamma(MUTED, 0.5 + 0.5 * hov) });
    p.text(pos2(r.left() + 38.0, r.center().y + 1.0), egui::Align2::LEFT_CENTER, label, cinzel_b(14.0), color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Mock-mode tools, kept apart: a small collapsed "Dev" toggle that opens onto an inset well.
fn dev_section(ui: &mut egui::Ui, dev: &mut dyn FnMut(&mut egui::Ui)) {
    let id = Id::unique("dev_open");
    let open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let r = ui.add(egui::Button::new(txt("     Dev tools", 10.5, FAINT)).frame(false));
    let c = pos2(r.rect.left() + 7.0, r.rect.center().y);
    let pts = if open { vec![c + vec2(-3.0, -1.5), c + vec2(3.0, -1.5), c + vec2(0.0, 2.0)] } else { vec![c + vec2(-1.5, -3.0), c + vec2(2.0, 0.0), c + vec2(-1.5, 3.0)] };
    ui.painter().add(egui::Shape::convex_polygon(pts, FAINT, Stroke::NONE));
    if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Mock mode only: sample items and screen checks").clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, !open));
    }
    if open {
        egui::Frame::new().fill(theme::WELL).stroke(Stroke::new(1.0, LINE)).corner_radius(2).inner_margin(Margin::same(6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            dev(ui);
        });
    }
}

fn hotkey_field(c: &mut Config, k: usize) -> &mut String {
    match k {
        0 => &mut c.price_check_hotkey,
        1 => &mut c.advanced_hotkey,
        2 => &mut c.regex_hotkey,
        3 => &mut c.screen_check_hotkey,
        4 => &mut c.waystone_hotkey,
        5 => &mut c.timer_hotkey,
        6 => &mut c.app_hotkey,
        _ => &mut c.chat_commands[k - ROWS.len()].hotkey,
    }
}

/// What else, besides row `k`, already uses `combo`.
fn clash(c: &mut Config, k: usize, combo: &str) -> Option<String> {
    let id = combo.parse::<HotKey>().ok()?.id();
    let j = (0..ROWS.len() + c.chat_commands.len()).filter(|&j| j != k).find(|&j| hotkey_field(c, j).parse::<HotKey>().is_ok_and(|h| h.id() == id))?;
    Some(if j < ROWS.len() { ROWS[j].0.to_string() } else { format!("the chat command \u{201c}{}\u{201d}", c.chat_commands[j - ROWS.len()].text) })
}

fn captured(ui: &egui::Ui) -> Option<String> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            // A modifier on its own is part of a combination still being pressed.
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if !matches!(key, Key::Escape | Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight) =>
            {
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
    form_row(ui, name, help, |ui| hotkey_button(ui, s, k, 150.0));
}

/// Click, then press a combination: hotkey `k` of the draft (see `hotkey_field`).
fn hotkey_button(ui: &mut egui::Ui, s: &mut Settings, k: usize, width: f32) {
    let capturing = s.capturing == Some(k);
    let value = hotkey_field(&mut s.draft, k);
    let (text, color) = match () {
        _ if capturing => ("Press keys\u{2026}".to_string(), ACCENT),
        _ if value.is_empty() => ("Set key".to_string(), FAINT),
        _ => (pretty(value), TEXT),
    };
    let b = egui::Button::new(txt(text, 12.0, color).font(theme::semi(12.0)))
        .fill(theme::WELL)
        .stroke(Stroke::new(1.0, if capturing { BRONZE } else { LINE_HI }))
        .corner_radius(2)
        .min_size(vec2(width, 28.0));
    let r = ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if capturing { "Press the new combination, or Esc to cancel" } else { "Click, then press a new combination" });
    if r.clicked() {
        s.capturing = if capturing { None } else { Some(k) };
        s.note = None;
    }
    if capturing {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            s.capturing = None;
        } else if let Some(combo) = captured(ui) {
            match combo.parse::<HotKey>() {
                Ok(_) => match clash(&mut s.draft, k, &combo) {
                    Some(other) => s.note = Some((format!("{} is already used by {other}.", pretty(&combo)), true)),
                    None => {
                        *hotkey_field(&mut s.draft, k) = combo;
                        s.capturing = None;
                    }
                },
                Err(_) => s.note = Some((format!("{} can't be used as a hotkey.", pretty(&combo)), true)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pretty_hotkeys() {
        assert_eq!(super::pretty("ctrl+shift+r"), "Ctrl + Shift + R");
        assert!("ctrl+alt+f5".parse::<global_hotkey::hotkey::HotKey>().is_ok());
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    /// Over the game, nothing may paint outside this rect or it covers the game.
    #[test]
    fn pages_paint_only_inside_their_rect() {
        let ctx = egui::Context::default();
        let mut m = MainUi::new(Config::default(), crate::regex_ui::RegexUi::new());
        m.open_over_game();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1920.0, 1080.0));
        let rect = Rect::from_center_size(screen.center(), vec2(1200.0, 760.0));
        let input = || egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        for page in [Page::Currency, Page::Settings, Page::Regex, Page::Craft] {
            m.page = page;
            let mut out = None;
            for _ in 0..3 {
                let mut o = ctx.run_ui(input(), |ui| {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        ui.set_clip_rect(rect);
                        m.show(ui, None);
                    });
                });
                o.textures_delta.clear();
                out = Some(o);
            }
            let out = out.unwrap();
            for s in &out.shapes {
                let b = s.shape.visual_bounding_rect();
                let shown = b.intersect(s.clip_rect);
                assert!(!shown.is_positive() || rect.expand(1.0).contains_rect(shown), "page {}: {:?} painted at {shown:?}, clip {:?}", page as u8, s.shape, s.clip_rect);
            }
        }
    }

    #[test]
    fn settings_text_never_overlaps() {
        let ctx = egui::Context::default();
        let mut m = MainUi::new(Config::default(), crate::regex_ui::RegexUi::new());
        m.page = Page::Settings;
        for size in [vec2(1040.0, 660.0), vec2(1200.0, 760.0)] {
            let rect = Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut out = None;
            for _ in 0..3 {
                let mut o = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| m.show(ui, None));
                o.textures_delta.clear();
                out = Some(o);
            }
            let texts: Vec<Rect> = out.unwrap().shapes.iter().filter(|s| matches!(s.shape, egui::Shape::Text(_))).map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive()).collect();
            for (i, a) in texts.iter().enumerate() {
                for b in &texts[i + 1..] {
                    let o = a.intersect(*b);
                    assert!(o.width() < 1.0 || o.height() < 3.0, "text overlap {a:?} {b:?} at {size:?}");
                }
            }
        }
    }
}

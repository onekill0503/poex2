//! The main window: sidebar navigation with the Currency, Regex and Settings pages.
use crate::config::{self, Config};
use crate::market::Market;
use crate::panel::{ABOUT, ACCENT, BG, FAINT, LINE, LINE_HI, MUTED, RAISED, RED, TEXT, WELL, bold, logo_tex, row_hover, semi, txt, LOGO_GOLD, LOGO_HERO};
use crate::regex_ui::RegexUi;
use eframe::egui::{self, Align, Color32, Id, Key, Layout, Margin, Rect, Sense, Stroke, pos2, vec2};
use global_hotkey::hotkey::HotKey;
use poex2_types::PriceSnapshot;
use std::sync::{Arc, Mutex};

pub const SIDEBAR_W: f32 = 176.0;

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
            status: (FAINT, String::new(), String::new()),
            config,
        }
    }

    /// Draws the whole window. `dev` adds a section at the foot of the sidebar.
    pub fn show(&mut self, ui: &mut egui::Ui, dev: Option<&mut dyn FnMut(&mut egui::Ui)>) {
        egui::Panel::left("nav")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin { left: 10, right: 10, top: 16, bottom: 12 }))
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
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, dev: Option<&mut dyn FnMut(&mut egui::Ui)>) {
        // Symbol plus the name as plain text; clear space is a quarter of the symbol height.
        let h = 40.0;
        ui.add_space(h / 4.0);
        ui.horizontal(|ui| {
            ui.add_space(h / 4.0);
            if let Some(t) = logo_tex(ui, "poex2-symbol-gold", LOGO_GOLD) {
                let w = h * t.resolution_vec2().x / t.resolution_vec2().y;
                ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(w, h)));
            }
            ui.add_space(h / 4.0);
            ui.label(bold("PoEx2", 20.0, TEXT));
        });
        ui.add_space(h / 4.0);
        ui.add_space(18.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (page, label) in [(Page::Currency, "Currency"), (Page::Regex, "Regex"), (Page::Settings, "Settings")] {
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

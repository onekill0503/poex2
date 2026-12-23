#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod compare;
mod config;
mod copy;
mod craft;
mod craftsim;
mod flip;
mod icons;
mod invest;
mod leveling;
mod main_ui;
mod market;
mod mock;
mod panel;
mod regex_ui;
mod reveal;
mod ritual;
mod screen;
mod theme;
mod timer;
#[cfg(any(windows, target_os = "macos"))]
mod tray;
mod update;
mod waystone;
mod win;
mod zone;

use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use poex2_net::{Exchange, Prices, Trade, TradeError};
use poex2_parser::Data;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

static ESC_PRESSED: AtomicBool = AtomicBool::new(false);
static REGEX_OPEN: AtomicBool = AtomicBool::new(false);
static APP_OPEN: AtomicBool = AtomicBool::new(false);
static TIMER_TOGGLE: AtomicBool = AtomicBool::new(false);

struct Panel {
    state: panel::PanelState,
    /// Window-local position in physical pixels.
    cursor: (i32, i32),
    advanced: bool,
    /// Filled by the trade search thread.
    result: Arc<Mutex<Option<panel::Search>>>,
}

/// Data file `name`: `<exe dir>/data/<name>` if present (per-patch update), else the embedded copy.
pub fn data_file(name: &str, embedded: &'static [u8]) -> std::borrow::Cow<'static, [u8]> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("data").join(name)));
    match beside.and_then(|p| std::fs::read(&p).ok().map(|b| (p, b))) {
        Some((p, b)) => {
            eprintln!("data: {name} from {}", p.display());
            b.into()
        }
        None => {
            eprintln!("data: {name} embedded");
            embedded.into()
        }
    }
}

pub fn load_data() -> Result<Data, String> {
    let items = data_file("items.ndjson", include_bytes!("../parser/data/items.ndjson"));
    let stats = data_file("stats.ndjson", include_bytes!("../parser/data/stats.ndjson"));
    Data::from_readers(items.as_ref(), stats.as_ref()).map_err(|e| format!("cannot load parser data: {e}"))
}

/// The main window, a second viewport next to the overlay (the root viewport).
fn main_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("poex2 main")
}

pub fn main_window(title: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size([1200.0, 760.0])
        .with_min_inner_size([1040.0, 660.0])
        // main_ui draws the title bar, window buttons and resize edges.
        .with_decorations(false)
        .with_resizable(true)
        .with_transparent(false)
        .with_icon(theme::window_icon())
}

fn show_main(ctx: &egui::Context, main: &Mutex<main_ui::MainUi>, page: Option<main_ui::Page>) {
    {
        let mut m = lock(main);
        if let Some(p) = page {
            m.page = p;
        }
        if std::mem::take(&mut m.over_game) {
            pages_keys(false);
        }
    }
    let id = main_viewport();
    for cmd in [egui::ViewportCommand::Visible(true), egui::ViewportCommand::Minimized(false), egui::ViewportCommand::Focus] {
        ctx.send_viewport_cmd_to(id, cmd);
    }
    ctx.request_repaint_of(id);
}

/// Keys for the pages over the game: from the keyboard hook on Windows, by focus elsewhere.
fn pages_keys(on: bool) {
    win::capture_keys(on);
    #[cfg(not(windows))]
    win::take_focus(on);
}

fn lock(m: &Mutex<main_ui::MainUi>) -> MutexGuard<'_, main_ui::MainUi> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct App {
    data: Result<Data, String>,
    panel: Option<Panel>,
    /// Shared with the main window's viewport, which paints on its own schedule.
    main: Arc<Mutex<main_ui::MainUi>>,
    passthrough: bool,
    /// Where the open overlay takes the mouse, from the last frame; elsewhere clicks reach the game.
    hot: Vec<egui::Rect>,
    app_rect: Option<egui::Rect>,
    timer: timer::Timer,
    /// The timer pill from the last frame; the one place the overlay takes the mouse while nothing else is open.
    timer_rect: Option<egui::Rect>,
    /// Mouse button state at the last frame, to see a new press.
    mouse_was: bool,
    rx: Receiver<copy::Copied>,
    /// Price chips over the game from the last screen check.
    screen: Option<screen::View>,
    screen_rx: Receiver<screen::Outcome>,
    /// Base and item level of the last item price-checked this session, for reveal chances.
    last_item: Option<reveal::Item>,
    hotkeys: Rc<win::Hotkeys>,
    esc: HotKey,
    /// The waystone checker's card and where the cursor was.
    waystone: Option<(waystone::Card, (i32, i32))>,
    /// Price check, advanced, regex, screen check and waystone check: what is registered now, as configured.
    bound: [String; 6],
    keys: [HotKey; 6],
    /// Ids of `keys`, read by the event handler.
    key_ids: Arc<[AtomicU32; 6]>,
    /// Chat commands as registered now, and what the event handler sends per hotkey id.
    chat: Vec<config::ChatCommand>,
    app_key: String,
    app_id: Arc<AtomicU32>,
    chat_keys: ChatKeys,
    chat_ids: ChatIds,
    /// Price service address and contact the clients were started with.
    service: (String, String),
    prices: Prices,
    exchange: Exchange,
    trade: Arc<Trade>,
    /// League the price thread was last told about.
    league: String,
    /// Kept alive for the tray icon to stay; `None` when it could not be created.
    #[cfg(any(windows, target_os = "macos"))]
    _tray: Option<tray_icon::TrayIcon>,
}

impl App {
    fn close(&mut self) {
        self.hot.clear();
        if std::mem::take(&mut lock(&self.main).over_game) {
            pages_keys(false);
        }
        if self.panel.take().is_some() | self.screen.take().is_some() | self.waystone.take().is_some() {
            win::capture_keys(false);
            let _ = self.hotkeys.unregister(self.esc);
            win::return_focus_to_game();
        }
    }

    /// Moves the global hotkeys to the configured combinations. On failure everything stays as
    /// it was and the error says which combination was refused.
    fn rebind(&mut self, want: &[String; 6]) -> Result<(), String> {
        let new: Vec<HotKey> = want.iter().zip(DEFAULT_KEYS).map(|(w, d)| parse(w, d)).collect();
        let changed: Vec<usize> = (0..6).filter(|&i| new[i].id() != self.keys[i].id()).collect();
        for &i in &changed {
            let _ = self.hotkeys.unregister(self.keys[i]);
        }
        let mut done = Vec::new();
        for &i in &changed {
            if let Err(e) = self.hotkeys.register(new[i]) {
                for j in done {
                    let _ = self.hotkeys.unregister(new[j]);
                }
                for &j in &changed {
                    let _ = self.hotkeys.register(self.keys[j]);
                }
                return Err(format!("{} can't be used as a hotkey ({e}); keeping the previous one.", main_ui::pretty(&want[i])));
            }
            done.push(i);
        }
        for &i in &changed {
            self.keys[i] = new[i];
            self.key_ids[i].store(new[i].id(), Relaxed);
        }
        Ok(())
    }

    fn rebind_chat(&mut self, want: &[config::ChatCommand], app: &str) -> Result<(), String> {
        let new = chat_keys(want);
        let app_key = app_key(app);
        let mut live = self.chat_keys.borrow_mut();
        if live.active {
            for k in &live.keys {
                let _ = self.hotkeys.unregister(*k);
            }
        }
        let keys: Vec<(HotKey, &str)> = new.iter().map(|(k, c)| (*k, c.hotkey.as_str())).chain(app_key.map(|k| (k, app))).collect();
        // Registered even while the game is in the background, to report refused keys on Save.
        for (i, (k, name)) in keys.iter().enumerate() {
            if let Err(e) = self.hotkeys.register(*k) {
                for (k, _) in &keys[..i] {
                    let _ = self.hotkeys.unregister(*k);
                }
                if live.active {
                    for k in &live.keys {
                        let _ = self.hotkeys.register(*k);
                    }
                }
                return Err(format!("{} can't be used as a hotkey ({e}); keeping the previous keys.", main_ui::pretty(name)));
            }
        }
        if !live.active {
            for (k, _) in &keys {
                let _ = self.hotkeys.unregister(*k);
            }
        }
        live.keys = keys.iter().map(|(k, _)| *k).collect();
        self.app_id.store(app_key.map_or(0, |k| k.id()), Relaxed);
        drop(live);
        *self.chat_ids.lock().unwrap_or_else(|e| e.into_inner()) = new.into_iter().map(|(k, c)| (k.id(), c.text.clone(), c.send)).collect();
        Ok(())
    }

    /// Esc closes whichever of the panel and the screen check is about to show.
    fn opening(&mut self) {
        if self.panel.is_none() && self.screen.is_none() && self.waystone.is_none() {
            let _ = self.hotkeys.register(self.esc);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        panel::set_upstream(&self.prices.status());
        screen::set_prices(self.prices.snapshot());
        win::pump();
        if win::CLOSE_PANEL.swap(false, Relaxed) || ESC_PRESSED.swap(false, Relaxed) {
            self.close();
        }
        if APP_OPEN.swap(false, Relaxed) {
            let open = !lock(&self.main).over_game;
            self.close();
            if open {
                lock(&self.main).open_over_game();
                ctx.send_viewport_cmd_to(main_viewport(), egui::ViewportCommand::Visible(false));
                pages_keys(true);
            }
        }
        for e in zone::take() {
            lock(&self.main).leveling.on_event(e);
        }
        if TIMER_TOGGLE.swap(false, Relaxed) {
            self.timer.toggle();
            ctx.request_repaint();
        }
        if REGEX_OPEN.swap(false, Relaxed) {
            self.close();
            show_main(ctx, &self.main, Some(main_ui::Page::Regex));
        }
        let update = lock(&self.main).update.clone();
        if matches!(update::lock(&update).phase, update::Phase::Restarting) {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(a) = tray::take() {
            match a {
                tray::Action::Open => show_main(ctx, &self.main, None),
                tray::Action::Regex => show_main(ctx, &self.main, Some(main_ui::Page::Regex)),
                tray::Action::Settings => show_main(ctx, &self.main, Some(main_ui::Page::Settings)),
                tray::Action::Quit => ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close),
            }
        }
        while let Ok(c) = self.rx.try_recv() {
            self.opening();
            self.screen = None;
            // A non-waystone falls through to the price check.
            if c.waystone
                && let Some(card) = waystone::read(&c.text, &lock(&self.main).config.waystone_rules)
            {
                self.panel = None;
                self.waystone = Some((card, c.cursor));
                continue;
            }
            self.waystone = None;
            let state = match &self.data {
                Ok(d) => panel::PanelState::from_text(c.text, d),
                Err(e) => panel::PanelState::error(c.text, e.clone()),
            };
            self.prices.touch();
            self.exchange.touch();
            if let Ok(it) = &state.item
                && let Some(i) = reveal::Item::from_parsed(it, reveal::db().ok())
            {
                self.last_item = Some(i);
            }
            let mut panel = Panel { state, cursor: c.cursor, advanced: c.advanced, result: Default::default() };
            if let Ok(d) = &self.data
                && let Ok(query) = panel.state.trade_query(d)
            {
                let league = lock(&self.main).config.league.clone();
                panel.state.search = panel::Search::Searching;
                trade_search(&self.trade, query, league, panel::exalted_rates(self.prices.snapshot().as_deref(), d), panel.result.clone(), ctx);
            }
            self.panel = Some(panel);
        }
        while let Ok(o) = self.screen_rx.try_recv() {
            self.opening();
            self.panel = None;
            self.waystone = None;
            self.prices.touch();
            self.exchange.touch();
            self.screen = Some(screen::View::new(o, self.prices.snapshot().as_deref(), self.last_item.clone()));
        }
        if let Some(p) = &mut self.panel
            && let Some(s) = p.result.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            p.state.search = s;
        }
        let (league, hk, chat, app, service) = {
            let m = lock(&self.main);
            let c = &m.config;
            let hk = [c.price_check_hotkey.clone(), c.advanced_hotkey.clone(), c.regex_hotkey.clone(), c.screen_check_hotkey.clone(), c.waystone_hotkey.clone(), c.timer_hotkey.clone()];
            (c.league.clone(), hk, c.chat_commands.clone(), c.app_hotkey.clone(), (c.price_service_url.clone(), c.contact.clone()))
        };
        if hk != self.bound {
            match self.rebind(&hk) {
                Ok(()) => self.bound = hk,
                Err(e) => lock(&self.main).hotkeys_rejected(&self.bound, &self.chat, &self.app_key, e),
            }
        }
        if chat != self.chat || app != self.app_key {
            match self.rebind_chat(&chat, &app) {
                Ok(()) => (self.chat, self.app_key) = (chat, app),
                Err(e) => lock(&self.main).hotkeys_rejected(&self.bound, &self.chat, &self.app_key, e),
            }
        }
        if service != self.service {
            let mut cfg = lock(&self.main).config.clone();
            (cfg.price_service_url, cfg.contact) = service.clone();
            let ua = poex2_net::user_agent(env!("CARGO_PKG_VERSION"), &cfg.contact);
            self.prices = start_feed(&cfg, &ua, ctx, "prices.json");
            self.exchange = start_feed(&cfg, &ua, ctx, "exchange.json");
            self.trade = Arc::new(Trade::new(&ua));
            self.league = cfg.league;
            self.service = service;
        }
        if league != self.league {
            self.prices.set_league(league.clone());
            self.exchange.set_league(league.clone());
            self.league = league;
        }
        if let Some(snap) = self.prices.snapshot() {
            icons::sync(&snap);
        }
        let over_game = lock(&self.main).over_game;
        let open = self.panel.is_some() || self.screen.is_some() || self.waystone.is_some() || over_game;
        let mut want = !open;
        let ppp = ctx.pixels_per_point();
        self.hot = if open { shown_rects(ctx) } else { Vec::new() };
        if over_game {
            self.hot.extend(self.app_rect);
        }
        let pill = self.timer_rect.filter(|_| self.timer.shown());
        self.hot.extend(pill);
        if (open || pill.is_some())
            && let Some((x, y)) = win::cursor_in_game()
        {
            // A click outside the overlay's boxes goes to the game and closes the overlay.
            let over = self.hot.iter().any(|r| r.contains(egui::pos2(x as f32 / ppp, y as f32 / ppp)));
            let down = win::mouse_down();
            if open && down && !self.mouse_was && !over && !self.hot.is_empty() {
                self.close();
                want = true;
            } else {
                want = !over;
            }
            self.mouse_was = down;
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        // Checked every pass on Windows (cheap): winit may restore its own styles at any time.
        if want != self.passthrough || cfg!(windows) {
            self.passthrough = want;
            win::set_passthrough(ctx, want);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        #[cfg(windows)]
        win::unhook();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let main = self.main.clone();
        let prices = self.prices.clone();
        let exchange = self.exchange.clone();
        ctx.show_viewport_deferred(main_viewport(), main_window("PoEx2"), move |ui, _| {
            win::plain_frame("PoEx2");
            let mut m = lock(&main);
            if m.over_game {
                return;
            }
            // With a tray icon, closing hides the window (the overlay and hotkeys keep running);
            // without one, it quits.
            if ui.input(|i| i.viewport().close_requested()) {
                if m.tray {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    m.request_hide();
                } else {
                    m.quit = true;
                }
            }
            refresh_main(&mut m, &prices, &exchange);
            m.show(ui, None);
            if std::mem::take(&mut m.hide) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
            if std::mem::take(&mut m.quit) {
                ui.ctx().send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
        });
        self.timer_rect = self.timer.draw(&ctx);
        lock(&self.main).leveling.draw_overlay(&ctx, self.timer_rect);
        let ppp = ctx.pixels_per_point();
        if lock(&self.main).over_game {
            let game = ctx.content_rect();
            let rect = egui::Rect::from_center_size(game.center(), egui::vec2(1200.0, 760.0).min(game.size() * 0.9));
            let mut m = lock(&self.main);
            refresh_main(&mut m, &self.prices, &self.exchange);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.set_clip_rect(rect);
                m.show(ui, None);
            });
            self.app_rect = Some(rect);
            if std::mem::take(&mut m.hide) {
                m.over_game = false;
                pages_keys(false);
            }
            if std::mem::take(&mut m.quit) {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            }
            return;
        }
        if let Some(v) = &mut self.screen {
            // The overlay covers the game's client area, so capture pixel (0, 0) is point (0, 0).
            let hot = screen::draw(&ctx, v, ctx.content_rect(), egui::Pos2::ZERO, 1.0 / ppp);
            let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !hot.iter().any(|r| r.contains(p))));
            if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.close();
                ctx.request_repaint();
            }
            return;
        }
        if let Some((card, cursor)) = &self.waystone {
            let pos = anchor(&ctx, cursor.0 as f32 / ppp, 368.0);
            let rect = waystone::overlay(&ctx, pos, card);
            let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)));
            if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.close();
                ctx.request_repaint();
            }
            return;
        }
        let Some(panel) = &mut self.panel else { return };
        let league = lock(&self.main).config.league.clone();
        let pos = anchor(&ctx, panel.cursor.0 as f32 / ppp, panel::PANEL_W + 24.0);
        let snap = self.prices.snapshot();
        let ex = self.exchange.snapshot();
        let (rects, search) = panel::overlay(&ctx, pos, &mut panel.state, snap.as_deref(), ex.as_deref(), &league, panel.advanced);
        // The overlay never takes focus, so typed values reach it through the keyboard hook.
        win::capture_keys(true);
        // Typed keys come from the hook, so the overlay never asks Windows for an input method.
        ctx.output_mut(|o| o.ime = None);
        if search {
            match self.data.as_ref().map_err(Clone::clone).and_then(|d| Ok((panel.state.trade_query(d)?, d))) {
                Err(e) => {
                    panel.state.search = panel::Search::Failed(e);
                }
                Ok((query, data)) => {
                    panel.state.search = panel::Search::Searching;
                    trade_search(&self.trade, query, league, panel::exalted_rates(snap.as_deref(), data), panel.result.clone(), &ctx);
                }
            }
        }
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rects.iter().any(|r| r.contains(p))));
        if outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close();
            // MousePassthrough(true) is sent from logic() on the next pass.
            ctx.request_repaint();
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // eframe runs this hook for every viewport; captured keys belong to the overlay only.
        if raw_input.viewport_id == egui::ViewportId::ROOT {
            win::feed_keys(raw_input);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// Fixed spot near the top, on the half of the screen away from the cursor, so the card never
/// covers the item or runs off the bottom.
fn anchor(ctx: &egui::Context, cursor_x: f32, width: f32) -> egui::Pos2 {
    let r = ctx.content_rect();
    let x = if cursor_x > r.center().x { (cursor_x - width - 24.0).max(r.left() + 12.0) } else { (cursor_x + 24.0).min(r.right() - width - 12.0) };
    egui::pos2(x, r.top() + r.height() * 0.08)
}

/// Once per start, off the UI thread: when the configured league is no longer listed (it has
/// ended), move to the current challenge league, else Standard.
fn follow_league(main: Arc<Mutex<main_ui::MainUi>>, url: String, ua: String, ctx: egui::Context) {
    std::thread::spawn(move || {
        let Ok(list) = poex2_net::fetch_leagues(&url, &ua) else { return };
        let mut m = lock(&main);
        if list.is_empty() || list.iter().any(|l| l.name.eq_ignore_ascii_case(&m.config.league)) {
            return;
        }
        let to = config::default_league(&list).unwrap_or_else(|| "Standard".into());
        m.switch_league(to);
        drop(m);
        ctx.request_repaint_of(main_viewport());
    });
}

fn ready(cfg: &config::Config) -> (egui::Color32, String, String) {
    (theme::GREEN, "Overlay ready".into(), format!("{} on an item in game", main_ui::pretty(&cfg.price_check_hotkey)))
}

const DEFAULT_KEYS: [&str; 6] = ["ctrl+d", "ctrl+alt+d", "ctrl+shift+r", "ctrl+shift+d", "ctrl+alt+w", "ctrl+alt+t"];

/// Starts a download thread for `cfg`, saved next to the config as `file`; every download repaints both windows.
fn start_feed<T: poex2_net::Snapshot>(cfg: &config::Config, ua: &str, ctx: &egui::Context, file: &str) -> poex2_net::Feed<T> {
    let repaint = ctx.clone();
    poex2_net::Feed::start(
        cfg.price_service_url.clone(),
        cfg.league.clone(),
        ua.to_string(),
        config::path().and_then(|p| Some(p.parent()?.join(file))),
        move || {
            repaint.request_repaint_of(egui::ViewportId::ROOT);
            repaint.request_repaint_of(main_viewport());
        },
    )
}

type ChatIds = Arc<Mutex<Vec<(u32, String, bool)>>>;

/// Chat command hotkeys are only registered while the game is the foreground window, so keys
/// like F5 keep working in other programs.
#[derive(Default)]
struct ChatLive {
    keys: Vec<HotKey>,
    active: bool,
}

type ChatKeys = Rc<RefCell<ChatLive>>;

fn set_chat_active(m: &win::Hotkeys, c: &mut ChatLive, on: bool) {
    if c.active == on {
        return;
    }
    c.active = on;
    for k in &c.keys {
        if !on {
            let _ = m.unregister(*k);
        } else if let Err(e) = m.register(*k) {
            eprintln!("poex2: cannot register chat hotkey: {e}");
        }
    }
}

/// Room for drop shadows the window region would cut off.
const SHADOW: f32 = 16.0;

fn refresh_main(m: &mut main_ui::MainUi, prices: &Prices, exchange: &Exchange) {
    m.snapshot = prices.snapshot();
    m.exchange = exchange.snapshot();
    let other = panel::other_league(m.snapshot.as_deref(), &m.config.league);
    if m.status.0 != theme::RED {
        let st = prices.status();
        m.status = match (st.error, st.warming) {
            (e, _) if other.is_some() => {
                let detail = e.map_or("The new league's prices are on their way.".into(), |e| format!("{e}. Keeping the previous league's prices."));
                (theme::AMBER, other.clone().unwrap_or_default(), detail)
            }
            (Some(e), _) => (theme::AMBER, "Price service offline".into(), format!("{e}. Showing the last saved prices.")),
            (None, Some(l)) => (theme::AMBER, format!("Preparing prices for {l}\u{2026}"), "The price service is fetching this league; prices appear shortly.".into()),
            (None, None) => match &m.notice {
                Some(n) => (theme::AMBER, "League changed".into(), n.clone()),
                None => ready(&m.config),
            },
        };
    }
}

/// One trade search on a worker thread; the outcome lands in `slot`.
fn trade_search(trade: &Arc<Trade>, query: poex2_net::Query, league: String, rates: std::collections::HashMap<String, f64>, slot: Arc<Mutex<Option<panel::Search>>>, ctx: &egui::Context) {
    let (trade, ctx) = (trade.clone(), ctx.clone());
    std::thread::spawn(move || {
        let s = match trade.search(&query, &league, "exalted", &rates) {
            Ok((id, total, rows)) => panel::Search::Done { total, rows, id },
            Err(TradeError::RateLimited(n)) => panel::Search::RateLimited(n),
            Err(TradeError::Failed(e)) => panel::Search::Failed(e),
        };
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    });
}

/// Overlay boxes drawn last frame (take the mouse); near-fullscreen rects are background.
fn shown_rects(ctx: &egui::Context) -> Vec<egui::Rect> {
    let screen = ctx.content_rect().area();
    ctx.memory(|m| m.areas().visible_layer_ids().into_iter().filter_map(|l| m.area_rect(l.id)).filter(|r| r.area() < screen * 0.9).map(|r| r.expand(SHADOW)).collect())
}

fn app_key(combo: &str) -> Option<HotKey> {
    combo.parse().ok().filter(|_| !combo.trim().is_empty())
}

/// Chat commands that have both a valid hotkey and text.
fn chat_keys(cmds: &[config::ChatCommand]) -> Vec<(HotKey, &config::ChatCommand)> {
    cmds.iter().filter(|c| !c.text.trim().is_empty()).filter_map(|c| Some((c.hotkey.parse().ok()?, c))).collect()
}

fn parse(s: &str, fallback: &str) -> HotKey {
    s.parse().unwrap_or_else(|e| {
        eprintln!("poex2: bad hotkey {s:?}: {e}; using {fallback}");
        fallback.parse().expect("default hotkey")
    })
}

/// Two copies would both hook the keyboard, and the one in front takes keys meant for the other's card.
/// After an update the old copy may still be closing, so the new one waits for it.
#[cfg(windows)]
fn first_instance(wait: bool) -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    for _ in 0..if wait { 50 } else { 1 } {
        // Held until the process exits.
        let held = unsafe { CreateMutexW(None, true, windows::core::w!("Local\\poex2-single-instance")) };
        if held.is_ok() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            return true;
        }
        if let Ok(h) = held {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(h) };
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--mock") || !cfg!(any(windows, target_os = "macos")) {
        let mut viewport = main_window("PoEx2 (mock)");
        if let Some(w) = std::env::var("POEX2_WIDTH").ok().and_then(|w| w.parse::<f32>().ok()) {
            viewport = viewport.with_inner_size([w, 760.0]);
        }
        if let Some(h) = std::env::var("POEX2_HEIGHT").ok().and_then(|h| h.parse::<f32>().ok()) {
            viewport = viewport.with_inner_size([std::env::var("POEX2_WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(1200.0), h]);
        }
        let options = eframe::NativeOptions { viewport, ..Default::default() };
        return eframe::run_native(
            "poex2",
            options,
            Box::new(|cc| {
                theme::apply_theme(&cc.egui_ctx);
                Ok(Box::new(mock::MockApp::new(&cc.egui_ctx)))
            }),
        );
    }
    let updated = std::env::args().any(|a| a == update::UPDATED_ARG);
    #[cfg(windows)]
    if !first_instance(updated) {
        return Ok(());
    }
    update::clean_up(updated);
    // Parsed while the window and GL context come up; the reveal data is warmed for the first check.
    let data = std::thread::spawn(|| {
        let data = load_data();
        if let Ok(d) = &data {
            theme::init_tags(d);
            ritual::init(d);
        }
        std::thread::spawn(|| reveal::db().map(|_| ()));
        data
    });
    let mut cfg = config::load();
    if cfg.league.trim().is_empty() {
        // First run: take the current challenge league from the price service.
        let ua = poex2_net::user_agent(env!("CARGO_PKG_VERSION"), &cfg.contact);
        match poex2_net::fetch_leagues(&cfg.price_service_url, &ua) {
            Ok(list) => {
                cfg.league = config::default_league(&list).unwrap_or_else(|| "Standard".into());
                if let Err(e) = config::save(&cfg) {
                    eprintln!("poex2: cannot save league: {e}");
                }
            }
            Err(e) => {
                eprintln!("poex2: cannot list leagues: {e}");
                cfg.league = "Standard".into();
            }
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("poex2 overlay")
            .with_inner_size([800.0, 600.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_mouse_passthrough(true)
            .with_icon(theme::window_icon()),
        ..Default::default()
    };
    eframe::run_native("poex2", options, Box::new(move |cc| {
        let ctx = cc.egui_ctx.clone();
        theme::apply_theme(&ctx);
        let (tx, rx) = channel();
        let (screen_tx, screen_rx) = channel();
        let hotkeys = Rc::new(win::Hotkeys::new().map_err(|e| e.to_string())?);
        let bound = [cfg.price_check_hotkey.clone(), cfg.advanced_hotkey.clone(), cfg.regex_hotkey.clone(), cfg.screen_check_hotkey.clone(), cfg.waystone_hotkey.clone(), cfg.timer_hotkey.clone()];
        let keys: [HotKey; 6] = std::array::from_fn(|i| parse(&bound[i], DEFAULT_KEYS[i]));
        let key_ids = Arc::new(keys.map(|k| AtomicU32::new(k.id())));
        for hk in keys {
            if let Err(e) = hotkeys.register(hk) {
                eprintln!("poex2: cannot register hotkey: {e}");
            }
        }
        let chat = cfg.chat_commands.clone();
        let cfg_app = cfg.app_hotkey.clone();
        let valid = self::chat_keys(&chat);
        let chat_ids: ChatIds = Arc::new(Mutex::new(valid.iter().map(|(k, c)| (k.id(), c.text.clone(), c.send)).collect()));
        let app = app_key(&cfg.app_hotkey);
        let app_id = Arc::new(AtomicU32::new(app.map_or(0, |k| k.id())));
        let chat_keys = ChatKeys::new(RefCell::new(ChatLive { keys: valid.iter().map(|(k, _)| *k).chain(app).collect(), active: false }));
        let (m, live) = (hotkeys.clone(), chat_keys.clone());
        win::on_game_focus(move |fg| set_chat_active(&m, &mut live.borrow_mut(), fg));
        let esc = HotKey::new(None, Code::Escape);
        let esc_id = esc.id();
        let ids = key_ids.clone();
        let chat_cmds = chat_ids.clone();
        let handler_ctx = ctx.clone();
        let app_open = app_id.clone();
        let handler = Arc::new(move |id: u32| {
            if id != 0 && id == app_open.load(Relaxed) {
                APP_OPEN.store(true, Relaxed);
                handler_ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            if id == esc_id {
                ESC_PRESSED.store(true, Relaxed);
                handler_ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            let [price_id, adv_id, regex_id, scan_id, way_id, timer_id] = [0, 1, 2, 3, 4, 5].map(|i| ids[i].load(Relaxed));
            if id == timer_id {
                TIMER_TOGGLE.store(true, Relaxed);
                handler_ctx.request_repaint_of(egui::ViewportId::ROOT);
                return;
            }
            if id == regex_id {
                // Brings the main window forward only; never sends input to the game.
                REGEX_OPEN.store(true, Relaxed);
                handler_ctx.request_repaint_of(egui::ViewportId::ROOT);
            } else if id == price_id || id == adv_id || id == way_id {
                copy::on_hotkey(id == adv_id, id == way_id, tx.clone(), handler_ctx.clone());
            } else if id == scan_id {
                // Reads the screen once for this press; never sends input to the game.
                screen::on_hotkey(screen_tx.clone(), handler_ctx.clone());
            } else if let Some((_, text, send)) = chat_cmds.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|c| c.0 == id) {
                copy::on_chat(text.clone(), *send);
            }
        });
        let h = handler.clone();
        win::on_hotkey(move |id| h(id));
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state == HotKeyState::Pressed {
                handler(e.id);
            }
        }));
        // Created here, on the main thread, so winit's message loop services it.
        #[cfg(any(windows, target_os = "macos"))]
        let tray = tray::install(&ctx).inspect_err(|e| eprintln!("poex2: no tray icon: {e}")).ok();
        win::install(ctx);
        let data = data.join().unwrap_or_else(|_| Err("cannot load parser data".into()));
        let ua = poex2_net::user_agent(env!("CARGO_PKG_VERSION"), &cfg.contact);
        let prices = start_feed(&cfg, &ua, &cc.egui_ctx, "prices.json");
        let exchange = start_feed(&cfg, &ua, &cc.egui_ctx, "exchange.json");
        let repaint = cc.egui_ctx.clone();
        icons::start(ua.clone(), move || {
            repaint.request_repaint_of(egui::ViewportId::ROOT);
            repaint.request_repaint_of(main_viewport());
        });
        let service = (cfg.price_service_url.clone(), cfg.contact.clone());
        let league = cfg.league.clone();
        let mut main = main_ui::MainUi::new(cfg, regex_ui::RegexUi::new());
        update::lock(&main.update).enabled = main.config.check_updates;
        crate::win::set_scroll_click(main.config.scroll_click);
        panel::set_tolerance(main.config.price_tolerance);
        update::start(&main.update, cc.egui_ctx.clone(), ua.clone());
        #[cfg(any(windows, target_os = "macos"))]
        {
            main.tray = tray.is_some();
        }
        main.status = match &data {
            Ok(_) => ready(&main.config),
            Err(e) => (theme::RED, "Parser data missing".into(), e.clone()),
        };
        main.leveling = leveling::Guide::load();
        zone::watch(cc.egui_ctx.clone());
        let main = Arc::new(Mutex::new(main));
        follow_league(main.clone(), service.0.clone(), ua.clone(), cc.egui_ctx.clone());
        Ok(Box::new(App {
            data,
            panel: None,
            main: main.clone(),
            passthrough: true,
            hot: Vec::new(),
            app_rect: None,
            timer: Default::default(),
            timer_rect: None,
            mouse_was: false,
            rx,
            screen: None,
            screen_rx,
            waystone: None,
            last_item: None,
            hotkeys,
            esc,
            bound,
            keys,
            key_ids,
            chat,
            app_key: cfg_app,
            app_id,
            chat_keys,
            chat_ids,
            service,
            prices,
            exchange,
            trade: Arc::new(Trade::new(&ua)),
            league,
            #[cfg(any(windows, target_os = "macos"))]
            _tray: tray,
        }))
    }))
}

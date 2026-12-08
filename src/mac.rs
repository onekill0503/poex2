//! macOS: game window tracking and key simulation, the counterpart of the Windows module in
//! `win.rs`. Sending keys needs the Accessibility permission (System Settings > Privacy &
//! Security > Accessibility); macOS asks for it on first start.
use eframe::egui::{self, ViewportCommand, ViewportId};
use objc2::runtime::AnyObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSPasteboard, NSRunningApplication,
    NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGMouseButton, CGRequestPostEventAccess,
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGNullWindowID,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, ns_string};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Set when the result panel should close (game regained focus, or overlay hidden).
pub static CLOSE_PANEL: AtomicBool = AtomicBool::new(false);
static GAME_FG: AtomicBool = AtomicBool::new(false);
static GAME_PID: AtomicI32 = AtomicI32::new(0);
/// Game window in global points (top-left origin): x, y, w, h.
static GAME_RECT: Mutex<Option<[f64; 4]>> = Mutex::new(None);
/// Backing scale of the overlay's screen, times 100.
static SCALE: AtomicU32 = AtomicU32::new(200);
static CTX: OnceLock<egui::Context> = OnceLock::new();
/// The overlay shows the main pages and needs the keyboard.
static TAKES_FOCUS: AtomicBool = AtomicBool::new(false);

pub fn take_focus(on: bool) {
    TAKES_FOCUS.store(on, Relaxed);
    if !on {
        return_focus_to_game();
    }
}

type FocusFn = Option<Box<dyn Fn(bool)>>;
thread_local! {
    static ON_FOCUS: std::cell::RefCell<FocusFn> = const { std::cell::RefCell::new(None) };
    static DELIVERED: Cell<bool> = const { Cell::new(false) };
    static SET_UP: Cell<bool> = const { Cell::new(false) };
}

pub fn on_game_focus(f: impl Fn(bool) + 'static) {
    ON_FOCUS.with(|c| *c.borrow_mut() = Some(Box::new(f)));
}

pub fn on_hotkey(_f: impl Fn(u32) + Send + Sync + 'static) {}
pub fn grab(_k: &global_hotkey::hotkey::HotKey, _on: bool) {}

/// The game's process names: the Steam and standalone clients.
fn is_poe(owner: &str) -> bool {
    let o: String = owner.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    o.contains("pathofexile")
}

fn num(d: &NSDictionary<NSString, AnyObject>, key: &NSString) -> Option<f64> {
    d.objectForKey(key)?.downcast::<NSNumber>().ok().map(|n| n.doubleValue())
}

/// The game's largest normal window: (pid, [x, y, w, h]) in global points.
fn find_game() -> Option<(i32, [f64; 4])> {
    find_window(is_poe)
}

fn find_window(owned_by: impl Fn(&str) -> bool) -> Option<(i32, [f64; 4])> {
    let list = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements, kCGNullWindowID)?;
    // CFArray of CFDictionary is toll-free bridged to NSArray of NSDictionary.
    let list: &NSArray<NSDictionary<NSString, AnyObject>> = unsafe { &*(&*list as *const _ as *const NSArray<NSDictionary<NSString, AnyObject>>) };
    let mut best: Option<(i32, [f64; 4])> = None;
    for w in list.iter() {
        let owner = w.objectForKey(ns_string!("kCGWindowOwnerName")).and_then(|o| o.downcast::<NSString>().ok());
        if !owner.is_some_and(|o| owned_by(&o.to_string())) || num(&w, ns_string!("kCGWindowLayer")) != Some(0.0) {
            continue;
        }
        let Some(b) = w.objectForKey(ns_string!("kCGWindowBounds")).and_then(|b| b.downcast::<NSDictionary>().ok()) else { continue };
        let b: &NSDictionary<NSString, AnyObject> = unsafe { &*(&*b as *const NSDictionary as *const NSDictionary<NSString, AnyObject>) };
        let r = [num(b, ns_string!("X")), num(b, ns_string!("Y")), num(b, ns_string!("Width")), num(b, ns_string!("Height"))];
        let (Some(x), Some(y), Some(ww), Some(h)) = (r[0], r[1], r[2], r[3]) else { continue };
        let pid = num(&w, ns_string!("kCGWindowOwnerPID")).unwrap_or(0.0) as i32;
        if best.is_none_or(|(_, b)| ww * h > b[2] * b[3]) {
            best = Some((pid, [x, y, ww, h]));
        }
    }
    best
}

fn front_pid() -> i32 {
    NSWorkspace::sharedWorkspace().frontmostApplication().map_or(0, |a| a.processIdentifier())
}

/// Polls the game window and the frontmost app four times a second; moves and shows the overlay
/// through viewport commands, which the UI thread applies.
pub fn install(ctx: egui::Context) {
    let _ = CTX.set(ctx.clone());
    // Asks for the Accessibility permission once; key presses are dropped until it is granted.
    let _ = CGRequestPostEventAccess();
    std::thread::spawn(move || {
        let me = std::process::id() as i32;
        let mut last: Option<(bool, [f64; 4])> = None;
        loop {
            // A thread of our own has no autorelease pool: without one, every poll would leave
            // the objects AppKit hands back alive for the rest of the session.
            let (game, front) = objc2::rc::autoreleasepool(|_| (find_game(), front_pid()));
            let game_fg = game.is_some_and(|(pid, _)| pid == front);
            let show = game.is_some() && (game_fg || front == me);
            GAME_PID.store(game.map_or(0, |(p, _)| p), Relaxed);
            *GAME_RECT.lock().unwrap_or_else(|e| e.into_inner()) = game.map(|(_, r)| r);
            let was = GAME_FG.swap(game_fg, Relaxed);
            if (game_fg && !was) || !show {
                CLOSE_PANEL.store(true, Relaxed);
            }
            let now = (show, game.map_or([0.0; 4], |(_, r)| r));
            if last != Some(now) {
                if let (true, [x, y, w, h]) = now {
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::OuterPosition(egui::pos2(x as f32, y as f32)));
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::InnerSize(egui::vec2(w as f32, h as f32)));
                }
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(show));
                last = Some(now);
            }
            if was != game_fg || CLOSE_PANEL.load(Relaxed) {
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

/// UI-thread work: one-time window setup, focus callbacks, and handing focus back to the game
/// when a click on the overlay activated this app.
pub fn pump() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let overlay = app.windows().iter().find(|w| w.title().to_string() == "poex2 overlay");
    if let Some(w) = &overlay {
        if !SET_UP.with(Cell::get) {
            // No Dock icon (the tray icon stands in), and the overlay floats over every Space,
            // including the game's full-screen one.
            app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
            w.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::Stationary,
            );
            // NSStatusWindowLevel: above full-screen windows.
            w.setLevel(25);
            SET_UP.with(|c| c.set(true));
        }
        SCALE.store((w.backingScaleFactor() * 100.0) as u32, Relaxed);
        if TAKES_FOCUS.load(Relaxed) {
            if !w.isKeyWindow() {
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
                w.makeKeyAndOrderFront(None);
            }
        } else if app.isActive() && app.keyWindow().is_some_and(|k| k == *w) {
            return_focus_to_game();
        }
    }
    let fg = GAME_FG.load(Relaxed);
    if DELIVERED.with(|d| d.replace(fg)) != fg {
        ON_FOCUS.with(|c| {
            if let Some(f) = &*c.borrow() {
                f(fg);
            }
        });
    }
}

pub fn game_foreground() -> bool {
    GAME_FG.load(Relaxed)
}

/// Cursor position relative to the game window, in backing pixels (as on Windows).
pub fn cursor_in_game() -> Option<(i32, i32)> {
    let [x, y, _, _] = (*GAME_RECT.lock().unwrap_or_else(|e| e.into_inner()))?;
    let p = CGEvent::location(CGEvent::new(None).as_deref());
    let s = SCALE.load(Relaxed) as f64 / 100.0;
    Some((((p.x - x) * s) as i32, ((p.y - y) * s) as i32))
}

pub fn plain_frame(_title: &str) {}

pub fn focus_game() {
    return_focus_to_game();
}

pub fn return_focus_to_game() {
    let pid = GAME_PID.load(Relaxed);
    if pid == 0 {
        return;
    }
    objc2::rc::autoreleasepool(|_| {
        if let Some(a) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            #[allow(deprecated)]
            a.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        }
    });
}

/// Click-through follows the cursor on macOS instead (see `App::logic`).
pub fn set_region(_rects: &[egui::Rect], _ppp: f32) {}

pub fn mouse_down() -> bool {
    let s = CGEventSourceStateID::CombinedSessionState;
    CGEventSource::button_state(s, CGMouseButton::Left) || CGEventSource::button_state(s, CGMouseButton::Right)
}

/// Changes on every clipboard write, by any program.
pub fn clipboard_seq() -> u32 {
    // Called from the copy thread, which has no autorelease pool of its own.
    objc2::rc::autoreleasepool(|_| NSPasteboard::generalPasteboard().changeCount() as u32)
}

const KEY_C: u16 = 8;
const KEY_V: u16 = 9;
const KEY_RETURN: u16 = 36;

/// One key press with exactly `flags` held; modifiers the user holds for the hotkey don't leak in.
fn tap(key: u16, flags: CGEventFlags) {
    for down in [true, false] {
        if let Some(e) = CGEvent::new_keyboard_event(None, key, down) {
            CGEvent::set_flags(Some(&e), flags);
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
        }
    }
    std::thread::sleep(Duration::from_millis(30));
}

/// One Cmd+C (or Cmd+Option+C for the advanced text).
pub fn send_copy(alt: bool) {
    let mut f = CGEventFlags::MaskCommand;
    if alt {
        f |= CGEventFlags::MaskAlternate;
    }
    tap(KEY_C, f);
}

/// Return (Cmd+Return for `reply`) to open chat, Cmd+V, then Return when `send`.
pub fn send_chat(reply: bool, send: bool) {
    tap(KEY_RETURN, if reply { CGEventFlags::MaskCommand } else { CGEventFlags::empty() });
    tap(KEY_V, CGEventFlags::MaskCommand);
    if send {
        tap(KEY_RETURN, CGEventFlags::empty());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_game_process() {
        assert!(super::is_poe("Path of Exile 2"));
        assert!(super::is_poe("PathOfExile2"));
        assert!(!super::is_poe("poex2"));
    }

    /// Needs a desktop session: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn reads_window_list() {
        let w = super::find_window(|_| true).expect("some window on screen");
        assert!(w.0 > 0 && w.1[2] > 0.0 && w.1[3] > 0.0, "{w:?}");
        println!("{w:?}");
    }
}

//! Copy-item flow: save clipboard, send Ctrl+C / Ctrl+Alt+C once, poll for item text, restore.
//! Chat commands: save clipboard, paste one line into chat, restore.
use crate::win;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(48);
const LIMIT: Duration = Duration::from_millis(500);

static BUSY: AtomicBool = AtomicBool::new(false);

pub struct Copied {
    pub text: String,
    /// Cursor position in game client pixels at the time of the key press.
    pub cursor: (i32, i32),
    pub advanced: bool,
    /// Pressed with the waystone checker's hotkey.
    pub waystone: bool,
}

fn is_item(text: &str) -> bool {
    text.starts_with("Item Class:")
}

/// Called per hotkey press; does the blocking work on its own thread. Ignored while a copy is running.
pub fn on_hotkey(advanced: bool, waystone: bool, tx: Sender<Copied>, ctx: eframe::egui::Context) {
    if !win::game_foreground() || BUSY.swap(true, SeqCst) {
        return;
    }
    let cursor = win::cursor_in_game().unwrap_or((0, 0));
    std::thread::spawn(move || {
        if let Some(text) = run(advanced) {
            let _ = tx.send(Copied { text, cursor, advanced, waystone });
            ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
        }
        BUSY.store(false, SeqCst);
    });
}

/// One chat command per hotkey press, only while the game is in front.
pub fn on_chat(text: String, send: bool) {
    // GGG's macro rule: one key press may send one chat message. No repeats, timers or chaining.
    if !win::game_foreground() || BUSY.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        chat(&text, send);
        BUSY.store(false, SeqCst);
    });
}

fn chat(text: &str, send: bool) {
    let (reply, body) = match text.strip_prefix("@last ") {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let Ok(mut cb) = arboard::Clipboard::new() else { return };
    let before = cb.get_text().ok();
    if cb.set_text(body).is_err() {
        return;
    }
    win::send_chat(reply, send);
    // The game reads the clipboard when it handles Ctrl+V; give it time before restoring.
    std::thread::sleep(Duration::from_millis(300));
    let _ = match before {
        Some(t) => cb.set_text(t),
        None => cb.clear(),
    };
}

fn run(advanced: bool) -> Option<String> {
    let mut cb = arboard::Clipboard::new().ok()?;
    // Previous text; item text left over from an earlier copy counts as empty (as EE2 does).
    // Non-text clipboard content (images, files) is not preserved.
    let before = cb.get_text().ok().filter(|t| !is_item(t));
    let _ = cb.clear();
    // Only text the game writes after this press counts. With nothing under the cursor the game
    // writes nothing, and an item left on the clipboard (if clearing failed) must not show again.
    // Hovering the same item again is a new write, so it is checked again.
    let seq = win::clipboard_seq();

    win::send_copy(advanced);

    let start = Instant::now();
    let mut found = None;
    while start.elapsed() < LIMIT {
        std::thread::sleep(POLL);
        if (cfg!(not(windows)) || win::clipboard_seq() != seq)
            && let Ok(t) = cb.get_text()
            && is_item(&t)
        {
            found = Some(t);
            break;
        }
    }
    match before {
        Some(t) => {
            let _ = cb.set_text(t);
        }
        None => {
            let _ = cb.clear();
        }
    }
    found
}

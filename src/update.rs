//! Update checks against GitHub Releases and, on Windows, replacing the running exe.
use eframe::egui;
use poex2_net::update::Release;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const REPO: &str = match option_env!("POEX2_REPO") {
    Some(r) => r,
    None => "onekill0503/poex2",
};
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// Passed to the new exe: the old process is exiting, wait for it before taking the hotkeys.
pub const UPDATED_ARG: &str = "--updated";

#[derive(Default)]
pub enum Phase {
    #[default]
    Idle,
    Downloading(f32),
    /// The new exe is running; this process must close through the normal quit path.
    #[cfg_attr(not(windows), allow(dead_code))]
    Restarting,
    Failed(String),
}

#[derive(Default)]
pub struct Updater {
    pub release: Option<Release>,
    pub phase: Phase,
    /// Outcome of the last check, for Settings.
    pub note: String,
    /// Found by "Check now": shown even if this version was dismissed before.
    pub forced: bool,
    pub enabled: bool,
    wake: Option<Sender<()>>,
}

pub type Shared = Arc<Mutex<Updater>>;

pub fn lock(s: &Shared) -> MutexGuard<'_, Updater> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Checks at start and every 6 hours while enabled, and whenever `check_now` asks.
pub fn start(shared: &Shared, ctx: egui::Context, ua: String) {
    let (tx, rx) = channel();
    lock(shared).wake = Some(tx);
    let shared = shared.clone();
    std::thread::spawn(move || {
        let mut forced = false;
        loop {
            if forced || lock(&shared).enabled {
                let r = poex2_net::update::latest(REPO, &ua, env!("CARGO_PKG_VERSION"));
                let mut u = lock(&shared);
                match r {
                    Ok(Some(rel)) => {
                        u.note = format!("Version {} is available.", rel.version);
                        u.forced |= forced;
                        if u.release.as_ref() != Some(&rel) {
                            u.release = Some(rel);
                        }
                    }
                    Ok(None) => u.note = "You have the latest version.".into(),
                    Err(e) => u.note = format!("Update check failed: {e}"),
                }
                drop(u);
                ctx.request_repaint_of(crate::main_viewport());
            }
            forced = match rx.recv_timeout(EVERY) {
                Ok(()) => true,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => false,
                Err(_) => return,
            };
        }
    });
}

pub fn check_now(shared: &Shared) {
    let mut u = lock(shared);
    u.note = match &u.wake {
        Some(w) if w.send(()).is_ok() => "Checking\u{2026}".into(),
        _ => "Update checks are off in mock mode.".into(),
    };
}

/// Downloads, verifies and swaps in the new exe, then starts it and exits. On any error the
/// current exe stays and the banner shows why.
#[cfg(windows)]
pub fn apply(shared: &Shared, ctx: egui::Context, ua: String) {
    let Some(rel) = lock(shared).release.clone() else { return };
    lock(shared).phase = Phase::Downloading(0.0);
    let shared = shared.clone();
    std::thread::spawn(move || {
        let repaint = || ctx.request_repaint_of(crate::main_viewport());
        let r = poex2_net::update::fetch_exe(&rel, &ua, |p| {
            lock(&shared).phase = Phase::Downloading(p);
            repaint();
        })
        .and_then(|bytes| replace(&bytes));
        match r {
            Ok(()) => {
                lock(&shared).phase = Phase::Restarting;
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                // exit() from this thread can hang on Windows while the UI thread still owns the
                // window, GL context and tray, so the UI closes itself; this is only a fallback.
                std::thread::sleep(Duration::from_secs(10));
                hard_exit();
            }
            Err(e) => lock(&shared).phase = Phase::Failed(e),
        }
        repaint();
    });
}

#[cfg(windows)]
fn hard_exit() -> ! {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::abort()
}

fn sibling(exe: &std::path::Path, ext: &str) -> std::path::PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(ext);
    s.into()
}

/// `<exe>.new` → exe, the running exe → `<exe>.old` (Windows allows renaming a running exe),
/// then starts the new one. Every failure puts the renames back.
#[cfg(windows)]
fn replace(bytes: &[u8]) -> Result<(), String> {
    use std::fs;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (new, old) = (sibling(&exe, ".new"), sibling(&exe, ".old"));
    fs::write(&new, bytes).map_err(|e| format!("cannot write {}: {e}", new.display()))?;
    let _ = fs::remove_file(&old);
    if let Err(e) = fs::rename(&exe, &old) {
        let _ = fs::remove_file(&new);
        return Err(format!("cannot move the running exe aside: {e}"));
    }
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        let _ = fs::remove_file(&new);
        return Err(format!("cannot put the new exe in place: {e}"));
    }
    if let Err(e) = std::process::Command::new(&exe).arg(UPDATED_ARG).spawn() {
        let _ = fs::rename(&exe, &new);
        let _ = fs::rename(&old, &exe);
        let _ = fs::remove_file(&new);
        return Err(format!("cannot start the new version: {e}"));
    }
    Ok(())
}

/// Deletes `<exe>.old` left by an update. After an update it waits (up to 3 s) for the old
/// process to exit, so its global hotkeys are free when this one registers them.
pub fn clean_up(updated: bool) {
    let Some(old) = std::env::current_exe().ok().map(|e| sibling(&e, ".old")) else { return };
    for _ in 0..if updated { 15 } else { 1 } {
        if !old.exists() || std::fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

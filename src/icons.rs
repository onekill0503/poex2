//! Art for priced items without an embedded icon (new-league items, uniques): one background
//! thread downloads the snapshot's icon URLs into the per-user cache; textures are made lazily by
//! `theme::icon_tex`.
use poex2_types::PriceSnapshot;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

const MAX_FILES: usize = 4000;
const PAUSE: Duration = Duration::from_millis(150);
const RETRY_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    /// Wanted icons that failed twice this session; not tried again until restart.
    pub failed: usize,
    /// Set once the queue is empty.
    pub finished: Option<Instant>,
}

#[derive(Default)]
struct State {
    progress: Progress,
    /// Item name to its cached file.
    files: HashMap<String, PathBuf>,
}

type Want = Vec<(String, String)>;

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
static TX: OnceLock<Sender<Want>> = OnceLock::new();
static LAST: Mutex<Weak<PriceSnapshot>> = Mutex::new(Weak::new());
/// Art wanted besides the snapshot's (unique art for Ritual), as (name, URL).
static EXTRA: Mutex<Want> = Mutex::new(Vec::new());

/// Item data art by name, used when the snapshot's icon is missing or not a PNG on the CDN.
static FALLBACK: OnceLock<HashMap<String, String>> = OnceLock::new();

pub fn init_fallback(data: &poex2_parser::Data) {
    use poex2_parser::Ns;
    FALLBACK.get_or_init(|| {
        let mut m = HashMap::new();
        for ns in [Ns::Gem, Ns::Item, Ns::Unique] {
            for i in data.all(ns) {
                if let Some(u) = i.icon.as_deref().filter(|u| icon_ok(u)) {
                    m.entry(i.name.to_string()).or_insert_with(|| u.to_string());
                }
            }
        }
        m
    });
}

/// GGG's PNG art, or poe.ninja's WebP art for items GGG does not list yet.
fn icon_ok(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    poex2_types::icon_url_ok(u)
        && ((l.starts_with("https://web.poecdn.com/") && l.ends_with(".png")) || (l.starts_with("https://assets.poe.ninja/") && l.ends_with(".webp")))
}

/// The entry's own GGG art, else the item data's, else poe.ninja's.
fn pick(icon: Option<&str>, fallback: Option<&String>) -> Option<String> {
    let icon = icon.filter(|u| icon_ok(u));
    icon.filter(|u| u.starts_with("https://web.poecdn.com/")).or(fallback.map(String::as_str)).or(icon).map(str::to_string)
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn dir() -> Option<PathBuf> {
    crate::config::cache_dir().map(|d| d.join("icons"))
}

/// FNV-1a of the URL: stable across builds, and new art gets a new file.
pub fn file_name(url: &str) -> String {
    let h = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}.png")
}

pub fn cached(name: &str) -> Option<PathBuf> {
    state().files.get(name).cloned()
}

pub fn progress() -> Progress {
    state().progress
}

pub fn set_progress(p: Progress) {
    state().progress = p;
}

/// Also caches `more`; the first call wins. Picked up by the next `sync`.
pub fn add(more: Want) {
    let mut extra = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
    if extra.is_empty() && !more.is_empty() {
        *extra = more;
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Weak::new();
    }
}

/// Starts the download thread; `repaint` runs whenever an icon lands or the progress changes.
pub fn start(ua: String, repaint: impl Fn() + Send + 'static) {
    let Some(dir) = dir() else { return };
    let (tx, rx) = channel();
    if TX.set(tx).is_ok() {
        let _ = std::thread::Builder::new().name("icons".into()).spawn(move || run(&rx, &dir, &ua, &repaint));
    }
}

/// Points the cache at `snap`'s art. Cheap while the snapshot is unchanged, so call it every frame.
/// Without a download thread (mock) only files already cached are used.
pub fn sync(snap: &Arc<PriceSnapshot>) {
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if std::ptr::eq(last.as_ptr(), Arc::as_ptr(snap)) {
            return;
        }
        *last = Arc::downgrade(snap);
    }
    let mut seen = HashSet::new();
    let want: Want = snap
        .entries
        .iter()
        .filter_map(|e| Some((e.name.clone(), pick(e.icon.as_deref(), FALLBACK.get().and_then(|m| m.get(&e.name)))?)))
        .chain(EXTRA.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned())
        .filter(|(n, u)| poex2_types::icon_url_ok(u) && !crate::theme::embedded(n) && seen.insert(n.clone()))
        .collect();
    match TX.get() {
        Some(tx) => drop(tx.send(want)),
        None => {
            if let Some(d) = dir() {
                state().files = plan(&d, want, &HashSet::new()).0;
            }
        }
    }
}

/// Cached files for `want`, what is left to download, and how many were skipped as failed.
fn plan(dir: &Path, want: Want, failed: &HashSet<String>) -> (HashMap<String, PathBuf>, Want, usize) {
    let (mut files, mut todo, mut skipped) = (HashMap::new(), Vec::new(), 0);
    for (name, url) in want {
        let path = dir.join(file_name(&url));
        if path.is_file() {
            files.insert(name, path);
        } else if failed.contains(&url) {
            skipped += 1;
        } else {
            todo.push((name, url));
        }
    }
    (files, todo, skipped)
}

/// When `adding` more would pass `MAX_FILES`, deletes cached files outside `keep`. Returns the
/// number of files left.
fn prune(dir: &Path, keep: &HashSet<PathBuf>, adding: usize) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let files: Vec<PathBuf> = rd.filter_map(|e| Some(e.ok()?.path())).collect();
    if files.len() + adding <= MAX_FILES {
        return files.len();
    }
    files.iter().filter(|f| keep.contains(*f) || std::fs::remove_file(f).is_err()).count()
}

fn run(rx: &Receiver<Want>, dir: &Path, ua: &str, repaint: &dyn Fn()) {
    let mut failed = HashSet::new();
    let mut next = None;
    'jobs: loop {
        let Some(want) = next.take().or_else(|| rx.recv().ok()) else { return };
        let (files, mut todo, skipped) = plan(dir, want, &failed);
        let keep: HashSet<PathBuf> = files.values().cloned().collect();
        todo.truncate(MAX_FILES.saturating_sub(prune(dir, &keep, todo.len())));
        {
            let mut s = state();
            s.files = files;
            s.progress = match (todo.len(), skipped) {
                (0, 0) => Progress::default(),
                (0, f) => Progress { failed: f, finished: Some(Instant::now()), ..Default::default() },
                (n, f) => Progress { done: 0, total: n, failed: f, finished: None },
            };
        }
        repaint();
        let mut queue: VecDeque<(String, String, Option<Instant>)> = todo.into_iter().map(|(n, u)| (n, u, None)).collect();
        if queue.is_empty() {
            continue;
        }
        while let Some((name, url, retry_at)) = queue.pop_front() {
            let wait = retry_at.map_or(PAUSE, |t| t.saturating_duration_since(Instant::now()).max(PAUSE));
            match rx.recv_timeout(wait) {
                Ok(w) => {
                    next = Some(w);
                    continue 'jobs;
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let path = dir.join(file_name(&url));
            match fetch(&url, &path, ua) {
                Ok(()) => {
                    let mut s = state();
                    s.files.insert(name, path);
                    s.progress.done += 1;
                }
                Err(_) if retry_at.is_none() => queue.push_back((name, url, Some(Instant::now() + RETRY_AFTER))),
                Err(e) => {
                    eprintln!("poex2: icon for {name}: {e}");
                    failed.insert(url);
                    state().progress.failed += 1;
                }
            }
            repaint();
        }
        state().progress.finished = Some(Instant::now());
        repaint();
    }
}

/// Icons are cached as PNG, the one format the rest of the app reads.
fn webp_to_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (w, h) = d.dimensions();
    if w > 2048 || h > 2048 {
        return Err("icon too large".into());
    }
    let mut buf = vec![0; d.output_buffer_size().ok_or("bad WebP")?];
    d.read_image(&mut buf).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(if d.has_alpha() { png::ColorType::Rgba } else { png::ColorType::Rgb });
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut wr| wr.write_image_data(&buf)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Downloads, checks it decodes as a PNG, then writes via a temp file so a partial file is never
/// taken for an icon.
fn fetch(url: &str, path: &Path, ua: &str) -> Result<(), String> {
    let mut bytes = poex2_net::fetch_icon(url, ua)?;
    if bytes.starts_with(b"RIFF") {
        bytes = webp_to_png(&bytes)?;
    }
    crate::theme::decode_png(&bytes).ok_or("not a PNG")?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webp_becomes_png() {
        let rgba: Vec<u8> = (0..16).map(|i| i * 16).collect();
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp).encode(&rgba, 2, 2, image_webp::ColorType::Rgba8).unwrap();
        let png = super::webp_to_png(&webp).unwrap();
        assert_eq!(crate::theme::decode_png(&png).unwrap(), ([2, 2], rgba));
        if let Ok(p) = std::env::var("POEX2_WEBP") {
            let png = super::webp_to_png(&std::fs::read(p).unwrap()).unwrap();
            assert!(crate::theme::decode_png(&png).is_some());
        }
    }

    #[test]
    fn picks_fallback_icon() {
        let own = "https://web.poecdn.com/gen/image/a/Own.png";
        let data = "https://web.poecdn.com/gen/image/b/LineageTul.png".to_string();
        assert_eq!(pick(None, Some(&data)), Some(data.clone()));
        assert_eq!(pick(Some(own), Some(&data)).as_deref(), Some(own));
        assert_eq!(pick(Some("https://assets.poe.ninja/poe2/items/x.webp"), Some(&data)), Some(data.clone()));
        assert_eq!(pick(Some("https://web.poecdn.com/x.webp"), Some(&data)), Some(data));
        assert_eq!(pick(None, None), None);
        let ninja = "https://assets.poe.ninja/poe2/items/stackablecurrency/bloodmooncurrencyitem.webp";
        assert_eq!(pick(Some(ninja), None).as_deref(), Some(ninja));
    }

    #[test]
    fn file_names_are_stable() {
        // FNV-1a 64 reference values.
        assert_eq!(file_name(""), "cbf29ce484222325.png");
        assert_eq!(file_name("a"), "af63dc4c8601ec8c.png");
        let url = "https://web.poecdn.com/gen/image/WzI1/33c430b8b4/Redbeak.png";
        assert_eq!(file_name(url), file_name(url));
        assert_ne!(file_name(url), file_name(&url.replace("Redbeak", "Bluetongue")));
    }

    #[test]
    fn plans_and_prunes() {
        let dir = std::env::temp_dir().join(format!("poex2-icons-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = ("https://web.poecdn.com/a.png", "https://web.poecdn.com/b.png", "https://web.poecdn.com/c.png");
        std::fs::write(dir.join(file_name(a)), b"x").unwrap();
        std::fs::write(dir.join("stale.png"), b"x").unwrap();
        let want = vec![("A".to_string(), a.to_string()), ("B".into(), b.into()), ("C".into(), c.into())];
        let (files, todo, skipped) = plan(&dir, want, &HashSet::from([c.to_string()]));
        assert_eq!(files.get("A"), Some(&dir.join(file_name(a))));
        assert_eq!(todo, vec![("B".to_string(), b.to_string())]);
        assert_eq!(skipped, 1);
        let keep: HashSet<PathBuf> = files.values().cloned().collect();
        assert_eq!(prune(&dir, &keep, 1), 2, "under the cap nothing is deleted");
        assert_eq!(prune(&dir, &keep, MAX_FILES), 1, "over the cap only wanted files stay");
        assert!(dir.join(file_name(a)).is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

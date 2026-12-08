//! PoEx2 Price Service client: `GET /v1/prices/{league}` and `/v1/exchange/{league}` with ETag,
//! on EE2's frugal schedule.
use poex2_types::{ExchangeSnapshot, LeagueInfo, PriceSnapshot};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CHECK_EVERY: Duration = Duration::from_secs(4 * 60);
const MAX_AGE_SECS: u64 = 30 * 60;
const RECENT_SECS: u64 = 20 * 60;

/// Whether to download now (unix seconds): always when nothing was fetched this session,
/// else when the data is older than 30 minutes and a price check happened in the last 20.
pub fn should_download(now: u64, checked_at: Option<u64>, touched_at: Option<u64>) -> bool {
    match checked_at {
        None => true,
        Some(c) => now.saturating_sub(c) > MAX_AGE_SECS && touched_at.is_some_and(|t| now.saturating_sub(t) <= RECENT_SECS),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    /// Last download failure; the previous snapshot stays in use and is stale.
    pub error: Option<String>,
    /// When the service last answered (200 or 304), unix seconds.
    pub checked_at: Option<u64>,
    /// When the service last refreshed from upstream (`X-Prices-Checked-At`), unix seconds.
    pub upstream_checked_at: Option<u64>,
    /// League the service is still preparing prices for (503 + Retry-After); not an error.
    pub warming: Option<String>,
}

enum Msg {
    Touch,
    League(String),
}

/// A per-league document the service serves at `/v1/{PATH}/{league}`.
pub trait Snapshot: Serialize + DeserializeOwned + Send + Sync + 'static {
    const PATH: &'static str;
    fn league(&self) -> &str;
}

impl Snapshot for PriceSnapshot {
    const PATH: &'static str = "prices";
    fn league(&self) -> &str {
        &self.league
    }
}

impl Snapshot for ExchangeSnapshot {
    const PATH: &'static str = "exchange";
    fn league(&self) -> &str {
        &self.league
    }
}

struct Shared<T> {
    snapshot: RwLock<Option<Arc<T>>>,
    status: Mutex<Status>,
    /// Last price check, unix seconds; 0 = none.
    touched: AtomicU64,
}

/// Handle to a background download thread. Cheap to clone; the UI polls `snapshot()`.
pub struct Feed<T> {
    shared: Arc<Shared<T>>,
    tx: Sender<Msg>,
}

pub type Prices = Feed<PriceSnapshot>;
pub type Exchange = Feed<ExchangeSnapshot>;

impl<T> Clone for Feed<T> {
    fn clone(&self) -> Self {
        Self { shared: self.shared.clone(), tx: self.tx.clone() }
    }
}

/// Only a snapshot of the configured league may replace the saved file.
fn persist(snapshot_league: &str, configured: &str) -> bool {
    snapshot_league == configured
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn load<T: Snapshot>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn save<T: Snapshot>(path: &Path, snap: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(snap)?)?;
    std::fs::rename(tmp, path)
}

impl<T: Snapshot> Feed<T> {
    /// Starts the download thread. `file` keeps the last snapshot across restarts; `on_update`
    /// runs on the thread after every download attempt (e.g. to request a repaint).
    pub fn start(base_url: String, league: String, user_agent: String, file: Option<PathBuf>, on_update: impl Fn() + Send + 'static) -> Self {
        let disk = file.as_deref().and_then(load);
        let shared = Arc::new(Shared {
            snapshot: RwLock::new(disk.map(Arc::new)),
            status: Mutex::new(Status::default()),
            touched: AtomicU64::new(0),
        });
        let (tx, rx) = channel();
        let s = shared.clone();
        std::thread::Builder::new()
            .name(format!("poex2-{}", T::PATH))
            .spawn(move || run(&s, &rx, &base_url, league, &user_agent, file.as_deref(), on_update))
            .expect("spawn price thread");
        Self { shared, tx }
    }

    pub fn snapshot(&self) -> Option<Arc<T>> {
        self.shared.snapshot.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Call on every price check: keeps the data fresh while the overlay is in use.
    pub fn touch(&self) {
        self.shared.touched.store(now(), Relaxed);
        let _ = self.tx.send(Msg::Touch);
    }

    /// Switches league; the next download happens right away. The previous league's snapshot
    /// stays available (`snapshot().league` differs from the configured league) until it arrives.
    pub fn set_league(&self, league: String) {
        let _ = self.tx.send(Msg::League(league));
    }
}

fn run<T: Snapshot>(s: &Shared<T>, rx: &Receiver<Msg>, base: &str, mut league: String, ua: &str, file: Option<&Path>, on_update: impl Fn()) {
    let agent = crate::agent(ua);
    let mut etag: Option<String> = None;
    let mut checked_at = None;
    loop {
        let t = now();
        let touched = Some(s.touched.load(Relaxed)).filter(|t| *t > 0);
        let mut wait = CHECK_EVERY;
        if !league.is_empty() && should_download(t, checked_at, touched) {
            let result = download::<T>(&agent, base, &league, etag.as_deref());
            let mut st = s.status.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(Download::Warming(secs)) => {
                    wait = Duration::from_secs(secs.clamp(5, 300));
                    *st = Status { error: None, warming: Some(league.clone()), ..st.clone() };
                }
                Ok(fresh) => {
                    let upstream = match &fresh {
                        Download::Fresh(.., u) | Download::NotModified(u) => *u,
                        Download::Warming(_) => None,
                    };
                    if let Download::Fresh(snap, tag, _) = fresh {
                        if let Some(f) = file
                            && persist(snap.league(), &league)
                            && let Err(e) = save(f, &snap)
                        {
                            eprintln!("poex2: cannot save {}: {e}", f.display());
                        }
                        *s.snapshot.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(snap));
                        etag = tag;
                    }
                    checked_at = Some(t);
                    *st = Status { error: None, checked_at, upstream_checked_at: upstream, warming: None };
                }
                Err(e) => {
                    st.error = Some(e);
                    st.warming = None;
                }
            }
            drop(st);
            on_update();
        }
        // Sleep until the next check or a message; handle everything queued meanwhile.
        let mut msg = match rx.recv_timeout(wait) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        while let Some(m) = msg {
            if let Msg::League(l) = m
                && l != league
            {
                league = l;
                etag = None;
                checked_at = None;
                // The old snapshot stays visible (marked by its league) until the new one arrives.
            }
            msg = rx.try_recv().ok();
        }
    }
}

enum Download<T> {
    Fresh(T, Option<String>, Option<u64>),
    NotModified(Option<u64>),
    /// The service is preparing the league; retry after this many seconds.
    Warming(u64),
}

pub fn fetch_leagues(base_url: &str, user_agent: &str) -> Result<Vec<LeagueInfo>, String> {
    let url = format!("{}/v1/leagues", base_url.trim_end_matches('/'));
    let mut resp = crate::agent(user_agent).get(&url).call().map_err(|e| format!("cannot reach the price service: {e}"))?;
    let code = resp.status().as_u16();
    if code != 200 {
        return Err(format!("price service returned HTTP {code}"));
    }
    let body = resp.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(|e| format!("price service: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| format!("price service sent bad data: {e}"))
}

fn download<T: Snapshot>(agent: &ureq::Agent, base: &str, league: &str, etag: Option<&str>) -> Result<Download<T>, String> {
    let url = format!("{}/v1/{}/{}", base.trim_end_matches('/'), T::PATH, crate::encode(league));
    let mut req = agent.get(&url);
    if let Some(t) = etag {
        req = req.header("If-None-Match", t);
    }
    let mut resp = req.call().map_err(|e| format!("cannot reach the price service: {e}"))?;
    let upstream = resp.headers().get("x-prices-checked-at").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
    match resp.status().as_u16() {
        304 => Ok(Download::NotModified(upstream)),
        200 => {
            let tag = resp.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
            let body = resp.body_mut().with_config().limit(64 << 20).read_to_vec().map_err(|e| format!("price service: {e}"))?;
            let snap = serde_json::from_slice(&body).map_err(|e| format!("price service sent bad data: {e}"))?;
            Ok(Download::Fresh(snap, tag, upstream))
        }
        503 => {
            let secs = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
            Ok(Download::Warming(secs.unwrap_or(30)))
        }
        404 => Err(format!("the price service has no {} for {league}", T::PATH)),
        c => Err(format!("price service returned HTTP {c}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_only_configured_league() {
        assert!(persist("Fate", "Fate"));
        assert!(!persist("Standard", "Fate"));
    }

    #[test]
    fn schedule() {
        let m = 60;
        let now = 100_000;
        assert!(should_download(now, None, None), "first run");
        assert!(!should_download(now, Some(now - 10 * m), Some(now)), "fresh data");
        assert!(should_download(now, Some(now - 31 * m), Some(now - 5 * m)), "old data, recent check");
        assert!(!should_download(now, Some(now - 31 * m), Some(now - 21 * m)), "old data, no recent check");
        assert!(!should_download(now, Some(now - 31 * m), None), "old data, never checked");
    }

    #[test]
    fn snapshot_round_trip() {
        let snap = PriceSnapshot {
            league: "Dawn".into(),
            source: "poe.ninja".into(),
            fetched_at: 1_700_000_000,
            divine_in_exalted: Some(380.0),
            entries: vec![poex2_types::PriceEntry {
                kind: poex2_types::Kind::Currency,
                category: "Currency".into(),
                id: "divine".into(),
                name: "Divine Orb".into(),
                base_type: None,
                value_divine: 1.0,
                value_exalted: Some(380.0),
                volume: Some(12.0),
                listings: None,
                sparkline: vec![Some(1.0), None],
                icon: None,
                implicits: vec![],
                mods: vec!["Adds 1 to 2 Physical Damage".into()],
                flavour: Some("a\nb".into()),
                fallback: false,
            }],
        };
        let path = std::env::temp_dir().join(format!("poex2-net-test-{}", std::process::id())).join("prices.json");
        save(&path, &snap).unwrap();
        assert_eq!(load::<PriceSnapshot>(&path), Some(snap));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}

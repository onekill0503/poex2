//! Trade API rate limiting, adapted from the server's `X-Rate-Limit-*` headers after every
//! response. Same model as EE2: a sliding window of request times per rule.
use std::time::{Duration, Instant};

/// Added to every server window to absorb clock and latency drift (EE2 uses 2 s by default).
const MARGIN: Duration = Duration::from_secs(2);
/// A wait this long or longer is refused instead of queued.
pub const MAX_WAIT: Duration = Duration::from_millis(1500);

#[derive(Debug)]
struct Rule {
    max: usize,
    window: Duration,
    /// Request times, oldest first.
    hits: Vec<Instant>,
}

/// The limits of one endpoint (search or fetch).
#[derive(Debug)]
pub struct Policy {
    rules: Vec<Rule>,
    blocked_until: Option<Instant>,
}

impl Default for Policy {
    /// Conservative until the server says otherwise: 1 request per 5 seconds.
    fn default() -> Self {
        Self { rules: vec![Rule { max: 1, window: Duration::from_secs(5), hits: Vec::new() }], blocked_until: None }
    }
}

impl Policy {
    /// How long from `now` until one more request fits every rule.
    pub fn wait(&mut self, now: Instant) -> Duration {
        let mut w = self.blocked_until.map_or(Duration::ZERO, |b| b.saturating_duration_since(now));
        for r in &mut self.rules {
            r.hits.retain(|h| *h + r.window > now);
            if r.hits.len() >= r.max {
                let oldest = r.hits[r.hits.len() - r.max];
                w = w.max((oldest + r.window).saturating_duration_since(now));
            }
        }
        w
    }

    pub fn record(&mut self, at: Instant) {
        for r in &mut self.rules {
            r.hits.push(at);
        }
    }

    /// Blocks every request until `until` (HTTP 429 `Retry-After`).
    pub fn block(&mut self, until: Instant) {
        self.blocked_until = Some(self.blocked_until.map_or(until, |b| b.max(until)));
    }

    /// Adopts the server's rules from `X-Rate-Limit-Rules`, `X-Rate-Limit-{rule}` and
    /// `X-Rate-Limit-{rule}-State`. `get` looks a header up by lower-case name.
    pub fn update(&mut self, get: impl Fn(&str) -> Option<String>, now: Instant) {
        let Some(names) = get("x-rate-limit-rules") else { return };
        let mut rules = Vec::new();
        for name in names.split(',').map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
            let (Some(limits), Some(states)) = (get(&format!("x-rate-limit-{name}")), get(&format!("x-rate-limit-{name}-state")))
            else {
                continue;
            };
            for (limit, state) in limits.split(',').zip(states.split(',')) {
                let num = |s: &str, i: usize| s.trim().split(':').nth(i).and_then(|v| v.trim().parse::<u64>().ok());
                // limit = max:period:restriction, state = hits:period:restricted-for
                let (Some(max), Some(period)) = (num(limit, 0), num(limit, 1)) else { continue };
                let window = Duration::from_secs(period) + MARGIN;
                let max = max.max(1) as usize;
                let mut hits = self
                    .rules
                    .iter()
                    .find(|r| r.max == max && r.window == window)
                    .map(|r| r.hits.clone())
                    .unwrap_or_default();
                hits.retain(|h| *h + window > now);
                // The server counted requests we did not see (another client, a restart):
                // count them as made just now.
                let server = num(state, 0).unwrap_or(0) as usize;
                while hits.len() < server {
                    hits.push(now);
                }
                if let Some(secs) = num(state, 2).filter(|s| *s > 0) {
                    self.block(now + Duration::from_secs(secs));
                }
                rules.push(Rule { max, window, hits });
            }
        }
        if !rules.is_empty() {
            self.rules = rules;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(list: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let owned: Vec<(String, String)> = list.iter().map(|(k, v)| (k.to_lowercase(), v.to_string())).collect();
        move |k| owned.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn starts_at_one_per_five_seconds() {
        let t = Instant::now();
        let mut p = Policy::default();
        assert_eq!(p.wait(t), Duration::ZERO);
        p.record(t);
        assert_eq!(p.wait(t + Duration::from_secs(1)), Duration::from_secs(4));
        assert!(p.wait(t + Duration::from_secs(1)) >= MAX_WAIT);
        assert_eq!(p.wait(t + Duration::from_secs(5)), Duration::ZERO);
    }

    #[test]
    fn adopts_server_rules_and_state() {
        let t = Instant::now();
        let mut p = Policy::default();
        p.record(t);
        let h = headers(&[
            ("X-Rate-Limit-Policy", "trade-search-request-limit"),
            ("X-Rate-Limit-Rules", "Ip,Account"),
            ("X-Rate-Limit-Ip", "8:10:60,15:60:120"),
            ("X-Rate-Limit-Ip-State", "1:10:0,1:60:0"),
            ("X-Rate-Limit-Account", "3:5:60"),
            ("X-Rate-Limit-Account-State", "3:5:0"),
        ]);
        p.update(h, t);
        assert_eq!(p.rules.len(), 3);
        assert_eq!(p.rules[0].window, Duration::from_secs(12));
        // Account rule is full (3 of 3): the next request waits 5 s + margin.
        assert_eq!(p.wait(t), Duration::from_secs(7));
        // Once it clears, the Ip rules (1 of 8, 1 of 15) allow more.
        assert_eq!(p.wait(t + Duration::from_secs(7)), Duration::ZERO);
    }

    #[test]
    fn allows_while_under_the_limit() {
        let t = Instant::now();
        let mut p = Policy::default();
        p.update(headers(&[("X-Rate-Limit-Rules", "Ip"), ("X-Rate-Limit-Ip", "5:10:60"), ("X-Rate-Limit-Ip-State", "0:10:0")]), t);
        for i in 0..5 {
            assert_eq!(p.wait(t), Duration::ZERO, "request {i}");
            p.record(t);
        }
        assert_eq!(p.wait(t), Duration::from_secs(12));
    }

    #[test]
    fn restriction_and_retry_after_block() {
        let t = Instant::now();
        let mut p = Policy::default();
        p.update(headers(&[("X-Rate-Limit-Rules", "Ip"), ("X-Rate-Limit-Ip", "5:10:60"), ("X-Rate-Limit-Ip-State", "6:10:60")]), t);
        assert_eq!(p.wait(t), Duration::from_secs(60));
        let mut q = Policy::default();
        q.block(t + Duration::from_secs(30));
        assert_eq!(q.wait(t + Duration::from_secs(10)), Duration::from_secs(20));
        assert_eq!(q.wait(t + Duration::from_secs(30)), Duration::ZERO);
    }

    #[test]
    fn ignores_missing_or_bad_headers() {
        let t = Instant::now();
        let mut p = Policy::default();
        p.update(headers(&[]), t);
        p.update(headers(&[("X-Rate-Limit-Rules", "Ip"), ("X-Rate-Limit-Ip", "x:y:z"), ("X-Rate-Limit-Ip-State", "0:10:0")]), t);
        assert_eq!(p.rules.len(), 1);
        assert_eq!(p.rules[0].window, Duration::from_secs(5));
    }
}

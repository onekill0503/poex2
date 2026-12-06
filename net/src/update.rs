//! GitHub Releases: is there a newer PoEx2, and downloading its exe with a checksum check.
use std::io::Read;
use std::time::Duration;

pub const EXE: &str = "poex2.exe";
const SUM: &str = "poex2.exe.sha256";
const MAX_EXE: u64 = 64 << 20;
/// Release asset downloads redirect from github.com to one of the others.
const HOSTS: [&str; 3] = ["https://github.com/", "https://objects.githubusercontent.com/", "https://release-assets.githubusercontent.com/"];

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the leading "v".
    pub version: String,
    /// The release page.
    pub page: String,
    pub exe: Option<String>,
    pub sum: Option<String>,
}

/// The latest published release of `repo` (`owner/name`) if it is newer than `current`.
pub fn latest(repo: &str, ua: &str, current: &str) -> Result<Option<Release>, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let mut resp = crate::agent(ua).get(&url).header("Accept", "application/vnd.github+json").call().map_err(|e| format!("cannot reach GitHub: {e}"))?;
    match resp.status().as_u16() {
        // No release published yet.
        404 => return Ok(None),
        200 => {}
        c => return Err(format!("GitHub returned HTTP {c}")),
    }
    let body = resp.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(|e| format!("GitHub: {e}"))?;
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("GitHub sent bad data: {e}"))?;
    Ok(release(&v, current))
}

fn release(v: &serde_json::Value, current: &str) -> Option<Release> {
    if v["draft"].as_bool() != Some(false) || v["prerelease"].as_bool() != Some(false) {
        return None;
    }
    let version = v["tag_name"].as_str()?.trim_start_matches('v');
    let page = v["html_url"].as_str().filter(|u| u.starts_with(HOSTS[0]))?;
    if !newer(version, current) {
        return None;
    }
    let asset = |name: &str| v["assets"].as_array()?.iter().find(|a| a["name"] == name)?["browser_download_url"].as_str().map(String::from);
    Some(Release { version: version.into(), page: page.into(), exe: asset(EXE), sum: asset(SUM) })
}

/// `tag` (with or without "v") is a release, not a prerelease, above `current`.
pub fn newer(tag: &str, current: &str) -> bool {
    match (semver::Version::parse(tag.trim_start_matches('v')), semver::Version::parse(current)) {
        (Ok(t), Ok(c)) => t.pre.is_empty() && t > c,
        _ => false,
    }
}

pub fn allowed(url: &str) -> bool {
    HOSTS.iter().any(|h| url.starts_with(h))
}

/// The hash from a `poex2.exe.sha256` file: `<hex>  poex2.exe` or bare hex, lowercased.
pub fn parse_sum(text: &str) -> Option<String> {
    let mut it = text.trim_start_matches('\u{feff}').split_whitespace();
    let hex = it.next()?;
    let name_ok = it.next().is_none_or(|n| n.trim_start_matches('*') == EXE);
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) && name_ok && it.next().is_none()).then(|| hex.to_ascii_lowercase())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the release's exe; fails unless its SHA-256 matches the published checksum.
/// `progress` gets 0..=1 while the exe downloads.
pub fn fetch_exe(rel: &Release, ua: &str, progress: impl FnMut(f32)) -> Result<Vec<u8>, String> {
    let exe = rel.exe.as_deref().ok_or("the release has no poex2.exe")?;
    let sum = rel.sum.as_deref().ok_or("the release has no checksum (poex2.exe.sha256)")?;
    let sum = download(sum, ua, 4096, |_| {})?;
    let want = parse_sum(&String::from_utf8_lossy(&sum)).ok_or("the release checksum is not valid")?;
    let bytes = download(exe, ua, MAX_EXE, progress)?;
    if sha256_hex(&bytes) != want {
        return Err("the download does not match the release checksum".into());
    }
    Ok(bytes)
}

/// GET with redirects followed by hand, so every hop is checked against `HOSTS`.
fn download(url: &str, ua: &str, limit: u64, mut progress: impl FnMut(f32)) -> Result<Vec<u8>, String> {
    let agent = crate::agent(ua);
    let mut url = url.to_string();
    for _ in 0..5 {
        if !allowed(&url) {
            return Err(format!("refusing to download from {url}"));
        }
        let mut resp = agent
            .get(&url)
            .config()
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .call()
            .map_err(|e| format!("download failed: {e}"))?;
        if resp.status().is_redirection() {
            url = resp.headers().get("location").and_then(|l| l.to_str().ok()).ok_or("download failed: redirect without a target")?.to_string();
            continue;
        }
        if !resp.status().is_success() {
            return Err(format!("download failed: HTTP {}", resp.status().as_u16()));
        }
        let total = resp.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
        if total.is_some_and(|t| t > limit) {
            return Err("download is too large".into());
        }
        let mut reader = resp.body_mut().as_reader().take(limit + 1);
        let (mut out, mut buf) = (Vec::new(), vec![0u8; 64 << 10]);
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("download failed: {e}"))?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            if out.len() as u64 > limit {
                return Err("download is too large".into());
            }
            if let Some(t) = total {
                progress(out.len() as f32 / t.max(1) as f32);
            }
        }
        return Ok(out);
    }
    Err("download failed: too many redirects".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(!newer("v0.1.0", "0.1.0"));
        assert!(!newer("v0.0.9", "0.1.0"));
        assert!(!newer("v0.2.0-beta.1", "0.1.0"));
        assert!(!newer("latest", "0.1.0"));
    }

    #[test]
    fn allows_only_github_hosts() {
        assert!(allowed("https://github.com/poex2/poex2/releases/download/v1.0.0/poex2.exe"));
        assert!(allowed("https://objects.githubusercontent.com/github-production-release-asset/1"));
        assert!(!allowed("http://github.com/poex2/poex2/releases/download/v1.0.0/poex2.exe"));
        assert!(!allowed("https://github.com.evil.example/poex2.exe"));
        assert!(!allowed("https://evil.example/https://github.com/"));
    }

    #[test]
    fn parses_checksums() {
        let h = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        let want = Some(h.to_ascii_lowercase());
        assert_eq!(parse_sum(&format!("{h}  poex2.exe\n")), want);
        assert_eq!(parse_sum(&format!("{h} *poex2.exe")), want);
        assert_eq!(parse_sum(&format!("\u{feff}{h}\r\n")), want);
        assert_eq!(parse_sum(&format!("{h}  other.exe")), None);
        assert_eq!(parse_sum(&h[1..]), None);
        assert_eq!(parse_sum(""), None);
        assert_eq!(sha256_hex(b"abc"), h.to_ascii_lowercase());
    }

    #[test]
    fn reads_release() {
        let v = serde_json::json!({
            "tag_name": "v9.0.0", "draft": false, "prerelease": false,
            "html_url": "https://github.com/poex2/poex2/releases/tag/v9.0.0",
            "assets": [{"name": "poex2.exe", "browser_download_url": "https://github.com/x/poex2.exe"}]
        });
        let r = release(&v, "0.1.0").unwrap();
        assert_eq!((r.version.as_str(), r.exe.is_some(), r.sum), ("9.0.0", true, None));
        assert!(release(&v, "9.0.0").is_none());
        let mut pre = v.clone();
        pre["prerelease"] = true.into();
        assert!(release(&pre, "0.1.0").is_none());
    }
}

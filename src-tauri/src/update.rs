//! Update check. One HTTPS GET when the user clicks the button, or once at launch if they
//! turned that setting on; nothing is downloaded or installed. No Tauri types here so it can be tested.

use serde::Serialize;
use std::cmp::Ordering;
use std::time::Duration;

/// The one place the repository is named.
pub const REPO_URL: &str = "https://github.com/Haraend/snip";
const API_URL: &str = "https://api.github.com/repos/Haraend/snip/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub url: String,
}

/// "v0.10.0-rc.1" -> ([0, 10, 0], true). Numeric parts only; a suffix marks a pre-release.
fn parse_version(v: &str) -> Option<(Vec<u64>, bool)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match v.split_once(['-', '+']) {
        Some((c, _)) => (c, true),
        None => (v, false),
    };
    let nums = core.split('.').map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
    (!nums.is_empty()).then_some((nums, pre))
}

/// Numeric comparison; a pre-release is older than the same plain version.
pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let (mut x, xp) = parse_version(a)?;
    let (mut y, yp) = parse_version(b)?;
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    Some(x.cmp(&y).then(yp.cmp(&xp)))
}

/// `tag_name` and `html_url` from the releases/latest JSON.
pub fn parse_release(body: &str) -> Result<(String, String), String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|_| "GitHub: unexpected response".to_string())?;
    let tag = v.get("tag_name").and_then(|t| t.as_str()).ok_or("GitHub: unexpected response")?;
    let url = v.get("html_url").and_then(|t| t.as_str()).ok_or("GitHub: unexpected response")?;
    if !url.starts_with(REPO_URL) {
        return Err("GitHub: unexpected response".into());
    }
    Ok((tag.to_string(), url.to_string()))
}

pub fn status_of(current: &str, body: &str) -> Result<UpdateStatus, String> {
    let (tag, url) = parse_release(body)?;
    let available = compare_versions(&tag, current).ok_or("GitHub: unexpected version")? == Ordering::Greater;
    Ok(UpdateStatus { current: current.to_string(), latest: tag.trim_start_matches(['v', 'V']).to_string(), available, url })
}

fn error_text(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(403 | 429) => "GitHub: rate limited".into(),
        ureq::Error::StatusCode(404) => "GitHub: no release found".into(),
        ureq::Error::StatusCode(c) => format!("GitHub: HTTP {c}"),
        ureq::Error::Timeout(_) => "Timed out".into(),
        _ => "No connection".into(),
    }
}

/// Blocking; run on a blocking thread.
pub fn check(current: &str) -> Result<UpdateStatus, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let mut resp = agent
        .get(API_URL)
        .header("User-Agent", format!("Snip/{current}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| error_text(&e))?;
    let body = resp.body_mut().read_to_string().map_err(|_| "No connection".to_string())?;
    status_of(current, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{"url":"https://api.github.com/x","tag_name":"v0.4.0","name":"Snip 0.4.0","html_url":"https://github.com/Haraend/snip/releases/tag/v0.4.0","draft":false,"assets":[]}"#;

    #[test]
    fn numeric_comparison() {
        assert_eq!(compare_versions("v0.10.0", "0.9.3"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.3.1", "v0.3.1"), Some(Ordering::Equal));
        assert_eq!(compare_versions("0.3", "0.3.0"), Some(Ordering::Equal));
        assert_eq!(compare_versions("1.0.0", "0.99.99"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.3.1", "0.3.2"), Some(Ordering::Less));
    }

    #[test]
    fn prerelease_is_older_than_plain() {
        assert_eq!(compare_versions("0.4.0-rc.1", "0.4.0"), Some(Ordering::Less));
        assert_eq!(compare_versions("0.4.0", "0.4.0-beta"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.4.0-rc.1", "0.3.9"), Some(Ordering::Greater));
        assert_eq!(compare_versions("0.4.0-a", "0.4.0-b"), Some(Ordering::Equal));
    }

    #[test]
    fn garbage_versions_do_not_compare() {
        assert_eq!(compare_versions("latest", "0.3.1"), None);
        assert_eq!(compare_versions("", "0.3.1"), None);
    }

    #[test]
    fn parses_fixture() {
        let (tag, url) = parse_release(FIXTURE).unwrap();
        assert_eq!(tag, "v0.4.0");
        assert_eq!(url, "https://github.com/Haraend/snip/releases/tag/v0.4.0");
    }

    #[test]
    fn rejects_bad_json_and_foreign_urls() {
        assert!(parse_release("<html>").is_err());
        assert!(parse_release(r#"{"tag_name":"v1.0.0"}"#).is_err());
        assert!(parse_release(r#"{"tag_name":"v1.0.0","html_url":"https://evil.example/x"}"#).is_err());
    }

    #[test]
    fn status_available_and_current() {
        let s = status_of("0.3.1", FIXTURE).unwrap();
        assert!(s.available);
        assert_eq!(s.latest, "0.4.0");
        let s = status_of("0.4.0", FIXTURE).unwrap();
        assert!(!s.available);
        let s = status_of("0.10.0", FIXTURE).unwrap();
        assert!(!s.available);
    }

    #[test]
    #[ignore = "network: one real request"]
    fn real_request() {
        let r = check("0.0.0");
        println!("{r:?}");
        assert!(r.is_ok() || r.is_err());
    }
}

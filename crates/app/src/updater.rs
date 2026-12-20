use serde::Deserialize;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/thedreamty/periscope/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/thedreamty/periscope/releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available { version: String, url: String },
}

#[derive(Debug, Deserialize)]
struct ReleaseResponse {
    tag_name: String,
    html_url: String,
}

/// Check GitHub Releases API for a newer version of Periscope.
pub async fn check_for_updates(current_version: &str) -> Result<UpdateStatus, String> {
    let ua = format!("periscope/{current_version}");
    let fut = Command::new("curl")
        .args([
            "-sSL",
            "-w",
            "\n%{http_code}",
            "-H",
            "Accept: application/vnd.github+json",
            "-A",
            &ua,
            "--max-time",
            "6",
            LATEST_RELEASE_API,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();

    let output = tokio::time::timeout(Duration::from_secs(8), fut)
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| e.to_string())?;

    if !output.status.success() {
        return Err(format!("curl exit {:?}", output.status.code()));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let (body, code) = raw
        .rsplit_once('\n')
        .map(|(b, c)| (b, c.trim()))
        .unwrap_or((raw.as_ref(), ""));

    if code == "404" {
        return Ok(UpdateStatus::UpToDate);
    }
    if code != "200" {
        return Err(format!("HTTP {code}"));
    }

    let release: ReleaseResponse =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON: {e}"))?;

    if is_newer_version(current_version, &release.tag_name) {
        Ok(UpdateStatus::Available {
            version: release.tag_name,
            url: release.html_url,
        })
    } else {
        Ok(UpdateStatus::UpToDate)
    }
}

/// Compare two semver-like strings (`"0.1.0"` vs `"v0.2.0"`).
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    cand > cur
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let stripped = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let base = stripped.split(['-', '+']).next()?;
    let mut parts = base.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "v0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "invalid"));
    }
}

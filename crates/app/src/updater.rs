use serde::Deserialize;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;

use crate::deps;

const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/thedreamty/periscope/releases/latest";
pub const RELEASES_PAGE_URL: &str = "https://github.com/thedreamty/periscope/releases";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available {
        version: String,
        url: String,
        appimage_url: Option<String>,
        sha256_url: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct ReleaseResponse {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

/// Return the writable AppImage file path when running from an AppImage, if self-update is safe.
pub fn detect_appimage_target() -> Option<PathBuf> {
    let raw = std::env::var_os("APPIMAGE")?;
    let path = PathBuf::from(raw);
    if !path.is_file() {
        return None;
    }
    let parent = path.parent()?;
    if !is_dir_writable(parent) {
        return None;
    }
    Some(path)
}

fn is_dir_writable(dir: &Path) -> bool {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let probe = dir.join(format!(".periscope-write-test-{}-{ts}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn current_appimage_suffix() -> String {
    format!("-{}.AppImage", std::env::consts::ARCH)
}

fn find_appimage_assets(assets: &[ReleaseAsset], suffix: &str) -> (Option<String>, Option<String>) {
    let sha_suffix = format!("{suffix}.sha256");
    let appimage_url = assets
        .iter()
        .find(|a| a.name.ends_with(suffix))
        .map(|a| a.browser_download_url.clone());
    let sha256_url = assets
        .iter()
        .find(|a| a.name.ends_with(&sha_suffix))
        .map(|a| a.browser_download_url.clone());
    (appimage_url, sha256_url)
}

/// Parse the first hex SHA-256 token from a `.sha256` file body.
pub fn parse_sha256_text(text: &str) -> Result<String, String> {
    let token = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid checksum file".to_string());
    }
    Ok(token)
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
            "8",
            LATEST_RELEASE_API,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();

    let output = tokio::time::timeout(Duration::from_secs(10), fut)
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
        let suffix = current_appimage_suffix();
        let (appimage_url, sha256_url) = find_appimage_assets(&release.assets, &suffix);
        Ok(UpdateStatus::Available {
            version: release.tag_name,
            url: release.html_url,
            appimage_url,
            sha256_url,
        })
    } else {
        Ok(UpdateStatus::UpToDate)
    }
}

/// Download a verified AppImage update and atomically replace `target`.
pub async fn install_appimage_update(
    appimage_url: &str,
    sha256_url: &str,
    target: &Path,
) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "target AppImage has no parent directory".to_string())?;
    let work = deps::temp_workdir("periscope-update")?;
    let sha_file = work.join("update.sha256");

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "Periscope.AppImage".to_string());
    // Download beside `target` so the final rename is atomic on the same filesystem.
    let staged_appimage = parent.join(format!(".{file_name}.update-{}-{ts}", std::process::id()));

    let res = async {
        deps::download_to_file(sha256_url, &sha_file).await?;
        let sha_text = std::fs::read_to_string(&sha_file)
            .map_err(|e| format!("failed to read checksum: {e}"))?;
        let expected_sha = parse_sha256_text(&sha_text)?;

        deps::download_to_file(appimage_url, &staged_appimage).await?;
        deps::verify_sha256_file(&staged_appimage, &expected_sha)?;

        let mut perms = std::fs::metadata(&staged_appimage)
            .map_err(|e| format!("stat failed: {e}"))?
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&staged_appimage, perms)
            .map_err(|e| format!("chmod failed: {e}"))?;

        std::fs::rename(&staged_appimage, target)
            .map_err(|e| format!("failed to replace AppImage: {e}"))?;
        Ok(())
    }
    .await;

    let _ = std::fs::remove_dir_all(&work);
    if res.is_err() {
        let _ = std::fs::remove_file(&staged_appimage);
    }
    res
}

fn filter_mount_paths(val: &str) -> String {
    val.split(':')
        .filter(|part| !part.is_empty() && !part.starts_with("/tmp/.mount_"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Spawn the newly updated AppImage with a clean environment (without stale mount variables).
pub fn restart_into(target: &Path) -> Result<(), String> {
    let mut cmd = StdCommand::new(target);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("APPDIR")
        .env_remove("APPIMAGE")
        .env_remove("ARGV0")
        .env_remove("OWD");

    for var in ["PATH", "LD_LIBRARY_PATH", "XDG_DATA_DIRS"] {
        if let Ok(val) = std::env::var(var) {
            let cleaned = filter_mount_paths(&val);
            if cleaned.is_empty() {
                cmd.env_remove(var);
            } else {
                cmd.env(var, cleaned);
            }
        }
    }

    cmd.spawn()
        .map_err(|e| format!("failed to restart Periscope: {e}"))?;
    Ok(())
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

    #[test]
    fn finds_matching_appimage_and_sha_assets() {
        let assets = vec![
            ReleaseAsset {
                name: "Periscope-0.1.4-x86_64.AppImage".into(),
                browser_download_url: "https://example/app.AppImage".into(),
            },
            ReleaseAsset {
                name: "Periscope-0.1.4-x86_64.AppImage.sha256".into(),
                browser_download_url: "https://example/app.AppImage.sha256".into(),
            },
        ];
        let (img, sha) = find_appimage_assets(&assets, "-x86_64.AppImage");
        assert_eq!(img.as_deref(), Some("https://example/app.AppImage"));
        assert_eq!(sha.as_deref(), Some("https://example/app.AppImage.sha256"));
    }

    #[test]
    fn parses_sha256_file_text() {
        let good = "7adb82c9634e015df3b34d7eef44a2a0fde4cd2a5d302a886e438e47f15c1739  Periscope-0.1.4-x86_64.AppImage\n";
        assert_eq!(
            parse_sha256_text(good).unwrap(),
            "7adb82c9634e015df3b34d7eef44a2a0fde4cd2a5d302a886e438e47f15c1739"
        );
        assert!(parse_sha256_text("not-a-hash").is_err());
    }

    #[test]
    fn filters_stale_appimage_mount_entries_from_env() {
        assert_eq!(
            filter_mount_paths("/usr/bin:/tmp/.mount_PeriscAbc/usr/bin:/usr/local/bin"),
            "/usr/bin:/usr/local/bin"
        );
        assert_eq!(filter_mount_paths("/tmp/.mount_Only/usr/lib"), "");
    }
}

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command as StdCommand, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::process::Command;

pub const PLATFORM_TOOLS_URL: &str =
    "https://dl.google.com/android/repository/platform-tools_r37.0.4-linux.zip";
pub const PLATFORM_TOOLS_SHA256: &str =
    "dc3b78d8707b2163a510bc6a4715315e7735df71282d5112544fceeb96ad9ec8";

pub const SCRCPY_SERVER_URL: &str =
    "https://github.com/Genymobile/scrcpy/releases/download/v5.1/scrcpy-server-v5.1";
pub const SCRCPY_SERVER_SHA256: &str =
    "7adb82c9634e015df3b34d7eef44a2a0fde4cd2a5d302a886e438e47f15c1739";

const SYSTEM_SERVER_PATHS: &[&str] = &[
    "/app/share/scrcpy/scrcpy-server",
    "/usr/share/scrcpy/scrcpy-server",
    "/usr/local/share/scrcpy/scrcpy-server",
    "/opt/scrcpy/scrcpy-server",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepStatus {
    Ok(String),
    Broken { path: String, reason: String },
    Missing,
}

impl DepStatus {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }

    pub fn resolved_path(&self) -> Option<&str> {
        match self {
            Self::Ok(path) => Some(path.as_str()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepsReport {
    pub adb: DepStatus,
    pub scrcpy_server: DepStatus,
}

impl DepsReport {
    pub fn all_ok(&self) -> bool {
        self.adb.is_ok() && self.scrcpy_server.is_ok()
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("periscope")
}

pub fn managed_adb_path() -> PathBuf {
    data_dir().join("platform-tools").join("adb")
}

pub fn managed_scrcpy_server_path() -> PathBuf {
    data_dir().join("scrcpy-server")
}

/// Test whether an `adb` binary actually executes (catches missing `.so` libraries).
pub fn probe_adb(candidate: &str) -> Result<(), String> {
    let output = StdCommand::new(candidate)
        .arg("version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;

    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let msg = stderr
        .lines()
        .next()
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("exit {:?}", output.status.code()));
    Err(msg)
}

/// Check `adb` across configured path, `$APPDIR`, managed storage, and `PATH`.
pub fn check_adb(configured: &str) -> DepStatus {
    let mut candidates: Vec<String> = Vec::new();
    let trimmed = configured.trim();
    if !trimmed.is_empty() && !is_stale_appimage_mount(trimmed) {
        candidates.push(trimmed.to_string());
    }
    if let Some(appdir) = std::env::var_os("APPDIR") {
        let bundled = PathBuf::from(appdir).join("usr/bin/adb");
        if bundled.exists() {
            candidates.push(bundled.to_string_lossy().to_string());
        }
    }
    let managed = managed_adb_path();
    if managed.exists() {
        candidates.push(managed.to_string_lossy().to_string());
    }
    if !candidates.iter().any(|c| c == "adb") {
        candidates.push("adb".to_string());
    }

    let mut last_broken: Option<(String, String)> = None;
    for candidate in candidates {
        match probe_adb(&candidate) {
            Ok(()) => return DepStatus::Ok(candidate),
            Err(reason) => {
                // Record real library/execution failures (not plain "No such file").
                let looks_missing = reason.contains("No such file or directory")
                    || reason.contains("not found") && !reason.contains(".so");
                if !looks_missing && last_broken.is_none() {
                    last_broken = Some((candidate, reason));
                }
            }
        }
    }

    if let Some((path, reason)) = last_broken {
        DepStatus::Broken { path, reason }
    } else {
        DepStatus::Missing
    }
}

/// Check `scrcpy-server` across configured path, `$APPDIR`, managed storage, and system dirs.
pub fn check_scrcpy_server(configured: &str) -> DepStatus {
    let trimmed = configured.trim();
    if !trimmed.is_empty() && !is_stale_appimage_mount(trimmed) && Path::new(trimmed).is_file() {
        return DepStatus::Ok(trimmed.to_string());
    }
    if let Some(appdir) = std::env::var_os("APPDIR") {
        let bundled = PathBuf::from(appdir).join("usr/share/scrcpy/scrcpy-server");
        if bundled.is_file() {
            return DepStatus::Ok(bundled.to_string_lossy().to_string());
        }
    }
    let managed = managed_scrcpy_server_path();
    if managed.is_file() {
        return DepStatus::Ok(managed.to_string_lossy().to_string());
    }
    for candidate in SYSTEM_SERVER_PATHS {
        if Path::new(candidate).is_file() {
            return DepStatus::Ok((*candidate).to_string());
        }
    }
    DepStatus::Missing
}

pub fn check_all(adb_path: &str, server_path: &str) -> DepsReport {
    DepsReport {
        adb: check_adb(adb_path),
        scrcpy_server: check_scrcpy_server(server_path),
    }
}

fn is_stale_appimage_mount(path: &str) -> bool {
    path.starts_with("/tmp/.mount_") && !Path::new(path).exists()
}

fn temp_workdir(prefix: &str) -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{ts}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("temp dir failed: {e}"))?;
    Ok(dir)
}

async fn curl_download(url: &str, dest: &Path) -> Result<(), String> {
    let dest_str = dest.to_string_lossy().to_string();
    let fut = Command::new("curl")
        .args([
            "-fsSL",
            "--retry",
            "2",
            "--max-time",
            "120",
            "-o",
            &dest_str,
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();

    let output = tokio::time::timeout(Duration::from_secs(130), fut)
        .await
        .map_err(|_| "download timed out".to_string())?
        .map_err(|e| format!("curl failed: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("curl exit {:?}", output.status.code())
        } else {
            err
        });
    }
    Ok(())
}

async fn verify_sha256(file: &Path, expected: &str) -> Result<(), String> {
    let file_str = file.to_string_lossy().to_string();
    let output = Command::new("sha256sum")
        .arg(&file_str)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("sha256sum failed: {e}"))?;

    if !output.status.success() {
        return Err("sha256sum returned error".to_string());
    }
    let out = String::from_utf8_lossy(&output.stdout);
    let actual = out.split_whitespace().next().unwrap_or("");
    if actual != expected {
        return Err(format!(
            "checksum mismatch: expected {expected}, got {actual}"
        ));
    }
    Ok(())
}

async fn extract_platform_tools(zip_path: &Path, dest_parent: &Path) -> Result<(), String> {
    let zip_str = zip_path.to_string_lossy().to_string();
    let dest_str = dest_parent.to_string_lossy().to_string();

    // Try unzip first, then fall back to python3 zipfile.
    let unzip_res = Command::new("unzip")
        .args([
            "-oq",
            &zip_str,
            "platform-tools/adb",
            "platform-tools/lib64/libc++.so",
            "-d",
            &dest_str,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;

    if matches!(unzip_res, Ok(s) if s.success()) {
        return Ok(());
    }

    let script = r#"
import sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
dest = sys.argv[2]
for name in ("platform-tools/adb", "platform-tools/lib64/libc++.so"):
    if name in z.namelist():
        z.extract(name, dest)
"#;
    let py_out = Command::new("python3")
        .args(["-c", script, &zip_str, &dest_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("failed to extract zip (need unzip or python3): {e}"))?;

    if !py_out.status.success() {
        let err = String::from_utf8_lossy(&py_out.stderr).trim().to_string();
        return Err(format!("extract failed: {err}"));
    }
    Ok(())
}

/// Download Google's standalone `adb` (`platform-tools_r37.0.4-linux.zip`) and verify SHA-256.
pub async fn download_adb() -> Result<String, String> {
    let work = temp_workdir("periscope-adb")?;
    let zip_path = work.join("platform-tools.zip");

    let res = async {
        curl_download(PLATFORM_TOOLS_URL, &zip_path).await?;
        verify_sha256(&zip_path, PLATFORM_TOOLS_SHA256).await?;
        extract_platform_tools(&zip_path, &work).await?;

        let src_dir = work.join("platform-tools");
        let src_adb = src_dir.join("adb");
        if !src_adb.is_file() {
            return Err("adb not found inside archive".to_string());
        }

        let target_dir = data_dir().join("platform-tools");
        let target_lib = target_dir.join("lib64");
        std::fs::create_dir_all(&target_lib).map_err(|e| format!("mkdir failed: {e}"))?;

        let target_adb = target_dir.join("adb");
        let _ = std::fs::remove_file(&target_adb);
        std::fs::copy(&src_adb, &target_adb).map_err(|e| format!("copy adb failed: {e}"))?;
        let mut perms = std::fs::metadata(&target_adb)
            .map_err(|e| e.to_string())?
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&target_adb, perms).map_err(|e| e.to_string())?;

        let src_lib = src_dir.join("lib64").join("libc++.so");
        if src_lib.is_file() {
            let dst_lib = target_lib.join("libc++.so");
            let _ = std::fs::remove_file(&dst_lib);
            std::fs::copy(&src_lib, &dst_lib).map_err(|e| format!("copy libc++.so failed: {e}"))?;
        }

        let adb_str = target_adb.to_string_lossy().to_string();
        probe_adb(&adb_str).map_err(|e| format!("downloaded adb failed to run: {e}"))?;
        Ok(adb_str)
    }
    .await;

    let _ = std::fs::remove_dir_all(&work);
    res
}

/// Download upstream `scrcpy-server v5.1` and verify SHA-256.
pub async fn download_scrcpy_server() -> Result<String, String> {
    let work = temp_workdir("periscope-scrcpy")?;
    let tmp_file = work.join("scrcpy-server");

    let res = async {
        curl_download(SCRCPY_SERVER_URL, &tmp_file).await?;
        verify_sha256(&tmp_file, SCRCPY_SERVER_SHA256).await?;

        let target = managed_scrcpy_server_path();
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        let _ = std::fs::remove_file(&target);
        std::fs::copy(&tmp_file, &target).map_err(|e| format!("copy server failed: {e}"))?;
        Ok(target.to_string_lossy().to_string())
    }
    .await;

    let _ = std::fs::remove_dir_all(&work);
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_stale_appimage_mount_path() {
        assert!(is_stale_appimage_mount(
            "/tmp/.mount_PeriscNONEXISTENT/usr/share/scrcpy/scrcpy-server"
        ));
        assert!(!is_stale_appimage_mount("/usr/share/scrcpy/scrcpy-server"));
    }

    #[test]
    fn probe_reports_error_for_nonexistent_binary() {
        assert!(probe_adb("/nonexistent/periscope-adb-binary").is_err());
    }

    #[test]
    fn check_scrcpy_server_finds_existing_file() {
        let dir = temp_workdir("periscope-dep-test").unwrap();
        let fake = dir.join("scrcpy-server");
        std::fs::write(&fake, b"jar").unwrap();
        let status = check_scrcpy_server(fake.to_str().unwrap());
        assert_eq!(status, DepStatus::Ok(fake.to_string_lossy().to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

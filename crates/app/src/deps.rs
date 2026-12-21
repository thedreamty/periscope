use std::fs::File;
use std::io::Read;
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

pub fn is_stale_appimage_mount(path: &str) -> bool {
    path.starts_with("/tmp/.mount_") && !Path::new(path).exists()
}

/// Heuristic: does an ADB error message look like a missing/broken executable or library mismatch?
pub fn looks_like_adb_failure(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("no such file or directory")
        || lower.contains("shared libraries")
        || lower.contains("cannot open shared object")
        || lower.contains("error while loading")
        || lower.contains("exec format error")
        || lower.contains("permission denied")
        || lower.contains("failed to spawn")
        || (lower.contains("not found") && lower.contains("adb"))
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

pub fn temp_workdir(prefix: &str) -> Result<PathBuf, String> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{ts}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("temp dir failed: {e}"))?;
    Ok(dir)
}

/// Download a URL to `dest`, trying `curl`, then `wget`, then `python3` urllib.
pub async fn download_to_file(url: &str, dest: &Path) -> Result<(), String> {
    let dest_str = dest.to_string_lossy().to_string();
    let mut errors: Vec<String> = Vec::new();

    // 1. curl
    let curl_fut = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "--retry",
            "2",
            "--max-time",
            "180",
            "-o",
            &dest_str,
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();

    match tokio::time::timeout(Duration::from_secs(195), curl_fut).await {
        Ok(Ok(out)) if out.status.success() => return Ok(()),
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            errors.push(format!(
                "curl: {}",
                if err.is_empty() {
                    format!("exit {:?}", out.status.code())
                } else {
                    err
                }
            ));
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            errors.push("curl: not installed".to_string());
        }
        Ok(Err(e)) => errors.push(format!("curl: {e}")),
        Err(_) => errors.push("curl: timeout".to_string()),
    }
    let _ = std::fs::remove_file(dest);

    // 2. wget
    let wget_fut = Command::new("wget")
        .args(["-q", "--tries=2", "--timeout=30", "-O", &dest_str, url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();

    match tokio::time::timeout(Duration::from_secs(195), wget_fut).await {
        Ok(Ok(out)) if out.status.success() => return Ok(()),
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            errors.push(format!(
                "wget: {}",
                if err.is_empty() {
                    format!("exit {:?}", out.status.code())
                } else {
                    err
                }
            ));
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            errors.push("wget: not installed".to_string());
        }
        Ok(Err(e)) => errors.push(format!("wget: {e}")),
        Err(_) => errors.push("wget: timeout".to_string()),
    }
    let _ = std::fs::remove_file(dest);

    // 3. python3 urllib fallback
    let script = r#"
import shutil, sys, urllib.request
req = urllib.request.Request(sys.argv[1], headers={"User-Agent": "periscope"})
with urllib.request.urlopen(req, timeout=180) as r, open(sys.argv[2], "wb") as f:
    shutil.copyfileobj(r, f)
"#;
    let py_fut = Command::new("python3")
        .args(["-c", script, url, &dest_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();

    match tokio::time::timeout(Duration::from_secs(195), py_fut).await {
        Ok(Ok(out)) if out.status.success() => return Ok(()),
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            errors.push(format!(
                "python3: {}",
                if err.is_empty() {
                    format!("exit {:?}", out.status.code())
                } else {
                    err
                }
            ));
        }
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            errors.push("python3: not installed".to_string());
        }
        Ok(Err(e)) => errors.push(format!("python3: {e}")),
        Err(_) => errors.push("python3: timeout".to_string()),
    }
    let _ = std::fs::remove_file(dest);

    Err(errors.join("; "))
}

/// Compute lowercase hex SHA-256 of a file using pure Rust (no external tools required).
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("open failed: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("read failed: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

pub fn verify_sha256_file(file: &Path, expected: &str) -> Result<(), String> {
    let expected = expected.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid expected SHA-256 checksum".to_string());
    }
    let actual = sha256_file(file)?;
    if actual != expected {
        return Err(format!(
            "checksum mismatch: expected {expected}, got {actual}"
        ));
    }
    Ok(())
}

/// Copy `src` to a temporary sibling file in `dst`'s directory, apply mode, and atomically rename.
pub fn atomic_install_file(src: &Path, dst: &Path, mode: Option<u32>) -> Result<(), String> {
    let parent = dst
        .parent()
        .ok_or_else(|| "destination has no parent directory".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = dst
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let tmp_dst = parent.join(format!(".{file_name}.tmp-{}-{ts}", std::process::id()));

    let res = (|| {
        std::fs::copy(src, &tmp_dst).map_err(|e| format!("copy failed: {e}"))?;
        if let Some(m) = mode {
            let mut perms = std::fs::metadata(&tmp_dst)
                .map_err(|e| e.to_string())?
                .permissions();
            perms.set_mode(m);
            std::fs::set_permissions(&tmp_dst, perms).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp_dst, dst).map_err(|e| format!("rename failed: {e}"))?;
        Ok(())
    })();

    if res.is_err() {
        let _ = std::fs::remove_file(&tmp_dst);
    }
    res
}

async fn extract_platform_tools(zip_path: &Path, dest_parent: &Path) -> Result<(), String> {
    let zip_str = zip_path.to_string_lossy().to_string();
    let dest_str = dest_parent.to_string_lossy().to_string();

    // Try unzip first (extract adb + any shared libs under platform-tools/lib64/).
    let unzip_res = Command::new("unzip")
        .args([
            "-oq",
            &zip_str,
            "platform-tools/adb",
            "platform-tools/lib64/*",
            "-d",
            &dest_str,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;

    if matches!(unzip_res, Ok(s) if s.success()) && dest_parent.join("platform-tools/adb").is_file()
    {
        return Ok(());
    }

    // Fall back to python3 zipfile with safe member filtering.
    let script = r#"
import os, sys, zipfile
z = zipfile.ZipFile(sys.argv[1])
dest = os.path.realpath(sys.argv[2])
for info in z.infolist():
    name = info.filename
    if info.is_dir():
        continue
    if name != "platform-tools/adb" and not name.startswith("platform-tools/lib64/"):
        continue
    target = os.path.realpath(os.path.join(dest, name))
    if not target.startswith(dest + os.sep):
        continue
    os.makedirs(os.path.dirname(target), exist_ok=True)
    with z.open(info, "r") as src, open(target, "wb") as dst:
        dst.write(src.read())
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
        download_to_file(PLATFORM_TOOLS_URL, &zip_path).await?;
        verify_sha256_file(&zip_path, PLATFORM_TOOLS_SHA256)?;
        extract_platform_tools(&zip_path, &work).await?;

        let src_dir = work.join("platform-tools");
        let src_adb = src_dir.join("adb");
        if !src_adb.is_file() {
            return Err("adb not found inside archive".to_string());
        }

        let target_dir = data_dir().join("platform-tools");
        let target_lib = target_dir.join("lib64");
        std::fs::create_dir_all(&target_lib).map_err(|e| format!("mkdir failed: {e}"))?;

        let src_lib_dir = src_dir.join("lib64");
        if src_lib_dir.is_dir() {
            let entries =
                std::fs::read_dir(&src_lib_dir).map_err(|e| format!("read lib64 failed: {e}"))?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    if let Some(name) = path.file_name() {
                        atomic_install_file(&path, &target_lib.join(name), Some(0o644))?;
                    }
                }
            }
        }

        let target_adb = target_dir.join("adb");
        atomic_install_file(&src_adb, &target_adb, Some(0o755))?;

        let adb_str = target_adb.to_string_lossy().to_string();
        probe_adb(&adb_str).map_err(|e| format!("downloaded adb failed to run: {e}"))?;

        // Reset any running incompatible adb daemon so the new binary takes over cleanly.
        let _ = Command::new(&adb_str)
            .arg("kill-server")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;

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
        download_to_file(SCRCPY_SERVER_URL, &tmp_file).await?;
        verify_sha256_file(&tmp_file, SCRCPY_SERVER_SHA256)?;

        let target = managed_scrcpy_server_path();
        atomic_install_file(&tmp_file, &target, Some(0o644))?;
        Ok(target.to_string_lossy().to_string())
    }
    .await;

    let _ = std::fs::remove_dir_all(&work);
    res
}

// Compact pure-Rust FIPS 180-4 SHA-256 implementation (avoids external `sha256sum` dependency).
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    const fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) << 3);
        while !data.is_empty() {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let j = i * 4;
            *word = u32::from_be_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    fn finalize_hex(mut self) -> String {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut hex = String::with_capacity(64);
        for word in self.state {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{word:08x}");
        }
        hex
    }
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

    #[test]
    fn sha256_matches_nist_vectors() {
        let mut h = Sha256::new();
        h.update(b"");
        assert_eq!(
            h.finalize_hex(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );

        let mut h = Sha256::new();
        h.update(b"abc");
        assert_eq!(
            h.finalize_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let dir = temp_workdir("periscope-sha-test").unwrap();
        let f = dir.join("sample.bin");
        let payload = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        std::fs::write(&f, payload).unwrap();
        assert_eq!(
            sha256_file(&f).unwrap(),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_adb_failure_messages() {
        assert!(looks_like_adb_failure(
            "adb: error while loading shared libraries: libprotobuf.so: cannot open shared object file"
        ));
        assert!(looks_like_adb_failure("No such file or directory"));
        assert!(!looks_like_adb_failure("device unauthorized"));
    }
}

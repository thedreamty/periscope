use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const EXTENSION_UUID: &str = "periscope-quick@thedreamty.github.io";

const METADATA_JSON: &str = include_str!("../data/gnome-extension/metadata.json");
const EXTENSION_JS: &str = include_str!("../data/gnome-extension/extension.js");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    NotInstalled,
    InstalledDisabled,
    Enabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallResult {
    Enabled,
    NeedsRelogin,
}

pub fn extension_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("gnome-shell")
        .join("extensions")
        .join(EXTENSION_UUID)
}

pub fn is_gnome_available() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktop.to_ascii_uppercase().contains("GNOME")
        && Command::new("gnome-extensions")
            .arg("version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

pub fn status() -> TrayStatus {
    let dir = extension_dir();
    if !dir.join("metadata.json").is_file() || !dir.join("extension.js").is_file() {
        return TrayStatus::NotInstalled;
    }
    let output = Command::new("gnome-extensions")
        .args(["info", EXTENSION_UUID])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    if let Ok(out) = output {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let trimmed = line.trim().to_ascii_lowercase();
            if (trimmed.starts_with("state:") || trimmed.starts_with("состояние:"))
                && (trimmed.contains("enabled")
                    || trimmed.contains("active")
                    || trimmed.contains("включено")
                    || trimmed.contains("активно"))
            {
                return TrayStatus::Enabled;
            }
        }
    }
    TrayStatus::InstalledDisabled
}

pub fn install_and_enable() -> Result<InstallResult, String> {
    let dir = extension_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir failed: {e}"))?;
    std::fs::write(dir.join("metadata.json"), METADATA_JSON)
        .map_err(|e| format!("write metadata.json failed: {e}"))?;
    std::fs::write(dir.join("extension.js"), EXTENSION_JS)
        .map_err(|e| format!("write extension.js failed: {e}"))?;

    let enable = Command::new("gnome-extensions")
        .args(["enable", EXTENSION_UUID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();

    match enable {
        Ok(out) if out.status.success() => Ok(InstallResult::Enabled),
        // On Wayland GNOME Shell, newly created extension dirs are discovered after re-login.
        Ok(_) => Ok(InstallResult::NeedsRelogin),
        Err(e) => Err(format!("gnome-extensions failed: {e}")),
    }
}

pub fn remove() -> Result<(), String> {
    let _ = Command::new("gnome-extensions")
        .args(["disable", EXTENSION_UUID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let dir = extension_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("remove failed: {e}"))?;
    }
    Ok(())
}

/// Update the installed extension files silently when Periscope itself is updated.
pub fn refresh_if_installed() {
    let dir = extension_dir();
    let meta_path = dir.join("metadata.json");
    let js_path = dir.join("extension.js");
    if !meta_path.is_file() || !js_path.is_file() {
        return;
    }
    let meta_changed = std::fs::read_to_string(&meta_path).ok().as_deref() != Some(METADATA_JSON);
    let js_changed = std::fs::read_to_string(&js_path).ok().as_deref() != Some(EXTENSION_JS);
    if meta_changed {
        let _ = std::fs::write(&meta_path, METADATA_JSON);
    }
    if js_changed {
        let _ = std::fs::write(&js_path, EXTENSION_JS);
    }
}

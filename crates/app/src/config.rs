use periscope_scrcpy_proto::{AudioCodec, AudioSource, ServerOptions, VideoCodec, VideoSource};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::deps;
use crate::i18n::{self, Language};

const DEFAULT_SERVER_PATHS: &[&str] = &[
    "/app/share/scrcpy/scrcpy-server",
    "/usr/share/scrcpy/scrcpy-server",
    "/usr/local/share/scrcpy/scrcpy-server",
    "/opt/scrcpy/scrcpy-server",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AudioMode {
    #[default]
    PcOnly,
    Both,
    Mic,
}

impl AudioMode {
    pub const fn index(self) -> u32 {
        match self {
            Self::PcOnly => 0,
            Self::Both => 1,
            Self::Mic => 2,
        }
    }

    pub const fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::Both,
            2 => Self::Mic,
            _ => Self::PcOnly,
        }
    }

    pub const fn to_source(self) -> AudioSource {
        match self {
            Self::PcOnly => AudioSource::Output,
            Self::Both => AudioSource::PlaybackDup,
            Self::Mic => AudioSource::Mic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RecordFormat {
    #[default]
    Mp4,
    Mkv,
}

impl RecordFormat {
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
        }
    }

    pub const fn index(self) -> u32 {
        match self {
            Self::Mp4 => 0,
            Self::Mkv => 1,
        }
    }

    pub const fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::Mkv,
            _ => Self::Mp4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    Balanced,
    Gaming,
    ScreenOff,
    Presentation,
    Camera,
    VirtualDisplay,
}

impl Preset {
    pub const fn all() -> [Self; 6] {
        [
            Self::Balanced,
            Self::Gaming,
            Self::ScreenOff,
            Self::Presentation,
            Self::Camera,
            Self::VirtualDisplay,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => i18n::tr("Balanced", "Баланс"),
            Self::Gaming => i18n::tr("Gaming", "Игры"),
            Self::ScreenOff => i18n::tr("Screen Off", "Экран выкл"),
            Self::Presentation => i18n::tr("Presentation", "Презентация"),
            Self::Camera => i18n::tr("Camera", "Камера"),
            Self::VirtualDisplay => i18n::tr("Virtual Display", "Вирт. экран"),
        }
    }

    pub const fn icon_name(self) -> &'static str {
        match self {
            Self::Balanced => "phone-symbolic",
            Self::Gaming => "input-gaming-symbolic",
            Self::ScreenOff => "weather-clear-night-symbolic",
            Self::Presentation => "video-display-symbolic",
            Self::Camera => "camera-video-symbolic",
            Self::VirtualDisplay => "window-new-symbolic",
        }
    }

    pub fn short_spec(self) -> &'static str {
        match self {
            Self::Balanced => "1600 · 60 fps",
            Self::Gaming => "1280 · 120 fps",
            Self::ScreenOff => i18n::tr("1600 · Screen off", "1600 · Экран выкл"),
            Self::Presentation => i18n::tr("1920 · Touches", "1920 · Касания"),
            Self::Camera => "1280 · 30 fps",
            Self::VirtualDisplay => i18n::tr("1920 · New screen", "1920 · Новый экран"),
        }
    }

    pub fn index(self) -> usize {
        Self::all().iter().position(|&p| p == self).unwrap_or(0)
    }

    pub fn apply_to_profile(self, profile: &mut DeviceProfile) {
        match self {
            Self::Balanced => {
                profile.video_codec = "h264".into();
                profile.max_size = 1600;
                profile.bitrate_mbps = 8;
                profile.max_fps = 60;
                profile.audio = true;
                profile.turn_screen_off = false;
                profile.stay_awake = false;
                profile.show_touches = false;
                profile.camera = false;
                profile.virtual_display = false;
            }
            Self::Gaming => {
                profile.video_codec = "h264".into();
                profile.max_size = 1280;
                profile.bitrate_mbps = 16;
                profile.max_fps = 120;
                profile.audio = true;
                profile.turn_screen_off = true;
                profile.stay_awake = true;
                profile.show_touches = false;
                profile.camera = false;
                profile.virtual_display = false;
            }
            Self::ScreenOff => {
                profile.video_codec = "h264".into();
                profile.max_size = 1600;
                profile.bitrate_mbps = 8;
                profile.max_fps = 60;
                profile.audio = true;
                profile.turn_screen_off = true;
                profile.stay_awake = true;
                profile.show_touches = false;
                profile.camera = false;
                profile.virtual_display = false;
            }
            Self::Presentation => {
                profile.video_codec = "h264".into();
                profile.max_size = 1920;
                profile.bitrate_mbps = 12;
                profile.max_fps = 60;
                profile.audio = false;
                profile.turn_screen_off = false;
                profile.stay_awake = true;
                profile.show_touches = true;
                profile.camera = false;
                profile.virtual_display = false;
            }
            Self::Camera => {
                profile.video_codec = "h264".into();
                profile.max_size = 1280;
                profile.bitrate_mbps = 10;
                profile.max_fps = 30;
                profile.audio = false;
                profile.turn_screen_off = false;
                profile.stay_awake = false;
                profile.show_touches = false;
                profile.camera = true;
                profile.virtual_display = false;
            }
            Self::VirtualDisplay => {
                profile.video_codec = "h264".into();
                profile.max_size = 1920;
                profile.bitrate_mbps = 12;
                profile.max_fps = 60;
                profile.audio = true;
                profile.turn_screen_off = false;
                profile.stay_awake = true;
                profile.show_touches = false;
                profile.camera = false;
                profile.virtual_display = true;
                if profile.virtual_display_size.trim().is_empty() {
                    profile.virtual_display_size = "1280x720/240".into();
                }
            }
        }
    }

    pub fn apply(self, settings: &mut AppSettings) {
        settings.active_preset = self;
        let mut profile = settings.global_profile();
        self.apply_to_profile(&mut profile);
        settings.apply_global_profile(profile);
    }
}

/// Optional per-device streaming override persisted by device serial.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceProfile {
    pub video_codec: String,
    pub max_size: u32,
    pub bitrate_mbps: u32,
    pub max_fps: u32,
    pub audio: bool,
    pub audio_mode: AudioMode,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub clipboard_autosync: bool,
    pub power_off_on_close: bool,
    pub camera: bool,
    pub virtual_display: bool,
    pub virtual_display_size: String,
}

impl Default for DeviceProfile {
    fn default() -> Self {
        Self {
            video_codec: "h264".into(),
            max_size: 1600,
            bitrate_mbps: 8,
            max_fps: 60,
            audio: true,
            audio_mode: AudioMode::PcOnly,
            turn_screen_off: false,
            stay_awake: false,
            show_touches: false,
            clipboard_autosync: true,
            power_off_on_close: false,
            camera: false,
            virtual_display: false,
            virtual_display_size: "1280x720/240".into(),
        }
    }
}

impl DeviceProfile {
    pub fn video_codec(&self) -> VideoCodec {
        VideoCodec::from_name(&self.video_codec).unwrap_or(VideoCodec::H264)
    }

    pub fn to_server_options(&self) -> ServerOptions {
        let now_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() ^ (d.as_secs() as u32))
            .unwrap_or(0x1337_CAFE);

        ServerOptions {
            scid: now_nanos & 0x7FFF_FFFF,
            video: true,
            audio: self.audio && !self.camera,
            control: !self.camera,
            video_codec: self.video_codec(),
            audio_codec: AudioCodec::Opus,
            audio_source: self.audio_mode.to_source(),
            video_source: if self.camera {
                VideoSource::Camera
            } else {
                VideoSource::Display
            },
            max_size: self.max_size,
            video_bit_rate: self.bitrate_mbps.saturating_mul(1_000_000),
            max_fps: self.max_fps,
            stay_awake: self.stay_awake,
            show_touches: self.show_touches,
            power_off_on_close: self.power_off_on_close,
            clipboard_autosync: self.clipboard_autosync,
            tunnel_forward: true,
            new_display: if self.virtual_display && !self.camera {
                Some(self.virtual_display_size.trim().to_string())
            } else {
                None
            },
        }
    }
}

/// Remembered device entry exposed to Quick Connect / GNOME Quick Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentDevice {
    pub serial: String,
    pub name: String,
    pub is_wireless: bool,
    pub last_used: u64,
    #[serde(default)]
    pub hardware_serial: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub language: Language,
    pub active_preset: Preset,
    pub video_codec: String,
    pub max_size: u32,
    pub bitrate_mbps: u32,
    pub max_fps: u32,
    pub audio: bool,
    pub audio_mode: AudioMode,
    pub mouse_shortcuts: bool,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub clipboard_autosync: bool,
    pub power_off_on_close: bool,
    pub camera: bool,
    pub virtual_display: bool,
    pub virtual_display_size: String,
    pub record_format: RecordFormat,
    pub scrcpy_server_path: String,
    pub adb_path: String,
    pub device_profiles: BTreeMap<String, DeviceProfile>,
    pub recent_devices: Vec<RecentDevice>,
    pub app_executable: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::Auto,
            active_preset: Preset::Balanced,
            video_codec: "h264".into(),
            max_size: 1600,
            bitrate_mbps: 8,
            max_fps: 60,
            audio: true,
            audio_mode: AudioMode::PcOnly,
            mouse_shortcuts: true,
            turn_screen_off: false,
            stay_awake: false,
            show_touches: false,
            clipboard_autosync: true,
            power_off_on_close: false,
            camera: false,
            virtual_display: false,
            virtual_display_size: "1280x720/240".into(),
            record_format: RecordFormat::Mp4,
            scrcpy_server_path: detect_scrcpy_server(),
            adb_path: "adb".into(),
            device_profiles: BTreeMap::new(),
            recent_devices: Vec::new(),
            app_executable: detect_app_executable(),
        }
    }
}

impl AppSettings {
    pub fn config_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("periscope").join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(content) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&content).unwrap_or_default();
        // Auto-heal stale/missing paths (e.g. from previous AppImage mounts or fresh installs).
        if let Some(resolved) =
            deps::check_scrcpy_server(&settings.scrcpy_server_path).resolved_path()
        {
            settings.scrcpy_server_path = resolved.to_string();
        }
        if let Some(resolved) = deps::check_adb(&settings.adb_path).resolved_path() {
            settings.adb_path = resolved.to_string();
        }
        if let Some(exe) = detect_app_executable() {
            if settings.app_executable.as_deref() != Some(exe.as_str()) {
                settings.app_executable = Some(exe);
                settings.save();
            }
        }
        settings
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn global_profile(&self) -> DeviceProfile {
        DeviceProfile {
            video_codec: self.video_codec.clone(),
            max_size: self.max_size,
            bitrate_mbps: self.bitrate_mbps,
            max_fps: self.max_fps,
            audio: self.audio,
            audio_mode: self.audio_mode,
            turn_screen_off: self.turn_screen_off,
            stay_awake: self.stay_awake,
            show_touches: self.show_touches,
            clipboard_autosync: self.clipboard_autosync,
            power_off_on_close: self.power_off_on_close,
            camera: self.camera,
            virtual_display: self.virtual_display,
            virtual_display_size: self.virtual_display_size.clone(),
        }
    }

    pub fn apply_global_profile(&mut self, profile: DeviceProfile) {
        self.video_codec = profile.video_codec;
        self.max_size = profile.max_size;
        self.bitrate_mbps = profile.bitrate_mbps;
        self.max_fps = profile.max_fps;
        self.audio = profile.audio;
        self.audio_mode = profile.audio_mode;
        self.turn_screen_off = profile.turn_screen_off;
        self.stay_awake = profile.stay_awake;
        self.show_touches = profile.show_touches;
        self.clipboard_autosync = profile.clipboard_autosync;
        self.power_off_on_close = profile.power_off_on_close;
        self.camera = profile.camera;
        self.virtual_display = profile.virtual_display;
        self.virtual_display_size = profile.virtual_display_size;
    }

    /// Resolve effective streaming profile for a device (per-device override or global default).
    pub fn effective_profile(&self, serial: &str) -> DeviceProfile {
        self.device_profiles
            .get(serial)
            .cloned()
            .unwrap_or_else(|| self.global_profile())
    }

    /// Move or insert a device at the front of `recent_devices` (deduplicates by hardware serial).
    pub fn record_recent_device(
        &mut self,
        serial: &str,
        name: &str,
        is_wireless: bool,
        hardware_serial: Option<&str>,
    ) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let hw = hardware_serial
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        self.recent_devices.retain(|d| {
            if d.serial == serial {
                return false;
            }
            if let (Some(new_hw), Some(old_hw)) = (hw.as_deref(), d.hardware_serial.as_deref()) {
                if new_hw == old_hw {
                    return false;
                }
            }
            true
        });
        self.recent_devices.insert(
            0,
            RecentDevice {
                serial: serial.to_string(),
                name: name.to_string(),
                is_wireless,
                last_used: now,
                hardware_serial: hw,
            },
        );
        self.recent_devices.truncate(8);
    }
}

pub fn detect_scrcpy_server() -> String {
    if let Some(found) = deps::check_scrcpy_server("").resolved_path() {
        return found.to_string();
    }
    for candidate in DEFAULT_SERVER_PATHS {
        if std::path::Path::new(candidate).exists() {
            return (*candidate).to_string();
        }
    }
    deps::managed_scrcpy_server_path()
        .to_string_lossy()
        .to_string()
}

/// Detect the real executable path to store for GNOME Quick Settings (prefers `$APPIMAGE`).
pub fn detect_app_executable() -> Option<String> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let p = PathBuf::from(appimage);
        if p.is_file() {
            return Some(p.to_string_lossy().to_string());
        }
    }
    let exe = std::env::current_exe().ok()?;
    let exe_str = exe.to_string_lossy().to_string();
    if exe_str.starts_with("/tmp/.mount_") || !exe.is_file() {
        return None;
    }
    Some(exe_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_recent_devices_newest_first_without_duplicates() {
        let mut s = AppSettings::default();
        s.record_recent_device("AAA", "Pixel 1", false, Some("HW1"));
        s.record_recent_device("192.168.1.10:5555", "Pixel 2", true, Some("HW2"));
        s.record_recent_device("192.168.1.50:5555", "Pixel 1 Wi-Fi", true, Some("HW1"));
        assert_eq!(s.recent_devices.len(), 2);
        assert_eq!(s.recent_devices[0].serial, "192.168.1.50:5555");
        assert_eq!(s.recent_devices[0].name, "Pixel 1 Wi-Fi");
        assert_eq!(s.recent_devices[1].serial, "192.168.1.10:5555");
    }

    #[test]
    fn applies_preset_to_individual_device_profile() {
        let mut p = DeviceProfile::default();
        Preset::Gaming.apply_to_profile(&mut p);
        assert_eq!(p.max_fps, 120);
        assert_eq!(p.bitrate_mbps, 16);
        assert!(p.turn_screen_off);
        assert!(!p.camera);

        Preset::Camera.apply_to_profile(&mut p);
        assert!(p.camera);
        assert!(!p.audio);
        assert_eq!(p.max_fps, 30);
    }
}

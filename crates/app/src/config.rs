use periscope_scrcpy_proto::{AudioCodec, ServerOptions, VideoCodec, VideoSource};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const DEFAULT_SERVER_PATHS: &[&str] = &[
    "/usr/share/scrcpy/scrcpy-server",
    "/usr/local/share/scrcpy/scrcpy-server",
    "/opt/scrcpy/scrcpy-server",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    Balanced,
    Gaming,
    ScreenOff,
    Presentation,
    Camera,
}

impl Preset {
    pub const fn all() -> [Self; 5] {
        [
            Self::Balanced,
            Self::Gaming,
            Self::ScreenOff,
            Self::Presentation,
            Self::Camera,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Gaming => "Gaming",
            Self::ScreenOff => "Screen Off",
            Self::Presentation => "Presentation",
            Self::Camera => "Camera",
        }
    }

    pub const fn icon_name(self) -> &'static str {
        match self {
            Self::Balanced => "phone-symbolic",
            Self::Gaming => "input-gaming-symbolic",
            Self::ScreenOff => "weather-clear-night-symbolic",
            Self::Presentation => "video-display-symbolic",
            Self::Camera => "camera-video-symbolic",
        }
    }

    pub fn apply(self, settings: &mut AppSettings) {
        settings.active_preset = self;
        match self {
            Self::Balanced => {
                settings.video_codec = "h264".into();
                settings.max_size = 1600;
                settings.bitrate_mbps = 8;
                settings.max_fps = 60;
                settings.audio = true;
                settings.turn_screen_off = false;
                settings.stay_awake = false;
                settings.show_touches = false;
                settings.camera = false;
            }
            Self::Gaming => {
                settings.video_codec = "h264".into();
                settings.max_size = 1280;
                settings.bitrate_mbps = 16;
                settings.max_fps = 120;
                settings.audio = true;
                settings.turn_screen_off = true;
                settings.stay_awake = true;
                settings.show_touches = false;
                settings.camera = false;
            }
            Self::ScreenOff => {
                settings.video_codec = "h264".into();
                settings.max_size = 1600;
                settings.bitrate_mbps = 8;
                settings.max_fps = 60;
                settings.audio = true;
                settings.turn_screen_off = true;
                settings.stay_awake = true;
                settings.show_touches = false;
                settings.camera = false;
            }
            Self::Presentation => {
                settings.video_codec = "h264".into();
                settings.max_size = 1920;
                settings.bitrate_mbps = 12;
                settings.max_fps = 60;
                settings.audio = false;
                settings.turn_screen_off = false;
                settings.stay_awake = true;
                settings.show_touches = true;
                settings.camera = false;
            }
            Self::Camera => {
                settings.video_codec = "h264".into();
                settings.max_size = 1280;
                settings.bitrate_mbps = 10;
                settings.max_fps = 30;
                settings.audio = false;
                settings.turn_screen_off = false;
                settings.stay_awake = false;
                settings.show_touches = false;
                settings.camera = true;
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub active_preset: Preset,
    pub video_codec: String,
    pub max_size: u32,
    pub bitrate_mbps: u32,
    pub max_fps: u32,
    pub audio: bool,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub clipboard_autosync: bool,
    pub power_off_on_close: bool,
    pub camera: bool,
    pub scrcpy_server_path: String,
    pub adb_path: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            active_preset: Preset::Balanced,
            video_codec: "h264".into(),
            max_size: 1600,
            bitrate_mbps: 8,
            max_fps: 60,
            audio: true,
            turn_screen_off: false,
            stay_awake: false,
            show_touches: false,
            clipboard_autosync: true,
            power_off_on_close: false,
            camera: false,
            scrcpy_server_path: detect_scrcpy_server(),
            adb_path: "adb".into(),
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
        serde_json::from_str(&content).unwrap_or_default()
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
        }
    }
}

pub fn detect_scrcpy_server() -> String {
    if let Some(appdir) = std::env::var_os("APPDIR") {
        let bundled = PathBuf::from(appdir).join("usr/share/scrcpy/scrcpy-server");
        if bundled.exists() {
            return bundled.to_string_lossy().to_string();
        }
    }
    for candidate in DEFAULT_SERVER_PATHS {
        if std::path::Path::new(candidate).exists() {
            return (*candidate).to_string();
        }
    }
    "/usr/share/scrcpy/scrcpy-server".to_string()
}

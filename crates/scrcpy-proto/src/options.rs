use crate::{AudioCodec, VideoCodec, SCRCPY_SERVER_VERSION};

/// Source video stream captured by `scrcpy-server`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoSource {
    Display,
    Camera,
}

/// Audio capture source for `scrcpy-server`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioSource {
    /// Device output captured exclusively to the PC (default).
    #[default]
    Output,
    /// Playback captured while also keeping audio playing on the phone (`audio_dup=true`, Android 13+).
    PlaybackDup,
    /// Phone microphone input.
    Mic,
}

impl AudioSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::PlaybackDup => "playback",
            Self::Mic => "mic",
        }
    }

    pub const fn audio_dup(self) -> bool {
        matches!(self, Self::PlaybackDup)
    }
}

impl VideoSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Display => "display",
            Self::Camera => "camera",
        }
    }
}

/// Launch options encoded as `key=value` arguments for `com.genymobile.scrcpy.Server`.
#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub scid: u32,
    pub video: bool,
    pub audio: bool,
    pub control: bool,
    pub video_codec: VideoCodec,
    pub audio_codec: AudioCodec,
    pub audio_source: AudioSource,
    pub video_source: VideoSource,
    pub max_size: u32,
    pub video_bit_rate: u32,
    pub max_fps: u32,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub power_off_on_close: bool,
    pub clipboard_autosync: bool,
    pub tunnel_forward: bool,
    /// Optional virtual display specification: `""` (auto), `"1280x720"`, or `"1280x720/240"`.
    pub new_display: Option<String>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            scid: 0x1234_5678,
            video: true,
            audio: true,
            control: true,
            video_codec: VideoCodec::H264,
            audio_codec: AudioCodec::Opus,
            audio_source: AudioSource::Output,
            video_source: VideoSource::Display,
            max_size: 1600,
            video_bit_rate: 8_000_000,
            max_fps: 60,
            stay_awake: false,
            show_touches: false,
            power_off_on_close: false,
            clipboard_autosync: true,
            tunnel_forward: true,
            new_display: None,
        }
    }
}

impl ServerOptions {
    /// Abstract Unix socket name created by `scrcpy-server` on the Android device.
    pub fn socket_name(&self) -> String {
        format!("scrcpy_{:08x}", self.scid & 0x7FFF_FFFF)
    }

    /// Build the command-line arguments passed after `app_process / com.genymobile.scrcpy.Server`.
    pub fn to_server_args(&self) -> Vec<String> {
        let mut args = vec![
            SCRCPY_SERVER_VERSION.to_string(),
            format!("scid={:08x}", self.scid & 0x7FFF_FFFF),
            "log_level=info".to_string(),
            format!("video={}", self.video),
            format!("audio={}", self.audio),
            format!("control={}", self.control),
            format!("video_codec={}", self.video_codec.as_str()),
            format!("audio_codec={}", self.audio_codec.as_str()),
            format!("audio_source={}", self.audio_source.as_str()),
            format!("audio_dup={}", self.audio_source.audio_dup()),
            format!("video_source={}", self.video_source.as_str()),
            format!("tunnel_forward={}", self.tunnel_forward),
            "send_device_meta=true".to_string(),
            "send_frame_meta=true".to_string(),
            "send_stream_meta=true".to_string(),
            "send_dummy_byte=true".to_string(),
            format!("clipboard_autosync={}", self.clipboard_autosync),
            format!("stay_awake={}", self.stay_awake),
            format!("show_touches={}", self.show_touches),
            format!("power_off_on_close={}", self.power_off_on_close),
        ];

        if self.max_size > 0 {
            args.push(format!("max_size={}", self.max_size));
        }
        if self.video_bit_rate > 0 {
            args.push(format!("video_bit_rate={}", self.video_bit_rate));
        }
        if self.max_fps > 0 {
            args.push(format!("max_fps={}", self.max_fps));
        }
        if let Some(spec) = &self.new_display {
            args.push(format!("new_display={}", spec.trim()));
            args.push("vd_name=Periscope".to_string());
        }

        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_scid_and_version_first() {
        let opts = ServerOptions {
            scid: 0xABCD_1234,
            max_size: 1280,
            max_fps: 30,
            new_display: Some("1280x720/240".into()),
            ..Default::default()
        };
        let args = opts.to_server_args();
        assert_eq!(args[0], SCRCPY_SERVER_VERSION);
        assert_eq!(args[1], "scid=2bcd1234");
        assert!(args.contains(&"send_stream_meta=true".to_string()));
        assert!(args.contains(&"audio_source=output".to_string()));
        assert!(args.contains(&"audio_dup=false".to_string()));
        assert!(args.contains(&"max_size=1280".to_string()));
        assert!(args.contains(&"max_fps=30".to_string()));
        assert!(args.contains(&"new_display=1280x720/240".to_string()));
        assert!(args.contains(&"vd_name=Periscope".to_string()));
        assert_eq!(opts.socket_name(), "scrcpy_2bcd1234");
    }
}

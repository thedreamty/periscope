use crate::ProtoError;

/// Video codec identifier sent in the 4-byte video stream header by `scrcpy-server` v5.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
    Vp8,
    Vp9,
}

impl VideoCodec {
    pub const ID_H264: u32 = 0x68_32_36_34; // "h264"
    pub const ID_H265: u32 = 0x68_32_36_35; // "h265"
    pub const ID_AV1: u32 = 0x00_61_76_31; // "\0av1"
    pub const ID_VP8: u32 = 0x00_76_70_38; // "\0vp8"
    pub const ID_VP9: u32 = 0x00_76_70_39; // "\0vp9"

    pub fn from_id(id: u32) -> Result<Self, ProtoError> {
        match id {
            Self::ID_H264 => Ok(Self::H264),
            Self::ID_H265 => Ok(Self::H265),
            Self::ID_AV1 => Ok(Self::Av1),
            Self::ID_VP8 => Ok(Self::Vp8),
            Self::ID_VP9 => Ok(Self::Vp9),
            0 => Err(ProtoError::StreamDisabled { error: false }),
            1 => Err(ProtoError::StreamDisabled { error: true }),
            other => Err(ProtoError::UnknownVideoCodec(other)),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::H265 => "h265",
            Self::Av1 => "av1",
            Self::Vp8 => "vp8",
            Self::Vp9 => "vp9",
        }
    }

    pub const fn id(self) -> u32 {
        match self {
            Self::H264 => Self::ID_H264,
            Self::H265 => Self::ID_H265,
            Self::Av1 => Self::ID_AV1,
            Self::Vp8 => Self::ID_VP8,
            Self::Vp9 => Self::ID_VP9,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265 (HEVC)",
            Self::Av1 => "AV1",
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "h264" => Some(Self::H264),
            "h265" | "hevc" => Some(Self::H265),
            "av1" => Some(Self::Av1),
            "vp8" => Some(Self::Vp8),
            "vp9" => Some(Self::Vp9),
            _ => None,
        }
    }

    pub const fn all() -> [Self; 5] {
        [Self::H264, Self::H265, Self::Av1, Self::Vp8, Self::Vp9]
    }
}

/// Audio codec identifier sent in the 4-byte audio stream header by `scrcpy-server` v5.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioCodec {
    Opus,
    Aac,
    Flac,
    Raw,
}

impl AudioCodec {
    pub const ID_OPUS: u32 = 0x6f_70_75_73; // "opus"
    pub const ID_AAC: u32 = 0x00_61_61_63; // "\0aac"
    pub const ID_FLAC: u32 = 0x66_6c_61_63; // "flac"
    pub const ID_RAW: u32 = 0x00_72_61_77; // "\0raw"

    pub fn from_id(id: u32) -> Result<Self, ProtoError> {
        match id {
            Self::ID_OPUS => Ok(Self::Opus),
            Self::ID_AAC => Ok(Self::Aac),
            Self::ID_FLAC => Ok(Self::Flac),
            Self::ID_RAW => Ok(Self::Raw),
            0 => Err(ProtoError::StreamDisabled { error: false }),
            1 => Err(ProtoError::StreamDisabled { error: true }),
            other => Err(ProtoError::UnknownAudioCodec(other)),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Aac => "aac",
            Self::Flac => "flac",
            Self::Raw => "raw",
        }
    }

    pub const fn id(self) -> u32 {
        match self {
            Self::Opus => Self::ID_OPUS,
            Self::Aac => Self::ID_AAC,
            Self::Flac => Self::ID_FLAC,
            Self::Raw => Self::ID_RAW,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_codec_roundtrip() {
        for codec in VideoCodec::all() {
            assert_eq!(VideoCodec::from_id(codec.id()).unwrap(), codec);
            assert_eq!(VideoCodec::from_name(codec.as_str()), Some(codec));
        }
    }

    #[test]
    fn stream_disabled_codes() {
        assert!(matches!(
            AudioCodec::from_id(0),
            Err(ProtoError::StreamDisabled { error: false })
        ));
        assert!(matches!(
            VideoCodec::from_id(1),
            Err(ProtoError::StreamDisabled { error: true })
        ));
    }
}

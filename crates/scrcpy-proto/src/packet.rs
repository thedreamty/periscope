use crate::ProtoError;

/// Length of the device-name metadata block sent on the first socket.
pub const DEVICE_NAME_FIELD_LEN: usize = 64;

/// Length of a packet or session-metadata header in `scrcpy-server` v5.1.
pub const HEADER_LEN: usize = 12;

/// First bit set in the 12-byte header marks session metadata (`width`, `height`, no trailing bytes).
pub const PACKET_FLAG_SESSION: u64 = 1u64 << 63;

/// Marks a codec configuration packet (SPS/PPS, OpusHead, etc.).
pub const PACKET_FLAG_CONFIG: u64 = 1u64 << 62;

/// Marks an encoded key frame.
pub const PACKET_FLAG_KEY_FRAME: u64 = 1u64 << 61;

/// Maximum packet payload we accept to guard against corrupted headers.
pub const MAX_PACKET_SIZE: usize = 64 * 1024 * 1024;

/// Video stream resolution update delivered inside a session metadata header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionMeta {
    pub width: u32,
    pub height: u32,
    pub is_client_resize: bool,
}

/// Decoded 12-byte header from `scrcpy-server` v5.1 video/audio sockets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketHeader {
    /// Resolution change header (no trailing payload bytes follow).
    Session(SessionMeta),
    /// Regular config or media packet header (followed by `size` payload bytes).
    Frame {
        pts_us: u64,
        config: bool,
        key_frame: bool,
        size: usize,
    },
}

/// Owned stream packet paired with its metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamPacket {
    pub pts_us: u64,
    pub config: bool,
    pub key_frame: bool,
    pub data: Vec<u8>,
}

impl PacketHeader {
    /// Parse a 12-byte big-endian header produced by `Streamer.java` in `scrcpy-server` v5.1.
    pub fn parse(bytes: [u8; HEADER_LEN]) -> Result<Self, ProtoError> {
        let first_u64 = u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]);

        if (first_u64 & PACKET_FLAG_SESSION) != 0 {
            let flags = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
            return Ok(Self::Session(SessionMeta {
                width,
                height,
                is_client_resize: (flags & 1) != 0,
            }));
        }

        let size = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if size > MAX_PACKET_SIZE {
            return Err(ProtoError::PayloadTooLarge {
                len: size,
                max: MAX_PACKET_SIZE,
            });
        }

        let config = (first_u64 & PACKET_FLAG_CONFIG) != 0;
        let key_frame = !config && (first_u64 & PACKET_FLAG_KEY_FRAME) != 0;
        let pts_us = if config {
            0
        } else {
            first_u64 & !(PACKET_FLAG_CONFIG | PACKET_FLAG_KEY_FRAME | PACKET_FLAG_SESSION)
        };

        Ok(Self::Frame {
            pts_us,
            config,
            key_frame,
            size,
        })
    }
}

/// Decode the 64-byte NUL-padded UTF-8 device name sent during handshake.
pub fn parse_device_name(bytes: &[u8; DEVICE_NAME_FIELD_LEN]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_session_meta_header() {
        let mut raw = [0u8; HEADER_LEN];
        raw[..4].copy_from_slice(&(0x8000_0001u32).to_be_bytes());
        raw[4..8].copy_from_slice(&1080u32.to_be_bytes());
        raw[8..12].copy_from_slice(&2400u32.to_be_bytes());

        assert_eq!(
            PacketHeader::parse(raw).unwrap(),
            PacketHeader::Session(SessionMeta {
                width: 1080,
                height: 2400,
                is_client_resize: true,
            })
        );
    }

    #[test]
    fn parses_config_header() {
        let mut raw = [0u8; HEADER_LEN];
        raw[..8].copy_from_slice(&PACKET_FLAG_CONFIG.to_be_bytes());
        raw[8..12].copy_from_slice(&42u32.to_be_bytes());

        assert_eq!(
            PacketHeader::parse(raw).unwrap(),
            PacketHeader::Frame {
                pts_us: 0,
                config: true,
                key_frame: false,
                size: 42,
            }
        );
    }

    #[test]
    fn parses_keyframe_header() {
        let pts = 123_456u64;
        let mut raw = [0u8; HEADER_LEN];
        raw[..8].copy_from_slice(&(PACKET_FLAG_KEY_FRAME | pts).to_be_bytes());
        raw[8..12].copy_from_slice(&8192u32.to_be_bytes());

        assert_eq!(
            PacketHeader::parse(raw).unwrap(),
            PacketHeader::Frame {
                pts_us: pts,
                config: false,
                key_frame: true,
                size: 8192,
            }
        );
    }

    #[test]
    fn parses_device_name_nul_terminated() {
        let mut raw = [0u8; DEVICE_NAME_FIELD_LEN];
        raw[..8].copy_from_slice(b"Pixel 9\0");
        assert_eq!(parse_device_name(&raw), "Pixel 9");
    }

    #[test]
    fn rejects_oversized_frame() {
        let mut raw = [0u8; HEADER_LEN];
        raw[8..12].copy_from_slice(&(MAX_PACKET_SIZE as u32 + 1).to_be_bytes());
        assert!(matches!(
            PacketHeader::parse(raw),
            Err(ProtoError::PayloadTooLarge { .. })
        ));
    }
}

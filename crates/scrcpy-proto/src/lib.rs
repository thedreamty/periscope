//! Wire protocol implementation for `scrcpy-server` v5.1.
//!
//! This crate is intentionally free of GUI and async-runtime dependencies so
//! packet framing, control-message serialization, and server option encoding
//! can be unit-tested in isolation.

pub mod codec;
pub mod control;
pub mod device_msg;
pub mod keycodes;
pub mod options;
pub mod packet;

pub use codec::{AudioCodec, VideoCodec};
pub use control::{
    ControlMessage, CopyKey, KeyAction, MotionAction, MouseButtons, Position,
    POINTER_ID_GENERIC_FINGER, POINTER_ID_MOUSE, POINTER_ID_VIRTUAL_FINGER, SEQUENCE_INVALID,
};
pub use device_msg::DeviceMessage;
pub use options::{AudioSource, ServerOptions, VideoSource};
pub use packet::{
    parse_device_name, PacketHeader, SessionMeta, StreamPacket, DEVICE_NAME_FIELD_LEN, HEADER_LEN,
    PACKET_FLAG_CONFIG, PACKET_FLAG_KEY_FRAME, PACKET_FLAG_SESSION,
};

/// Exact `scrcpy-server` version targeted by this protocol implementation.
pub const SCRCPY_SERVER_VERSION: &str = "5.1";

/// Errors returned while decoding protocol frames or device messages.
#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("unknown video codec id: 0x{0:08x}")]
    UnknownVideoCodec(u32),

    #[error("unknown audio codec id: 0x{0:08x}")]
    UnknownAudioCodec(u32),

    #[error("stream explicitly disabled by server (error={error})")]
    StreamDisabled { error: bool },

    #[error("unknown device message type: {0}")]
    UnknownDeviceMessage(u8),

    #[error("payload length {len} exceeds maximum {max}")]
    PayloadTooLarge { len: usize, max: usize },

    #[error("invalid UTF-8 string in protocol message: {0}")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),

    #[error("unexpected end of buffer: needed {needed} bytes, got {available}")]
    UnexpectedEof { needed: usize, available: usize },
}

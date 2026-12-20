//! Device-to-client message decoding matching `DeviceMessageWriter.java` in `scrcpy-server` v5.1.

use crate::ProtoError;

pub const TYPE_CLIPBOARD: u8 = 0;
pub const TYPE_ACK_CLIPBOARD: u8 = 1;
pub const TYPE_UHID_OUTPUT: u8 = 2;

pub const CLIPBOARD_MAX_LEN: usize = (1 << 18) - 5;

/// Messages sent from `scrcpy-server` back to the host client over the control socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceMessage {
    Clipboard(String),
    AckClipboard(u64),
    UhidOutput { id: u16, data: Vec<u8> },
}

impl DeviceMessage {
    /// Parse a single message if enough bytes are buffered; returns `(msg, consumed)`.
    /// Returns `Ok(None)` when more bytes are needed from the socket.
    pub fn parse_from_slice(buf: &[u8]) -> Result<Option<(Self, usize)>, ProtoError> {
        let Some(&msg_type) = buf.first() else {
            return Ok(None);
        };

        match msg_type {
            TYPE_CLIPBOARD => {
                if buf.len() < 5 {
                    return Ok(None);
                }
                let len = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]) as usize;
                if len > CLIPBOARD_MAX_LEN {
                    return Err(ProtoError::PayloadTooLarge {
                        len,
                        max: CLIPBOARD_MAX_LEN,
                    });
                }
                let total = 5 + len;
                if buf.len() < total {
                    return Ok(None);
                }
                let text = String::from_utf8(buf[5..total].to_vec())?;
                Ok(Some((Self::Clipboard(text), total)))
            }
            TYPE_ACK_CLIPBOARD => {
                if buf.len() < 9 {
                    return Ok(None);
                }
                let sequence = u64::from_be_bytes([
                    buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8],
                ]);
                Ok(Some((Self::AckClipboard(sequence), 9)))
            }
            TYPE_UHID_OUTPUT => {
                if buf.len() < 5 {
                    return Ok(None);
                }
                let id = u16::from_be_bytes([buf[1], buf[2]]);
                let len = u16::from_be_bytes([buf[3], buf[4]]) as usize;
                let total = 5 + len;
                if buf.len() < total {
                    return Ok(None);
                }
                Ok(Some((
                    Self::UhidOutput {
                        id,
                        data: buf[5..total].to_vec(),
                    },
                    total,
                )))
            }
            other => Err(ProtoError::UnknownDeviceMessage(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clipboard_message() {
        let mut raw = vec![TYPE_CLIPBOARD];
        raw.extend_from_slice(&5u32.to_be_bytes());
        raw.extend_from_slice(b"world");
        let (msg, n) = DeviceMessage::parse_from_slice(&raw).unwrap().unwrap();
        assert_eq!(n, raw.len());
        assert_eq!(msg, DeviceMessage::Clipboard("world".into()));
    }

    #[test]
    fn handles_partial_ack_message() {
        let raw = [TYPE_ACK_CLIPBOARD, 0, 0, 0];
        assert!(DeviceMessage::parse_from_slice(&raw).unwrap().is_none());
    }

    #[test]
    fn parses_ack_message() {
        let mut raw = vec![TYPE_ACK_CLIPBOARD];
        raw.extend_from_slice(&99u64.to_be_bytes());
        let (msg, n) = DeviceMessage::parse_from_slice(&raw).unwrap().unwrap();
        assert_eq!(n, 9);
        assert_eq!(msg, DeviceMessage::AckClipboard(99));
    }
}

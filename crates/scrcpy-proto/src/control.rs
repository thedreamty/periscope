//! Control message serialization matching `ControlMessageReader.java` in `scrcpy-server` v5.1.

pub const TYPE_INJECT_KEYCODE: u8 = 0;
pub const TYPE_INJECT_TEXT: u8 = 1;
pub const TYPE_INJECT_TOUCH_EVENT: u8 = 2;
pub const TYPE_INJECT_SCROLL_EVENT: u8 = 3;
pub const TYPE_BACK_OR_SCREEN_ON: u8 = 4;
pub const TYPE_EXPAND_NOTIFICATION_PANEL: u8 = 5;
pub const TYPE_EXPAND_SETTINGS_PANEL: u8 = 6;
pub const TYPE_COLLAPSE_PANELS: u8 = 7;
pub const TYPE_GET_CLIPBOARD: u8 = 8;
pub const TYPE_SET_CLIPBOARD: u8 = 9;
pub const TYPE_SET_DISPLAY_POWER: u8 = 10;
pub const TYPE_ROTATE_DEVICE: u8 = 11;
pub const TYPE_OPEN_HARD_KEYBOARD_SETTINGS: u8 = 15;
pub const TYPE_START_APP: u8 = 16;
pub const TYPE_RESET_VIDEO: u8 = 17;
pub const TYPE_CAMERA_SET_TORCH: u8 = 18;
pub const TYPE_CAMERA_ZOOM_IN: u8 = 19;
pub const TYPE_CAMERA_ZOOM_OUT: u8 = 20;
pub const TYPE_RESIZE_DISPLAY: u8 = 21;

pub const INJECT_TEXT_MAX_LENGTH: usize = 300;
pub const CLIPBOARD_TEXT_MAX_LENGTH: usize = (1 << 18) - 14;
pub const SEQUENCE_INVALID: u64 = 0;

/// Special pointer IDs understood by `scrcpy-server`.
pub const POINTER_ID_MOUSE: u64 = u64::MAX; // -1i64
pub const POINTER_ID_GENERIC_FINGER: u64 = u64::MAX - 1; // -2i64
pub const POINTER_ID_VIRTUAL_FINGER: u64 = u64::MAX - 2; // -3i64

/// Android `KeyEvent.ACTION_*` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyAction {
    Down = 0,
    Up = 1,
}

/// Android `MotionEvent.ACTION_*` values used for touch/mouse injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MotionAction {
    Down = 0,
    Up = 1,
    Move = 2,
    HoverMove = 7,
}

/// Android `MotionEvent.BUTTON_*` bitmask constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseButtons(pub i32);

impl MouseButtons {
    pub const NONE: Self = Self(0);
    pub const PRIMARY: Self = Self(1 << 0);
    pub const SECONDARY: Self = Self(1 << 1);
    pub const TERTIARY: Self = Self(1 << 2);
}

/// Copy/cut key sent alongside `GET_CLIPBOARD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CopyKey {
    None = 0,
    Copy = 1,
    Cut = 2,
}

/// Device-space pointer coordinates paired with the reference video frame dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
    pub screen_width: u16,
    pub screen_height: u16,
}

/// Messages sent from the host client to `scrcpy-server` over the control socket.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlMessage {
    InjectKeycode {
        action: KeyAction,
        keycode: i32,
        repeat: i32,
        meta_state: i32,
    },
    InjectText(String),
    InjectTouchEvent {
        action: MotionAction,
        pointer_id: u64,
        position: Position,
        pressure: f32,
        action_button: MouseButtons,
        buttons: MouseButtons,
    },
    InjectScrollEvent {
        position: Position,
        h_scroll: f32,
        v_scroll: f32,
        buttons: MouseButtons,
    },
    BackOrScreenOn {
        action: KeyAction,
    },
    ExpandNotificationPanel,
    ExpandSettingsPanel,
    CollapsePanels,
    GetClipboard {
        copy_key: CopyKey,
    },
    SetClipboard {
        sequence: u64,
        paste: bool,
        text: String,
    },
    SetDisplayPower {
        on: bool,
    },
    RotateDevice,
    OpenHardKeyboardSettings,
    StartApp(String),
    ResetVideo,
    CameraSetTorch {
        on: bool,
    },
    CameraZoomIn,
    CameraZoomOut,
    ResizeDisplay {
        width: u16,
        height: u16,
    },
}

impl ControlMessage {
    /// Serialize the message into big-endian wire bytes expected by `ControlMessageReader`.
    pub fn serialize(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(32);
        match self {
            Self::InjectKeycode {
                action,
                keycode,
                repeat,
                meta_state,
            } => {
                buf.push(TYPE_INJECT_KEYCODE);
                buf.push(*action as u8);
                buf.extend_from_slice(&keycode.to_be_bytes());
                buf.extend_from_slice(&repeat.to_be_bytes());
                buf.extend_from_slice(&meta_state.to_be_bytes());
            }
            Self::InjectText(text) => {
                buf.push(TYPE_INJECT_TEXT);
                let bytes = truncate_utf8(text.as_bytes(), INJECT_TEXT_MAX_LENGTH);
                buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
                buf.extend_from_slice(bytes);
            }
            Self::InjectTouchEvent {
                action,
                pointer_id,
                position,
                pressure,
                action_button,
                buttons,
            } => {
                buf.push(TYPE_INJECT_TOUCH_EVENT);
                buf.push(*action as u8);
                buf.extend_from_slice(&pointer_id.to_be_bytes());
                write_position(&mut buf, *position);
                buf.extend_from_slice(&float_to_u16_fixed_point(*pressure).to_be_bytes());
                buf.extend_from_slice(&action_button.0.to_be_bytes());
                buf.extend_from_slice(&buttons.0.to_be_bytes());
            }
            Self::InjectScrollEvent {
                position,
                h_scroll,
                v_scroll,
                buttons,
            } => {
                buf.push(TYPE_INJECT_SCROLL_EVENT);
                write_position(&mut buf, *position);
                // Wire encoding maps [-16, 16] onto signed 16-bit fixed point [-1, 1].
                buf.extend_from_slice(&float_to_i16_fixed_point(*h_scroll / 16.0).to_be_bytes());
                buf.extend_from_slice(&float_to_i16_fixed_point(*v_scroll / 16.0).to_be_bytes());
                buf.extend_from_slice(&buttons.0.to_be_bytes());
            }
            Self::BackOrScreenOn { action } => {
                buf.push(TYPE_BACK_OR_SCREEN_ON);
                buf.push(*action as u8);
            }
            Self::ExpandNotificationPanel => buf.push(TYPE_EXPAND_NOTIFICATION_PANEL),
            Self::ExpandSettingsPanel => buf.push(TYPE_EXPAND_SETTINGS_PANEL),
            Self::CollapsePanels => buf.push(TYPE_COLLAPSE_PANELS),
            Self::GetClipboard { copy_key } => {
                buf.push(TYPE_GET_CLIPBOARD);
                buf.push(*copy_key as u8);
            }
            Self::SetClipboard {
                sequence,
                paste,
                text,
            } => {
                buf.push(TYPE_SET_CLIPBOARD);
                buf.extend_from_slice(&sequence.to_be_bytes());
                buf.push(u8::from(*paste));
                let bytes = truncate_utf8(text.as_bytes(), CLIPBOARD_TEXT_MAX_LENGTH);
                buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
                buf.extend_from_slice(bytes);
            }
            Self::SetDisplayPower { on } => {
                buf.push(TYPE_SET_DISPLAY_POWER);
                buf.push(u8::from(*on));
            }
            Self::RotateDevice => buf.push(TYPE_ROTATE_DEVICE),
            Self::OpenHardKeyboardSettings => buf.push(TYPE_OPEN_HARD_KEYBOARD_SETTINGS),
            Self::StartApp(name) => {
                buf.push(TYPE_START_APP);
                let bytes = truncate_utf8(name.as_bytes(), u8::MAX as usize);
                buf.push(bytes.len() as u8);
                buf.extend_from_slice(bytes);
            }
            Self::ResetVideo => buf.push(TYPE_RESET_VIDEO),
            Self::CameraSetTorch { on } => {
                buf.push(TYPE_CAMERA_SET_TORCH);
                buf.push(u8::from(*on));
            }
            Self::CameraZoomIn => buf.push(TYPE_CAMERA_ZOOM_IN),
            Self::CameraZoomOut => buf.push(TYPE_CAMERA_ZOOM_OUT),
            Self::ResizeDisplay { width, height } => {
                buf.push(TYPE_RESIZE_DISPLAY);
                buf.extend_from_slice(&width.to_be_bytes());
                buf.extend_from_slice(&height.to_be_bytes());
            }
        }
        buf
    }
}

fn write_position(buf: &mut Vec<u8>, pos: Position) {
    buf.extend_from_slice(&pos.x.to_be_bytes());
    buf.extend_from_slice(&pos.y.to_be_bytes());
    buf.extend_from_slice(&pos.screen_width.to_be_bytes());
    buf.extend_from_slice(&pos.screen_height.to_be_bytes());
}

/// Convert `[0.0, 1.0]` to unsigned 16-bit fixed point matching `Binary.u16FixedPointToFloat`.
pub fn float_to_u16_fixed_point(value: f32) -> u16 {
    let clamped = value.clamp(0.0, 1.0);
    let scaled = clamped * 65536.0;
    if scaled >= 65535.0 {
        0xFFFF
    } else {
        scaled as u16
    }
}

/// Convert `[-1.0, 1.0]` to signed 16-bit fixed point matching `Binary.i16FixedPointToFloat`.
pub fn float_to_i16_fixed_point(value: f32) -> i16 {
    let clamped = value.clamp(-1.0, 1.0);
    let scaled = clamped * 32768.0;
    if scaled >= 32767.0 {
        i16::MAX
    } else if scaled <= -32768.0 {
        i16::MIN
    } else {
        scaled as i16
    }
}

fn truncate_utf8(bytes: &[u8], max_len: usize) -> &[u8] {
    if bytes.len() <= max_len {
        return bytes;
    }
    let mut end = max_len;
    // Walk back over UTF-8 continuation bytes (0b10xx_xxxx).
    while end > 0 && (bytes[end] & 0b1100_0000) == 0b1000_0000 {
        end -= 1;
    }
    &bytes[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_inject_keycode() {
        let msg = ControlMessage::InjectKeycode {
            action: KeyAction::Down,
            keycode: 3, // HOME
            repeat: 0,
            meta_state: 0,
        };
        let bytes = msg.serialize();
        assert_eq!(bytes.len(), 14);
        assert_eq!(bytes[0], TYPE_INJECT_KEYCODE);
        assert_eq!(bytes[1], 0);
        assert_eq!(&bytes[2..6], &3i32.to_be_bytes());
    }

    #[test]
    fn serialize_touch_event_length_and_pressure() {
        let msg = ControlMessage::InjectTouchEvent {
            action: MotionAction::Down,
            pointer_id: POINTER_ID_MOUSE,
            position: Position {
                x: 540,
                y: 1200,
                screen_width: 1080,
                screen_height: 2400,
            },
            pressure: 1.0,
            action_button: MouseButtons::PRIMARY,
            buttons: MouseButtons::PRIMARY,
        };
        let bytes = msg.serialize();
        assert_eq!(bytes.len(), 32);
        assert_eq!(bytes[0], TYPE_INJECT_TOUCH_EVENT);
        assert_eq!(&bytes[2..10], &POINTER_ID_MOUSE.to_be_bytes());
        assert_eq!(&bytes[22..24], &0xFFFFu16.to_be_bytes());
    }

    #[test]
    fn serialize_scroll_event() {
        let msg = ControlMessage::InjectScrollEvent {
            position: Position {
                x: 100,
                y: 200,
                screen_width: 1080,
                screen_height: 2400,
            },
            h_scroll: 0.0,
            v_scroll: -1.0,
            buttons: MouseButtons::NONE,
        };
        let bytes = msg.serialize();
        assert_eq!(bytes.len(), 21);
        assert_eq!(bytes[0], TYPE_INJECT_SCROLL_EVENT);
        assert_eq!(&bytes[13..15], &0i16.to_be_bytes());
        assert_eq!(&bytes[15..17], &(-2048i16).to_be_bytes());
    }

    #[test]
    fn utf8_truncation_keeps_boundary() {
        let s = "привет"; // 12 bytes (2 bytes per cyrillic char)
        let truncated = truncate_utf8(s.as_bytes(), 5);
        assert_eq!(std::str::from_utf8(truncated).unwrap(), "пр");
    }

    #[test]
    fn serialize_set_clipboard() {
        let msg = ControlMessage::SetClipboard {
            sequence: 7,
            paste: true,
            text: "hello".into(),
        };
        let bytes = msg.serialize();
        assert_eq!(bytes[0], TYPE_SET_CLIPBOARD);
        assert_eq!(&bytes[1..9], &7u64.to_be_bytes());
        assert_eq!(bytes[9], 1);
        assert_eq!(&bytes[10..14], &5u32.to_be_bytes());
        assert_eq!(&bytes[14..], b"hello");
    }
}

use gtk4::gdk::{self, Key, ModifierType};
use periscope_scrcpy_proto::keycodes::*;
use periscope_scrcpy_proto::{ControlMessage, KeyAction};

/// Convert a GTK modifier mask to Android `KeyEvent.META_*` flags.
pub fn modifiers_to_android(state: ModifierType) -> i32 {
    let mut meta = 0;
    if state.contains(ModifierType::SHIFT_MASK) {
        meta |= AMETA_SHIFT_ON;
    }
    if state.contains(ModifierType::CONTROL_MASK) {
        meta |= AMETA_CTRL_ON;
    }
    if state.contains(ModifierType::ALT_MASK) {
        meta |= AMETA_ALT_ON;
    }
    if state.contains(ModifierType::SUPER_MASK) || state.contains(ModifierType::META_MASK) {
        meta |= AMETA_META_ON;
    }
    meta
}

/// Map a GDK keyval into a `ControlMessage` (either keycode or UTF-8 text injection).
pub fn key_event_to_control(
    keyval: Key,
    state: ModifierType,
    action: KeyAction,
) -> Option<ControlMessage> {
    let meta_state = modifiers_to_android(state);
    let has_shortcut_mod =
        state.contains(ModifierType::CONTROL_MASK) || state.contains(ModifierType::ALT_MASK);

    if let Some(keycode) = special_keycode(keyval) {
        return Some(ControlMessage::InjectKeycode {
            action,
            keycode,
            repeat: 0,
            meta_state,
        });
    }

    // ASCII letters and digits with modifiers go through keycodes (e.g. Ctrl+C, Ctrl+V).
    if has_shortcut_mod {
        if let Some(keycode) = ascii_keycode(keyval) {
            return Some(ControlMessage::InjectKeycode {
                action,
                keycode,
                repeat: 0,
                meta_state,
            });
        }
    }

    // Printable Unicode text (including Cyrillic and emoji!) is sent cleanly via InjectText on press.
    if action == KeyAction::Down && !has_shortcut_mod {
        if let Some(ch) = keyval.to_unicode() {
            if !ch.is_control() {
                return Some(ControlMessage::InjectText(ch.to_string()));
            }
        }
    }

    // Fallback for plain ASCII keys on key release so modifiers stay balanced.
    if let Some(keycode) = ascii_keycode(keyval) {
        if !has_shortcut_mod {
            return Some(ControlMessage::InjectKeycode {
                action,
                keycode,
                repeat: 0,
                meta_state,
            });
        }
    }

    let _ = gdk::Key::VoidSymbol;
    None
}

fn special_keycode(key: Key) -> Option<i32> {
    match key {
        Key::Return | Key::KP_Enter => Some(AKEYCODE_ENTER),
        Key::BackSpace => Some(AKEYCODE_DEL),
        Key::Delete | Key::KP_Delete => Some(AKEYCODE_FORWARD_DEL),
        Key::Tab | Key::ISO_Left_Tab => Some(AKEYCODE_TAB),
        Key::Escape => Some(AKEYCODE_ESCAPE),
        Key::Up | Key::KP_Up => Some(AKEYCODE_DPAD_UP),
        Key::Down | Key::KP_Down => Some(AKEYCODE_DPAD_DOWN),
        Key::Left | Key::KP_Left => Some(AKEYCODE_DPAD_LEFT),
        Key::Right | Key::KP_Right => Some(AKEYCODE_DPAD_RIGHT),
        Key::Home | Key::KP_Home => Some(AKEYCODE_MOVE_HOME),
        Key::End | Key::KP_End => Some(AKEYCODE_MOVE_END),
        Key::Page_Up | Key::KP_Page_Up => Some(AKEYCODE_PAGE_UP),
        Key::Page_Down | Key::KP_Page_Down => Some(AKEYCODE_PAGE_DOWN),
        Key::space | Key::KP_Space => Some(AKEYCODE_SPACE),
        Key::Menu => Some(AKEYCODE_MENU),
        Key::AudioRaiseVolume => Some(AKEYCODE_VOLUME_UP),
        Key::AudioLowerVolume => Some(AKEYCODE_VOLUME_DOWN),
        _ => None,
    }
}

fn ascii_keycode(key: Key) -> Option<i32> {
    let ch = key.to_unicode()?;
    match ch.to_ascii_lowercase() {
        'a'..='z' => Some(AKEYCODE_A + (ch.to_ascii_lowercase() as i32 - 'a' as i32)),
        '0'..='9' => Some(AKEYCODE_0 + (ch as i32 - '0' as i32)),
        ',' => Some(AKEYCODE_COMMA),
        '.' => Some(AKEYCODE_PERIOD),
        '-' => Some(AKEYCODE_MINUS),
        '=' => Some(AKEYCODE_EQUALS),
        '[' => Some(AKEYCODE_LEFT_BRACKET),
        ']' => Some(AKEYCODE_RIGHT_BRACKET),
        '\\' => Some(AKEYCODE_BACKSLASH),
        ';' => Some(AKEYCODE_SEMICOLON),
        '\'' => Some(AKEYCODE_APOSTROPHE),
        '/' => Some(AKEYCODE_SLASH),
        '`' => Some(AKEYCODE_GRAVE),
        _ => None,
    }
}

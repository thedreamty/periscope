use serde::{Deserialize, Serialize};
use std::sync::RwLock;

/// User-facing language preference stored in settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    Auto,
    En,
    Ru,
}

impl Language {
    pub const fn index(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::En => 1,
            Self::Ru => 2,
        }
    }

    pub const fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::En,
            2 => Self::Ru,
            _ => Self::Auto,
        }
    }

    pub fn resolve(self) -> Lang {
        match self {
            Self::Auto => detect_system_lang(),
            Self::En => Lang::En,
            Self::Ru => Lang::Ru,
        }
    }
}

/// Effective runtime language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
}

static CURRENT_LANG: RwLock<Lang> = RwLock::new(Lang::En);

pub fn init(pref: Language) {
    set(pref);
}

pub fn set(pref: Language) {
    if let Ok(mut guard) = CURRENT_LANG.write() {
        *guard = pref.resolve();
    }
}

pub fn current() -> Lang {
    CURRENT_LANG.read().map(|g| *g).unwrap_or(Lang::En)
}

pub fn is_ru() -> bool {
    current() == Lang::Ru
}

/// Return the English or Russian string depending on the active language.
pub fn tr<'a>(en: &'a str, ru: &'a str) -> &'a str {
    if is_ru() {
        ru
    } else {
        en
    }
}

/// Parse a POSIX locale tag (e.g. `ru_RU.UTF-8`, `ru`) into a supported `Lang`.
pub fn parse_locale(locale: &str) -> Option<Lang> {
    let normalized = locale.trim().to_ascii_lowercase();
    if normalized.is_empty() || normalized == "c" || normalized == "posix" {
        return None;
    }
    if normalized.starts_with("ru") {
        Some(Lang::Ru)
    } else {
        Some(Lang::En)
    }
}

pub fn detect_system_lang() -> Lang {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            if let Some(lang) = parse_locale(&val) {
                return lang;
            }
        }
    }
    Lang::En
}

pub fn device_count_label(count: usize) -> String {
    if is_ru() {
        match count {
            0 => String::new(),
            1 => "1 устройство".to_string(),
            2..=4 => format!("{count} устройства"),
            n => format!("{n} устройств"),
        }
    } else {
        match count {
            0 => String::new(),
            1 => "1 device".to_string(),
            n => format!("{n} devices"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_russian_and_english_locales() {
        assert_eq!(parse_locale("ru_RU.UTF-8"), Some(Lang::Ru));
        assert_eq!(parse_locale("ru"), Some(Lang::Ru));
        assert_eq!(parse_locale("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(parse_locale("C"), None);
        assert_eq!(parse_locale(""), None);
    }

    #[test]
    fn russian_pluralization() {
        set(Language::Ru);
        assert_eq!(device_count_label(1), "1 устройство");
        assert_eq!(device_count_label(3), "3 устройства");
        assert_eq!(device_count_label(5), "5 устройств");
        set(Language::En);
        assert_eq!(device_count_label(1), "1 device");
        assert_eq!(device_count_label(3), "3 devices");
    }
}

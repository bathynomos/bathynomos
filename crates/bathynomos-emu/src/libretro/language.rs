//! The language a core is told the player speaks.

use std::ffi::c_uint;

use super::ffi;

/// A language, as libretro numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language(c_uint);

impl Language {
    pub(super) fn as_raw(self) -> c_uint {
        self.0
    }
}

impl Default for Language {
    fn default() -> Language {
        Language(ffi::LANGUAGE_ENGLISH)
    }
}

/// The language of a code such as `fr`; `pt` is that of Brazil, as the interface has it. One that no console here has is English.
impl From<&str> for Language {
    fn from(code: &str) -> Language {
        Language(match code {
            "de" => ffi::LANGUAGE_GERMAN,
            "es" => ffi::LANGUAGE_SPANISH,
            "fr" => ffi::LANGUAGE_FRENCH,
            "it" => ffi::LANGUAGE_ITALIAN,
            "ja" => ffi::LANGUAGE_JAPANESE,
            "ko" => ffi::LANGUAGE_KOREAN,
            "nl" => ffi::LANGUAGE_DUTCH,
            "pt" => ffi::LANGUAGE_PORTUGUESE_BRAZIL,
            "ru" => ffi::LANGUAGE_RUSSIAN,
            "zh" | "zh-CN" => ffi::LANGUAGE_CHINESE_SIMPLIFIED,
            "zh-TW" => ffi::LANGUAGE_CHINESE_TRADITIONAL,
            _ => ffi::LANGUAGE_ENGLISH,
        })
    }
}

//! 화면에 보이는 글의 언어. 한국어, 영어, 일본어를 고를 수 있다.
//!
//! 글은 쓰는 자리에 세 언어를 나란히 적는다(`tr!("한국어", "English", "日本語")`). 따로 번역 파일을
//! 두지 않는 것은, 글이 많지 않고 고칠 때 세 언어를 한 자리에서 함께 보는 편이 빠뜨리지 않기 때문이다.
//!
//! 고른 언어는 이 PC 의 설정 파일(`bm_ops::settings`)에 `"language"` 로 저장한다. 저장한 값이
//! 없으면 Windows 의 표시 언어를 따른다(한국어, 일본어가 아니면 영어).
//!
//! 키보드에서 받은 오류 글 가운데 아래 크레이트(`bm-core`, `bm-ops`, `bm-hid`)가 만든 것은 아직
//! 한국어로만 나온다.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
    Ja,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Ko, Lang::En, Lang::Ja];

    /// 설정 파일에 쓰는 이름.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|lang| lang.code().eq_ignore_ascii_case(code.trim()))
    }

    /// 고르는 목록에 보이는 이름. 어느 언어로 보고 있든 그 언어 자신의 이름으로 쓴다.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Ko => "한국어",
            Lang::En => "English",
            Lang::Ja => "日本語",
        }
    }

    fn index(self) -> u8 {
        match self {
            Lang::Ko => 0,
            Lang::En => 1,
            Lang::Ja => 2,
        }
    }
}

/// 지금 언어.
pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Ja,
        _ => Lang::Ko,
    }
}

/// 언어를 바꾼다. 다음에 그리는 화면부터 바뀐다.
pub fn set_lang(lang: Lang) {
    CURRENT.store(lang.index(), Ordering::Relaxed);
}

/// OS 의 표시 언어. 한국어, 일본어가 아니면 영어.
pub fn system_lang() -> Lang {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: 인자가 없고 언어 번호 하나를 돌려주는 Windows API 다.
        let language_id = unsafe { GetUserDefaultUILanguage() };
        // 아래 10비트가 주 언어다. 0x12 한국어, 0x11 일본어.
        match language_id & 0x3FF {
            0x12 => Lang::Ko,
            0x11 => Lang::Ja,
            _ => Lang::En,
        }
    }
    #[cfg(not(windows))]
    {
        let locale = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).unwrap_or_default();
        if locale.starts_with("ko") {
            Lang::Ko
        } else if locale.starts_with("ja") {
            Lang::Ja
        } else {
            Lang::En
        }
    }
}

/// 지금 언어로 고정된 글 하나를 고른다. `&'static str` 이 필요한 자리에 쓴다.
pub fn pick(ko: &'static str, en: &'static str, ja: &'static str) -> &'static str {
    match lang() {
        Lang::Ko => ko,
        Lang::En => en,
        Lang::Ja => ja,
    }
}

/// 지금 언어로 글을 고른다. 세 글은 `format!` 과 같은 모양이고, 결과는 `String` 이다.
///
/// ```ignore
/// ui.label(tr!("키보드 {count}대", "{count} keyboards", "キーボード {count} 台"));
/// ```
macro_rules! tr {
    ($ko:literal, $en:literal, $ja:literal $(,)?) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::Ko => format!($ko),
            $crate::i18n::Lang::En => format!($en),
            $crate::i18n::Lang::Ja => format!($ja),
        }
    };
    ($ko:literal, $en:literal, $ja:literal, $($arg:tt)+) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::Ko => format!($ko, $($arg)+),
            $crate::i18n::Lang::En => format!($en, $($arg)+),
            $crate::i18n::Lang::Ja => format!($ja, $($arg)+),
        }
    };
}
pub(crate) use tr;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
        assert_eq!(Lang::from_code(" JA "), Some(Lang::Ja));
        assert_eq!(Lang::from_code("fr"), None);
    }
}

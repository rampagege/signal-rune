//! The interface in Chinese or English: Chinese for a Chinese system, English otherwise, or
//! as chosen in Settings. Each string sits at its call site in both languages:
//! `tr!("搜索", "Search")` for fixed text, `trf!("{n} 条未读消息", "{n} unread")` to format.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Whether the interface is in English now.
pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Follow the choice in Settings (`None`: the system's language).
pub fn apply(choice: crate::prefs::Language) {
    use crate::prefs::Language;
    let english = match choice {
        Language::Chinese => false,
        Language::English => true,
        Language::System => !system_is_chinese(),
    };
    // `SR_LANG=en` / `zh` overrides (snapshots, checking a translation).
    let english = match std::env::var("SR_LANG").as_deref() {
        Ok("en") => true,
        Ok("zh") => false,
        _ => english,
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

/// The first language macOS prefers is a Chinese one.
pub fn system_is_chinese() -> bool {
    rune_i18n::system_languages().first().is_none_or(|l| l.to_ascii_lowercase().starts_with("zh"))
}

/// An English count with its noun: "1 day", "3 days".
pub fn count(n: impl Into<u64>, one: &str, many: &str) -> String {
    let n = n.into();
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Fixed text in both languages.
#[macro_export]
macro_rules! tr {
    ($zh:literal, $en:literal) => {
        if $crate::i18n::en() { $en } else { $zh }
    };
}

/// Formatted text in both languages (both see the same `{names}` in scope).
#[macro_export]
macro_rules! trf {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::en() { format!($en $(, $arg)*) } else { format!($zh $(, $arg)*) }
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_format_with_captured_names() {
        let n = 3;
        super::ENGLISH.store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(crate::trf!("{n} 条未读消息", "{n} unread"), "3 条未读消息");
        assert_eq!(crate::tr!("搜索", "Search"), "搜索");
        super::ENGLISH.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(crate::trf!("{n} 条未读消息", "{n} unread"), "3 unread");
        assert_eq!(crate::tr!("搜索", "Search"), "Search");
        super::ENGLISH.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

//! The interface in Chinese or English: Chinese for a Chinese system, English otherwise, or
//! as chosen in Settings. Each string sits at its call site in both languages:
//! `tr!("搜索", "Search")` for fixed text, `trf!("{n} 条未读消息", "{n} unread")` to format.

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Whether the interface is in English now.
pub fn en() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Rune's own words (a text field's menu, a picture's, the macOS menu bar's) in the interface
/// language: English is Rune's, the Chinese is macOS's.
pub fn name_runes_words() {
    rune::set_labels(|label| {
        use rune::Label as L;
        if en() {
            return None;
        }
        let word = match label {
            L::Cut => "剪切",
            L::Copy => "复制",
            L::Paste => "粘贴",
            L::SelectAll => "全选",
            L::Undo => "撤销",
            L::Redo => "重做",
            L::LearnSpelling => "学习拼写",
            L::NoGuesses => "没有拼写建议",
            L::Spellcheck => "检查拼写",
            L::SpellcheckLanguages => "拼写检查语言",
            L::OpenLink => "打开链接",
            L::CopyLink => "复制链接",
            L::SaveImageAs => "图片另存为…",
            L::CopyImage => "复制图片",
            L::CopyImageAddress => "复制图片地址",
            L::Minimize => "最小化",
            L::Zoom => "缩放",
            L::Close => "关闭",
            L::BringAllToFront => "前置全部窗口",
            L::StartDictation => "开始听写…",
            L::EmojiAndSymbols => "表情与符号",
            L::Services => "服务",
            L::HideOthers => "隐藏其他",
            L::ShowAll => "全部显示",
            L::About(app) => return Some(format!("关于 {app}")),
            L::Hide(app) => return Some(format!("隐藏 {app}")),
            L::Quit(app) => return Some(format!("退出 {app}")),
            L::Menu("Edit") => "编辑",
            L::Menu("Window") => "窗口",
            _ => return None,
        };
        Some(word.to_string())
    });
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
    /// (One test: the language is the whole process's.) Rune's own words follow it too.
    #[test]
    fn both_languages_format_with_captured_names() {
        use rune::Label as L;
        super::name_runes_words();
        let n = 3;
        super::ENGLISH.store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(crate::trf!("{n} 条未读消息", "{n} unread"), "3 条未读消息");
        assert_eq!(crate::tr!("搜索", "Search"), "搜索");
        assert_eq!((rune::labels::label(L::CopyImage), rune::labels::label(L::Paste)), ("复制图片".to_string(), "粘贴".to_string()));
        assert_eq!(rune::labels::label(L::Quit("sr")), "退出 sr");
        super::ENGLISH.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(crate::trf!("{n} 条未读消息", "{n} unread"), "3 unread");
        assert_eq!(crate::tr!("搜索", "Search"), "Search");
        assert_eq!(rune::labels::label(L::CopyImage), "Copy Image");
        super::ENGLISH.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

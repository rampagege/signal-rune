//! The chat list in a one-column (narrow) window: it and the chat take each other's place.

use super::*;

fn narrow() -> State {
    let s = State::default();
    s.window_size.set((520.0, 720.0));
    s
}

/// Back to the list, then a click on the chat that was open: the chat shows again (0.1.10
/// left the list there, since the chat was "already selected").
#[test]
fn the_open_chat_comes_back_from_the_list() {
    let mut s = narrow();
    s.selected = Some("a".into());
    assert!(s.one_column() && !s.list_shown(), "a narrow window shows the chat alone");
    s.show_list();
    assert!(s.list_shown(), "back: the list in the chat's place");
    s.select("a");
    assert!(!s.list_shown(), "a click on the same chat goes back to it");
}

/// Nothing open: the list is all there is to show, whatever was chosen before.
#[test]
fn no_chat_open_shows_the_list() {
    let mut s = narrow();
    assert!(s.list_shown());
    s.window_size.set((1100.0, 720.0));
    s.prefs.sidebar_hidden = true;
    assert!(s.list_shown());
    s.selected = Some("a".into());
    assert!(!s.list_shown(), "put away beside an open chat");
}

/// Starting up and connected: nothing beside the title. Trouble: the status, as a warning.
#[test]
fn only_trouble_shows_beside_the_title() {
    let mut s = State::default();
    assert_eq!(s.conn_warning(), None, "starting up");
    for fine in ["在线", "在线 · 已同步", "Online", "Online · synced", ""] {
        s.status = fine.into();
        assert_eq!(s.conn_warning(), None, "{fine}");
    }
    s.status = "连接断开，正在重连…".into();
    assert_eq!(s.conn_warning(), Some("连接断开，正在重连…"));
}

/// Tests (and headless runs) never reach the person's files: what sits beside the store is
/// somewhere that doesn't exist, so a setting saved in a test goes nowhere.
#[test]
fn tests_keep_off_the_persons_files() {
    let store = crate::backend::store_path();
    assert!(store.starts_with(std::env::temp_dir()), "{}", store.display());
    assert!(!store.parent().unwrap().exists());
    let mut p = crate::prefs::Prefs::default();
    p.look = "forest".into();
    p.save();
    assert_eq!(crate::prefs::Prefs::load().look, "default", "nothing was written");
}

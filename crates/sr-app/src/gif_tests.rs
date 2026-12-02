//! GIFs loop in their bubbles while sr has focus, as Signal's do: the ones near the screen,
//! nearest first; in the background they pause; a chat opened again plays them again.

use super::*;

/// A chat of `n` GIF messages whose files are here already (as after a download): row
/// `i + 1` shows `keys[i]`.
fn open(s: &mut State, thread: &str, n: usize) -> Vec<String> {
    let mut keys = Vec::new();
    let mut msgs = Vec::new();
    for i in 0..n {
        let mut a = Att::from_path(std::path::Path::new("/nowhere/gif.mp4"), 0);
        a.key = format!("{thread}-{i}");
        a.local = None;
        a.kind = model::AttKind::Video;
        a.gif = true;
        a.dims = Some((200, 150));
        s.media_files.insert(a.key.clone(), format!("/nowhere/{i}.mp4").into());
        keys.push(a.key.clone());
        msgs.push(Msg { id: format!("{thread}-m{i}"), ts: 1 + i as u64, sender: "me".into(), sender_aci: "me".into(), mine: true, body: String::new(), atts: vec![a], quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
    }
    s.read_marks.insert(thread.to_string(), u64::MAX);
    s.selected = Some(thread.to_string());
    s.apply(Event::History { thread: thread.to_string(), msgs });
    keys
}

fn playing(s: &State) -> usize {
    s.gifs.values().filter(|p| p.is_playing()).count()
}

#[test]
fn gifs_on_screen_play_nearest_first() {
    let mut s = State::default();
    let keys = open(&mut s, "g:a", 40);
    s.rows_visible(37..41);
    assert_eq!(s.gifs.len(), MAX_GIFS);
    assert_eq!(playing(&s), MAX_GIFS);
    for key in &keys[36..40] {
        assert!(s.gifs.contains_key(key), "{key} on screen plays");
    }
    // Scrolled up: the ones left behind go, the ones now on screen play.
    s.rows_visible(1..5);
    for key in &keys[0..4] {
        assert!(s.gifs.contains_key(key), "{key} on screen plays");
    }
    assert!(!s.gifs.contains_key(&keys[39]));
}

#[test]
fn gifs_pause_while_sr_is_in_the_background() {
    let mut s = State::default();
    let keys = open(&mut s, "g:a", 3);
    s.focused = false;
    s.sync_gifs();
    assert_eq!(s.gifs.len(), 0, "none start in the background");
    s.focused = true;
    s.rows_visible(1..4);
    assert_eq!(playing(&s), 3);
    s.focused = false;
    s.sync_gifs();
    assert_eq!((s.gifs.len(), playing(&s)), (3, 0), "paused where they are");
    s.focused = true;
    s.sync_gifs();
    assert_eq!(playing(&s), 3);
    assert!(keys.iter().all(|k| s.gifs.contains_key(k)));
}

#[test]
fn a_chat_opened_again_plays_its_gifs_again() {
    let mut s = State::default();
    open(&mut s, "g:a", 2);
    s.rows_visible(1..3);
    assert_eq!(playing(&s), 2);
    open(&mut s, "g:b", 1);
    s.rows_visible(1..2);
    // Back to the first chat: its files are here, so they play without a download.
    s.select("g:a");
    let keys = open(&mut s, "g:a", 2);
    s.rows_visible(1..3);
    assert!(keys.iter().all(|k| s.gifs.contains_key(k)));
    assert_eq!(playing(&s), 2);
}

#[test]
fn a_gif_from_the_picker_is_one() {
    let a = model::Att::from_pointer(&presage::proto::AttachmentPointer { content_type: Some("video/mp4".into()), flags: Some(8), ..Default::default() }, false);
    assert!(a.is_gif());
    let v = model::Att::from_pointer(&presage::proto::AttachmentPointer { content_type: Some("video/mp4".into()), ..Default::default() }, false);
    assert!(!v.is_gif());
}

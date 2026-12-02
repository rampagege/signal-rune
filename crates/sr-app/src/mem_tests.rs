//! Memory stays bounded: what the UI holds follows what is on screen, not how long a chat is
//! or how many chats were opened. A change that keeps pictures, bytes or players around
//! (as 0.1.4 did: every picture of every chat opened, decoded whole) fails here.

use std::sync::Arc;

use super::*;

/// A PNG, different for each `seed` (so no two share a decode).
fn png(w: u32, h: u32, seed: usize) -> Vec<u8> {
    let seed = seed as u32;
    let img = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x ^ seed) as u8, y.wrapping_add(seed) as u8, seed as u8, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("encode");
    out.into_inner()
}

/// The app with an image cache and a throwaway disk cache, and no backend: an attachment a
/// row asks for comes straight from the disk cache, as the backend would answer.
fn app() -> State {
    State { image_cache: Some(rune::ImageCache::new(Arc::new(|| {}))), disk: cache::Cache::scratch(), ..State::default() }
}

/// Open chat `thread` with `n` messages of one `w` × `h` photo each, downloaded into the disk
/// cache only (as a prefetch leaves them). The photos' keys, oldest first: row `i + 1` shows
/// `keys[i]`.
fn open(s: &mut State, thread: &str, n: usize, (w, h): (u32, u32)) -> Vec<String> {
    let mut keys = Vec::new();
    let mut msgs = Vec::new();
    for i in 0..n {
        let mut a = Att::from_path(std::path::Path::new("/nowhere/photo.png"), 0);
        a.key = format!("{thread}-{i}");
        a.local = None;
        a.dims = Some((w, h));
        a.pointer = Some(Default::default());
        s.disk.as_ref().expect("scratch cache").put(&a.key, &png(w, h, i));
        keys.push(a.key.clone());
        // Mine, so opening the chat marks nothing read (which would be saved to disk).
        msgs.push(Msg { id: format!("{thread}-m{i}"), ts: 1 + i as u64, sender: "me".into(), sender_aci: "me".into(), mine: true, body: String::new(), atts: vec![a], quote: None, preview: None, reactions: Vec::new(), status: Status::Read, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None });
    }
    s.prefs.auto_download_images = true;
    s.read_marks.insert(thread.to_string(), u64::MAX);
    s.selected = Some(thread.to_string());
    s.apply(Event::History { thread: thread.to_string(), msgs });
    keys
}

/// Rows on screen in these tests, and the most the app may then hold: those and the rows kept
/// built around them (`rows_visible`).
const SCREEN: usize = 4;
const HELD: usize = SCREEN + 2 * (2 * SCREEN + 2);

#[test]
fn opening_a_chat_loads_nothing() {
    let mut s = app();
    open(&mut s, "g:a", 300, (64, 48));
    let m = s.memory();
    assert_eq!((m.pictures.0, m.bytes.0, m.messages), (0, 0, 300), "{m:?}");
}

#[test]
fn memory_follows_the_screen_not_the_chat() {
    let mut s = app();
    let keys = open(&mut s, "g:a", 300, (64, 48));
    let mut most = 0;
    // From the newest to the oldest and back, a screen at a time.
    let up = (1..=300 - SCREEN + 1).rev().step_by(SCREEN);
    let down = (1..=300 - SCREEN + 1).step_by(SCREEN);
    for top in up.chain(down) {
        s.rows_visible(top..top + SCREEN);
        let m = s.memory();
        assert!(m.pictures.0 <= HELD && m.bytes.0 <= HELD, "rows from {top}: {m:?}");
        for key in &keys[top - 1..top - 1 + SCREEN] {
            assert!(s.images.contains_key(key) && s.blobs.contains_key(key), "row on screen has its picture ({key})");
        }
        most = most.max(m.pictures.0);
    }
    assert!(most > SCREEN, "rows around the screen are ready before they scroll in");
    // 300 pictures passed by; only the last screen's neighbourhood is held.
    assert!(s.memory().pictures.0 <= HELD);
}

#[test]
fn pictures_decode_no_larger_than_they_draw() {
    let mut s = app();
    let keys = open(&mut s, "g:a", 1, (1600, 1200));
    s.rows_visible(1..2);
    let img = s.images.get(&keys[0]).expect("decoding");
    let [w, h] = img.wait().expect("decodes");
    let side = (PHOTO_PT * 2.0) as u32;
    assert!(w.max(h) <= side, "{w} × {h}");
    // With its smaller copies (a third more), still far from the 7.7 MB the whole picture takes.
    assert!(img.decoded_bytes() <= (side * side * 4) as usize * 4 / 3 + 1024, "{}", img.decoded_bytes());

    // The viewer takes the whole picture while it shows it, and lets it go.
    s.view_image(&keys[0]);
    let full = s.viewer.as_ref().and_then(|v| v.full.as_ref()).expect("whole picture asked for");
    assert_eq!(full.wait(), Ok([1600, 1200]));
    s.close_viewer();
    assert!(s.viewer.is_none());
    assert_eq!(s.memory().pictures.0, 1, "only the row's own");
}

#[test]
fn leaving_a_chat_leaves_nothing_of_it() {
    let mut s = app();
    let a = open(&mut s, "g:a", 40, (64, 48));
    s.rows_visible(30..34);
    assert!(s.memory().pictures.0 >= SCREEN);
    let b = open(&mut s, "g:b", 40, (64, 48));
    for key in &a {
        assert!(!s.images.contains_key(key) && !s.blobs.contains_key(key) && !s.thumbs.contains_key(key) && !s.gifs.contains_key(key), "{key} outlived its chat");
    }
    s.rows_visible(37..41);
    let m = s.memory();
    assert!(m.pictures.0 >= SCREEN && m.pictures.0 <= HELD, "{m:?}");
    assert!(s.images.keys().all(|k| b.contains(k)));
}

#[test]
fn back_and_forth_between_chats_does_not_add_up() {
    let mut s = app();
    let mut high = 0;
    for round in 0..6 {
        for thread in ["g:a", "g:b", "g:c"] {
            open(&mut s, thread, 60, (64, 48));
            s.rows_visible(57..61);
            s.rows_visible(20..24);
            let m = s.memory();
            assert!(m.pictures.0 <= HELD && m.bytes.0 <= HELD, "round {round}, {thread}: {m:?}");
            high = high.max(m.bytes.1);
        }
    }
    assert!(s.memory().bytes.1 <= high);
}

#[test]
fn without_a_disk_cache_bytes_stay_but_pictures_still_go() {
    let mut s = app();
    let keys = open(&mut s, "g:a", 60, (64, 48));
    // No disk cache (the Keychain refused): bytes can't be read back, so they are kept.
    let all: Vec<(String, Vec<u8>)> = keys.iter().map(|k| (k.clone(), s.disk.as_ref().unwrap().get(k).unwrap())).collect();
    s.disk = None;
    for (k, bytes) in all {
        s.blobs.insert(k, bytes.into());
    }
    s.rows_visible(57..61);
    s.rows_visible(1..5);
    let m = s.memory();
    assert_eq!(m.bytes.0, 60, "{m:?}");
    assert!(m.pictures.0 <= HELD, "{m:?}");
}

#[test]
fn faces_decode_at_the_size_they_show() {
    let mut s = app();
    s.apply(Event::Avatar { key: "c:x".into(), bytes: png(640, 640, 1) });
    let [w, h] = s.avatars["c:x"].wait().expect("decodes");
    assert!(w.max(h) <= (AVATAR_PT * 2.0) as u32, "{w} × {h}");
}

#[test]
fn the_picker_decodes_stickers_only_while_it_shows_them() {
    let mut s = app();
    for i in 0..30 {
        s.apply(Event::StickerImage { key: format!("st{i}"), bytes: png(256, 256, i) });
    }
    assert_eq!((s.memory().pictures.0, s.memory().stickers.0), (0, 30), "none decoded as they arrive");
    // Open, three cells built and one held large.
    s.emoji_open = true;
    s.mount_images(["st0", "st1", "st2", "big:st0"]);
    while s.decode_mounted() {}
    assert_eq!(s.memory().pictures.0, 4);
    let [w, h] = s.images["st1"].wait().expect("decodes");
    assert!(w.max(h) <= (STICKER_PT * 2.0) as u32, "{w} × {h}");
    assert_eq!(s.images["big:st0"].wait(), Ok([256, 256]), "the held one is whole");
    // Closed: decoded ones go, bytes stay.
    s.close_picker();
    s.release_picker();
    assert_eq!((s.memory().pictures.0, s.memory().stickers.0), (0, 30));
}

#[test]
fn what_is_not_the_chats_is_not_let_go() {
    let mut s = app();
    // A GIF search still, and a staged picture's thumbnail.
    s.gif_landed("still:abc", png(64, 48, 7));
    s.store_bytes("local:/nowhere/staged.png".into(), png(64, 48, 8).into(), true);
    open(&mut s, "g:a", 40, (64, 48));
    s.rows_visible(37..41);
    s.rows_visible(1..5);
    assert!(s.images.contains_key("gifstill:abc"), "the GIF picker's still");
    assert!(s.images.contains_key("local:/nowhere/staged.png") && s.blobs.contains_key("local:/nowhere/staged.png"), "the staged picture");
}

#[test]
fn the_media_grid_decodes_small_and_lets_go() {
    let mut s = app();
    let keys = open(&mut s, "g:a", 30, (800, 600));
    // The details page's grid: a cell per picture, read from the disk cache, small.
    s.details_open = true;
    let cells: Vec<String> = keys.iter().map(|k| format!("grid:{k}")).collect();
    s.mount_images(cells.iter().map(String::as_str));
    while s.decode_mounted() {}
    assert_eq!(s.memory().pictures.0, 30);
    let [w, h] = s.images[&cells[0]].wait().expect("decodes");
    assert!(w.max(h) <= (GRID_PT * 2.0) as u32, "{w} × {h}");
    assert_eq!(s.memory().bytes.0, 0, "cells don't keep their bytes");
    // Back to the messages: the cells go.
    s.details_open = false;
    s.rows_visible(27..31);
    assert!(s.images.keys().all(|k| !k.starts_with("grid:")));
    assert!(s.memory().pictures.0 <= HELD);
}

#[test]
fn a_sent_sticker_stays_drawn_when_the_picker_closes() {
    let mut s = app();
    open(&mut s, "g:a", 3, (64, 48));
    s.rows_visible(1..4);
    let st = model::StickerRef { pack_id: "p".into(), pack_key: "k".into(), id: 1, emoji: String::new() };
    s.apply(Event::StickerImage { key: st.key(), bytes: png(256, 256, 1) });
    // Picked from the open picker: its cell decoded, then sent and drawn in the chat.
    s.emoji_open = true;
    s.mount_images([st.key().as_str()]);
    while s.decode_mounted() {}
    s.send_sticker(st.clone());
    s.rows_visible(2..5);
    assert!(s.images.contains_key(&st.key()), "the sent sticker draws");
    // The picker's decoded stickers go; the chat's sticker is the same picture and stays.
    s.release_picker();
    assert!(s.images.contains_key(&st.key()), "the sent sticker still draws");
}

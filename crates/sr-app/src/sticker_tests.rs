//! A sticker in a chat opens its pack, as Signal's "表情包" preview: the message keeps which
//! pack it came from, the preview fills in as the pack arrives, and its pictures stay decoded
//! while it shows.

use std::sync::Arc;

use super::*;
use presage::proto::{AttachmentPointer, DataMessage, data_message};

fn png(seed: u8) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(64, 64, |_, _| image::Rgba([seed, 0, 0, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).expect("encode");
    out.into_inner()
}

fn st(id: u32) -> model::StickerRef {
    model::StickerRef { pack_id: "ab".into(), pack_key: "cd".into(), id, emoji: String::new() }
}

fn pack() -> model::PackView {
    model::PackView { id: "ab".into(), title: "Pack".into(), author: "Someone".into(), cover: Some(st(0)), stickers: (0..3).map(st).collect(), installed: true }
}

#[test]
fn a_sticker_message_knows_its_pack() {
    let dm = DataMessage {
        sticker: Some(data_message::Sticker {
            pack_id: Some(vec![0xab]),
            pack_key: Some(vec![0xcd]),
            sticker_id: Some(7),
            emoji: Some("🙂".into()),
            data: Some(AttachmentPointer { digest: Some(vec![1, 2]), ..Default::default() }),
        }),
        ..Default::default()
    };
    let atts = model::atts_of(&dm);
    assert_eq!(atts.len(), 1);
    assert_eq!(atts[0].kind, model::AttKind::Sticker);
    assert_eq!(atts[0].sticker, Some(model::StickerRef { pack_id: "ab".into(), pack_key: "cd".into(), id: 7, emoji: "🙂".into() }));
    // A photo has none.
    let photo = DataMessage { attachments: vec![AttachmentPointer { content_type: Some("image/png".into()), ..Default::default() }], ..Default::default() };
    assert_eq!(model::atts_of(&photo)[0].sticker, None);
}

#[test]
fn the_preview_fills_in_as_the_pack_arrives() {
    let mut s = State::default();
    s.open_sticker_pack(&st(1));
    let pv = s.sticker_pack.as_ref().expect("open");
    assert!(pv.pack.is_none() && !pv.failed, "loading");
    // Another pack's answer is not this one's.
    s.apply(Event::StickerPack { id: "other".into(), pack: None });
    assert!(!s.sticker_pack.as_ref().expect("open").failed);
    s.apply(Event::StickerPack { id: "ab".into(), pack: Some(pack()) });
    let pv = s.sticker_pack.as_ref().expect("open");
    assert_eq!(pv.pack.as_ref().map(|p| p.stickers.len()), Some(3));
}

#[test]
fn a_pack_that_cannot_be_had_says_so() {
    let mut s = State::default();
    s.open_sticker_pack(&st(1));
    s.apply(Event::StickerPack { id: "ab".into(), pack: None });
    assert!(s.sticker_pack.as_ref().expect("open").failed);
    // The picker's copy of the pack shows at once, and a failed fetch doesn't take it away.
    let mut s = State { sticker_packs: vec![pack()], ..Default::default() };
    s.open_sticker_pack(&st(1));
    assert!(s.sticker_pack.as_ref().expect("open").pack.is_some());
    s.apply(Event::StickerPack { id: "ab".into(), pack: None });
    let pv = s.sticker_pack.as_ref().expect("open");
    assert!(pv.pack.is_some() && !pv.failed);
}

#[test]
fn its_pictures_stay_while_it_shows() {
    let mut s = State { image_cache: Some(rune::ImageCache::new(Arc::new(|| {}))), ..Default::default() };
    for i in 0..3 {
        s.apply(Event::StickerImage { key: st(i).key(), bytes: png(i as u8) });
    }
    s.open_sticker_pack(&st(1));
    s.mount_images(["stk:ab:0", "stk:ab:1", "stk:ab:2"]);
    while s.decode_mounted() {}
    s.release_picker();
    assert_eq!(s.memory().pictures.0, 3, "kept while the preview shows");
    s.sticker_pack = None;
    s.release_picker();
    assert_eq!(s.memory().pictures.0, 0, "let go once it closes");
}

#[test]
fn the_link_is_signals() {
    assert_eq!(model::sticker_link("ab", "cd"), "https://signal.art/addstickers#pack_id=ab&pack_key=cd");
}

fn shelf(s: &State) -> Vec<(String, bool)> {
    s.sticker_packs.iter().map(|p| (p.id.clone(), p.installed)).collect()
}

#[test]
fn removing_and_adding_a_pack_follows_the_answer() {
    let other = |id: &str, installed| model::PackView { id: id.into(), installed, ..pack() };
    let mut s = State { sticker_packs: vec![pack(), other("cd", true), other("ef", false)], ..Default::default() };
    s.open_sticker_pack(&st(1));
    // "移除" asks first; the confirmed one waits for the backend.
    s.sticker_pack.as_mut().expect("open").confirm_remove = true;
    s.install_pack(false);
    let pv = s.sticker_pack.as_ref().expect("open");
    assert!(pv.busy && !pv.confirm_remove);
    assert!(pv.pack.as_ref().expect("pack").installed, "installed until the backend says");
    s.apply(Event::PackInstalled { id: "ab".into(), install: false, ok: true });
    let pv = s.sticker_pack.as_ref().expect("stays open, offering 添加表情");
    assert!(!pv.busy && !pv.pack.as_ref().expect("pack").installed);
    // The shelf: installed packs first, then ones met in chats.
    assert_eq!(shelf(&s), [("cd".into(), true), ("ab".into(), false), ("ef".into(), false)]);
    s.install_pack(true);
    s.apply(Event::PackInstalled { id: "ab".into(), install: true, ok: true });
    assert!(s.sticker_pack.as_ref().expect("open").pack.as_ref().expect("pack").installed);
    assert_eq!(shelf(&s), [("cd".into(), true), ("ab".into(), true), ("ef".into(), false)]);
    // A failure changes nothing and says so.
    s.install_pack(false);
    s.apply(Event::PackInstalled { id: "ab".into(), install: false, ok: false });
    let pv = s.sticker_pack.as_ref().expect("open");
    assert!(!pv.busy && pv.pack.as_ref().expect("pack").installed);
    assert!(s.notice.is_some());
}

#[test]
fn a_pack_added_from_a_chat_joins_the_shelf() {
    let mut s = State::default();
    s.open_sticker_pack(&st(1));
    // Nothing to add until the pack has come.
    s.install_pack(true);
    assert!(!s.sticker_pack.as_ref().expect("open").busy);
    s.apply(Event::StickerPack { id: "ab".into(), pack: Some(model::PackView { installed: false, ..pack() }) });
    s.install_pack(true);
    assert!(s.sticker_pack.as_ref().expect("open").busy);
    s.apply(Event::PackInstalled { id: "ab".into(), install: true, ok: true });
    assert_eq!(shelf(&s), [("ab".into(), true)]);
}

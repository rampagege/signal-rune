//! Pasting into the composer, as Signal does: words only from elsewhere, formatting kept for
//! the composer's own copies.

use super::*;
use rune::{Block, ClipboardContent, Mark, MarkRange};

/// A web page's list item in dark ink: the words come in, not the ink or the bullet.
#[test]
fn a_web_paste_brings_only_its_words() {
    let mut s = State::default();
    let web = ClipboardContent::new("Your message will be sent").with_html(r#"<ul><li><span style="color:#1f1f1f"><b>Your message</b> will be sent</span></li></ul>"#);
    assert!(s.paste_into_composer(&web), "the composer takes it");
    assert_eq!(s.composer.text, "Your message will be sent");
    assert!(s.composer.marks().is_empty(), "no colour or bold: {:?}", s.composer.marks());
    assert!(s.composer.blocks().iter().all(|b| *b == Block::Paragraph), "no bullet");
}

/// Copied from the composer and pasted back: left to the editor, which keeps the formatting.
#[test]
fn the_composers_own_copy_keeps_its_formatting() {
    let mut s = State { composer_copy: Some("hello".into()), ..Default::default() };
    let own = ClipboardContent::new("hello").with_html("<b>hello</b>");
    assert!(!s.paste_into_composer(&own));
    s.composer.paste_html(own.html().unwrap_or_default(), own.text());
    assert_eq!(s.composer.marks().first().map(|m| &m.mark), Some(&Mark::Bold));
    // Plain text alone is the editor's too.
    assert!(!s.paste_into_composer(&ClipboardContent::new("plain")));
}

/// Even rich HTML that reaches the editor can't make a list (Signal can't send one).
#[test]
fn the_composer_holds_no_lists() {
    let mut edit = composer_edit("");
    edit.paste_html("<ul><li>one</li><li>two</li></ul>", "one\ntwo");
    assert!(edit.blocks().iter().all(|b| *b == Block::Paragraph), "{:?}", edit.blocks());
}

/// Only the app's own inks (spoiler, monospace) stay as colour.
#[test]
fn foreign_ink_goes() {
    let mut s = State { composer: composer_edit("dark spoiler"), ..Default::default() };
    s.composer.set_marks(vec![MarkRange::new(0..4, Mark::Color("#1f1f1f".into())), MarkRange::new(5..12, Mark::Color(SPOILER_INK.into()))]);
    s.composer_changed();
    let kept: Vec<_> = s.composer.marks().iter().map(|m| (m.start, m.end, m.mark.clone())).collect();
    assert_eq!(kept, vec![(5, 12, Mark::Color(SPOILER_INK.into()))]);
}

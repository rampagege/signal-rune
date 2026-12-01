//! Editing our messages, by Signal's rules: what can be edited, ↑ for the last one, and the
//! words coming back into the composer as they were written.

use super::*;
use model::{RangeKind as K, TextRange};

const DAY: u64 = 24 * 3600 * 1000;

fn mine(id: &str, ago: u64, body: &str) -> Msg {
    Msg { id: id.into(), ts: model::now_millis() - ago, sender: "Me".into(), sender_aci: "me".into(), mine: true, body: body.into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status: Status::Sent, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None }
}

fn chat(is_self: bool) -> State {
    let mut s = State { selected: Some("c:a".into()), ..Default::default() };
    s.threads = vec![model::ThreadRow { key: "c:a".into(), title: "A".into(), is_group: false, is_self, subtitle: String::new(), last_ts: 0, preview: String::new(), last_mine: true, last_status: Status::Sent, unread: 0, left: false }];
    s
}

#[test]
fn what_can_be_edited() {
    let s = chat(false);
    assert!(s.can_edit(&mine("a", 1000, "hi")));
    let mut photo = mine("b", 1000, "a caption");
    photo.atts.push(model::Att::from_path(std::path::Path::new("/x/photo.jpg"), 10));
    assert!(s.can_edit(&photo), "a picture's words");
    photo.body.clear();
    assert!(!s.can_edit(&photo), "no words to edit");
    assert!(!s.can_edit(&mine("c", DAY + 1000, "old")), "past a day");
    assert!(chat(true).can_edit(&mine("c", 30 * DAY, "old")), "Note to Self: any time");
    let mut failed = mine("d", 1000, "x");
    failed.status = Status::Failed("no".into());
    assert!(!s.can_edit(&failed), "never went out");
    let mut theirs = mine("e", 1000, "x");
    theirs.mine = false;
    assert!(!s.can_edit(&theirs));
}

/// ↑ in an empty composer takes our last editable message; not with words there already.
#[test]
fn up_edits_the_last_one() {
    let mut s = chat(false);
    s.msgs = vec![mine("a", 5000, "first"), mine("b", 4000, "second"), Msg { mine: false, ..mine("c", 3000, "theirs") }];
    let up = rune::KeyEvent { key: rune::Key::Up, mods: Default::default() };
    s.composer = composer_edit("typing");
    assert!(!s.composer_key(&up));
    assert!(s.editing.is_none());
    s.composer = composer_edit("");
    assert!(s.composer_key(&up));
    assert_eq!(s.editing.as_ref().map(|m| m.id.as_str()), Some("b"));
    assert_eq!(s.composer.text, "second");
}

/// Bold, spoiler and a mention come back as the composer writes them, so sending again keeps
/// them.
#[test]
fn the_words_come_back_as_written() {
    let body = "@Bob see the secret plan";
    let ranges = vec![
        TextRange { start: 0, end: 4, kind: K::Mention, mention: Some("bob-aci".into()) },
        TextRange { start: 9, end: 12, kind: K::Bold, mention: None },
        TextRange { start: 13, end: 19, kind: K::Spoiler, mention: None },
    ];
    let edit = composer_from(body, &ranges);
    assert_eq!(edit.text, body);
    let (styles, mentions) = composer_ranges(&edit, body.len());
    assert_eq!(mentions, vec![(0, 4, "bob-aci".to_string())]);
    let mut styles = styles;
    styles.sort_by_key(|r| r.0);
    assert_eq!(styles, vec![(9, 12, K::Bold), (13, 19, K::Spoiler)]);
    assert!(same_ranges(&shown_ranges(&styles, &mentions), &ranges));
}

/// Sending the edit: the bubble takes the new words and keeps their styles; the draft that was
/// waiting comes back. Unchanged, it's not edited at all.
#[test]
fn an_edit_replaces_the_words_and_the_draft_returns() {
    let mut s = chat(false);
    s.msgs = vec![mine("a", 1000, "see you at 8")];
    s.drafts.insert("c:a".into(), "half-written".into());
    s.start_edit("a");
    s.send();
    assert!(s.editing.is_none() && !s.msgs[0].edited, "nothing changed: nothing sent");
    assert_eq!(s.composer.text, "half-written");
    s.start_edit("a");
    s.composer = composer_from("see you at 9", &[TextRange { start: 11, end: 12, kind: K::Bold, mention: None }]);
    s.composer_changed();
    assert_eq!(s.drafts.get("c:a").map(String::as_str), Some("half-written"), "an edit isn't the draft");
    s.send();
    assert!(s.editing.is_none());
    assert_eq!((s.msgs[0].body.as_str(), s.msgs[0].edited), ("see you at 9", true));
    assert_eq!(s.msgs[0].ranges.iter().map(|r| (r.start, r.end, r.kind)).collect::<Vec<_>>(), vec![(11, 12, K::Bold)]);
    assert_eq!(s.composer.text, "half-written");
}

//! Calls and sends as the app keeps them: the microphone a call needs, incoming calls turned
//! off, a call's line in its chat, and sending again what didn't go. No helper is started.

use super::*;

fn row(key: &str) -> ThreadRow {
    ThreadRow { key: key.into(), title: "Bob".into(), is_group: false, is_self: false, subtitle: String::new(), last_ts: 1, preview: String::new(), last_mine: true, last_status: Status::Read, unread: 0, left: false }
}

fn msg(id: &str, body: &str, status: Status) -> Msg {
    Msg { id: id.into(), ts: 10, sender: "Me".into(), sender_aci: "me".into(), mine: true, body: body.into(), atts: Vec::new(), quote: None, preview: None, reactions: Vec::new(), status, expire_secs: 0, notice: false, ranges: Vec::new(), edited: false, deleted: false, extra: model::Extra::None }
}

/// Bob's chat open, on a linked device.
fn with_bob() -> State {
    let mut s = State::default();
    s.account.device_id = 2;
    s.account.aci = "me".into();
    s.threads = vec![row("c:b")];
    s.selected = Some("c:b".into());
    s
}

/// Refused: no call, and the way to allow it. Not asked yet and then refused: the same, once
/// macOS answers.
#[test]
fn a_call_needs_the_microphone() {
    rune::FakeMicrophone::default().permission(rune::MicPermission::Denied).install();
    let mut s = with_bob();
    assert!(s.can_call());
    s.start_call();
    assert!(s.mic_needed && s.calls.call.is_none());
    s.mic_needed = false;

    rune::FakeMicrophone::default().permission(rune::MicPermission::Undetermined).answers(rune::MicPermission::Denied).install();
    s.call_accept();
    assert!(!s.mic_needed, "waits for the answer");
    assert!(s.poll_mic());
    assert!(s.mic_needed && s.mic_wait.is_none() && s.calls.call.is_none());
    rune::FakeMicrophone::uninstall();
}

/// Off: an offer doesn't ring (no call, no helper); the chat still has its line.
#[test]
fn incoming_calls_can_be_turned_off() {
    let mut s = with_bob();
    s.prefs.incoming_calls = false;
    s.apply(Event::CallSignal { from: "b".into(), device: 1, call_id: 5, signal: call::Signal::Offer { media: call::Media::Audio, opaque: "00".into() }, age_ms: 0, their_key: "aa".into(), our_key: "bb".into() });
    assert!(s.calls.call.is_none() && !s.calls.active());
}

/// The call's line from the call log takes the place of the offer's (one call, one line), and
/// isn't something unread.
#[test]
fn a_calls_line_takes_the_offers_place() {
    let mut s = with_bob();
    let mut offer = msg("call-5", "语音来电", Status::Received);
    offer.notice = true;
    offer.extra = model::Extra::Notice(model::NoticeKind::Call);
    s.msgs = vec![msg("m1", "hi", Status::Read), offer];
    let mut logged = msg("call-5", "未接语音来电", Status::Received);
    logged.ts = 99;
    logged.notice = true;
    logged.extra = model::Extra::Notice(model::NoticeKind::MissedCall);
    s.apply(Event::CallLogged { thread: row("c:b"), msg: logged.clone() });
    assert_eq!(s.msgs.len(), 2);
    assert_eq!((s.msgs[1].body.as_str(), s.msgs[1].ts), ("未接语音来电", 10), "in the offer's place");
    assert_eq!(s.threads[0].unread, 0);
    // One with no offer goes where its time puts it.
    logged.id = "call-6".into();
    logged.ts = 5;
    s.apply(Event::CallLogged { thread: row("c:b"), msg: logged });
    assert_eq!(s.msgs[0].id, "call-6");
}

/// A send that fails can be sent again (from its bubble or its menu), comes back with its
/// chat until it goes, and is gone for good once deleted.
#[test]
fn a_failed_send_can_be_sent_again() {
    let mut s = with_bob();
    s.msgs.push(msg("local-1", "Running late", Status::Sending));
    s.send_out("c:b".into(), "local-1".into(), Outgoing::Text { text: "Running late".into(), ranges: Vec::new(), quote: None });
    s.apply(Event::SendResult { thread: "c:b".into(), local_id: "local-1".into(), ts: 20, error: Some("Untrusted identity".into()), lost: false });
    let failed = s.msgs[0].clone();
    assert!(matches!(failed.status, Status::Failed(_)) && s.can_retry(&failed));

    // Opening the chat again keeps it, with its retry.
    s.apply(Event::History { thread: "c:b".into(), msgs: vec![msg("100-x", "older", Status::Read)] });
    assert_eq!(s.msgs.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["100-x", "local-1"]);

    s.retry_send("local-1");
    let again = s.msgs.iter().find(|m| m.id == "local-1").unwrap();
    assert_eq!(again.status, Status::Sending);
    assert!(!s.can_retry(again));
    s.apply(Event::SendResult { thread: "c:b".into(), local_id: "local-1".into(), ts: 20, error: None, lost: false });
    assert!(s.outbox.is_empty(), "gone: nothing to send again");

    // Failed and deleted: no retry left for it.
    s.msgs.push(msg("local-2", "x", Status::Sending));
    s.send_out("c:b".into(), "local-2".into(), Outgoing::Text { text: "x".into(), ranges: Vec::new(), quote: None });
    s.apply(Event::SendResult { thread: "c:b".into(), local_id: "local-2".into(), ts: 40, error: Some("no".into()), lost: false });
    s.delete_local("local-2");
    assert!(s.outbox.is_empty());
}

/// A send that fails because the connection dropped stays "sending" and goes again by itself,
/// at its first time; after the last try it fails, saying the connection was the reason.
#[test]
fn a_send_waits_out_a_dropped_connection() {
    let mut s = with_bob();
    s.msgs.push(msg("local-1", "Running late", Status::Sending));
    s.send_out("c:b".into(), "local-1".into(), Outgoing::Text { text: "Running late".into(), ranges: Vec::new(), quote: None });
    let lost = |s: &mut State| s.apply(Event::SendResult { thread: "c:b".into(), local_id: "local-1".into(), ts: 20, error: Some("libsignal-service error: Websocket error: reqwest error".into()), lost: true });
    lost(&mut s);
    assert_eq!(s.msgs[0].status, Status::Sending, "still sending");
    assert!(!s.can_retry(&s.msgs[0]));
    let wait = s.send_due().expect("a try is due later");
    assert!(wait <= std::time::Duration::from_secs(2));
    // Due now: it goes again, at the time of the first try.
    s.outbox.get_mut("local-1").unwrap().again_at = Some(std::time::Instant::now());
    assert_eq!(s.send_due(), None);
    assert_eq!(s.outbox["local-1"].ts, Some(20));
    for _ in 1..SEND_AGAIN_AFTER.len() {
        lost(&mut s);
        assert_eq!(s.msgs[0].status, Status::Sending);
    }
    lost(&mut s);
    let Status::Failed(why) = &s.msgs[0].status else { panic!("{:?}", s.msgs[0].status) };
    assert!(why.starts_with("网络连接中断") || why.starts_with("The connection dropped"), "{why}");
    assert!(s.can_retry(&s.msgs[0]));
    // "重试发送" starts the tries again.
    s.retry_send("local-1");
    lost(&mut s);
    assert_eq!(s.msgs[0].status, Status::Sending);
}

/// The camera refused: a video call isn't placed, one coming in is answered without video;
/// either way, the way to allow it.
#[test]
fn a_video_call_needs_the_camera() {
    let mut s = with_bob();
    s.camera_go(MicFor::Place("c:b".into(), call::Media::Video), false);
    assert!(s.camera_needed && s.calls.call.is_none());
    s.camera_needed = false;

    let mut ringing = call::Call::demo("b", true, call::Phase::Ringing);
    ringing.answered = false;
    ringing.media = call::Media::Video;
    s.calls.call = Some(ringing);
    s.camera_go(MicFor::Answer { video: true }, false);
    let c = s.calls.call.as_ref().expect("answered");
    assert!(s.camera_needed && c.answered && !c.camera, "answered, camera off");
    assert!(s.call_full, "with the call screen");
}

/// A call's line knows a video call's words (its icon, and calling back with video).
#[test]
fn a_video_calls_line_is_known() {
    for body in ["视频来电", "未接视频来电", "拨出视频通话", "Missed video call", "Outgoing video call"] {
        assert!(model::is_video_call_line(body), "{body}");
    }
    for body in ["语音来电", "Missed voice call", "未接语音通话"] {
        assert!(!model::is_video_call_line(body), "{body}");
    }
}

/// A group's quick readers answer before the send to everyone is done, so before the message
/// on screen has its time: their receipts wait for it, then mark it (and ours before it) read.
#[test]
fn a_receipt_before_the_send_is_done_counts() {
    let mut s = with_bob();
    s.msgs.push(msg("10-me", "Earlier", Status::Delivered));
    s.msgs.push(msg("local-1", "Running late", Status::Sending));
    s.msgs[1].ts = 15;
    s.send_out("c:b".into(), "local-1".into(), Outgoing::Text { text: "Running late".into(), ranges: Vec::new(), quote: None });
    s.apply(Event::Receipt { status: Status::Delivered, timestamps: vec![20] });
    s.apply(Event::Receipt { status: Status::Read, timestamps: vec![20] });
    assert_eq!(s.msgs[1].status, Status::Sending, "no time yet");

    s.apply(Event::SendResult { thread: "c:b".into(), local_id: "local-1".into(), ts: 20, error: None, lost: false });
    assert_eq!(s.msgs[1].status, Status::Read);
    assert_eq!(s.msgs[0].status, Status::Read, "and ours before it");
    assert_eq!(s.threads[0].last_status, Status::Read, "the chat list too");
    assert!(s.early_receipts.is_empty(), "nothing going out: nothing kept");

    s.apply(Event::Receipt { status: Status::Read, timestamps: vec![30] });
    assert!(s.early_receipts.is_empty(), "kept only while a send is going out");
}

/// Sent in the open chat, it goes down to what was sent, however far up it was, as Signal
/// does; sent to another chat (a forward), the open one stays where it is.
#[test]
fn sending_goes_down_to_it() {
    let mut s = with_bob();
    s.far_from_bottom = true;
    s.send_out("c:b".into(), "local-1".into(), Outgoing::Text { text: "Running late".into(), ranges: Vec::new(), quote: None });
    assert!(std::mem::take(&mut s.scroll_down));

    s.send_out("c:other".into(), "local-2".into(), Outgoing::Text { text: "Fwd".into(), ranges: Vec::new(), quote: None });
    assert!(!s.scroll_down);
}

/// The connection down: the notice connects again at a click, says "连接中……" for a few
/// seconds (as Signal's), then is the notice again if it's still down.
#[test]
fn the_notice_connects_again() {
    let mut s = with_bob();
    s.status = "连接断开，正在重连…".into();
    assert!(matches!(s.conn_note(), Some(ConnNote::Down(_))));
    s.reconnect();
    assert!(matches!(s.conn_note(), Some(ConnNote::Connecting)));
    s.reconnecting_at = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(6));
    assert!(matches!(s.conn_note(), Some(ConnNote::Down(_))));
    s.status = "在线".into();
    assert!(s.conn_note().is_none());
}

/// Deleted for everyone and not kept (the default, as in Signal): what it said goes, in the
/// open chat and in the chat list, and "This message was deleted" stays.
#[test]
fn a_deleted_message_leaves_only_the_placeholder() {
    assert!(!crate::prefs::Prefs::default().keep_deleted, "off unless the person turns it on");
    let mut s = with_bob();
    s.prefs.keep_deleted = false;
    let mut m = msg("20-b", "Meet at 6", Status::Received);
    (m.ts, m.mine, m.sender_aci) = (20, false, "b".into());
    s.msgs.push(m);
    s.threads[0].last_ts = 20;
    s.threads[0].preview = "Meet at 6".into();
    s.threads.push(ThreadRow { last_ts: 30, preview: "See you there".into(), ..row("c:a") });

    s.apply(Event::Deleted { thread: "c:b".into(), ts: 20 });
    assert!(s.msgs[0].deleted && s.msgs[0].is_deleted_placeholder());
    assert_eq!(s.msgs[0].body, model::deleted_text());
    assert_eq!(s.threads[0].preview, model::deleted_text());

    s.apply(Event::Deleted { thread: "c:a".into(), ts: 30 });
    assert_eq!(s.threads[1].preview, model::deleted_text(), "a chat that isn't open too");

    // A group admin's delete the same way.
    let mut g = msg("40-c", "Off topic", Status::Received);
    (g.ts, g.mine, g.sender_aci) = (40, false, "c".into());
    s.msgs.push(g);
    s.apply(Event::Aimed { thread: "c:b".into(), aimed: model::Aimed::AdminDelete { target_ts: 40, target_aci: "c".into() } });
    assert!(s.msgs[1].deleted && s.msgs[1].is_deleted_placeholder());
}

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

/// Starting up and connected: no notice. The connection down, something under way, or
/// unlinked (over everything else): each its own.
#[test]
fn only_trouble_gets_a_notice() {
    let mut s = State::default();
    assert_eq!(s.conn_note(), None, "starting up");
    for fine in ["在线", "在线 · 已同步", "Online", "Online · synced", ""] {
        s.status = fine.into();
        assert_eq!(s.conn_note(), None, "{fine}");
    }
    s.status = "连接断开，正在重连…".into();
    assert_eq!(s.conn_note(), Some(ConnNote::Down("连接断开，正在重连…")));
    s.status = "Couldn't connect: x; retrying in 4s".into();
    assert!(matches!(s.conn_note(), Some(ConnNote::Down(_))));
    s.status = "已导入 120 条历史消息（3 个会话）".into();
    assert!(matches!(s.conn_note(), Some(ConnNote::Other(_))));
    s.status = "正在同步消息…（已处理 42 条）".into();
    assert_eq!(s.conn_note(), Some(ConnNote::Syncing("正在同步消息…（已处理 42 条）")));
    s.status = "Syncing messages… (42 so far)".into();
    assert_eq!(s.conn_note(), Some(ConnNote::Syncing("Syncing messages… (42 so far)")));
    s.unlinked = true;
    assert_eq!(s.conn_note(), Some(ConnNote::Unlinked));
}

/// Only the server refusing this device's own socket means unlinked; a dropped connection,
/// or a group's 403, doesn't.
#[test]
fn unlinked_is_the_sockets_refusal() {
    use crate::model::{connection_lost, deauthorized};
    let refused = "libsignal-service error: Websocket error: websocket upgrade failed (unexpected status code: 403 Forbidden)";
    assert!(deauthorized(refused));
    assert!(deauthorized(&refused.replace("403 Forbidden", "401 Unauthorized")));
    assert!(!deauthorized("libsignal-service error: Websocket error: websocket upgrade failed (connection reset)"));
    assert!(!deauthorized("Unexpected response: HTTP 403: group"));
    assert!(!deauthorized("Authorization failed"));
    assert!(connection_lost(refused), "it reads as a websocket error, so the retry check has to ask this first");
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

fn thread_row(key: &str, last_ts: u64, unread: u32, last_mine: bool) -> ThreadRow {
    ThreadRow {
        key: key.into(),
        title: key.into(),
        is_group: false,
        is_self: false,
        subtitle: String::new(),
        last_ts,
        preview: String::new(),
        last_mine,
        last_status: if last_mine { Status::Sent } else { Status::Received },
        unread,
        left: false,
    }
}

fn sample_msg(id: &str, ts: u64, mine: bool) -> Msg {
    Msg {
        id: id.into(),
        ts,
        sender: String::new(),
        sender_aci: String::new(),
        mine,
        body: id.into(),
        atts: Vec::new(),
        quote: None,
        preview: None,
        reactions: Vec::new(),
        status: if mine { Status::Sent } else { Status::Received },
        expire_secs: 0,
        notice: false,
        ranges: Vec::new(),
        edited: false,
        deleted: false,
        extra: model::Extra::None,
    }
}

/// One settled `Event::Synced` reconciles unread counts against phone read-syncs, applies
/// receipts/requests, and reloads the open chat once instead of streaming envelopes one by one.
#[test]
fn synced_catchup_reconciles_unread_and_reloads_open_chat_once() {
    let mut s = State::default();
    let (cmd_tx, mut cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let (_ev_tx, ev_rx) = std::sync::mpsc::channel();
    s.backend = Some(Handle { cmds: cmd_tx, events: ev_rx });
    s.screen = Screen::Main;
    s.focused = true;
    s.selected = Some("c:open".into());
    s.far_from_bottom = true;
    s.msgs = vec![sample_msg("m1", 50, true)];
    s.threads = vec![
        thread_row("c:open", 50, 0, true),
        thread_row("c:read_on_phone", 100, 4, false),
        thread_row("c:mixed", 100, 2, false),
    ];

    s.apply(Event::Synced {
        threads: vec![
            thread_row("c:mixed", 220, 0, false),
            thread_row("c:open", 200, 0, false),
            thread_row("c:read_on_phone", 150, 0, false),
        ],
        touched: ["c:open", "c:mixed"].into_iter().map(String::from).collect(),
        incoming_ts: HashMap::from([
            ("c:open".into(), vec![180, 200]),
            ("c:read_on_phone".into(), vec![120, 150]),
            ("c:mixed".into(), vec![110, 130, 210, 220]),
        ]),
        read_up_to: HashMap::from([
            ("c:read_on_phone".into(), 150),
            ("c:mixed".into(), 150),
        ]),
        receipts: HashMap::from([(50, 3)]),
        viewed_once: Vec::new(),
        requests: vec![("c:mixed".into(), true)],
    });

    let unread = |k: &str| s.threads.iter().find(|t| t.key == k).unwrap().unread;
    assert_eq!(unread("c:open"), 0, "open focused chat stays read");
    assert_eq!(s.unseen_below, 2, "scrolled-up open chat tracks newly arrived messages below");
    assert_eq!(unread("c:read_on_phone"), 0, "phone read-sync clears both old and queued unread");
    assert_eq!(unread("c:mixed"), 2, "only messages newer than phone read-sync count as unread");
    assert_eq!(s.msgs[0].status, Status::Read, "batched receipts advance open chat messages");
    assert!(s.chat_sync.get("c:mixed").is_some_and(|c| c.whitelisted), "answered request applied");

    let mut reloaded = Vec::new();
    while let Ok(cmd) = cmd_rx.try_recv() {
        if let Cmd::OpenThread(k) = cmd {
            reloaded.push(k);
        }
    }
    assert_eq!(reloaded, vec!["c:open"], "open touched chat reloads exactly once");
}

/// When a reloaded history shifts the window forward (after a large catch-up), the append-only
/// timeline epoch bumps so rows lay out fresh instead of reusing shifted heights.
#[test]
fn history_reload_shifting_window_bumps_timeline_epoch() {
    let mut s = State::default();
    s.selected = Some("c:a".into());
    s.apply(Event::History {
        thread: "c:a".into(),
        msgs: vec![sample_msg("m1", 10, false), sample_msg("m2", 20, false)],
    });
    let e0 = s.timeline_epoch;

    // Pure append keeps the epoch steady.
    s.apply(Event::History {
        thread: "c:a".into(),
        msgs: vec![sample_msg("m1", 10, false), sample_msg("m2", 20, false), sample_msg("m3", 30, false)],
    });
    assert_eq!(s.timeline_epoch, e0, "pure append keeps layout cache");

    // Window shifted forward after many new messages: epoch bumps.
    s.apply(Event::History {
        thread: "c:a".into(),
        msgs: vec![sample_msg("m2", 20, false), sample_msg("m3", 30, false), sample_msg("m4", 40, false)],
    });
    assert_eq!(s.timeline_epoch, e0 + 1, "shifted window resets append-only cache");
}

/// With "keep deleted messages" on, remote deletes (by sender or group admin) keep the original
/// message content visible while marking it deleted, whereas legacy blank placeholders stay
/// recognized as placeholders.
#[test]
fn remote_delete_keeps_original_content_and_marks_deleted() {
    let mut s = State::default();
    s.prefs.keep_deleted = true;
    s.selected = Some("c:a".into());
    s.threads = vec![ThreadRow { preview: "secret plan".into(), ..thread_row("c:a", 100, 0, false) }];
    let mut m = sample_msg("m1", 100, false);
    m.body = "secret plan".into();
    m.sender_aci = "alice".into();
    s.msgs = vec![m];

    s.apply(Event::Deleted { thread: "c:a".into(), ts: 100 });
    assert!(s.msgs[0].deleted);
    assert_eq!(s.msgs[0].body, "secret plan", "original content preserved");
    assert!(!s.msgs[0].is_deleted_placeholder());
    assert!(s.threads[0].preview.contains("secret plan"), "sidebar preview keeps original words: {}", s.threads[0].preview);

    // Group admin delete also preserves original content.
    let mut g = sample_msg("g1", 200, false);
    g.body = "admin removed this".into();
    g.sender_aci = "bob".into();
    let mut list = vec![g];
    assert!(model::apply_aimed(&mut list, &model::Aimed::AdminDelete { target_ts: 200, target_aci: "bob".into() }));
    assert!(list[0].deleted);
    assert_eq!(list[0].body, "admin removed this");
    assert!(!list[0].is_deleted_placeholder());

    // Blank placeholder (no original content) is still identified as a placeholder.
    let mut blank = sample_msg("b1", 300, false);
    blank.body = model::deleted_text().into();
    blank.deleted = true;
    assert!(blank.is_deleted_placeholder());
}

/// Media volume adjusts smoothly for both video and voice playback, remembers the last
/// non-zero level across mute/unmute, clamps out-of-range/NaN inputs, and leaves GIFs silent.
#[test]
fn media_volume_controls_video_and_voice_and_restores_after_mute() {
    let mut s = State::default();
    assert!((s.effective_volume() - 1.0).abs() < 1e-6);
    assert!(!s.is_media_muted());

    // Attach a mock video player and active voice player to verify propagation.
    let vp = rune::Player::file("/tmp/nonexistent-video.mp4");
    let ap = rune::Player::audio("/tmp/nonexistent-voice.m4a");
    s.video = Some(VideoView { key: "v1".into(), player: vp, gif: false });
    s.players.insert("a1".into(), ap);
    s.playing = Some("a1".into());

    s.set_media_volume(0.45, false);
    assert!((s.effective_volume() - 0.45).abs() < 1e-6);
    assert!(!s.is_media_muted());
    assert!((s.video.as_ref().unwrap().player.volume() - 0.45).abs() < 1e-6);
    assert!(!s.video.as_ref().unwrap().player.muted());
    assert!((s.players["a1"].volume() - 0.45).abs() < 1e-6);
    assert!(!s.players["a1"].muted());

    // Mute then unmute restores 0.45 (not 1.0).
    s.toggle_media_mute();
    assert!(s.is_media_muted());
    assert_eq!(s.effective_volume(), 0.0);
    assert!(s.video.as_ref().unwrap().player.muted());
    assert!(s.players["a1"].muted());

    s.toggle_media_mute();
    assert!(!s.is_media_muted());
    assert!((s.effective_volume() - 0.45).abs() < 1e-6);
    assert!((s.players["a1"].volume() - 0.45).abs() < 1e-6);

    // Dragging down to 0 mutes; unmuting restores previous non-zero volume.
    s.set_media_volume(0.0, false);
    assert!(s.is_media_muted());
    s.toggle_media_mute();
    assert!((s.effective_volume() - 0.45).abs() < 1e-6);

    // Stepping clamps cleanly and NaN is ignored.
    s.set_media_volume(f32::NAN, false);
    assert!((s.effective_volume() - 0.45).abs() < 1e-6);
    s.step_media_volume(0.8);
    assert!((s.effective_volume() - 1.0).abs() < 1e-6);
    s.step_media_volume(-1.5);
    assert!(s.is_media_muted());

    // A GIF overlay stays muted even when unmuting general media volume.
    let gp = rune::Player::file("/tmp/nonexistent-gif.mp4");
    gp.set_muted(true);
    s.video = Some(VideoView { key: "g1".into(), player: gp, gif: true });
    s.set_media_volume(0.7, false);
    assert!(s.video.as_ref().unwrap().player.muted(), "GIFs stay silent");
}

/// The Dock badge updates on the same turn that incoming/synced messages arrive or UI actions
/// change unread/mute state, excluding muted chats and honoring the `dock_badge` setting.
#[test]
fn dock_badge_syncs_immediately_after_events_and_actions() {
    let mut s = State::default();
    let (cmd_tx, _cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = std::sync::mpsc::channel();
    s.backend = Some(Handle { cmds: cmd_tx, events: ev_rx });
    s.screen = Screen::Main;
    s.focused = false;
    s.prefs.dock_badge = true;
    s.prefs.marked_unread = vec!["c:marked".into()];

    // Ready applies `marked_unread` right away; `sync_badge` reflects it.
    s.apply(Event::Ready {
        threads: vec![thread_row("c:open", 10, 0, false), thread_row("c:marked", 20, 0, false)],
    });
    s.sync_badge();
    assert_eq!(s.last_badge, 1, "marked-unread chat counts at launch");

    // An incoming message in a background poll updates `last_badge` on the SAME poll turn
    // (previously `set_badge` ran before `s.apply(e)` and missed it).
    ev_tx.send(Event::Incoming {
        thread: thread_row("c:bob", 100, 0, false),
        msg: sample_msg("m1", 100, false),
    }).unwrap();
    let mut tx = Tx::default();
    poll(&mut s, 0.0, &mut tx);
    assert_eq!(s.last_badge, 2, "incoming message updates Dock badge on the same poll");

    // Muting a chat immediately removes its unread from the Dock badge.
    s.set_muted_until("c:bob", model::now_millis() + 3_600_000);
    assert_eq!(s.last_badge, 1, "muted chat excluded immediately");

    // Selecting the remaining unread chat clears the Dock badge immediately.
    s.select("c:marked");
    assert_eq!(s.last_badge, 0, "opening unread chat clears Dock badge immediately");

    // Marking unread and toggling the `dock_badge` preference both update immediately.
    s.set_marked_unread("c:open", true);
    assert_eq!(s.last_badge, 1);
    s.set_prefs(|p| p.dock_badge = false);
    assert_eq!(s.last_badge, 0, "disabling dock_badge clears it immediately");
}

/// A profile name change shows at once in the open chat (once, however often it comes), and
/// leaves another chat and the unread counts alone: it's read, as in Signal.
#[test]
fn a_name_change_line_joins_only_the_open_chat() {
    let mut s = State::default();
    s.selected = Some("c:a".into());
    s.apply(Event::History { thread: "c:a".into(), msgs: vec![sample_msg("m1", 10, false)] });
    let unread = s.threads.iter().map(|t| t.unread).sum::<u32>();
    let line = model::name_change_line("Annie", "a", "Ann", "Annie", 20);
    s.apply(Event::NameChanged { thread: "c:a".into(), msg: line.clone() });
    s.apply(Event::NameChanged { thread: "c:a".into(), msg: line.clone() });
    s.apply(Event::NameChanged { thread: "g:other".into(), msg: model::name_change_line("Annie", "a", "Ann", "Annie", 21) });
    assert_eq!(s.msgs.iter().filter(|m| m.notice).count(), 1);
    assert_eq!(s.msgs.last().map(|m| m.id.as_str()), Some(line.id.as_str()));
    assert_eq!(s.threads.iter().map(|t| t.unread).sum::<u32>(), unread);
}

/// Signal Desktop's two wordings: someone in the phone's contacts by the name we call them
/// (our nickname first); anyone else by their old name alone.
#[test]
fn a_name_change_is_worded_by_whether_the_phone_knows_them() {
    let mut s = State::default();
    let line = model::name_change_line("Annie", "a", "Ann", "Annie", 20);
    assert_eq!(s.name_change_text(&line), model::name_change_text("Ann", false, "Ann", "Annie"), "a stranger: the old name alone");
    s.chat_sync.insert("c:a".into(), model::ChatSync { in_contacts: true, ..Default::default() });
    assert_eq!(s.name_change_text(&line), model::name_change_text("Annie", true, "Ann", "Annie"));
    s.prefs.chats.entry("c:a".into()).or_default().nickname = Some("Sis".into());
    assert_eq!(s.name_change_text(&line), model::name_change_text("Sis", true, "Ann", "Annie"), "by our nickname for her");
}

/// "更新" on a name change in a group: the person's own chat, its page, the nickname open to
/// edit with what it is now.
#[test]
fn update_on_a_name_change_edits_their_nickname() {
    let mut s = State::default();
    s.selected = Some("g:team".into());
    s.prefs.chats.entry("c:a".into()).or_default().nickname = Some("Sis".into());
    s.edit_nickname_of("a", "Annie");
    assert_eq!(s.selected.as_deref(), Some("c:a"));
    assert!(s.details_open);
    assert_eq!(s.nickname_edit.as_ref().map(|e| e.text.as_str()), Some("Sis"));
}

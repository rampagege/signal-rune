//! Right-click on a message, as Telegram lays it out: a strip of quick reactions over a menu of
//! Signal's actions, at the pointer. "删除…" asks first, for this device or for everyone.

use rune::{Color, El, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, popover};

use super::icons;
use crate::model::{self, Msg, Status};
use crate::State;

const ITEM_H: f32 = 32.0;
const CARD_W: f32 = 216.0;
const PAD: f32 = 6.0;
const SEP_H: f32 = 9.0;
const EMOJI: f32 = 38.0;
const BAR_PAD: f32 = 5.0;
const BAR_H: f32 = EMOJI + 2.0 * BAR_PAD;
/// Six reactions, the divider and the "more" button.
const BAR_W: f32 = 6.0 * EMOJI + 5.0 * 2.0 + 9.0 + 32.0 + 2.0 * BAR_PAD;
const GAP: f32 = 8.0;
const EDGE: f32 = 8.0;

#[derive(Clone, Copy)]
enum Act {
    Retry,
    Reply,
    Copy,
    CopyPicture,
    Open,
    Save,
    Edit,
    Forward,
    Pin,
    Unpin,
    Select,
    Info,
    Delete,
}

impl Act {
    fn look(self) -> (&'static rune::Icon, &'static str) {
        match self {
            Act::Retry => (&icons::SEND, tr!("重试发送", "Retry Send")),
            Act::Reply => (&icons::REPLY, tr!("回复", "Reply")),
            Act::Copy => (&icons::COPY, tr!("复制文字", "Copy text")),
            Act::CopyPicture => (&icons::COPY, tr!("复制图片", "Copy picture")),
            Act::Open => (&icons::EXTERNAL, tr!("打开附件", "Open attachment")),
            Act::Save => (&icons::SAVE, tr!("另存为…", "Save As…")),
            Act::Edit => (&icons::COMPOSE, tr!("编辑", "Edit")),
            Act::Forward => (&icons::FORWARD, tr!("转发", "Forward")),
            Act::Pin => (&icons::PIN, tr!("置顶", "Pin")),
            Act::Unpin => (&icons::UNPIN, tr!("取消置顶", "Unpin")),
            Act::Select => (&icons::SELECT, tr!("选择", "Select")),
            Act::Info => (&icons::INFO, tr!("信息", "Info")),
            Act::Delete => (&icons::TRASH, tr!("删除…", "Delete…")),
        }
    }
}

/// Signal lets you edit your text, and delete it for everyone, within a day.
pub fn fresh(m: &Msg) -> bool {
    // One that never went out (still sending, or not sent) is only here: nothing to edit or
    // delete for anyone else.
    m.mine && !m.deleted && model::now_millis().saturating_sub(m.ts) < 24 * 3600 * 1000 && !matches!(m.status, Status::Sending | Status::Failed(_))
}

fn acts(s: &State, m: &Msg) -> Vec<Act> {
    let mut v = Vec::new();
    if s.can_retry(m) {
        v.push(Act::Retry);
    }
    if !m.deleted {
        v.push(Act::Reply);
    }
    if !m.body.is_empty() {
        v.push(Act::Copy);
    }
    if m.atts.first().is_some_and(|a| a.kind == crate::model::AttKind::Image) && !matches!(m.extra, crate::model::Extra::ViewOnce { .. }) {
        v.push(Act::CopyPicture);
    }
    if !m.atts.is_empty() {
        v.extend([Act::Open, Act::Save]);
    }
    if fresh(m) && m.atts.is_empty() && !m.body.is_empty() {
        v.push(Act::Edit);
    }
    if !m.deleted {
        v.push(Act::Forward);
        v.push(if s.pinned_msgs().contains(&m.id) { Act::Unpin } else { Act::Pin });
    }
    v.extend([Act::Select, Act::Info]);
    v
}

fn run(s: &mut State, tx: &mut Tx, id: &str, act: Act) {
    s.msg_menu = None;
    let m = s.msgs.iter().find(|m| m.id == id).cloned();
    let att = m.as_ref().and_then(|m| m.atts.first().cloned());
    match act {
        Act::Retry => s.retry_send(id),
        Act::Reply => s.start_reply(id),
        Act::Copy => {
            if let Some(m) = m {
                tx.copy(m.body);
            }
        }
        Act::CopyPicture => {
            if let Some(a) = att {
                s.copy_picture(&a, tx);
            }
        }
        Act::Open => {
            if let Some(a) = att {
                s.open_att(&a);
            }
        }
        Act::Save => {
            if let Some(a) = att {
                s.save_att(&a, tx);
            }
        }
        Act::Edit => s.start_edit(id),
        Act::Forward => {
            s.forwarding = m;
            s.forward_query = rune::TextEdit::new("");
            s.forward_query.focused = true;
        }
        Act::Pin => s.set_pinned(id, true),
        Act::Unpin => s.set_pinned(id, false),
        Act::Select => s.start_selecting(id),
        Act::Info => s.show_info(id),
        Act::Delete => s.confirm_delete_msg = Some(id.to_string()),
    }
}

/// The open menu's layer: a full-window catcher (a press outside closes it) holding the
/// reaction strip and the menu, both inside it so they take presses.
pub fn layer(s: &State, k: &Kit) -> Vec<El> {
    let Some(menu) = &s.msg_menu else { return Vec::new() };
    let Some(m) = s.msgs.iter().find(|m| m.id == menu.id) else { return Vec::new() };
    let id = m.id.clone();
    let can_react = !m.deleted && !m.sender_aci.is_empty() && m.status != Status::Sending;
    let acts = acts(s, m);

    let mut card = col().key("msg-menu").w(CARD_W).padding(PAD).gap(1.0).role("menu").label(tr!("消息操作", "Message actions")).focus_group();
    for (i, act) in acts.iter().copied().enumerate() {
        card = card.child(item(k, act, false).key(format!("msg-menu-{i}")).on_press_tx({
            let id = id.clone();
            move |s: &mut State, tx: &mut Tx| run(s, tx, &id, act)
        }));
    }
    card = card.child(el().h(1.0).mx(6.0).my(4.0).fill(k.c.border_base))
        .child(item(k, Act::Delete, true).key("msg-menu-delete").on_press_tx({
            let id = id.clone();
            move |s: &mut State, tx: &mut Tx| run(s, tx, &id, Act::Delete)
        }));
    let card_h = 2.0 * PAD + (acts.len() + 1) as f32 * ITEM_H + acts.len() as f32 + SEP_H;

    // The strip over the menu's top-left at the pointer, all of it kept inside the window.
    let (ww, wh) = s.window_size.get();
    let strip_h = if can_react { BAR_H + GAP } else { 0.0 };
    let w = if can_react { BAR_W.max(CARD_W) } else { CARD_W };
    let x = menu.x.min(ww - EDGE - w).max(EDGE);
    let y = (menu.y - strip_h).min(wh - EDGE - strip_h - card_h).max(EDGE);

    let mut root = el().key("msg-menu-layer").absolute(0.0, 0.0).w_full().h_full()
        .modal(false, |s: &mut State| s.msg_menu = None)
        .on_press(|s: &mut State| s.msg_menu = None)
        .on_secondary_press(|s: &mut State, _, _: &mut Tx| s.msg_menu = None)
        .focusable(true).no_focus_ring().autofocus();
    if can_react {
        let (px, py) = (menu.x, menu.y);
        let mut strip = row().key("msg-reactions").gap(2.0).padding(BAR_PAD).center_y().role("toolbar").label(tr!("表情回应", "Reactions")).focus_group();
        for (e, mine) in s.quick_reactions(&id) {
            let label = if mine { trf!("{e}，已回应，再点取消", "{e}, yours: click to take it back") } else { trf!("用 {e} 回应", "React with {e}") };
            let id = id.clone();
            let on = e.clone();
            strip = strip.child(
                el().size(EMOJI, EMOJI).radius(EMOJI / 2.0).center().role("button").label(label).focusable(true)
                    .fill(if mine { super::accent().alpha(0.35) } else { Color::TRANSPARENT })
                    .focus_highlight(k.c.hover)
                    .on_press(move |s: &mut State| {
                        s.msg_menu = None;
                        s.react(&id, &on);
                    })
                    .child(text(e).font(super::ts(23.0, 400.0))),
            );
        }
        let more = el().size(32.0, 32.0).radius(16.0).center().fill(k.c.text_base.alpha(0.08)).hover(k.c.hover)
            .role("button").label(tr!("更多表情", "More emoji")).help(tr!("更多表情", "More emoji")).focusable(true)
            .on_press({
                let id = id.clone();
                move |s: &mut State| s.react_more(&id, px, py)
            })
            .child(icon(&icons::CHEVRON_DOWN, 16.0).color(k.c.text_muted));
        strip = strip.child(el().w(1.0).h(22.0).mx(3.0).fill(k.c.border_base)).child(more);
        root = root.child(popover::raised(k, strip, BAR_H / 2.0).absolute(x, y));
    }
    root = root.child(popover::raised(k, card, 12.0).absolute(x, y + strip_h));
    vec![root]
}

fn item(k: &Kit, act: Act, danger: bool) -> El {
    let (glyph, label) = act.look();
    let (fg, ic) = if danger { (k.c.danger.fg, k.c.danger.fg) } else { (k.c.text_base, k.c.text_muted) };
    row().h(ITEM_H).px(10.0).gap(10.0).radius(7.0).center_y().role("menuitem").label(label).focusable(true)
        .focus_highlight(k.c.hover)
        .child(icon(glyph, 16.0).color(ic))
        .child(text(label).font(k.ty.ui).color(fg))
}

/// "删除消息？": for this device, or (my own, within a day) for everyone.
pub fn confirm_delete(s: &State, k: &Kit) -> Vec<El> {
    let Some(id) = s.confirm_delete_msg.clone() else { return Vec::new() };
    let Some(m) = s.msgs.iter().find(|m| m.id == id) else { return Vec::new() };
    let everyone = fresh(m);
    let body = if everyone {
        tr!("可以只从此设备上删除，也可以为所有人删除。", "Delete it from this device only, or for everyone in the chat.")
    } else {
        tr!("这条消息会从此设备上删除，其他人和你的其他设备不受影响。", "Deletes it from this device. Other people and your other devices keep it.")
    };
    let local = {
        let id = id.clone();
        move |s: &mut State| {
            s.confirm_delete_msg = None;
            s.delete_local(&id);
        }
    };
    let mut buttons = row().gap(8.0).justify_end().pt(6.0)
        .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.confirm_delete_msg = None).build(k));
    if everyone {
        buttons = buttons
            .child(Button::new(tr!("在此设备上删除", "Delete on this device")).variant(ButtonVariant::Neutral).on_press(local).build(k))
            .child(Button::new(tr!("为所有人删除", "Delete for everyone")).variant(ButtonVariant::Danger).on_press(move |s: &mut State| {
                s.confirm_delete_msg = None;
                s.delete_for_everyone(&id);
            }).build(k));
    } else {
        buttons = buttons.child(Button::new(tr!("删除", "Delete")).variant(ButtonVariant::Danger).on_press(local).build(k));
    }
    let panel = col().key("confirm-msg").w(380.0).padding(20.0).gap(12.0)
        .child(text(tr!("删除消息？", "Delete message?")).font(super::ts(16.0, 650.0)).color(k.c.text_base).wrap())
        .child(text(body).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(buttons);
    super::dialog(k, "confirm-msg", panel, |s| s.confirm_delete_msg = None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(status: Status) -> Msg {
        Msg {
            id: "m".into(),
            ts: model::now_millis(),
            sender: String::new(),
            sender_aci: "me".into(),
            mine: true,
            body: "hi".into(),
            atts: Vec::new(),
            quote: None,
            preview: None,
            reactions: Vec::new(),
            status,
            expire_secs: 0,
            notice: false,
            ranges: Vec::new(),
            edited: false,
            deleted: false,
            extra: model::Extra::None,
        }
    }

    /// Only a message that went out can be edited or deleted for everyone.
    #[test]
    fn an_unsent_message_is_only_here() {
        assert!(fresh(&mine(Status::Sent)));
        assert!(!fresh(&mine(Status::Sending)));
        assert!(!fresh(&mine(Status::Failed("no such file".into()))));
    }
}

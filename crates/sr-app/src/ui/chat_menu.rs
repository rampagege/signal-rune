//! The open chat's menu, under the ⋯ at its top right, as Signal Desktop has it: disappearing
//! messages and muting (each opens its choices), the chat's settings and media, choosing
//! messages, then what the chat list's own menu does: unread, pin, archive, block, delete.

use rune::{El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Placement, popover};

use super::icons;
use crate::{ChatMenu, State, model};

pub const ANCHOR: &str = "chat-more";
const W: f32 = 232.0;

/// A row: icon, label, and at its end a chevron (it opens choices) or a tick (the one chosen).
fn item(k: &Kit, glyph: Option<&'static rune::Icon>, label: &str, end: Option<&'static rune::Icon>) -> El {
    let mut r = row().h(32.0).px(10.0).gap(10.0).radius(7.0).center_y().role("menuitem").label(label.to_string()).focusable(true).focus_highlight(k.c.hover);
    r = match glyph {
        Some(g) => r.child(icon(g, 16.0).color(k.c.text_muted)),
        None => r.child(el().size(16.0, 16.0)),
    };
    r = r.child(text(label.to_string()).font(k.ty.ui).color(k.c.text_base).grow(1.0).min_w(0.0).truncate());
    match end {
        Some(g) => r.child(icon(g, 14.0).color(k.c.text_muted)),
        None => r,
    }
}

fn separator(k: &Kit) -> El {
    el().h(1.0).mx(6.0).my(4.0).fill(k.c.border_base)
}

/// A page's first row: back to the list.
fn back(k: &Kit, title: &str) -> El {
    item(k, Some(&icons::BACK), title, None).key("chat-menu-back").on_press(|s: &mut State| s.chat_menu = Some(ChatMenu::Main))
}

pub fn layer(s: &State, k: &Kit) -> Vec<El> {
    let (Some(page), Some(key)) = (s.chat_menu, s.selected.clone()) else { return Vec::new() };
    let Some(t) = s.threads.iter().find(|t| t.key == key) else { return Vec::new() };
    let details = s.details.as_ref().filter(|d| d.key == key);
    let mut card = col().key("chat-menu").w(W).padding(6.0).gap(1.0).role("menu").label(tr!("聊天菜单", "Chat menu")).focus_group();
    match page {
        ChatMenu::Main => {
            let (group, muted, pinned, archived, blocked) = (t.is_group, s.is_muted(&key), s.pinned_keys().contains(&key), s.is_archived(t), s.is_blocked(&key));
            // A group's timer is the group's to change: not offered when we may not.
            if !(group && details.is_some_and(|d| !d.can_edit())) && !t.left {
                card = card.child(item(k, Some(&icons::TIMER), tr!("限时消息", "Disappearing messages"), Some(&icons::CHEVRON_RIGHT)).key("chat-menu-timer").on_press(|s: &mut State| s.chat_menu = Some(ChatMenu::Timer)));
            }
            card = card
                .child(item(k, Some(if muted { &icons::BELL_OFF } else { &icons::BELL }), tr!("静音通知", "Mute notifications"), Some(&icons::CHEVRON_RIGHT)).key("chat-menu-mute").on_press(|s: &mut State| s.chat_menu = Some(ChatMenu::Mute)))
                .child(item(k, Some(&icons::SETTINGS), if group { tr!("群组设置", "Group settings") } else { tr!("聊天设置", "Chat settings") }, None).on_press(|s: &mut State| {
                    s.chat_menu = None;
                    s.open_details();
                }))
                .child(item(k, Some(&icons::MEDIA), tr!("全部媒体", "All media"), None).on_press(|s: &mut State| {
                    s.chat_menu = None;
                    s.open_media();
                }));
            // An agent looks after the chat (not Note to Self, nor a group we left).
            if !t.is_self && !t.left {
                let key = key.clone();
                card = card.child(item(k, Some(&icons::BOT), tr!("托管…", "Look after…"), None).key("chat-menu-tend").on_press(move |s: &mut State| {
                    s.chat_menu = None;
                    s.open_tend(&key);
                }));
            }
            card = card
                .child(separator(k))
                .child(item(k, Some(&icons::SELECT), tr!("选择消息", "Select messages"), None).on_press(|s: &mut State| {
                    s.chat_menu = None;
                    s.start_choosing();
                }))
                .child(separator(k));
            let toggle = |card: El, glyph: &'static rune::Icon, label: &str, act: fn(&mut State, &str)| {
                let key = key.clone();
                card.child(item(k, Some(glyph), label, None).on_press(move |s: &mut State| {
                    s.chat_menu = None;
                    act(s, &key);
                }))
            };
            card = toggle(card, &icons::UNREAD, tr!("标记为未读", "Mark as unread"), |s, key| s.set_marked_unread(key, true));
            card = if pinned { toggle(card, &icons::UNPIN, tr!("取消置顶", "Unpin chat"), |s, key| s.set_chat_pinned(key, false)) } else { toggle(card, &icons::PIN, tr!("置顶聊天", "Pin chat"), |s, key| s.set_chat_pinned(key, true)) };
            card = if archived { toggle(card, &icons::ARCHIVE, tr!("取消归档", "Unarchive"), |s, key| s.set_archived(key, false)) } else { toggle(card, &icons::ARCHIVE, tr!("归档", "Archive"), |s, key| s.set_archived(key, true)) };
            if !t.is_self {
                card = if blocked { toggle(card, &icons::BLOCK, tr!("解除屏蔽", "Unblock"), |s, key| s.set_blocked(key, false)) } else { toggle(card, &icons::BLOCK, tr!("屏蔽", "Block"), |s, key| s.confirm_block = Some(key.to_string())) };
            }
            card = toggle(card, &icons::TRASH, tr!("删除", "Delete"), |s, key| s.confirm_delete_chat = Some(key.to_string()));
        }
        ChatMenu::Timer => {
            let (group, now) = (t.is_group, details.map(|d| d.timer));
            card = card.child(back(k, tr!("限时消息", "Disappearing messages"))).child(separator(k));
            for secs in [0u32, 30, 300, 3600, 8 * 3600, 86400, 7 * 86400, 28 * 86400] {
                card = card.child(item(k, None, &model::timer_label(secs), (now == Some(secs)).then_some(&icons::TICK)).on_press(move |s: &mut State| {
                    s.chat_menu = None;
                    if group {
                        s.group_change(crate::groups::Change::Timer(secs));
                    } else {
                        s.set_timer(secs);
                    }
                }));
            }
        }
        ChatMenu::Mute => {
            const HOUR: u64 = 3600 * 1000;
            card = card.child(back(k, tr!("静音通知", "Mute notifications"))).child(separator(k));
            let mut choices: Vec<(String, Option<u64>)> = Vec::new();
            if s.is_muted(&key) {
                choices.push((tr!("取消静音", "Unmute").to_string(), None));
            }
            choices.extend([
                (tr!("静音 1 小时", "Mute for 1 hour").to_string(), Some(HOUR)),
                (tr!("静音 8 小时", "Mute for 8 hours").to_string(), Some(8 * HOUR)),
                (tr!("静音 1 天", "Mute for 1 day").to_string(), Some(24 * HOUR)),
                (tr!("静音 1 周", "Mute for 1 week").to_string(), Some(7 * 24 * HOUR)),
                (tr!("始终静音", "Mute always").to_string(), Some(u64::MAX)),
            ]);
            for (label, span) in choices {
                let key = key.clone();
                card = card.child(item(k, None, &label, None).on_press(move |s: &mut State| {
                    s.chat_menu = None;
                    let until = match span {
                        None => 0,
                        Some(u64::MAX) => i64::MAX as u64,
                        Some(span) => model::now_millis() + span,
                    };
                    s.set_muted_until(&key, until);
                }));
            }
        }
    }
    let scrim = rune_kit::scrim("chat-menu-scrim", |s: &mut State| s.chat_menu = None);
    vec![scrim, popover::anchored(k, popover::raised(k, card, 12.0), ANCHOR, Placement::BottomEnd, 6.0)]
}

/// "屏蔽 X？": what blocking does, then the block.
pub fn confirm_block(s: &State, k: &Kit) -> Vec<El> {
    let Some(key) = s.confirm_block.clone() else { return Vec::new() };
    let title = s.threads.iter().find(|t| t.key == key).map(|t| s.title_of(&t.key, &t.title)).unwrap_or_default();
    let body = if key.starts_with("g:") {
        tr!("屏蔽后不再收到这个群组的消息和更新，其他成员也无法再把你加回来。", "You won't get this group's messages or updates, and its members can't add you again.")
    } else {
        tr!("屏蔽后对方无法给你打电话或发消息，对方不会收到通知。", "They won't be able to call you or send you messages, and they won't be told.")
    };
    let panel = col().key("confirm-block").w(380.0).padding(20.0).gap(12.0)
        .child(text(trf!("屏蔽「{title}」？", "Block “{title}”?")).font(super::ts(16.0, 650.0)).color(k.c.text_base).wrap())
        .child(text(body).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(row().gap(8.0).justify_end().pt(6.0)
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.confirm_block = None).build(k))
            .child(Button::new(tr!("屏蔽", "Block")).variant(ButtonVariant::Danger).on_press(move |s: &mut State| {
                s.confirm_block = None;
                s.set_blocked(&key, true);
            }).build(k)));
    super::dialog(k, "confirm-block", panel, |s| s.confirm_block = None)
}

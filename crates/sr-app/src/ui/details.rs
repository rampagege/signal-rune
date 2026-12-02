//! A conversation's details, as Signal Desktop lays them out: the face and name, quick
//! actions, settings cards (nickname, colour, notifications, media, safety number), then shared
//! groups for a person or members for a group. Calls, reporting and group administration are
//! the official client's and stay out.

use rune::{Color, El, ScrollSpec, Tx, col, el, icon, oklch, row, text};
use rune_kit::{Kit, TextInput};

use super::avatar::{avatar, badged};
use super::{TITLEBAR, accent, icons, official_title};
use crate::model::{self, AttKind, ThreadRow};
use crate::{DetailsPage, State};

/// Signal's chat colours (bubble fill for what we send).
pub const COLORS: [(&str, &str, f32, f32, f32); 9] = [
    ("蓝色", "Blue", 0.55, 0.2, 262.0),
    ("靛蓝", "Indigo", 0.5, 0.2, 280.0),
    ("紫色", "Purple", 0.52, 0.2, 305.0),
    ("梅红", "Plum", 0.52, 0.19, 345.0),
    ("绯红", "Crimson", 0.55, 0.2, 22.0),
    ("橙色", "Orange", 0.62, 0.17, 50.0),
    ("森绿", "Forest", 0.55, 0.13, 150.0),
    ("青色", "Teal", 0.58, 0.11, 200.0),
    ("灰色", "Gray", 0.5, 0.02, 260.0),
];

pub fn color(i: usize) -> Color {
    let (_, _, l, c, h) = COLORS[i.min(COLORS.len() - 1)];
    oklch(l, c, h)
}

/// The bubble colour for what we send in `key`.
pub fn bubble(s: &State, key: &str) -> Color {
    s.prefs.chats.get(key).and_then(|c| c.color).map_or_else(super::theme::mine, color)
}

const W: f32 = 680.0;

pub fn page(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let back = el().size(32.0, 32.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("返回", "Back")).focusable(true)
        .on_press(|s: &mut State| match s.details_page {
            DetailsPage::Main => s.details_open = false,
            _ => s.details_page = DetailsPage::Main,
        })
        .child(icon(&icons::BACK, 20.0).color(k.c.text_base));
    let bar = row().key("details-bar").h(TITLEBAR).px(16.0).gap(8.0).center_y().window_drag().child(back);
    let body = match s.details_page {
        DetailsPage::Main => main(s, k, t),
        DetailsPage::Media => media(s, k, t),
        DetailsPage::Safety => safety(s, k, t),
    };
    col().grow(1.0).h_full().min_w(0.0).fill(k.c.page)
        .child(bar)
        .child(col().key("details-scroll").scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0)
            .child(row().w_full().justify_center().pb(40.0).child(col().w(W).max_w(W).gap(16.0).child(body))))
}

fn card(k: &Kit) -> El {
    col().w_full().py(6.0).radius(14.0).fill(k.c.bg_base)
}

/// A settings row: icon, label (and a second line), and what sits at the right.
fn line(k: &Kit, glyph: &'static rune::Icon, label: &str, sub: Option<String>, right: Option<El>) -> El {
    let mut words = col().gap(2.0).grow(1.0).min_w(0.0).child(text(label.to_string()).font(k.ty.ui).color(k.c.text_base));
    if let Some(sub) = sub {
        words = words.child(text(sub).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
    }
    let mut r = row().px(14.0).py(10.0).gap(12.0).center_y().radius(10.0).mx(4.0)
        .child(icon(glyph, 20.0).color(k.c.text_base))
        .child(words);
    if let Some(right) = right {
        r = r.child(right);
    }
    r
}

fn section_title(k: &Kit, title: String) -> El {
    row().px(14.0).pt(8.0).child(text(title).font(crate::ui::ts(13.0, 650.0)).color(k.c.text_base))
}

fn mute_label(until: u64) -> Option<String> {
    let now = model::now_millis();
    if until <= now {
        return None;
    }
    // Signal writes "always" as a far-future time.
    if until > now + 365 * 24 * 3600 * 1000 {
        return Some(tr!("已总是静音", "Muted").into());
    }
    let t = chrono::DateTime::from_timestamp_millis(until as i64).map(|d| d.with_timezone(&chrono::Local));
    Some(match t {
        Some(t) => trf!("静音至 {}", "Muted until {}", t.format("%m-%d %H:%M")),
        None => tr!("已静音", "Muted").into(),
    })
}


/// The mute menu (Signal's durations), anchored to the element keyed `anchor`.
fn mute_menu(tx: &mut Tx, key: String, anchor: &str, muted: bool) {
    const H: u64 = 3600 * 1000;
    let mut menu = rune::PopupMenu::new();
    if muted {
        menu = menu.item(rune::PopupItem::new("0", tr!("取消静音", "Unmute"))).separator();
    }
    for (id, label) in [("1h", tr!("静音 1 小时", "Mute for 1 hour")), ("8h", tr!("静音 8 小时", "Mute for 8 hours")), ("1d", tr!("静音 1 天", "Mute for 1 day")), ("1w", tr!("静音 1 周", "Mute for 1 week")), ("always", tr!("始终静音", "Mute always"))] {
        menu = menu.item(rune::PopupItem::new(id, label));
    }
    tx.popup_menu(menu, anchor, move |s: &mut State, picked, _| {
        let now = model::now_millis();
        let until = match picked.as_deref() {
            Some("0") => 0,
            Some("1h") => now + H,
            Some("8h") => now + 8 * H,
            Some("1d") => now + 24 * H,
            Some("1w") => now + 7 * 24 * H,
            Some("always") => i64::MAX as u64,
            _ => return,
        };
        s.set_muted_until(&key, until);
    });
}

fn action(k: &Kit, key: &str, glyph: &'static rune::Icon, label: &str) -> El {
    col().key(key.to_string()).gap(6.0).items_center().w(64.0).role("button").label(label.to_string()).focusable(true)
        .child(el().size(48.0, 36.0).radius(18.0).fill(k.c.bg_base).hover(k.c.hover).center().child(icon(glyph, 20.0).color(k.c.text_base)))
        .child(text(label.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_base))
}

fn main(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let dark = s.dark.get();
    let d = s.details.as_ref().filter(|d| d.key == t.key);
    let title = s.title_of(&t.key, &t.title);
    // Face, name, about.
    let face = badged(avatar(k, &t.key, &title, t.is_self, 80.0, s.avatars.get(&t.key)), 80.0, s.badges.get(&t.key), dark);
    let name = text(title.clone()).font(crate::ui::ts(24.0, 600.0)).color(k.c.text_base);
    let mut head = col().items_center().gap(6.0).pt(12.0)
        .child(face)
        .child(if t.is_self { official_title(name, 22.0) } else { name });
    let sub = match d {
        Some(d) if t.is_group => d.description.clone(),
        Some(d) => d.about.clone(),
        None => String::new(),
    };
    if !sub.is_empty() {
        head = head.child(text(sub).font(k.ty.small).color(k.c.text_muted).wrap().align(rune::Align::Center).max_w(480.0));
    }
    let muted = s.is_muted(&t.key);
    let key = t.key.clone();
    let mute = action(k, "act-mute", if muted { &icons::BELL_OFF } else { &icons::BELL }, if muted { tr!("取消静音", "Unmute") } else { tr!("静音", "Mute") })
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            if s.is_muted(&key) {
                s.set_muted_until(&key, 0);
            } else {
                mute_menu(tx, key.clone(), "act-mute", false);
            }
        });
    let search = action(k, "act-search", &icons::SEARCH, tr!("搜索", "Search")).on_press(|s: &mut State| s.search_chat());
    let mut actions = row().pt(10.0).gap(8.0);
    if !t.is_self {
        actions = actions.child(mute);
    }
    actions = actions.child(search);
    // A group we may edit: its name and description, and (click the face) its photo.
    if t.is_group && !t.left && d.is_some_and(|d| d.can_edit()) {
        actions = actions.child(action(k, "act-edit", &icons::COMPOSE, tr!("编辑", "Edit")).on_press(|s: &mut State| s.open_group_edit()));
        actions = actions.child(action(k, "act-photo", &icons::MEDIA, tr!("群头像", "Photo")).on_press_tx(|s: &mut State, tx: &mut Tx| s.pick_group_avatar(tx)));
    }
    head = head.child(actions);

    // Settings card.
    let mut settings = card(k);
    if let Some(d) = d
        && !t.is_self
    {
        let sub = if t.is_group { tr!("启用后，该群组收发的消息将在查看之后消失。", "When on, messages in this group disappear after they've been seen.") } else { tr!("启用后，此一对一聊天中收发的消息将会在读取后消失。", "When on, messages in this chat disappear after they've been read.") };
        let row_ = line(k, &icons::TIMER, tr!("限时消息", "Disappearing messages"), Some(sub.into()), Some(pill(k, model::timer_label(d.timer)))).key("row-timer");
        // A 1:1 timer is ours to set; a group's is a group change (when we may make it).
        let group = t.is_group;
        settings = settings.child(if group && !d.can_edit() {
            row_
        } else {
            let current = d.timer;
            row_.hover(k.c.hover).role("button").focusable(true).on_press_tx(move |_: &mut State, tx: &mut Tx| {
                let mut menu = rune::PopupMenu::new();
                for secs in [0u32, 30, 300, 3600, 8 * 3600, 86400, 7 * 86400, 28 * 86400] {
                    let mark = if secs == current { "✓ " } else { "" };
                    menu = menu.item(rune::PopupItem::new(secs.to_string(), format!("{mark}{}", model::timer_label(secs))));
                }
                tx.popup_menu(menu, "row-timer", move |s: &mut State, picked, _| {
                    if let Some(secs) = picked.and_then(|p| p.parse::<u32>().ok()) {
                        if group {
                            s.group_change(crate::groups::Change::Timer(secs));
                        } else {
                            s.set_timer(secs);
                        }
                    }
                });
            })
        });
    }
    if !t.is_group && !t.is_self {
        settings = settings.child(nickname_line(s, k, t));
    }
    let ci = s.prefs.chats.get(&t.key).and_then(|c| c.color);
    let key = t.key.clone();
    settings = settings.child(
        line(k, &icons::PALETTE, tr!("聊天颜色", "Chat color"), None, Some(el().size(20.0, 20.0).radius(10.0).fill(bubble(s, &t.key))))
            .key("row-color").hover(k.c.hover).role("button").focusable(true)
            .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                let mut menu = rune::PopupMenu::new();
                for (i, (zh, en, ..)) in COLORS.iter().enumerate() {
                    let name = if crate::i18n::en() { en } else { zh };
                    let mark = if ci.unwrap_or(0) == i { "✓ " } else { "" };
                    menu = menu.item(rune::PopupItem::new(i.to_string(), format!("{mark}{name}")));
                }
                let key = key.clone();
                tx.popup_menu(menu, "row-color", move |s: &mut State, picked, _| {
                    if let Some(i) = picked.and_then(|p| p.parse::<usize>().ok()) {
                        s.set_chat_color(&key, if i == 0 { None } else { Some(i) });
                    }
                });
            }),
    );
    if !t.is_self {
        let key = t.key.clone();
        let value = mute_label(s.muted_until(&t.key)).unwrap_or_default();
        settings = settings.child(
            line(k, &icons::BELL, tr!("提醒", "Notifications"), None, Some(text(value).font(k.ty.small).color(k.c.text_muted)))
                .key("row-notify").hover(k.c.hover).role("button").focusable(true)
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    let muted = s.is_muted(&key);
                    mute_menu(tx, key.clone(), "row-notify", muted);
                }),
        );
    }
    settings = settings.child(
        line(k, &icons::MEDIA, tr!("媒体、链接和文件", "Media, links and files"), None, None).hover(k.c.hover).role("button").focusable(true)
            .on_press(|s: &mut State| s.details_page = DetailsPage::Media),
    );
    if !t.is_group && !t.is_self && d.is_some_and(|d| d.safety.is_some()) {
        settings = settings.child(
            line(k, &icons::SHIELD, tr!("查看安全码", "View safety number"), None, None).hover(k.c.hover).role("button").focusable(true)
                .on_press(|s: &mut State| s.details_page = DetailsPage::Safety),
        );
    }
    let mut out = col().gap(16.0).child(head).child(settings);

    let Some(d) = d else {
        return out.child(row().justify_center().py(12.0).child(text(tr!("正在载入…", "Loading…")).font(k.ty.small).color(k.c.text_muted)));
    };
    if !t.is_group && !t.is_self && !d.common_groups.is_empty() {
        let mut groups = card(k);
        for (key, title) in &d.common_groups {
            let key2 = key.clone();
            groups = groups.child(
                row().px(14.0).py(8.0).mx(4.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("button").label(title.clone()).focusable(true)
                    .on_press(move |s: &mut State| s.select(&key2))
                    .child(avatar(k, key, title, false, 32.0, s.avatars.get(key)))
                    .child(text(title.clone()).font(k.ty.ui).color(k.c.text_base)),
            );
        }
        out = out.child(col().gap(8.0).child(section_title(k, if crate::i18n::en() { crate::i18n::count(d.common_groups.len() as u64, "group in common", "groups in common") } else { format!("{} 个共同群组", d.common_groups.len()) })).child(groups));
    }
    if t.is_group && !t.left && d.admin {
        // The invite link: on (with or without an admin's approval), copy, reset, off.
        let (sub, on, approval, link) = match &d.link {
            Some(l) if d.link_approval => (tr!("已开启 · 需要管理员批准", "On · admin approval").to_string(), true, true, l.clone()),
            Some(l) => (tr!("已开启", "On").to_string(), true, false, l.clone()),
            None => (tr!("已关闭", "Off").to_string(), false, false, String::new()),
        };
        out = out.child(card(k).child(
            line(k, &icons::EXTERNAL, tr!("群组链接", "Group link"), Some(sub), None).key("row-link").hover(k.c.hover).role("button").focusable(true)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    let mut menu = rune::PopupMenu::new();
                    if on {
                        menu = menu.item(rune::PopupItem::new("copy", tr!("复制链接", "Copy link")))
                            .item(rune::PopupItem::new("approval", if approval { tr!("取消管理员批准", "Don't require approval") } else { tr!("需要管理员批准", "Require admin approval") }))
                            .item(rune::PopupItem::new("reset", tr!("重置链接", "Reset link")))
                            .separator()
                            .item(rune::PopupItem::new("off", tr!("关闭链接", "Turn off link")));
                    } else {
                        menu = menu.item(rune::PopupItem::new("on", tr!("开启链接", "Turn on link"))).item(rune::PopupItem::new("on-approval", tr!("开启链接（需要管理员批准）", "Turn on link (admin approval)")));
                    }
                    let link = link.clone();
                    tx.popup_menu(menu, "row-link", move |s: &mut State, picked, tx| {
                        use crate::groups::Change;
                        match picked.as_deref() {
                            Some("copy") => tx.copy(link.clone()),
                            Some("approval") => s.group_change(Change::Link { on: true, approval: !approval }),
                            Some("reset") => s.group_change(Change::ResetLink),
                            Some("off") => s.group_change(Change::Link { on: false, approval: false }),
                            Some("on") => s.group_change(Change::Link { on: true, approval: false }),
                            Some("on-approval") => s.group_change(Change::Link { on: true, approval: true }),
                            _ => {}
                        }
                    });
                }),
        ));
    }
    if t.is_group {
        out = out.child(members(s, k, d));
        if d.requests > 0 {
            out = out.child(card(k).child(line(k, &icons::PEOPLE, tr!("请求与邀请", "Requests & invites"), None, Some(text(d.requests.to_string()).font(k.ty.small).color(k.c.text_muted)))));
        }
    }
    if !t.is_self {
        out = out.child(danger_card(s, k, t));
    }
    out
}

/// Archive, and block (red, confirmed from a menu), at the foot as in Signal.
fn danger_card(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let archived = s.prefs.chats.get(&t.key).and_then(|c| c.archived).unwrap_or_else(|| s.chat_sync.get(&t.key).is_some_and(|c| c.archived));
    let key = t.key.clone();
    let archive = line(k, &icons::ARCHIVE, if archived { tr!("取消归档", "Unarchive") } else { tr!("归档", "Archive") }, None, None)
        .hover(k.c.hover).role("button").focusable(true)
        .on_press(move |s: &mut State| s.set_archived(&key, !archived));
    let blocked = s.is_blocked(&t.key);
    let what = if t.is_group { tr!("群组", "group") } else { tr!("联系人", "person") };
    let red = k.c.danger.fg;
    let key = t.key.clone();
    let block = row().key("row-block").px(14.0).py(10.0).gap(12.0).center_y().radius(10.0).mx(4.0).hover(k.c.hover).role("button").focusable(true)
        .child(icon(&icons::BLOCK, 20.0).color(if blocked { k.c.text_base } else { red }))
        .child(text(if blocked { trf!("解除屏蔽此{what}", "Unblock this {what}") } else { trf!("屏蔽此{what}", "Block this {what}") }).font(k.ty.ui).color(if blocked { k.c.text_base } else { red }))
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            if blocked {
                s.set_blocked(&key, false);
                return;
            }
            let menu = rune::PopupMenu::new().item(rune::PopupItem::new("block", if key.starts_with("g:") { tr!("屏蔽后不再收到这个群组的消息", "Blocking stops this group's messages") } else { tr!("屏蔽后对方无法给你发消息", "Blocking stops them from messaging you") }).symbol("hand.raised"));
            let key = key.clone();
            tx.popup_menu(menu, "row-block", move |s: &mut State, picked, _| {
                if picked.as_deref() == Some("block") {
                    s.set_blocked(&key, true);
                }
            });
        });
    let mut card_ = card(k).child(archive);
    if t.is_group && !t.left {
        let key = t.key.clone();
        card_ = card_.child(
            row().key("row-leave").px(14.0).py(10.0).gap(12.0).center_y().radius(10.0).mx(4.0).hover(k.c.hover).role("button").focusable(true)
                .child(icon(&icons::LEAVE, 20.0).color(red))
                .child(text(tr!("退出群组", "Leave group")).font(k.ty.ui).color(red))
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    let menu = rune::PopupMenu::new().item(rune::PopupItem::new("leave", tr!("退出后将不再收到这个群组的消息", "After leaving you won't get this group's messages")).symbol("rectangle.portrait.and.arrow.right"));
                    let key = key.clone();
                    tx.popup_menu(menu, "row-leave", move |s: &mut State, picked, _| {
                        if picked.as_deref() == Some("leave") {
                            s.leave_group(&key);
                        }
                    });
                }),
        );
    }
    card_.child(block)
}

fn pill(k: &Kit, label: String) -> El {
    row().px(10.0).py(4.0).radius(12.0).fill(k.c.bg_button_neutral).child(text(label).font(k.ty.small_medium).color(k.c.text_base))
}

fn nickname_line(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let current = s.prefs.chats.get(&t.key).and_then(|c| c.nickname.clone()).or_else(|| s.chat_sync.get(&t.key).and_then(|c| c.nickname.clone()));
    if let Some(edit) = &s.nickname_edit {
        let key = t.key.clone();
        let key2 = t.key.clone();
        let input = TextInput::new(edit)
            .placeholder(tr!("只有你能看到的名字", "A name only you see"))
            .width(None)
            .on_edit(|s: &mut State| s.nickname_edit.as_mut().expect("editing"))
            .on_submit(move |s: &mut State, _: &mut Tx| {
                let name = s.nickname_edit.as_ref().map(|e| e.text.clone());
                s.set_nickname(&key, name);
            })
            .build(k)
            .key("nickname-input");
        let clear = el().px(10.0).py(5.0).radius(8.0).hover(k.c.hover).role("button").label(tr!("清除昵称", "Clear nickname")).focusable(true)
            .on_press(move |s: &mut State| s.set_nickname(&key2, None))
            .child(text(tr!("清除", "Clear")).font(k.ty.small).color(k.c.text_muted));
        return row().px(14.0).py(8.0).mx(4.0).gap(12.0).center_y()
            .child(icon(&icons::COMPOSE, 20.0).color(k.c.text_base))
            .child(col().grow(1.0).min_w(0.0).child(input))
            .child(clear);
    }
    line(k, &icons::COMPOSE, tr!("昵称", "Nickname"), current.clone().map(|n| trf!("{n}（只有你能看到）", "{n} (only you see it)")), Some(text(tr!("编辑", "Edit")).font(k.ty.small).color(k.c.text_muted)))
        .hover(k.c.hover).role("button").focusable(true)
        .on_press(move |s: &mut State| {
            let mut e = rune::TextEdit::new(current.clone().unwrap_or_default());
            e.focused = true;
            s.nickname_edit = Some(e);
        })
}

fn members(s: &State, k: &Kit, d: &model::Details) -> El {
    let dark = s.dark.get();
    let search_on = s.member_query.is_some();
    let toggle = el().size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("搜索成员", "Search members")).focusable(true)
        .on_press(|s: &mut State| {
            s.member_query = if s.member_query.is_some() {
                None
            } else {
                let mut e = rune::TextEdit::new("");
                e.focused = true;
                Some(e)
            };
        })
        .child(icon(&icons::SEARCH, 19.0).color(k.c.text_base));
    let title = row().center_y().pr(4.0).child(section_title(k, if crate::i18n::en() { crate::i18n::count(d.members.len() as u64, "member", "members") } else { format!("{} 名成员", d.members.len()) }).grow(1.0)).child(toggle);
    let mut list = card(k);
    let q = s.member_query.as_ref().map(|e| e.text.trim().to_lowercase()).unwrap_or_default();
    if let Some(edit) = &s.member_query {
        list = list.child(row().px(12.0).py(6.0).child(
            super::clearable(
                TextInput::new(edit).placeholder(tr!("搜索成员", "Search members")).leading_icon(&rune_kit::glyphs::SEARCH).width(None).on_edit(|s: &mut State| s.member_query.as_mut().expect("searching")),
                edit,
                |s| s.member_query.as_mut().expect("searching"),
                |_| {},
            )
            .build(k)
            .key("member-search"),
        ));
    }
    let shown: Vec<&model::MemberRow> = d
        .members
        .iter()
        .filter(|m| q.is_empty() || s.title_of(&m.key, &m.name).to_lowercase().contains(&q) || m.label.to_lowercase().contains(&q))
        .collect();
    let limit = if s.members_all || search_on { shown.len() } else { shown.len().min(5) };
    let left = s.threads.iter().any(|t| t.key == d.key && t.left);
    if d.can_add() && !left && q.is_empty() {
        let key = d.key.clone();
        list = list.child(
            row().px(14.0).py(7.0).mx(4.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("button").label(tr!("添加成员", "Add members")).focusable(true)
                .on_press(move |s: &mut State| s.open_people_pick(Some(key.clone())))
                .child(el().size(36.0, 36.0).radius(18.0).fill(k.c.bg_button_neutral).center().child(icon(&icons::PLUS, 18.0).color(k.c.text_base)))
                .child(text(tr!("添加成员", "Add members")).font(k.ty.ui).color(k.c.text_base)),
        );
    }
    for m in &shown[..limit] {
        let name = if m.me { m.name.clone() } else { s.title_of(&m.key, &m.name) };
        let face_key = if m.me { "me".to_string() } else { m.key.clone() };
        let mut words = col().gap(3.0).grow(1.0).min_w(0.0).child(text(name.clone()).font(k.ty.ui).color(k.c.text_base).truncate());
        if !m.label.is_empty() {
            // In the member's colour, as their name and label show in the chat.
            let aci = m.key.strip_prefix("c:").unwrap_or(&m.key);
            words = words.child(row().child(super::chat::label_pill(k, &m.label, super::avatar::name_color(s.name_place(aci), dark))));
        }
        let mut r = row().px(14.0).py(7.0).mx(4.0).gap(12.0).center_y().radius(10.0)
            .child(badged(avatar(k, &face_key, &name, false, 36.0, s.avatars.get(&face_key)), 36.0, s.badges.get(&m.key), dark))
            .child(words);
        if m.admin {
            r = r.child(text(tr!("管理员", "Admin")).font(k.ty.small).color(k.c.text_muted));
        }
        if !m.me {
            let key = m.key.clone();
            r = r.hover(k.c.hover).role("button").label(name).focusable(true).on_press(move |s: &mut State| s.select(&key));
            // An admin's member menu: message, make or unmake admin, remove.
            if d.admin && !left {
                let (key, admin) = (m.key.clone(), m.admin);
                r = r.on_secondary_press(move |_: &mut State, press, tx: &mut Tx| {
                    let menu = rune::PopupMenu::new()
                        .item(rune::PopupItem::new("chat", tr!("发消息", "Message")))
                        .item(rune::PopupItem::new("admin", if admin { tr!("取消管理员", "Remove admin") } else { tr!("设为管理员", "Make admin") }))
                        .separator()
                        .item(rune::PopupItem::new("remove", tr!("移出群组", "Remove from group")));
                    let key = key.clone();
                    tx.popup_menu(menu, press, move |s: &mut State, picked, _| {
                        let aci = key.trim_start_matches("c:").to_string();
                        match picked.as_deref() {
                            Some("chat") => s.select(&key),
                            Some("admin") => s.group_change(crate::groups::Change::Admin { aci, admin: !admin }),
                            Some("remove") => s.group_change(crate::groups::Change::Remove(aci)),
                            _ => {}
                        }
                    });
                });
            }
        }
        list = list.child(r);
    }
    if limit < shown.len() {
        list = list.child(
            row().px(14.0).py(7.0).mx(4.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("button").label(tr!("查看全部", "See all")).focusable(true)
                .on_press(|s: &mut State| s.members_all = true)
                .child(el().size(36.0, 36.0).radius(18.0).fill(k.c.bg_button_neutral).center().child(icon(&icons::CHEVRON_DOWN, 18.0).color(k.c.text_base)))
                .child(text(tr!("查看全部", "See all")).font(k.ty.ui).color(k.c.text_base)),
        );
    }
    col().gap(8.0).child(title).child(list)
}

// ---------- media, links and files ----------

fn links_in(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || "，。！？、（）()<>\"'".contains(c))
        .filter(|w| w.starts_with("https://") || w.starts_with("http://"))
        .map(str::to_string)
        .collect()
}

fn media(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let title = row().justify_center().pt(4.0).child(text(tr!("媒体、链接和文件", "Media, links and files")).font(crate::ui::ts(18.0, 650.0)).color(k.c.text_base));
    let msgs: Vec<&model::Msg> = s.msgs.iter().rev().collect();
    let _ = t;
    // Photos and videos, newest first.
    let mut grid = row().flex_wrap().gap(4.0);
    let mut n_media = 0;
    for m in &msgs {
        for a in m.atts.iter().filter(|a| matches!(a.kind, AttKind::Image | AttKind::Video)) {
            n_media += 1;
            let a2 = a.clone();
            let mut cell = el().size(132.0, 132.0).radius(8.0).fill(k.c.bg_base).center().role("button").label(a.label()).focusable(true)
                .on_press(move |s: &mut State| s.open_att(&a2));
            // Its own small decode, as the grid draws it.
            let grid_key = format!("grid:{}", a.key);
            s.mount_images([grid_key.as_str()]);
            cell = match s.images.get(&grid_key).filter(|i| i.is_ready()) {
                Some(img) => cell.child(el().size(132.0, 132.0).radius(8.0).pixels_fit(&img.pixels(), rune::SurfaceFit::Fill)),
                None => cell.child(text(if a.kind == AttKind::Video { tr!("视频", "Video") } else { tr!("图片", "Photo") }).font(k.ty.text_xsmall).color(k.c.text_muted)),
            };
            grid = grid.child(cell);
        }
    }
    let mut files = card(k);
    let mut n_files = 0;
    for m in &msgs {
        for a in m.atts.iter().filter(|a| matches!(a.kind, AttKind::File | AttKind::Voice)) {
            n_files += 1;
            let a2 = a.clone();
            let name = a.name.clone().unwrap_or_else(|| a.label());
            files = files.child(
                row().px(14.0).py(8.0).mx(4.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("button").label(name.clone()).focusable(true)
                    .on_press(move |s: &mut State| s.open_att(&a2))
                    .child(col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(name).font(k.ty.ui).color(k.c.text_base).truncate())
                        .child(text(format!("{} · {}", model::human_size(a.size), model::day_label(m.ts))).font(k.ty.text_xsmall).color(k.c.text_muted))),
            );
        }
    }
    let mut links = card(k);
    let mut n_links = 0;
    for m in &msgs {
        for url in links_in(&m.body) {
            n_links += 1;
            let u = url.clone();
            links = links.child(
                row().px(14.0).py(8.0).mx(4.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("link").label(url.clone()).focusable(true)
                    .on_press(move |_: &mut State| {
                        let _ = std::process::Command::new("open").arg(&u).spawn();
                    })
                    .child(col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(url).font(k.ty.small).color(accent()).truncate())
                        .child(text(format!("{} · {}", m.sender, model::day_label(m.ts))).font(k.ty.text_xsmall).color(k.c.text_muted))),
            );
        }
    }
    let mut out = col().gap(16.0).child(title);
    let empty = |what: &str| row().px(14.0).py(10.0).child(text(trf!("还没有{what}", "No {what} yet")).font(k.ty.small).color(k.c.text_muted));
    out = out.child(section_title(k, trf!("媒体 · {n_media}", "Media · {n_media}"))).child(if n_media > 0 { grid } else { empty(tr!("照片或视频", "photos or videos")) });
    out = out.child(section_title(k, trf!("文件 · {n_files}", "Files · {n_files}"))).child(if n_files > 0 { files } else { card(k).child(empty(tr!("文件", "files"))) });
    out = out.child(section_title(k, trf!("链接 · {n_links}", "Links · {n_links}"))).child(if n_links > 0 { links } else { card(k).child(empty(tr!("链接", "links"))) });
    out.child(row().px(14.0).child(text(tr!("只列出这台设备上已有的消息。", "Lists only messages on this device.")).font(k.ty.text_xsmall).color(k.c.text_muted)))
}

// ---------- safety number ----------

fn safety(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let title = s.title_of(&t.key, &t.title);
    let Some(number) = s.details.as_ref().filter(|d| d.key == t.key).and_then(|d| d.safety.clone()) else {
        return col().child(text(tr!("没有这位联系人的身份密钥，暂时算不出安全码。", "No identity key for this person yet, so no safety number.")).font(k.ty.small).color(k.c.text_muted));
    };
    let groups: Vec<&str> = number.split(' ').collect();
    let mut digits = col().gap(10.0).items_center().py(24.0).px(28.0).radius(16.0).fill(k.c.bg_base);
    for chunk in groups.chunks(4) {
        let mut r = row().gap(22.0);
        for g in chunk {
            r = r.child(text(g.to_string()).font(crate::ui::ts(22.0, 500.0).mono()).color(k.c.text_base));
        }
        digits = digits.child(r);
    }
    col().gap(18.0).items_center().pt(8.0)
        .child(text(tr!("查看安全码", "View safety number")).font(crate::ui::ts(18.0, 650.0)).color(k.c.text_base))
        .child(digits)
        .child(text(trf!("如需验证与 {title} 的端到端加密，请将上方号码与对方设备上显示的号码进行比对。号码一致，说明你们之间的通信没有被他人截获。", "To verify end-to-end encryption with {title}, compare the numbers above with those on their device. If they match, no one is intercepting your messages.")).font(k.ty.small).color(k.c.text_muted).wrap().align(rune::Align::Center).max_w(480.0))
}

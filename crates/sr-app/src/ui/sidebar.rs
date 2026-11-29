//! Thread list: title band with compose, search, rows (avatar, name, time, preview, status).

use rune::{Color, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Kit, TextInput};

use super::avatar::{avatar, badged};
use super::{TITLEBAR, icons, signal_blue};
use crate::State;
use crate::model::{self, Status};

/// What the list shows: threads matching the search, then contacts to start a chat with.
pub enum Item {
    Thread(usize),
    Header(&'static str),
    Contact(usize),
    /// A message found by search (index into `State::hits`).
    Hit(usize),
    /// "已归档的聊天", with how many.
    Archived(usize),
}

pub fn items(s: &State) -> Vec<Item> {
    let q = s.search.text.trim().to_lowercase();
    if s.search_in.is_some() {
        // In-chat search: only its messages.
        return if q.is_empty() { Vec::new() } else { hit_items(s) };
    }
    if q.is_empty() {
        if s.show_archived {
            return (0..s.threads.len()).filter(|i| s.is_archived(&s.threads[*i])).map(Item::Thread).collect();
        }
        // The phone's pinned chats first, in its order, then everything by time; the archive
        // at the foot, as in Signal.
        let pinned = s.pinned_keys();
        // A folder tab narrows the list by its rules.
        let folder = s.folder.and_then(|i| s.folders.get(i));
        let fits = |i: &usize| {
            let t = &s.threads[*i];
            !s.is_archived(t) && folder.is_none_or(|f| f.holds(&t.key, t.is_group, t.unread > 0, s.is_muted(&t.key)))
        };
        let mut out: Vec<Item> = pinned.iter().filter_map(|k| s.threads.iter().position(|t| t.key == *k)).filter(fits).map(Item::Thread).collect();
        out.extend((0..s.threads.len()).filter(|i| !pinned.contains(&s.threads[*i].key) && fits(i)).map(Item::Thread));
        let archived = s.threads.iter().filter(|t| s.is_archived(t)).count();
        if archived > 0 && folder.is_none() {
            out.push(Item::Archived(archived));
        }
        return out;
    }
    let mut out: Vec<Item> = s.threads.iter().enumerate().filter(|(_, t)| t.title.to_lowercase().contains(&q)).map(|(i, _)| Item::Thread(i)).collect();
    let contacts: Vec<Item> = s
        .contacts
        .iter()
        .enumerate()
        .filter(|(_, c)| c.title.to_lowercase().contains(&q) && !s.threads.iter().any(|t| t.key == c.key))
        .map(|(i, _)| Item::Contact(i))
        .collect();
    if !contacts.is_empty() {
        out.push(Item::Header(tr!("联系人", "Contact")));
        out.extend(contacts);
    }
    out.extend(hit_items(s));
    out
}

/// The "消息" section: what search found, or that it's still looking / found nothing.
fn hit_items(s: &State) -> Vec<Item> {
    let current = s.hits_query == s.search.text.trim();
    let mut out = vec![Item::Header(if s.hits.is_empty() {
        if s.searching || !current { tr!("正在搜索消息…", "Searching messages…") } else { tr!("没有找到相关消息", "No messages found") }
    } else {
        tr!("消息", "Messages")
    })];
    out.extend((0..s.hits.len()).map(Item::Hit));
    out
}

fn item_key(s: &State, item: &Item) -> String {
    match item {
        Item::Thread(i) => s.threads[*i].key.clone(),
        Item::Header(h) => format!("h:{h}"),
        Item::Contact(i) => format!("n:{}", s.contacts[*i].key),
        Item::Hit(i) => format!("m:{}:{}", s.hits[*i].thread, s.hits[*i].id),
        Item::Archived(n) => format!("archived:{n}"),
    }
}

pub fn sidebar(s: &State, k: &Kit) -> El {
    // Like Signal: nothing next to the title while connected; a warning while not.
    let offline = !s.status.is_empty() && !(s.status.starts_with("在线") || s.status.starts_with("Online"));
    let header = row().h(TITLEBAR).px(20.0).gap(8.0).center_y().window_drag();
    let header = if s.show_archived {
        header.pl(10.0)
            .child(el().size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("返回", "Back")).help(tr!("返回", "Back")).focusable(true)
                .on_press(|s: &mut State| s.show_archived = false)
                .child(icon(&icons::BACK, 20.0).color(k.c.text_base)))
            .child(text(tr!("已归档的聊天", "Archived chats")).font(crate::ui::ts(17.0, 700.0)).color(k.c.text_base))
    } else {
        header.child(text(tr!("聊天", "Chats")).font(crate::ui::ts(17.0, 700.0)).color(k.c.text_base))
    };
    let header = header
        .child(if offline {
            text(s.status.clone()).font(k.ty.text_xsmall).color(k.c.warning.fg).truncate().grow(1.0).min_w(0.0)
        } else {
            el().grow(1.0)
        })
        .child(
            el().key("compose").size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("新建", "New")).help(tr!("新建聊天或群组", "New chat or group")).focusable(true)
                .on_press_tx(|_: &mut State, tx: &mut Tx| {
                    let menu = rune::PopupMenu::new()
                        .item(rune::PopupItem::new("chat", tr!("新建聊天", "New chat")).symbol("square.and.pencil"))
                        .item(rune::PopupItem::new("group", tr!("新建群组", "New group")).symbol("person.3"));
                    tx.popup_menu(menu, "compose", |s: &mut State, picked, _| match picked.as_deref() {
                        Some("chat") => s.search.focused = true,
                        Some("group") => s.open_people_pick(None),
                        _ => {}
                    });
                })
                .child(icon(&icons::COMPOSE, 19.0).color(k.c.text_base)),
        );
    let search = TextInput::new(&s.search)
        .placeholder(if s.search_in.is_some() { tr!("搜索此聊天中的消息", "Search this chat") } else { tr!("搜索或新建聊天", "Search or start a chat") })
        .leading_icon(&rune_kit::glyphs::SEARCH)
        .width(None)
        .on_edit(|s: &mut State| &mut s.search)
        .on_change(|s: &mut State, _: &mut Tx| s.search_changed())
        // Esc leaves a chat's search, then clears the box.
        .on_key(|s: &mut State, key: &rune::KeyEvent, _: &mut Tx| {
            if key.key != rune::Key::Escape {
                return false;
            }
            if s.search_in.is_some() {
                s.end_chat_search();
            } else if !s.search.text.is_empty() {
                s.search = rune::TextEdit::new("");
                s.search.focused = true;
                s.search_changed();
            } else {
                return false;
            }
            true
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.open_first_search_hit())
        .build(k)
        .key("search");
    let list = items(s);
    let count = list.len();
    let rows = col().key("threads").growth(GrowthSpec::default())
        .virtual_rows(
            count,
            74.0,
            |s: &State, i| items(s).get(i).map(|it| item_key(s, it)).unwrap_or_default().into(),
            |s: &State, i| match items(s).get(i) {
                Some(Item::Thread(t)) => thread_row(s, *t),
                Some(Item::Header(h)) => {
                    let k = crate::ui::kit(s.dark.get());
                    row().px(20.0).pt(14.0).pb(6.0).child(text(*h).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
                }
                Some(Item::Contact(c)) => contact_row(s, *c),
                Some(Item::Hit(h)) => hit_row(s, *h),
                Some(Item::Archived(n)) => archived_row(s, *n),
                None => el(),
            },
        )
        .virtual_rows_version((s.search.text.clone(), s.threads.len(), s.contacts.len(), (s.pinned_keys(), s.folder), (s.hits.len(), s.hits.first().map(|h| h.ts), s.searching, s.search_in.clone()), (s.show_archived, s.threads.iter().filter(|t| s.is_archived(t)).count())));
    let mut side = col().key("sidebar").w(320.0).h_full().fill(k.c.bg_base).child(header);
    if let Some(key) = &s.search_in {
        // Signal's in-chat search: the chat it's limited to, which a click leaves.
        let title = s.threads.iter().find(|t| t.key == *key).map(|t| s.title_of(&t.key, &t.title)).unwrap_or_default();
        side = side.child(
            row().mx(12.0).mb(6.0).pl(10.0).pr(4.0).py(4.0).gap(6.0).radius(8.0).fill(k.c.pressed).center_y()
                .child(text(trf!("在「{title}」中搜索", "Searching in “{title}”")).font(k.ty.text_xsmall_medium).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
                .child(el().size(22.0, 22.0).radius(11.0).center().hover(k.c.hover).role("button").label(tr!("搜索全部聊天", "Search all chats")).focusable(true).help(tr!("搜索全部聊天", "Search all chats"))
                    .on_press(|s: &mut State| s.end_chat_search())
                    .child(icon(&icons::CLOSE, 14.0).color(k.c.text_muted))),
        );
    }
    let mut side = side.child(row().px(12.0).pb(10.0).child(search));
    if !s.folders.is_empty() && !s.show_archived && s.search.text.trim().is_empty() {
        // The phone's folders as tabs: 全部, then each.
        let tab = |label: String, on: bool, pick: Option<usize>| {
            el().h(28.0).px(12.0).radius(14.0).center().role("tab").label(label.clone()).focusable(true)
                .fill(if on { k.c.pressed } else { Color::TRANSPARENT })
                .hover(k.c.hover)
                .on_press(move |s: &mut State| s.folder = pick)
                .child(text(label).font(if on { k.ty.small_medium } else { k.ty.small }).color(if on { k.c.text_base } else { k.c.text_muted }))
        };
        let mut tabs = row().gap(4.0).child(tab(tr!("全部", "All").into(), s.folder.is_none(), None));
        for (i, f) in s.folders.iter().enumerate() {
            tabs = tabs.child(tab(f.name.clone(), s.folder == Some(i), Some(i)));
        }
        side = side.child(row().px(12.0).pb(8.0).child(col().scroll_x().w_full().child(tabs)));
    }
    let mut side = side
        .child(col().scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(rows));
    // A downloaded update waits for a restart, as Signal Desktop's banner says.
    if let crate::UpdateState::Ready { version, .. } = &s.update {
        side = side.child(
            row().mx(10.0).mb(10.0).px(12.0).py(8.0).gap(8.0).radius(10.0).fill(signal_blue()).center_y()
                .child(text(trf!("新版本 {version} 已就绪", "Version {version} is ready")).font(k.ty.small_medium).color(Color::WHITE).grow(1.0).min_w(0.0))
                .child(row().px(10.0).py(4.0).radius(8.0).fill(Color::WHITE.alpha(0.2)).hover(Color::WHITE.alpha(0.3)).role("button").label(tr!("重启并更新", "Restart to update")).focusable(true)
                    .on_press(|s: &mut State| s.restart_to_update())
                    .child(text(tr!("重启更新", "Restart")).font(k.ty.small_medium).color(Color::WHITE))),
        );
    }
    if let Some(note) = &s.notice {
        side = side.child(
            row().mx(10.0).mb(10.0).px(12.0).py(8.0).gap(8.0).radius(10.0).fill(k.c.pressed).center_y()
                .child(text(note.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0))
                .child(el().size(20.0, 20.0).radius(10.0).center().hover(k.c.hover).role("button").label(tr!("关闭提示", "Dismiss")).focusable(true)
                    .on_press(|s: &mut State| s.notice = None)
                    .child(text("✕").font(k.ty.text_xsmall).color(k.c.text_muted))),
        );
    }
    side
}

/// Delivery state with Signal's icons: dotted circle (sending), circle (sent), two circles
/// (delivered), two filled circles with the tick cut out (read). `_bg` is what it sits on.
fn status_icon(k: &Kit, status: &Status, color: Color, _bg: Color) -> Option<El> {
    const S: f32 = 18.0;
    let glyph: &'static rune::Icon = match status {
        Status::Sending => &icons::SENDING,
        Status::Sent => &icons::CHECK,
        Status::Delivered => &icons::CHECK2,
        Status::Read => &icons::READ,
        Status::Failed(_) => return Some(icon(&icons::ALERT, 15.0).color(k.c.danger.fg)),
        Status::Received => return None,
    };
    Some(icon(glyph, S).color(color))
}

/// In a bubble: `on` is the bubble's text colour, `bg` its fill.
pub fn status_glyph(k: &Kit, status: &Status, on: Color, bg: Color) -> Option<El> {
    status_icon(k, status, on, bg)
}

/// The list's preview line, as large as Signal's.
const PREVIEW: rune::TextStyle = crate::ui::ts(14.0, 400.0);

fn thread_row(s: &State, i: usize) -> El {
    let k = crate::ui::kit(s.dark.get());
    let t = &s.threads[i];
    let key = t.key.clone();
    let selected = s.selected.as_deref() == Some(t.key.as_str());
    let name = row().gap(6.0).center_y()
        .child({
            let title = text(s.title_of(&t.key, &t.title)).font(crate::ui::ts(15.0, 650.0)).color(k.c.text_base).truncate();
            let title = if t.is_self { super::official_title(title, 15.0) } else { title.min_w(0.0) };
            // Muted chats carry Signal's crossed bell after the name.
            if s.is_muted(&t.key) {
                row().gap(5.0).center_y().grow(1.0).min_w(0.0).child(title).child(icon(&icons::BELL_OFF, 15.0).color(k.c.text_muted))
            } else {
                row().grow(1.0).min_w(0.0).child(title)
            }
        })
        .child(if s.pinned_keys().contains(&t.key) { icon(&icons::PIN, 14.0).color(k.c.text_muted) } else { el() })
        .child(text(model::list_time(t.last_ts)).font(crate::ui::ts(12.0, 400.0)).color(k.c.text_muted));
    let preview_text = match (t.last_mine, t.preview.is_empty()) {
        (_, true) if t.is_group => format!("{}", t.subtitle),
        (_, true) => String::new(),
        (true, false) if !t.is_self => trf!("您: {}", "You: {}", t.preview),
        _ => t.preview.clone(),
    };
    let typing = s.typing_in.get(&t.key).map(|(name, _)| if t.is_group { trf!("{name} 正在输入…", "{name} is typing…") } else { tr!("正在输入…", "typing…").to_string() });
    // An unsent draft shows instead of the last message, as in Signal ("草稿：…" in red).
    let draft = s.drafts.get(&t.key).filter(|_| !selected).map(|d| d.lines().next().unwrap_or_default().to_string());
    let mut preview = row().gap(6.0).center_y()
        .child(match (typing, draft) {
            (Some(tx), _) => text(tx).font(PREVIEW).color(signal_blue()).truncate().grow(1.0).min_w(0.0),
            (None, Some(d)) => {
                let label = trf!("草稿：{d}", "Draft: {d}");
                let cut = tr!("草稿：", "Draft: ").len();
                text(label).font(PREVIEW).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0)
                    .spans(vec![rune::text::Span { color: Some(k.c.danger.fg), ..rune::text::Span::new(0, cut) }])
            }
            (None, None) => text(preview_text).font(PREVIEW).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0),
        });
    if t.unread > 0 {
        let badge_fill = if s.is_muted(&t.key) { k.c.text_muted } else { signal_blue() };
        preview = preview.child(
            el().px(6.0).h(18.0).min_w(18.0).radius(9.0).fill(badge_fill).center()
                .child(text(t.unread.to_string()).font(k.ty.text_xsmall_medium).color(Color::WHITE)),
        );
    } else if t.last_mine && let Some(g) = status_icon(&k, &t.last_status, k.c.text_muted, if selected { k.c.pressed } else { k.c.bg_base }) {
        preview = preview.child(g);
    }
    let body = row().mx(8.0).px(10.0).py(10.0).gap(12.0).center_y().radius(12.0)
        .fill(if selected { k.c.pressed } else { Color::TRANSPARENT })
        .hover(k.c.hover)
        .role("button").label(t.title.clone()).focusable(true)
        .on_press(move |s: &mut State| s.select(&key))
        .on_secondary_press({
            let key = t.key.clone();
            let archived = s.is_archived(t) || s.show_archived;
            let (pinned, unread) = (s.pinned_keys().contains(&t.key), t.unread > 0);
            move |_: &mut State, press, tx: &mut Tx| {
                // Signal's chat menu.
                let menu = rune::PopupMenu::new()
                    .item(if pinned { rune::PopupItem::new("unpin", tr!("取消置顶", "Unpin")).symbol("pin.slash") } else { rune::PopupItem::new("pin", tr!("置顶", "Pin")).symbol("pin") })
                    .item(if unread { rune::PopupItem::new("read", tr!("标为已读", "Mark as read")).symbol("envelope.open") } else { rune::PopupItem::new("unread", tr!("标为未读", "Mark as unread")).symbol("envelope.badge") })
                    .item(if archived {
                        rune::PopupItem::new("unarchive", tr!("取消归档", "Unarchive")).symbol("tray.and.arrow.up")
                    } else {
                        rune::PopupItem::new("archive", tr!("归档", "Archive")).symbol("archivebox")
                    })
                    .separator()
                    .item(rune::PopupItem::new("delete", tr!("删除聊天", "Delete chat")).symbol("trash"));
                let key = key.clone();
                tx.popup_menu(menu, press, move |s: &mut State, picked, _| match picked.as_deref() {
                    Some("pin") => s.set_chat_pinned(&key, true),
                    Some("unpin") => s.set_chat_pinned(&key, false),
                    Some("unread") => s.set_marked_unread(&key, true),
                    Some("read") => s.set_marked_unread(&key, false),
                    Some("archive") => s.set_archived(&key, true),
                    Some("unarchive") => s.set_archived(&key, false),
                    Some("delete") => s.confirm_delete_chat = Some(key.clone()),
                    _ => {}
                });
            }
        })
        .child(badged(avatar(&k, &t.key, &s.title_of(&t.key, &t.title), t.is_self, 50.0, s.avatars.get(&t.key)), 50.0, s.badges.get(&t.key), s.dark.get()))
        .child(col().grow(1.0).min_w(0.0).gap(4.0).child(name).child(preview));
    // Row padding, not margins on the row itself: virtual rows need internal spacing.
    col().w_full().py(1.0).child(body)
}

/// The archive's entry at the foot of the list.
fn archived_row(s: &State, n: usize) -> El {
    let k = crate::ui::kit(s.dark.get());
    col().w_full().pt(6.0).pb(10.0).child(
        row().mx(8.0).px(10.0).py(10.0).gap(10.0).center_y().justify_center().radius(12.0).hover(k.c.hover)
            .role("button").label(trf!("已归档的聊天（{n}）", "Archived chats ({n})")).focusable(true)
            .on_press(|s: &mut State| s.show_archived = true)
            .child(text(trf!("已归档的聊天（{n}）", "Archived chats ({n})")).font(k.ty.small_medium).color(k.c.text_muted)),
    )
}

/// A found message: where and who, its date, and the text around the match in bold.
fn hit_row(s: &State, i: usize) -> El {
    let k = crate::ui::kit(s.dark.get());
    let h = &s.hits[i];
    let t = s.threads.iter().find(|t| t.key == h.thread);
    let title = t.map(|t| s.title_of(&t.key, &t.title)).unwrap_or_default();
    let (is_group, is_self) = t.map_or((false, false), |t| (t.is_group, t.is_self));
    let who = if h.mine { tr!("您", "You").to_string() } else { h.sender.clone() };
    let head = if s.search_in.is_some() || is_self {
        if is_self { title.clone() } else { who }
    } else if is_group {
        format!("{who} · {title}")
    } else if h.mine {
        trf!("您 → {title}", "You → {title}")
    } else {
        title.clone()
    };
    let (line, at) = model::snippet(&h.body, &s.hits_query);
    let mut body = text(line).font(PREVIEW).color(k.c.text_muted).wrap().max_lines(2);
    if let Some((a, b)) = at {
        body = body.spans(vec![rune::text::Span { color: Some(k.c.text_base), ..rune::text::Span::new(a, b).bold() }]);
    }
    let hit = h.clone();
    let selected = s.flash.as_ref().is_some_and(|(id, _)| *id == h.id);
    // In a chat's search, who said it; across chats, where.
    let face = if s.search_in.is_some() && !h.mine && is_group {
        let key = format!("c:{}", h.sender_aci);
        avatar(&k, &key, &h.sender, false, 40.0, s.avatars.get(&key))
    } else if s.search_in.is_some() && h.mine {
        avatar(&k, "me", tr!("我", "Me"), false, 40.0, s.avatars.get("me"))
    } else {
        avatar(&k, &h.thread, &title, is_self, 40.0, s.avatars.get(&h.thread))
    };
    col().w_full().py(1.0).child(
        row().mx(8.0).px(10.0).py(8.0).gap(12.0).items_start().radius(12.0)
            .fill(if selected { k.c.pressed } else { Color::TRANSPARENT })
            .hover(k.c.hover)
            .role("button").label(trf!("{head}：{}", "{head}: {}", h.body.chars().take(40).collect::<String>())).focusable(true)
            .on_press(move |s: &mut State| s.open_hit(&hit))
            .child(face)
            .child(col().grow(1.0).min_w(0.0).gap(3.0)
                .child(row().gap(6.0).center_y()
                    .child(text(head).font(crate::ui::ts(14.0, 650.0)).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
                    .child(text(model::list_time(h.ts)).font(crate::ui::ts(12.0, 400.0)).color(k.c.text_muted)))
                .child(body)),
    )
}

fn contact_row(s: &State, i: usize) -> El {
    let k = crate::ui::kit(s.dark.get());
    let c = &s.contacts[i];
    let (key, title) = (c.key.clone(), c.title.clone());
    col().w_full().py(1.0).child(
        row().mx(8.0).px(10.0).py(8.0).gap(12.0).center_y().radius(12.0).hover(k.c.hover)
            .role("button").label(c.title.clone()).focusable(true)
            .on_press(move |s: &mut State| s.open_contact(&key, &title))
            .child(avatar(&k, &c.key, &c.title, false, 36.0, s.avatars.get(&c.key)))
            .child(text(c.title.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate().grow(1.0).min_w(0.0)),
    )
}

/// Design check: each delivery state on a sent bubble and on the list, at 1× and 4×.
pub fn status_preview(_s: &State) -> El {
    let k = crate::ui::kit(true);
    let states = [Status::Sending, Status::Sent, Status::Delivered, Status::Read];
    let line = |bg: Color, fg: Color, big: bool| {
        let mut r = row().gap(if big { 40.0 } else { 18.0 }).padding(14.0).radius(16.0).fill(bg).center_y();
        for st in &states {
            let g = status_icon(&k, st, fg, bg).unwrap_or_else(el);
            r = r.child(if big { el().size(72.0, 72.0).center().child(g.scale(4.0)) } else { g });
        }
        r
    };
    col().w_full().h_full().gap(16.0).padding(24.0).fill(k.c.page)
        .child(line(signal_blue(), Color::WHITE.alpha(0.85), false))
        .child(line(k.c.bg_base, k.c.text_muted, false))
        .child(line(signal_blue(), Color::WHITE.alpha(0.85), true))
        .child(line(k.c.bg_base, k.c.text_muted, true))
}

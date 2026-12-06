//! Thread list: title band with compose, search, rows (avatar, name, time, preview, status).

use rune::{Color, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Kit, TextInput};

use super::avatar::{avatar, badged};
use super::{TITLEBAR, accent, icons};
use crate::model::{self, FindBy, Status};
use crate::{NewChat, NewChatPage, State};

/// What the list shows: threads matching the search, then contacts to start a chat with.
pub enum Item {
    Thread(usize),
    Header(&'static str),
    Contact(usize),
    /// A message found by search (index into `State::hits`).
    Hit(usize),
    /// "已归档的聊天", with how many.
    Archived(usize),
    /// The Agent chat (AI agents on this Mac), at the top while agent access is on.
    Agent,
}

/// The chats as the list has them with nothing searched (indices into `State::threads`): the
/// phone's pinned ones first, in its order, then everything by time; none archived; a folder
/// tab narrowing them by its rules.
pub fn chats(s: &State) -> Vec<usize> {
    let pinned = s.pinned_keys();
    let folder = s.folder.and_then(|i| s.folders.get(i));
    let fits = |i: &usize| {
        let t = &s.threads[*i];
        !s.is_archived(t) && folder.is_none_or(|f| f.holds(&t.key, t.is_group, t.unread > 0, s.is_muted(&t.key)))
    };
    let mut out: Vec<usize> = pinned.iter().filter_map(|k| s.threads.iter().position(|t| t.key == *k)).filter(fits).collect();
    out.extend((0..s.threads.len()).filter(|i| !pinned.contains(&s.threads[*i].key) && fits(i)));
    out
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
        // The chats, and the archive at the foot, as in Signal; agents' chat on top.
        let mut out: Vec<Item> = Vec::new();
        if s.prefs.agent_on && s.folder.and_then(|i| s.folders.get(i)).is_none() {
            out.push(Item::Agent);
        }
        out.extend(chats(s).into_iter().map(Item::Thread));
        let archived = s.threads.iter().filter(|t| s.is_archived(t)).count();
        if archived > 0 && s.folder.and_then(|i| s.folders.get(i)).is_none() {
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
        Item::Agent => crate::agent::KEY.to_string(),
    }
}

/// The list's width: its own beside the chat, the whole pane in a one-column window.
/// The list's width beside the chat.
pub const WIDTH: f32 = 320.0;

fn width(side: El, s: &State) -> El {
    if s.one_column() { side.grow(1.0).min_w(0.0) } else { side.w(WIDTH) }
}

/// Signal's notices above the list: unlinked (a click offers a relink), the connection down
/// (it reconnects by itself; the error on hover), or something under way (a history import).
fn conn_banner(s: &State, k: &Kit) -> Option<El> {
    use crate::ConnNote;
    let note = s.conn_note()?;
    let ink = Color::BLACK.alpha(0.88);
    let notice = |lead: El, title: &str, line: &str| {
        row().key("conn-note").mx(12.0).mb(8.0).px(12.0).py(10.0).gap(10.0).radius(10.0).fill(rune::oklch(0.88, 0.16, 95.0)).items_start()
            .child(lead)
            .child(col().gap(2.0).grow(1.0).min_w(0.0)
                .child(text(title.to_string()).font(k.ty.small_medium).color(ink))
                .child(text(line.to_string()).font(k.ty.text_xsmall).color(ink.alpha(0.75)).wrap()))
    };
    Some(match note {
        ConnNote::Unlinked => {
            let line = tr!("点击将 sr 与你的手机重新关联，以便继续收发消息。", "Click to relink sr to your phone to continue messaging.");
            notice(icon(&icons::UNLINK, 20.0).color(ink), tr!("未连接", "Unlinked"), line)
                .role("button").label(format!("{} {line}", tr!("未连接", "Unlinked"))).focusable(true)
                .hover(rune::oklch(0.84, 0.16, 95.0))
                .on_press(|s: &mut State| s.relink_ask = true)
        }
        // Signal's: it reconnects by itself, and a click connects at once.
        ConnNote::Down(raw) => {
            let (title, line, act) = (tr!("已断开连接", "Disconnected"), tr!("检查网络连接状态", "Check your network connection."), tr!("点击以进行重连", "Click to reconnect."));
            notice(icon(&icons::OFFLINE, 20.0).color(ink), title, &format!("{line}\n{act}"))
                .role("button").label(format!("{title} {line} {act}")).help(raw.to_string()).focusable(true)
                .hover(rune::oklch(0.84, 0.16, 95.0))
                .on_press(|s: &mut State| s.reconnect())
        }
        ConnNote::Connecting => notice(rune_kit::Spinner::new().size(20.0).color(ink).build(k), tr!("连接中……", "Connecting..."), tr!("不应该太久", "Shouldn't be long")).role("status"),
        ConnNote::Syncing(raw) => row().key("conn-note").mx(12.0).mb(8.0).px(12.0).py(8.0).gap(8.0).radius(10.0).center_y().fill(k.c.layer_01).role("status")
            .child(rune_kit::Spinner::new().size(14.0).color(k.c.text_muted).build(k))
            .child(text(raw.to_string()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0)),
        ConnNote::Other(raw) => row().key("conn-note").mx(12.0).mb(8.0).px(12.0).py(8.0).radius(10.0).fill(k.c.layer_01).role("status")
            .child(text(raw.to_string()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0)),
    })
}

/// Puts the list away (when there is a chat to show in its place or beside it).
fn hide_button(s: &State, k: &Kit) -> El {
    if s.selected.is_none() {
        return el();
    }
    let label = if s.one_column() { tr!("回到聊天 (⌃⌘S)", "Back to the chat (⌃⌘S)") } else { tr!("隐藏聊天列表 (⌃⌘S)", "Hide the chat list (⌃⌘S)") };
    el().key("list-hide").size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(label).help(label).focusable(true)
        .on_press(|s: &mut State| s.toggle_list())
        .child(icon(&icons::SIDEBAR, 19.0).color(k.c.text_base))
}

pub fn sidebar(s: &State, k: &Kit) -> El {
    if let Some(n) = &s.new_chat {
        return new_chat(s, n, k);
    }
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
        .child(el().grow(1.0))
        .child(hide_button(s, k))
        .child(
            el().key("compose").size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("新聊天", "New chat")).help(tr!("新聊天 (⌘N)", "New chat (⌘N)")).focusable(true)
                .on_press(|s: &mut State| s.open_new_chat())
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
        .on_submit(|s: &mut State, _: &mut Tx| s.open_first_search_hit());
    // Signal's "×" also leaves a chat's search.
    let search = super::clearable(search, &s.search, |s| &mut s.search, |s| {
        if s.search_in.is_some() {
            s.end_chat_search();
        } else {
            s.search_changed();
        }
    })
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
                Some(Item::Agent) => super::agent::list_row(s),
                None => el(),
            },
        )
        .virtual_rows_version((s.search.text.clone(), s.threads.len(), s.contacts.len(), (s.pinned_keys(), s.folder), (s.hits.len(), s.hits.first().map(|h| h.ts), s.searching, s.search_in.clone()), (s.show_archived, s.threads.iter().filter(|t| s.is_archived(t)).count(), s.prefs.agent_on)));
    let mut side = width(col().key("sidebar"), s).h_full().fill(k.c.bg_base).child(header);
    if let Some(note) = conn_banner(s, k) {
        side = side.child(note);
    }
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
            row().mx(10.0).mb(10.0).px(12.0).py(8.0).gap(8.0).radius(10.0).fill(accent()).center_y()
                .child(text(trf!("新版本 {version} 已就绪", "Version {version} is ready")).font(k.ty.small_medium).color(super::theme::ink_on(accent())).grow(1.0).min_w(0.0))
                .child(row().px(10.0).py(4.0).radius(8.0).fill(super::theme::ink_on(accent()).alpha(0.2)).hover(super::theme::ink_on(accent()).alpha(0.3)).role("button").label(tr!("重启并更新", "Restart to update")).focusable(true)
                    .on_press(|s: &mut State| s.restart_to_update())
                    .child(text(tr!("重启更新", "Restart")).font(k.ty.small_medium).color(super::theme::ink_on(accent())))),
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
    let typing = s.typing_in.contains_key(&t.key);
    // An unsent draft shows instead of the last message, as in Signal ("草稿：…" in red).
    let draft = s.drafts.get(&t.key).filter(|_| !selected).map(|d| d.lines().next().unwrap_or_default().to_string());
    let mut preview = row().gap(6.0).center_y()
        .child(match (typing, draft) {
            // Someone typing: Signal's three moving dots in place of the preview, no name.
            (true, _) => {
                let dot = |i: u8| el().size(6.0, 6.0).radius(3.0).fill(k.c.text_muted).looping(rune::LoopSpec::opacity(1.2, f64::from(i) * 0.2, 0.3, 0.95));
                row().gap(3.0).h(18.0).center_y().grow(1.0).min_w(0.0).role("status").label(tr!("正在输入", "Typing")).child(dot(0)).child(dot(1)).child(dot(2))
            }
            (false, Some(d)) => {
                let label = trf!("草稿：{d}", "Draft: {d}");
                let cut = tr!("草稿：", "Draft: ").len();
                text(label).font(PREVIEW).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0)
                    .spans(vec![rune::text::Span { color: Some(k.c.danger.fg), ..rune::text::Span::new(0, cut) }])
            }
            (false, None) => text(preview_text).font(PREVIEW).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0),
        });
    if t.unread > 0 {
        let badge_fill = if s.is_muted(&t.key) { k.c.text_muted } else { accent() };
        preview = preview.child(
            el().px(6.0).h(18.0).min_w(18.0).radius(9.0).fill(badge_fill).center()
                .child(text(t.unread.to_string()).font(k.ty.text_xsmall_medium).color(super::theme::ink_on(badge_fill))),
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
        .child(line(accent(), Color::WHITE.alpha(0.85), false))
        .child(line(k.c.bg_base, k.c.text_muted, false))
        .child(line(accent(), Color::WHITE.alpha(0.85), true))
        .child(line(k.c.bg_base, k.c.text_muted, true))
}

/// What the New chat panel lists.
enum NewItem {
    NewGroup,
    ByUsername,
    ByPhone,
    /// The search box read as a username or phone number: find it.
    Find(FindBy),
    Header(&'static str),
    NoteToSelf,
    Contact(usize),
    Group(usize),
    Nothing,
}

fn new_items(s: &State) -> Vec<NewItem> {
    let Some(n) = &s.new_chat else { return Vec::new() };
    let q = n.query.text.trim().to_lowercase();
    let mut out = Vec::new();
    if q.is_empty() {
        out.extend([NewItem::NewGroup, NewItem::ByUsername, NewItem::ByPhone]);
    } else {
        out.extend(FindBy::username(&q).or_else(|| FindBy::phone(&q)).map(NewItem::Find));
    }
    let fits = |title: &str| q.is_empty() || title.to_lowercase().contains(&q);
    let me = s.threads.iter().find(|t| t.is_self);
    let note = fits(tr!("备忘录", "Note to Self"));
    let contacts: Vec<usize> = (0..s.contacts.len())
        .filter(|i| {
            let c = &s.contacts[*i];
            fits(&s.title_of(&c.key, &c.title)) && !s.is_blocked(&c.key) && me.is_none_or(|m| m.key != c.key)
        })
        .collect();
    if note || !contacts.is_empty() {
        out.push(NewItem::Header(tr!("联系人", "Contacts")));
        if note {
            out.push(NewItem::NoteToSelf);
        }
        out.extend(contacts.into_iter().map(NewItem::Contact));
    }
    let mut groups: Vec<usize> = (0..s.threads.len())
        .filter(|i| {
            let t = &s.threads[*i];
            t.is_group && !t.left && !s.is_blocked(&t.key) && fits(&s.title_of(&t.key, &t.title))
        })
        .collect();
    groups.sort_by_cached_key(|i| s.title_of(&s.threads[*i].key, &s.threads[*i].title).to_lowercase());
    if !groups.is_empty() {
        out.push(NewItem::Header(tr!("群组", "Groups")));
        out.extend(groups.into_iter().map(NewItem::Group));
    }
    if out.is_empty() {
        out.push(NewItem::Nothing);
    }
    out
}

fn new_item_key(s: &State, item: &NewItem) -> String {
    match item {
        NewItem::NewGroup => "new-group".into(),
        NewItem::ByUsername => "by-username".into(),
        NewItem::ByPhone => "by-phone".into(),
        NewItem::Find(by) => format!("find:{by:?}"),
        NewItem::Header(h) => format!("h:{h}"),
        NewItem::NoteToSelf => "note".into(),
        NewItem::Contact(i) => format!("n:{}", s.contacts[*i].key),
        NewItem::Group(i) => format!("g:{}", s.threads[*i].key),
        NewItem::Nothing => "nothing".into(),
    }
}

/// The chat Note to Self lives in: its thread, or our own ACI's.
fn note_key(s: &State) -> String {
    s.threads.iter().find(|t| t.is_self).map(|t| t.key.clone()).unwrap_or_else(|| format!("c:{}", s.account.aci))
}

/// Open what a row stands for (a press, or Return in the search box on the first row).
fn new_item_press(s: &mut State, item: NewItem) {
    match item {
        NewItem::NewGroup => {
            s.new_chat = None;
            s.open_people_pick(None);
        }
        NewItem::ByUsername => s.new_chat_page(NewChatPage::Username, ""),
        NewItem::ByPhone => s.new_chat_page(NewChatPage::Phone, ""),
        NewItem::Find(by) => s.new_chat_find(Some(by)),
        NewItem::NoteToSelf => {
            let key = note_key(s);
            s.new_chat_open(&key, tr!("备忘录", "Note to Self"));
        }
        NewItem::Contact(i) => {
            let (key, title) = (s.contacts[i].key.clone(), s.contacts[i].title.clone());
            s.new_chat_open(&key, &title);
        }
        NewItem::Group(i) => {
            let (key, title) = (s.threads[i].key.clone(), s.threads[i].title.clone());
            s.new_chat_open(&key, &title);
        }
        NewItem::Header(_) | NewItem::Nothing => {}
    }
}

/// The panel's title band: back, and the title centred.
fn new_chat_header(k: &Kit, title: &str) -> El {
    row().h(TITLEBAR).px(10.0).gap(8.0).center_y().window_drag()
        .child(el().size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("返回", "Back")).help(tr!("返回", "Back")).focusable(true)
            .on_press(|s: &mut State| s.new_chat_back())
            .child(icon(&icons::BACK, 20.0).color(k.c.text_base)))
        .child(row().grow(1.0).min_w(0.0).center().child(text(title.to_string()).font(crate::ui::ts(15.0, 700.0)).color(k.c.text_base).truncate()))
        .child(el().size(30.0, 30.0))
}

/// One row: a round leading part, a title and an optional line under it.
fn new_row(k: &Kit, label: String, lead: El, title: El, sub: Option<String>) -> El {
    let mut words = col().grow(1.0).min_w(0.0).gap(1.0).child(title);
    if let Some(sub) = sub.filter(|t| !t.is_empty()) {
        words = words.child(text(sub).font(k.ty.text_xsmall).color(k.c.text_muted).truncate());
    }
    row().mx(8.0).px(10.0).py(7.0).gap(12.0).center_y().radius(12.0).hover(k.c.hover)
        .role("button").label(label).focusable(true)
        .child(lead)
        .child(words)
}

fn action_row(k: &Kit, glyph: &'static rune::Icon, label: &str) -> El {
    let lead = el().size(36.0, 36.0).radius(18.0).center().fill(k.c.text_base.alpha(0.1)).child(icon(glyph, 20.0).color(k.c.text_base));
    new_row(k, label.to_string(), lead, text(label.to_string()).font(k.ty.ui_medium).color(k.c.text_base).truncate(), None)
}

fn new_item_row(s: &State, i: usize) -> El {
    let k = crate::ui::kit(s.dark.get());
    let items = new_items(s);
    let Some(item) = items.into_iter().nth(i) else { return el() };
    let name = |t: String| text(t).font(k.ty.ui_medium).color(k.c.text_base).truncate();
    let row = match &item {
        NewItem::NewGroup => action_row(&k, &icons::PEOPLE, tr!("新建群组", "New group")),
        NewItem::ByUsername => action_row(&k, &icons::AT, tr!("按用户名查找", "Find by username")),
        NewItem::ByPhone => action_row(&k, &icons::HASH, tr!("按手机号码查找", "Find by phone number")),
        NewItem::Find(FindBy::Username(u)) => action_row(&k, &icons::AT, &trf!("查找用户名 {u}", "Find username {u}")),
        NewItem::Find(FindBy::Phone(p)) => action_row(&k, &icons::HASH, &trf!("查找号码 {p}", "Find number {p}")),
        NewItem::Header(h) => return row().px(20.0).pt(14.0).pb(6.0).child(text(*h).font(k.ty.text_xsmall_medium).color(k.c.text_muted)),
        NewItem::Nothing => {
            let q = s.new_chat.as_ref().map(|n| n.query.text.trim().to_string()).unwrap_or_default();
            return col().px(20.0).py(18.0).child(text(trf!("没有找到「{q}」", "No results for “{q}”")).font(k.ty.small).color(k.c.text_muted).wrap());
        }
        NewItem::NoteToSelf => {
            let key = note_key(s);
            let title = super::official_title(name(tr!("备忘录", "Note to Self").into()).min_w(0.0), 15.0);
            new_row(&k, tr!("备忘录", "Note to Self").into(), avatar(&k, &key, "", true, 36.0, None), title, None)
        }
        NewItem::Contact(c) => {
            let c = &s.contacts[*c];
            let title = s.title_of(&c.key, &c.title);
            new_row(&k, title.clone(), avatar(&k, &c.key, &title, false, 36.0, s.avatars.get(&c.key)), name(title), Some(c.about.clone()))
        }
        NewItem::Group(g) => {
            let t = &s.threads[*g];
            let title = s.title_of(&t.key, &t.title);
            new_row(&k, title.clone(), avatar(&k, &t.key, &title, false, 36.0, s.avatars.get(&t.key)), name(title), Some(t.subtitle.clone()))
        }
    };
    col().w_full().py(1.0).child(row.on_press(move |s: &mut State| {
        if let Some(item) = new_items(s).into_iter().nth(i) {
            new_item_press(s, item);
        }
    }))
}

fn new_chat(s: &State, n: &NewChat, k: &Kit) -> El {
    let side = width(col().key("sidebar"), s).h_full().fill(k.c.bg_base);
    match n.page {
        NewChatPage::Home => {
            let search = TextInput::new(&n.query)
                .placeholder(tr!("姓名、用户名或手机号码", "Name, username or number"))
                .leading_icon(&rune_kit::glyphs::SEARCH)
                .width(None)
                .on_edit(|s: &mut State| &mut s.new_chat.as_mut().expect("new chat open").query)
                .on_key(|s: &mut State, key: &rune::KeyEvent, _: &mut Tx| {
                    if key.key != rune::Key::Escape {
                        return false;
                    }
                    s.new_chat_back();
                    true
                })
                // Return opens the first thing listed.
                .on_submit(|s: &mut State, _: &mut Tx| {
                    if s.new_chat.as_ref().is_some_and(|n| !n.query.text.trim().is_empty())
                        && let Some(item) = new_items(s).into_iter().find(|it| !matches!(it, NewItem::Header(_) | NewItem::Nothing))
                    {
                        new_item_press(s, item);
                    }
                });
            let search = super::clearable(search, &n.query, |s| &mut s.new_chat.as_mut().expect("new chat open").query, |_| {}).build(k).key("new-chat-search");
            let count = new_items(s).len();
            let rows = col().key("new-chat-rows").growth(GrowthSpec::default())
                .virtual_rows(count, 56.0, |s: &State, i| new_items(s).get(i).map(|it| new_item_key(s, it)).unwrap_or_default().into(), new_item_row)
                .virtual_rows_version((n.query.text.clone(), s.contacts.len(), s.threads.len()));
            side.child(new_chat_header(k, tr!("新聊天", "New chat")))
                .child(row().px(12.0).pb(8.0).child(search))
                .child(col().key("new-chat-scroll").scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(rows))
        }
        page => {
            let by_name = page == NewChatPage::Username;
            let field = TextInput::new(&n.field)
                .placeholder(if by_name { tr!("用户名", "Username") } else { tr!("手机号码", "Phone number") })
                .width(None)
                .on_edit(|s: &mut State| &mut s.new_chat.as_mut().expect("new chat open").field)
                .on_change(|s: &mut State, _: &mut Tx| {
                    if let Some(n) = &mut s.new_chat {
                        n.error = None;
                    }
                })
                .on_key(|s: &mut State, key: &rune::KeyEvent, _: &mut Tx| {
                    if key.key != rune::Key::Escape {
                        return false;
                    }
                    s.new_chat_back();
                    true
                })
                .on_submit(|s: &mut State, _: &mut Tx| s.new_chat_find(None))
                .build(k)
                .key("new-chat-field");
            let hint = if by_name {
                tr!("输入完整的用户名：昵称、一个点和后面的数字，例如 alice.42。", "Enter the whole username: the nickname, a dot and its digits, like alice.42.")
            } else {
                tr!("带上国家区号，例如 +86 138 0013 8000；不带时按你自己号码所在的国家。", "Include the country code, like +1 555 010 0199; without one, your own number's country is used.")
            };
            let mut body = col().px(16.0).pt(4.0).gap(10.0)
                .child(field)
                .child(text(hint).font(k.ty.small).color(k.c.text_muted).wrap());
            if let Some(e) = &n.error {
                body = body.child(text(e.clone()).font(k.ty.small).color(k.c.danger.fg).wrap());
            }
            let empty = n.field.text.trim().is_empty();
            body = body.child(
                row().pt(4.0).child(el().grow(1.0)).child(
                    rune_kit::Button::new(if n.finding { tr!("正在查找…", "Looking…") } else { tr!("下一步", "Next") })
                        .variant(rune_kit::ButtonVariant::Contrast)
                        .disabled(n.finding || empty)
                        .on_press(|s: &mut State| s.new_chat_find(None))
                        .build(k),
                ),
            );
            side.child(new_chat_header(k, if by_name { tr!("按用户名查找", "Find by username") } else { tr!("按手机号码查找", "Find by phone number") })).child(body)
        }
    }
}

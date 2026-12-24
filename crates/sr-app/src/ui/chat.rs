//! The open conversation: header, timeline (intro card, day separators, grouped bubbles with
//! time and delivery status), composer.

use rune::{Color, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, memo, row, text};
use rune_kit::{Kit, TextArea};

use super::avatar::{avatar, badged, name_color};
use super::sidebar::status_glyph;
use super::theme::ink_on;
use super::{TITLEBAR, accent, icons};
use crate::State;
use crate::model::{self, Att, AttKind, Msg, Status, ThreadRow};

pub fn conversation(s: &State, k: &Kit) -> El {
    if s.selected.as_deref() == Some(crate::agent::KEY) {
        return super::agent::view(s, k);
    }
    let chat = chat_pane(s, k);
    match s.selected.as_deref() {
        // The 托管 panel beside the chat (in a narrow window, in its place).
        Some(key) if s.tend_open && !s.details_open => {
            if s.one_column() {
                super::tend::panel(s, k, key).w_full()
            } else {
                row().grow(1.0).h_full().min_w(0.0).child(chat).child(super::tend::panel(s, k, key))
            }
        }
        _ => chat,
    }
}

fn chat_pane(s: &State, k: &Kit) -> El {
    let Some(t) = s.selected.as_deref().and_then(|key| s.threads.iter().find(|t| t.key == key)) else {
        return col().grow(1.0).h_full().center().window_drag().child(text(tr!("选择一个会话", "Choose a chat")).font(k.ty.body).color(k.c.text_muted));
    };
    if s.details_open {
        return super::details::page(s, k, t);
    }
    let shown_title = s.title_of(&t.key, &t.title);
    let title = text(shown_title.clone()).font(crate::ui::ts(14.0, 650.0)).color(k.c.text_base).truncate();
    let mut titles = col().gap(1.0).min_w(0.0).child(if t.is_self { super::official_title(title, 15.0) } else { title });
    // Who is typing shows in the timeline's bubble (with their face in a group), not here: as
    // Signal Desktop, whose header says nothing of it.
    if let Some(line) = super::tend::header_line(s, k, &t.key) {
        titles = titles.child(line);
    } else if !t.subtitle.is_empty() {
        titles = titles.child(text(t.subtitle.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).truncate());
    }
    // Clicking the face or name opens the details, as in Signal.
    let who = row().gap(10.0).center_y().min_w(0.0).radius(10.0).pr(8.0).hover(k.c.hover).role("button").label(trf!("{shown_title} 的详情", "{shown_title} details")).focusable(true)
        .on_press(|s: &mut State| s.open_details())
        .child(badged(avatar(k, &t.key, &shown_title, t.is_self, 32.0, s.avatars.get(&t.key)), 32.0, s.badges.get(&t.key), s.dark.get()))
        .child(titles);
    // At the left when the list isn't beside the chat: the way to it (back, in a one-column
    // window; out again, when it was put away).
    let mut header = row().key("header").h(TITLEBAR).px(16.0).gap(10.0).center_y().window_drag();
    if !s.list_shown() {
        let (glyph, label) = if s.one_column() { (&icons::BACK, tr!("聊天列表 (⌃⌘S)", "Chat list (⌃⌘S)")) } else { (&icons::SIDEBAR, tr!("显示聊天列表 (⌃⌘S)", "Show the chat list (⌃⌘S)")) };
        header = header.child(round_button(k, glyph, label, false).key("list-show").help(label).on_press(|s: &mut State| s.toggle_list()));
    }
    header = header.child(who);
    // At the right, as in Signal: call, search this chat, and the chat's menu.
    header = header.child(el().grow(1.0));
    if s.can_call() && s.calls.call.is_none() {
        header = header
            .child(round_button(k, &icons::VIDEO, tr!("视频通话", "Video call"), false).key("video-call-button").on_press(|s: &mut State| s.start_video_call()))
            .child(round_button(k, &icons::PHONE, tr!("语音通话", "Voice call"), false).key("call-button").on_press(|s: &mut State| s.start_call()));
    }
    header = header
        .child(round_button(k, &icons::SEARCH, tr!("搜索此聊天 (⌘⇧F)", "Search this chat (⌘⇧F)"), false).key("chat-search").on_press(|s: &mut State| s.search_chat()))
        .child(round_button(k, &icons::MORE, tr!("更多", "More"), s.chat_menu.is_some()).key(super::chat_menu::ANCHOR).on_press(|s: &mut State| s.open_chat_menu()));

    let is_group = t.is_group;
    let timeline = col().key("timeline").growth(GrowthSpec::default())
        // Pictures decode for the rows on screen and near it, and go when they scroll away.
        .on_visible_rows(|s: &mut State, rows| s.rows_visible(rows))
        .virtual_rows(
            s.msgs.len() + 1,
            48.0,
            |s: &State, i| if i == 0 { "intro".into() } else { s.msgs[i - 1].id.as_str().into() },
            move |s: &State, i| {
                if i == 0 {
                    return intro(s);
                }
                let m = &s.msgs[i - 1];
                let prev = i.checked_sub(2).map(|p| &s.msgs[p]);
                let new_day = prev.is_none_or(|p| !model::same_day(p.ts, m.ts));
                let first_of_run = new_day || prev.is_none_or(|p| p.mine != m.mine || p.sender != m.sender);
                let next = s.msgs.get(i);
                let last_of_run = next.is_none_or(|n| n.mine != m.mine || n.sender != m.sender || !model::same_day(n.ts, m.ts));
                let dark = s.dark.get();
                let scale = (s.prefs.text_scale * 100.0) as u32;
                let ready = m.atts.iter().chain(m.quote.as_ref().and_then(|q| q.thumb.as_ref())).chain(m.preview.as_ref().and_then(|p| p.image.as_ref())).filter(|a| s.images.get(&a.key).is_some_and(|i| i.is_ready())).count()
                    + m.atts.iter().filter(|a| s.thumbs.get(&a.key).is_some_and(|t| t.is_done()) || s.gifs.contains_key(&a.key)).count() * 100;
                let busy = m.atts.iter().filter(|a| s.fetching.contains(&a.key)).count();
                let reacts: Vec<(&str, &str)> = m.reactions.iter().map(|r| (r.emoji.as_str(), r.reactor_aci.as_str())).collect();
                let voice: Vec<(bool, bool, u32, u8, u16)> = m.atts.iter().filter(|a| a.kind == AttKind::Voice).map(|a| {
                    let playing = s.playing.as_deref() == Some(a.key.as_str());
                    let t = s.players.get(&a.key).map_or(0, |p| (p.time() * 10.0) as u32);
                    // Its words: none yet, coming, here, or didn't come (and whether they're on).
                    let words = if !s.prefs.stt_on { 0 } else if s.ai.texts.contains_key(&a.key) { 1 } else if s.ai.transcribing.contains(&a.key) { 2 } else if s.ai.failed.contains_key(&a.key) { 3 } else { 4 + s.prefs.stt as u8 };
                    let ctrl = if playing { ((s.effective_volume() * 100.0).round() as u16) * 8 + (s.voice_rate * 2.0) as u16 } else { 0 };
                    (s.voice.contains_key(&a.key), playing, t, words, ctrl)
                }).collect();
                let fk = format!("c:{}", m.sender_aci);
                let face = (s.avatars.get(&fk).is_some_and(|i| i.is_ready()), s.badges.get(&fk).is_some_and(|b| b.dark.is_ready()));
                let text_state = (m.body.len(), m.edited, m.deleted, s.revealed.contains(&m.id), m.expire_secs);
                // A search result just jumped to flashes, as in Signal.
                let flashed = s.flash.as_ref().is_some_and(|(id, _)| *id == m.id);
                // Choosing messages: a check circle before each, a click toggles it.
                let chosen = s.selecting.as_ref().filter(|_| !m.notice).map(|sel| sel.contains(&m.id));
                let unread = s.unread_from.as_ref().filter(|(id, _)| *id == m.id).map(|(_, n)| *n);
                // The summary under the unread line: open, and how far along.
                let summary = unread.and(s.ai.summary.as_ref()).filter(|x| s.selected.as_deref() == Some(x.thread.as_str())).map(|x| (x.open, match &x.state {
                    crate::ai::SummaryState::Working => 0usize,
                    crate::ai::SummaryState::Done(p) => 1 + p.len(),
                    crate::ai::SummaryState::Failed(_) => usize::MAX,
                }));
                // Votes (each new vote counts higher), a poll's end, a view-once being opened.
                let extra_sig: u64 = match &m.extra {
                    model::Extra::Poll(p) => p.votes.iter().map(|v| u64::from(v.3) * 31 + v.2.iter().map(|o| u64::from(*o) + 1).sum::<u64>()).sum::<u64>() * 2 + u64::from(p.ended),
                    model::Extra::ViewOnce { viewed } => 1 + u64::from(*viewed),
                    _ => 0,
                };
                memo(&m.id, (dark, tag(&m.status), new_day, first_of_run, last_of_run, face, ready, busy, scale, reacts, voice, (text_state, flashed, unread, extra_sig, chosen, crate::i18n::en(), s.name_place(&m.sender_aci), summary)), || {
                    let row = message(s, m, is_group, dark, new_day, first_of_run, last_of_run, unread);
                    let row = if flashed { row.fill(accent().alpha(0.16)) } else { row };
                    match chosen {
                        Some(on) => {
                            let k = crate::ui::kit(dark);
                            let id = m.id.clone();
                            let tick = if on {
                                el().size(20.0, 20.0).radius(10.0).fill(accent()).center().child(icon(&icons::OFFICIAL_TICK, 18.0).color(ink_on(accent())))
                            } else {
                                el().size(20.0, 20.0).radius(10.0).border(1.5, k.c.text_muted)
                            };
                            rune::row().w_full().items_end().pl(16.0).pb(4.0).role("checkbox").label(if on { tr!("已选择", "Selected") } else { tr!("未选择", "Not selected") }).focusable(true)
                                .on_press(move |s: &mut State| s.toggle_selected(&id))
                                .child(tick)
                                .child(row.grow(1.0).min_w(0.0))
                        }
                        None => row,
                    }
                })
            },
        )
        .virtual_rows_version(format!("{}#{}", t.key, s.timeline_epoch))
        .virtual_rows_append_only()
        .selection_group(true);

    // Someone is typing: Signal's bubble of three dots under the last message (in a group,
    // beside their face). It scrolls with the messages.
    let typing = s.typing_in.contains_key(&t.key).then(|| {
        let dot = |i: u8| el().size(7.0, 7.0).radius(3.5).fill(k.c.text_base).looping(rune::LoopSpec::opacity(1.2, f64::from(i) * 0.2, 0.3, 0.95));
        let bubble = row().key("typing-bubble").gap(4.0).px(13.0).h(34.0).radius(17.0).center_y().fill(k.c.bg_button_neutral)
            .role("status").label(tr!("对方正在输入", "Typing"))
            .child(dot(0)).child(dot(1)).child(dot(2));
        let mut line = row().key("typing").w_full().px(20.0).pt(8.0).gap(8.0).items_end();
        if is_group && let Some(aci) = s.typing_who.get(&t.key) {
            let key = format!("c:{aci}");
            let name = s.typing_in.get(&t.key).map(|(name, _)| name.clone()).unwrap_or_default();
            line = line.child(badged(avatar(k, &key, &name, false, 28.0, s.avatars.get(&key)), 28.0, s.badges.get(&key), s.dark.get()));
        }
        line.child(bubble)
    });
    let scroller = col().key("scroller").scroll(ScrollSpec::stick_bottom()).w_full().h_full().child(timeline).child(typing.unwrap_or_else(|| el().key("typing")))
        .on_far_from_bottom(320.0, |s: &mut State, far| {
            s.far_from_bottom = far;
            if !far {
                s.unseen_below = 0;
            }
        });
    let mut pane = el().grow(1.0).min_h(0.0).w_full().child(scroller);
    if s.far_from_bottom {
        // Signal's "jump to latest", with what arrived meanwhile.
        let mut jump = el().size(40.0, 40.0).radius(20.0).center().fill(k.c.bg_base).hover(k.c.hover).border(1.0, k.c.border_base)
            .role("button").label(tr!("回到最新消息", "Jump to latest")).focusable(true)
            .on_press_tx(|s: &mut State, tx: &mut Tx| {
                s.unseen_below = 0;
                tx.scroll_to_bottom("scroller");
            })
            .child(icon(&icons::CHEVRON_DOWN, 20.0).color(k.c.text_base));
        if s.unseen_below > 0 {
            jump = jump.child(
                el().absolute(24.0, -6.0).px(5.0).h(18.0).min_w(18.0).radius(9.0).fill(accent()).center()
                    .child(text(s.unseen_below.to_string()).font(k.ty.text_xsmall_medium).color(ink_on(accent()))),
            );
        }
        pane = pane.child(jump.pin(None, None, Some(20.0), Some(14.0)));
    }
    // Files dropped anywhere on the conversation wait in the composer.
    col().grow(1.0).h_full().min_w(0.0).fill(k.c.page)
        .on_drop_files(|s: &mut State, paths: &[std::path::PathBuf], _: &mut Tx| s.stage(paths))
        .child(header)
        .child(match pin_bar(s, k) {
            Some(bar) => bar,
            None => el(),
        })
        .child(pane)
        .child(if let Some(sel) = &s.selecting {
            selection_bar(k, sel.len())
        } else if s.is_blocked(&t.key) {
            blocked_bar(k, t)
        } else if s.is_request(&t.key) {
            request_bar(s, k, t)
        } else if t.left {
            col().px(16.0).py(18.0).items_center().child(text(tr!("你已不在此群组中，无法发送消息。", "You're no longer in this group, so you can't send messages.")).font(k.ty.small).color(k.c.text_muted))
        } else {
            composer(s, k)
        })
}

/// A poll: the question, each option with its share of the votes (ours ticked), who voted,
/// and for our own open poll the way to end it. A tap votes, or takes the vote back.
fn poll_card(s: &State, k: &Kit, m: &Msg, p: &model::Poll, fg: Color) -> El {
    let me = s.account.aci.as_str();
    let mine: Vec<u32> = p.mine(me).map(|v| v.2.clone()).unwrap_or_default();
    let voters = p.voters().max(1);
    let mut kind = if p.multiple { tr!("投票 · 可多选", "Poll · multiple choice").to_string() } else { tr!("投票", "Poll").to_string() };
    if p.ended {
        kind.push_str(tr!(" · 已结束", " · ended"));
    }
    let mut card = col().gap(8.0)
        .child(row().gap(6.0).center_y().child(icon(&icons::POLL, 14.0).color(fg.alpha(0.7))).child(text(kind).font(k.ty.text_xsmall).color(fg.alpha(0.7))))
        .child(text(p.question.clone()).font(k.ty.ui_medium).color(fg).wrap_anywhere());
    for (i, opt) in p.options.iter().enumerate() {
        let i = i as u32;
        let n = p.count(i);
        let frac = n as f32 / voters as f32;
        let chosen = mine.contains(&i);
        let tick = if chosen {
            el().size(18.0, 18.0).radius(9.0).fill(fg).center().child(icon(&icons::OFFICIAL_TICK, 16.0).color(if fg == Color::WHITE { accent() } else { k.c.bg_base }))
        } else {
            el().size(18.0, 18.0).radius(9.0).border(1.5, fg.alpha(0.5))
        };
        let bar = row().h(4.0).w_full().radius(2.0).fill(fg.alpha(0.15))
            .child(el().h(4.0).grow(frac.max(0.0001)).radius(2.0).fill(fg.alpha(0.85)))
            .child(el().h(4.0).grow((1.0 - frac).max(0.0001)));
        let mut line = row().gap(10.0).center_y().px(6.0).py(5.0).radius(10.0)
            .child(tick)
            .child(col().gap(5.0).grow(1.0).min_w(0.0).child(text(opt.clone()).font(k.ty.small).color(fg).wrap_anywhere()).child(bar))
            .child(text(n.to_string()).font(k.ty.text_xsmall_medium).color(fg.alpha(0.8)));
        if !p.ended {
            let id = m.id.clone();
            line = line.hover(fg.alpha(0.08)).role("button").label(opt.clone()).focusable(true).on_press(move |s: &mut State| s.vote(&id, i));
        }
        card = card.child(line);
    }
    let who: Vec<&str> = p.votes.iter().filter(|v| !v.2.is_empty()).map(|v| v.1.as_str()).take(4).collect();
    let summary = match p.voters() {
        0 => tr!("还没有人投票", "No votes yet").to_string(),
        n if n > who.len() => trf!("{} 等 {n} 人已投票", "{} and others · {n} voted", who.join(tr!("、", ", "))),
        n => trf!("{} · {n} 人已投票", "{} · {n} voted", who.join(tr!("、", ", "))),
    };
    card = card.child(text(summary).font(k.ty.text_xsmall).color(fg.alpha(0.7)).wrap_anywhere());
    if m.mine && !p.ended {
        let id = m.id.clone();
        card = card.child(
            row().justify_center().py(4.0).radius(10.0).hover(fg.alpha(0.08)).role("button").label(tr!("结束投票", "End poll")).focusable(true)
                .on_press(move |s: &mut State| s.end_poll(&id))
                .child(text(tr!("结束投票", "End poll")).font(k.ty.small_medium).color(fg)),
        );
    }
    card
}

/// A shared contact: name, number(s), email; copy a number with a click.
fn contact_card(k: &Kit, c: &model::ContactCard, fg: Color) -> El {
    let mut info = col().gap(2.0).grow(1.0).min_w(0.0).child(text(c.name.clone()).font(k.ty.ui_medium).color(fg).truncate());
    if !c.organization.is_empty() && c.organization != c.name {
        info = info.child(text(c.organization.clone()).font(k.ty.text_xsmall).color(fg.alpha(0.7)).truncate());
    }
    for e in c.emails.iter().take(1) {
        info = info.child(text(e.clone()).font(k.ty.text_xsmall).color(fg.alpha(0.7)).truncate());
    }
    let mut card = col().gap(6.0).child(
        row().gap(10.0).center_y()
            .child(el().size(40.0, 40.0).radius(20.0).fill(fg.alpha(0.15)).center().child(icon(&icons::PERSON, 22.0).color(fg)))
            .child(info),
    );
    for n in c.numbers.iter().take(3) {
        let number = n.clone();
        card = card.child(
            row().gap(8.0).px(8.0).py(5.0).radius(8.0).fill(fg.alpha(0.08)).hover(fg.alpha(0.14)).center_y().role("button").label(trf!("复制 {n}", "Copy {n}")).focusable(true).help(tr!("复制号码", "Copy number"))
                .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(number.clone()))
                .child(icon(&icons::PHONE, 14.0).color(fg.alpha(0.8)))
                .child(text(n.clone()).font(k.ty.small).color(fg).grow(1.0)),
        );
    }
    card
}

/// The pinned-messages bar under the header: the pinned message (newest pin first, a click
/// jumps to it and moves on to the next one).
fn pin_bar(s: &State, k: &Kit) -> Option<El> {
    let pins = s.pinned_msgs();
    if pins.is_empty() {
        return None;
    }
    let i = s.pin_index % pins.len();
    let m = s.msgs.iter().find(|m| m.id == pins[i])?;
    let preview = if m.body.is_empty() { m.preview() } else { m.body.lines().next().unwrap_or_default().to_string() };
    let target = pins[i].clone();
    let count = pins.len();
    let mut bar = row().px(16.0).py(8.0).gap(10.0).center_y().fill(k.c.bg_base).hover(k.c.hover).role("button").label(tr!("跳到置顶的消息", "Go to the pinned message")).focusable(true)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            tx.scroll_center(target.clone());
            s.pin_index = (s.pin_index + 1) % count.max(1);
        })
        .child(icon(&icons::PIN, 16.0).color(accent()))
        .child(col().grow(1.0).min_w(0.0)
            .child(text(if m.mine { tr!("你", "You").to_string() } else { m.sender.clone() }).font(k.ty.text_xsmall_medium).color(accent()))
            .child(text(preview).font(k.ty.small).color(k.c.text_base).truncate()));
    if count > 1 {
        bar = bar.child(text(format!("{}/{count}", i + 1)).font(k.ty.text_xsmall).color(k.c.text_muted));
    }
    Some(bar)
}

/// The "N 条未读" line, with "总结" (enough unread for one to help) and, once asked, the
/// summary under it: its points, each going to the message it comes from.
fn unread_line(s: &State, k: &Kit, n: u32) -> El {
    use crate::ai::SummaryState;
    let summary = s.ai.summary.as_ref().filter(|x| s.selected.as_deref() == Some(x.thread.as_str()));
    if n < 3 && summary.is_none() {
        return row_divider(k, trf!("{n} 条未读消息", "{n} unread"));
    }
    let open = summary.is_some_and(|x| x.open);
    let label = if open { tr!("收起总结", "Hide summary") } else { tr!("总结", "Summarize") };
    let button = row().px(10.0).h(24.0).gap(5.0).radius(12.0).center_y().fill(k.c.bg_button_neutral).hover(k.c.hover).role("button").label(label).focusable(true)
        .on_press(move |s: &mut State| match s.ai.summary.as_mut().filter(|x| Some(x.thread.as_str()) == s.selected.as_deref()) {
            Some(x) if !matches!(x.state, SummaryState::Failed(_)) => {
                x.open = !x.open;
                s.timeline_epoch += 1;
            }
            _ => s.summarize_unread(),
        })
        .child(icon(&icons::LIST, 12.0).color(k.c.text_base))
        .child(text(label).font(k.ty.text_xsmall_medium).color(k.c.text_base));
    let line = row().w_full().pt(6.0).pb(10.0).gap(12.0).center_y()
        .child(el().h(1.0).grow(1.0).fill(k.c.border_base))
        .child(text(trf!("{n} 条未读消息", "{n} unread")).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
        .child(button)
        .child(el().h(1.0).grow(1.0).fill(k.c.border_base));
    let Some(x) = summary.filter(|x| x.open) else { return line };
    let mut card = col().w_full().max_w(560.0).gap(10.0).padding(14.0).radius(14.0).fill(k.c.bg_base)
        .child(row().gap(8.0).center_y()
            .child(text(tr!("要点", "Key points")).font(k.ty.small_medium).color(k.c.text_base).grow(1.0))
            .child(text(trf!("{} 生成，可能有错", "By {}; may be wrong", x.by)).font(k.ty.text_xsmall).color(k.c.text_muted)));
    match &x.state {
        SummaryState::Working => card = card.child(text(tr!("正在总结…", "Summarizing…")).font(k.ty.small).color(k.c.text_muted)),
        SummaryState::Failed(e) => card = card.child(text(trf!("没总结成：{e}", "Couldn't summarize: {e}")).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere()),
        SummaryState::Done(points) => {
            for p in points {
                let mut item = row().w_full().gap(8.0).items_start()
                    .child(text("•").font(k.ty.small).color(k.c.text_muted))
                    .child(text(p.text.clone()).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).min_w(0.0).selectable(true));
                if let Some(id) = p.msg.clone() {
                    let label = tr!("跳到", "Go to");
                    item = item.child(el().px(8.0).py(2.0).radius(8.0).hover(k.c.hover).role("button").label(label).focusable(true)
                        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                            tx.scroll_center(id.clone());
                            s.flash = Some((id.clone(), std::time::Instant::now()));
                        })
                        .child(text(label).font(k.ty.text_xsmall_medium).color(accent())));
                }
                card = card.child(item);
            }
        }
    }
    col().w_full().items_center().child(line).child(card.mb(8.0))
}

fn row_divider(k: &Kit, label: String) -> El {
    row().w_full().pt(6.0).pb(10.0).gap(12.0).center_y()
        .child(el().h(1.0).grow(1.0).fill(k.c.border_base))
        .child(text(label).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
        .child(el().h(1.0).grow(1.0).fill(k.c.border_base))
}

fn tag(s: &Status) -> u8 {
    match s {
        Status::Received => 0,
        Status::Sending => 1,
        Status::Sent => 2,
        Status::Delivered => 3,
        Status::Read => 4,
        Status::Failed(_) => 5,
    }
}

/// The card at the top of a conversation, as the first timeline row.
fn intro(s: &State) -> El {
    let k = crate::ui::kit(s.dark.get());
    let Some(t): Option<&ThreadRow> = s.selected.as_deref().and_then(|key| s.threads.iter().find(|t| t.key == key)) else { return el() };
    let blurb = if t.is_self {
        tr!("您可以在此聊天中添加备忘。如果您的账户关联了其他设备，新的备忘将会同步到其他设备上。", "Add notes to yourself in this chat. If your account has other linked devices, new notes sync to them.")
    } else if t.is_group {
        tr!("群聊消息端到端加密。", "Group messages are end-to-end encrypted.")
    } else {
        tr!("消息端到端加密。", "Messages are end-to-end encrypted.")
    };
    let title = text(s.title_of(&t.key, &t.title)).font(crate::ui::ts(17.0, 700.0)).color(k.c.text_base);
    let mut card = col().w(250.0).items_center().gap(8.0).padding(20.0).radius(22.0).border(1.0, k.c.border_base)
        .child(avatar(&k, &t.key, &t.title, t.is_self, 72.0, s.avatars.get(&t.key)))
        .child(if t.is_self { super::official_title(title, 19.0) } else { title });
    if t.is_self {
        // Signal's "官方聊天号" pill under the name.
        let dark = s.dark.get();
        let (bg, fg) = if dark { (rune::oklch(0.33, 0.1, 272.0), rune::oklch(0.86, 0.07, 272.0)) } else { (rune::oklch(0.92, 0.05, 272.0), rune::oklch(0.45, 0.16, 272.0)) };
        card = card.child(
            row().gap(4.0).px(9.0).py(3.0).radius(12.0).fill(bg).center_y()
                .child(icon(&icons::CHECK, 15.0).color(fg))
                .child(text(tr!("官方聊天号", "Official chat")).font(k.ty.text_xsmall_medium).color(fg)),
        );
    }
    let card = card.child(text(blurb).font(k.ty.text_xsmall).color(k.c.text_base.alpha(0.8)).wrap_anywhere().align(rune::Align::Center));
    row().w_full().justify_center().pt(24.0).pb(8.0).child(card)
}

/// `unread`: the first unread message, with how many: Signal's divider goes above it.
#[allow(clippy::too_many_arguments)]
fn message(s: &State, m: &Msg, is_group: bool, dark: bool, new_day: bool, first_of_run: bool, last_of_run: bool, unread: Option<u32>) -> El {
    let k = crate::ui::kit(dark);
    let mine_fill = s.selected.as_deref().map_or_else(super::theme::mine, |key| super::details::bubble(s, key));
    let (base_fill, fg) = if m.mine { (mine_fill, super::theme::ink_on(mine_fill)) } else { (k.c.bg_button_neutral, k.c.text_base) };
    let preserved_deleted = m.deleted && !m.is_deleted_placeholder();
    let fill = if preserved_deleted { base_fill.alpha(0.65) } else { base_fill };
    if m.notice {
        // Chat events (timer changes) sit centred in the timeline, as in Signal.
        let mut r = col().w_full().px(20.0).pt(8.0).items_center();
        if new_day {
            r = r.child(row().w_full().justify_center().py(10.0).child(text(model::day_label(m.ts)).font(k.ty.text_xsmall_medium).color(k.c.text_muted)));
        }
        use model::{Extra, NoticeKind as N};
        // A call: Signal's call line, with calling back (or going back to the call).
        if let Extra::Notice(kind @ (N::Call | N::MissedCall | N::CallOut)) = &m.extra {
            return r.child(call_line(s, &k, m, *kind));
        }
        let (glyph, tint): (&'static rune::Icon, Color) = match &m.extra {
            Extra::Notice(N::Group) => (&icons::PEOPLE, k.c.text_muted),
            Extra::Notice(N::Call | N::CallOut) => (&icons::PHONE, k.c.text_muted),
            Extra::Notice(N::MissedCall) => (&icons::PHONE, k.c.danger.fg),
            Extra::Notice(N::Poll) => (&icons::POLL, k.c.text_muted),
            Extra::Notice(N::Identity) => (&icons::SHIELD, k.c.text_muted),
            Extra::NameChange { .. } => (&icons::PERSON, k.c.text_muted),
            Extra::Pin { .. } => (&icons::PIN, k.c.text_muted),
            _ if m.deleted => (&icons::TRASH, k.c.text_muted),
            _ => (&icons::HOURGLASS, k.c.text_muted),
        };
        let mut line = row().gap(6.0).center_y().py(4.0).max_w(520.0)
            .child(icon(glyph, 14.0).color(tint))
            .child(text(s.name_change_text(m)).font(k.ty.text_xsmall).color(if tint == k.c.text_muted { k.c.text_muted } else { tint }).wrap_anywhere().min_w(0.0));
        line = line.child(text(m.time_label()).font(k.ty.text_xsmall).color(k.c.text_muted.alpha(0.7)));
        // A pin line jumps to what it pinned.
        if let Extra::Pin { target_ts, target_aci, .. } = &m.extra {
            let target = format!("{target_ts}-{target_aci}");
            line = line.role("button").label(tr!("跳到被置顶的消息", "Go to the pinned message")).on_press_tx(move |_: &mut State, tx: &mut Tx| tx.scroll_center(target.clone()));
        }
        // A name change of someone with a nickname: Signal's way to look at it again.
        if matches!(m.extra, Extra::NameChange { .. }) && s.nickname_of(&format!("c:{}", m.sender_aci)).is_some() {
            let (aci, name) = (m.sender_aci.clone(), m.sender.clone());
            let update = rune_kit::Button::new(tr!("更新", "Update")).variant(rune_kit::ButtonVariant::Neutral).on_press(move |s: &mut State| s.edit_nickname_of(&aci, &name)).build(&k);
            return r.child(line).child(el().pt(4.0).pb(6.0).child(update));
        }
        // A safety number change comes with the way to look at the number, as in Signal.
        if matches!(m.extra, Extra::Notice(N::Identity)) {
            let view = rune_kit::Button::new(tr!("查看安全码", "View safety number")).variant(rune_kit::ButtonVariant::Neutral).on_press(|s: &mut State| s.view_safety_number()).build(&k);
            return r.child(line).child(el().pt(4.0).pb(6.0).child(view));
        }
        return r.child(line);
    }
    let mut meta = row().gap(4.0).justify_end().center_y();
    if m.expire_secs > 0 {
        meta = meta.child(icon(&icons::HOURGLASS, 12.0).color(fg.alpha(0.7)));
    }
    if preserved_deleted {
        meta = meta.child(text(tr!("已删除", "Deleted")).font(k.ty.text_xsmall).color(fg.alpha(0.75)));
    }
    if m.edited {
        meta = meta.child(text(tr!("已编辑", "Edited")).font(k.ty.text_xsmall).color(fg.alpha(0.7)));
    }
    let meta = meta.child(text(m.time_label()).font(k.ty.text_xsmall).color(fg.alpha(0.7)));
    let meta = match status_glyph(&k, &m.status, fg.alpha(0.85), fill).filter(|_| m.mine) {
        Some(g) => meta.child(g),
        None => meta,
    };

    let only_sticker = m.body.is_empty() && m.atts.len() == 1 && m.atts[0].kind == AttKind::Sticker;
    // One to five emoji alone: large and bubble-less, as Signal draws them.
    let jumbo = (m.atts.is_empty() && m.quote.is_none() && m.preview.is_none()).then(|| model::emoji_only_count(&m.body)).flatten();
    let meta_plain = || {
        let mut r = row().gap(4.0).justify_end().center_y();
        if preserved_deleted {
            r = r.child(text(tr!("已删除", "Deleted")).font(k.ty.text_xsmall).color(k.c.text_muted));
        }
        r = r.child(text(m.time_label()).font(k.ty.text_xsmall).color(k.c.text_muted));
        if m.mine && let Some(g) = status_glyph(&k, &m.status, k.c.text_muted, k.c.page) {
            r = r.child(g);
        }
        r
    };
    // The sender's name over the first of their run; a click opens their card, like their face.
    let sender_line = (is_group && !m.mine && first_of_run).then(|| {
        let (aci, name) = (m.sender_aci.clone(), m.sender.clone());
        sender_name(s, &k, m, dark).role("button").label(name.clone()).on_press(move |s: &mut State| s.open_member_card(&aci, &name))
    });
    let content = if let model::Extra::Poll(p) = &m.extra {
        let mut b = col().w(300.0).px(14.0).py(10.0).gap(8.0).radius(18.0).fill(fill);
        if let Some(n) = sender_line {
            b = b.child(n);
        }
        b.child(poll_card(s, &k, m, p, fg)).child(meta)
    } else if let model::Extra::Contacts(cards) = &m.extra {
        let mut b = col().w(280.0).px(12.0).py(9.0).gap(8.0).radius(18.0).fill(fill);
        if let Some(n) = sender_line {
            b = b.child(n);
        }
        for c in cards {
            b = b.child(contact_card(&k, c, fg));
        }
        b.child(meta)
    } else if let model::Extra::ViewOnce { viewed } = &m.extra {
        let video = m.atts.iter().any(|a| a.kind == AttKind::Video);
        let what = if video { tr!("视频", "video") } else { tr!("照片", "photo") };
        let (label, live) = if m.mine {
            (trf!("查看一次的{what}", "View-once {what}"), false)
        } else if *viewed || m.atts.is_empty() {
            (tr!("已查看", "Viewed").to_string(), false)
        } else if m.atts.iter().any(|a| s.fetching.contains(&a.key)) {
            (tr!("下载中…", "Downloading…").to_string(), false)
        } else {
            (trf!("查看{what}", "View {what}"), true)
        };
        let mut pill = row().gap(8.0).px(12.0).py(8.0).radius(18.0).fill(fill).center_y()
            .child(icon(&icons::ONCE, 20.0).color(fg.alpha(if live { 1.0 } else { 0.6 })))
            .child(text(label).font(k.ty.small_medium).color(fg.alpha(if live { 1.0 } else { 0.7 })))
            .child(meta);
        if live {
            let id = m.id.clone();
            pill = pill.hover(fill.mix(fg, 0.08)).role("button").focusable(true).on_press(move |s: &mut State| s.open_view_once(&id));
        }
        match sender_line {
            Some(n) => col().gap(2.0).child(n).child(pill),
            None => pill,
        }
    } else if let Some(n) = jumbo {
        let size = match n {
            1 => 56.0,
            2 => 48.0,
            3 => 40.0,
            4 => 36.0,
            _ => 32.0,
        } * s.prefs.text_scale;
        let mut c = col().gap(2.0).items_end();
        if !m.mine {
            c = col().gap(2.0).items_start();
        }
        if is_group && !m.mine && first_of_run {
            c = c.child(sender_name(s, &k, m, dark));
        }
        c.child(text(m.body.trim().to_string()).font(crate::ui::ts(size, 400.0).lh(size * 1.1)).selectable(true)).child(meta_plain())
    } else if only_sticker {
        // Stickers float without a bubble, the time under them.
        let mut c = col().gap(2.0);
        if is_group && !m.mine && first_of_run {
            c = c.child(sender_name(s, &k, m, dark));
        }
        c.child(visual(s, &k, &m.atts[0], 140.0, 140.0, None, None)).child(meta_plain())
    } else if m.body.is_empty() && m.atts.len() == 1 && m.atts[0].kind == AttKind::Voice && m.quote.is_none() {
        let mut b = col().w(280.0).px(10.0).py(8.0).gap(2.0).radius(18.0).fill(fill);
        if is_group && !m.mine && first_of_run {
            b = b.child(sender_name(s, &k, m, dark).px(2.0));
        }
        b.child(voice_player(s, &k, &m.atts[0], fg, Some(meta)))
    } else if m.atts.iter().any(|a| matches!(a.kind, AttKind::Image | AttKind::Video)) {
        image_bubble(s, &k, m, is_group && !m.mine && first_of_run, fill, fg, meta)
    } else {
        let has_image = false;
        // No wider than the pane leaves it (a narrow window), nor than reads well.
        let mut bubble = col().max_w(520.0).min_w(0.0).px(if has_image { 4.0 } else { 12.0 }).py(if has_image { 4.0 } else { 7.0 }).gap(4.0).radius(18.0).fill(fill);
        let inner_px = if has_image { 8.0 } else { 0.0 };
        if is_group && !m.mine && first_of_run {
            bubble = bubble.child(sender_name(s, &k, m, dark).px(inner_px));
        }
        if let Some(q) = &m.quote {
            bubble = bubble.child(quote_block(s, &k, m, q, fg).mx(inner_px));
        }
        for a in &m.atts {
            bubble = bubble.child(match a.kind {
                AttKind::Image | AttKind::Sticker => visual(s, &k, a, 320.0, 320.0, None, None),
                AttKind::Voice => voice_player(s, &k, a, fg, None),
                _ => chip(s, &k, a, fg),
            });
        }
        if let Some(p) = &m.preview {
            bubble = bubble.child(link_card(s, &k, p, fg));
        }
        if !m.body.is_empty() {
            let z = s.prefs.text_scale;
            let body = body_text(s, m, fg, z);
            // Short one-line messages keep the time on the same line, as Signal does.
            let short = m.preview.is_none() && m.atts.is_empty() && !m.body.contains('\n') && m.body.chars().count() <= 28;
            bubble = if short {
                bubble.child(row().gap(10.0).items_end().child(body).child(meta.pb(1.0)))
            } else {
                bubble.child(body.px(inner_px)).child(meta.px(inner_px).pb(if has_image { 4.0 } else { 0.0 }))
            };
        } else {
            bubble = bubble.child(meta.px(inner_px).pb(if has_image { 4.0 } else { 0.0 }));
        }
        if let Status::Failed(e) = &m.status {
            bubble = bubble.child(text(trf!("发送失败：{e}", "Not sent: {e}")).font(k.ty.text_xsmall).color(fg).wrap_anywhere().px(inner_px));
            if s.can_retry(m) {
                bubble = bubble.child(retry(m, fg).mx(inner_px).mb(4.0));
            }
        }
        bubble
    };

    let content = with_menu(content, m);
    // As wide as the row leaves it, so a bubble in it wraps in a narrow window.
    let mut block = col().gap(2.0).grow(1.0).min_w(0.0).child(content);
    if !m.reactions.is_empty() {
        block = block.child(reactions(s, &k, m));
    }
    // Sent by an agent for us: said so here (only here; the other side sees our message).
    if m.mine
        && let Some(who) = s.selected.as_deref().and_then(|key| s.agent.sent_by(key, m.ts))
    {
        block = block.child(row().gap(4.0).center_y().px(4.0)
            .child(icon(&icons::BOT, 12.0).color(k.c.text_muted))
            .child(text(trf!("{who} 代发", "Sent by {who}")).font(k.ty.text_xsmall).color(k.c.text_muted)));
    }
    let block = if m.mine { block.items_end() } else { block.items_start() };

    let mut r = col().w_full().px(20.0).pt(if first_of_run { 8.0 } else { 2.0 });
    if new_day {
        r = r.child(row().w_full().justify_center().py(10.0).child(text(model::day_label(m.ts)).font(k.ty.text_xsmall_medium).color(k.c.text_muted)));
    }
    if let Some(n) = unread {
        r = r.child(unread_line(s, &k, n));
    }
    let line = row().w_full();
    if m.mine {
        return r.child(line.justify_end().child(block));
    }
    if is_group {
        // Signal's group timeline: the sender's face beside the last message of their run.
        const FACE: f32 = 28.0;
        let face = if last_of_run {
            // Their face opens their card (message them, call them), as in Signal.
            let key = format!("c:{}", m.sender_aci);
            let (aci, name) = (m.sender_aci.clone(), m.sender.clone());
            badged(avatar(&k, &key, &m.sender, false, FACE, s.avatars.get(&key)), FACE, s.badges.get(&key), dark)
                .role("button").label(trf!("{} 的名片", "{}'s card", m.sender)).focusable(true)
                .on_press(move |s: &mut State| s.open_member_card(&aci, &name))
        } else {
            el().size(FACE, FACE)
        };
        return r.child(line.gap(8.0).items_end().child(face).child(block));
    }
    r.child(line.child(block))
}

/// Right-click a message: its menu (quick reactions over actions) at the pointer.
/// The sender's name over their run in a group, in their colour, with the label they gave
/// themselves in this group beside it (Signal's member label), as Signal shows it.
fn sender_name(s: &State, k: &Kit, m: &Msg, dark: bool) -> El {
    let color = name_color(s.name_place(&m.sender_aci), dark);
    let mut line = row().gap(6.0).center_y().min_w(0.0).child(text(m.sender.clone()).font(k.ty.small_medium).color(color).truncate());
    if let Some(label) = s.member_label(&m.sender_aci) {
        line = line.child(label_pill(k, label, color));
    }
    line
}

/// A member label: its words in the member's colour on a wash of it.
pub fn label_pill(k: &Kit, label: &str, color: Color) -> El {
    row().px(6.0).py(1.0).radius(8.0).fill(color.alpha(0.16)).min_w(0.0)
        .child(text(label.to_string()).font(k.ty.text_xsmall_medium).color(color).truncate().max_w(220.0))
}

fn with_menu(content: El, m: &Msg) -> El {
    let id = m.id.clone();
    content.on_secondary_press(move |s: &mut State, press, _: &mut Tx| s.open_msg_menu(&id, press.x, press.y))
}

/// Reaction pills under a bubble: emoji and count, mine outlined; click toggles mine.
fn reactions(s: &State, k: &Kit, m: &Msg) -> El {
    let mut groups: Vec<(String, usize, bool)> = Vec::new();
    for r in &m.reactions {
        let mine = r.reactor_aci == s.account.aci;
        match groups.iter_mut().find(|g| g.0 == r.emoji) {
            Some(g) => {
                g.1 += 1;
                g.2 |= mine;
            }
            None => groups.push((r.emoji.clone(), 1, mine)),
        }
    }
    let mut row_ = row().gap(4.0);
    for (emoji, n, mine) in groups {
        let id = m.id.clone();
        let e = emoji.clone();
        let who: Vec<String> = m.reactions.iter().filter(|r| r.emoji == emoji).map(|r| r.reactor.clone()).collect();
        let mut pill = row().gap(3.0).px(7.0).py(2.0).radius(11.0).center_y().fill(k.c.bg_button_neutral)
            .role("button").label(format!("{emoji} {}", who.join(tr!("、", ", ")))).focusable(true)
            .on_press(move |s: &mut State| s.react(&id, &e))
            .child(text(emoji).font(crate::ui::ts(13.0, 400.0)));
        if n > 1 {
            pill = pill.child(text(n.to_string()).font(k.ty.text_xsmall).color(k.c.text_muted));
        }
        if mine {
            pill = pill.border(1.5, accent());
        }
        row_ = row_.child(pill);
    }
    row_
}

/// A message with photos, as Signal draws it: photos fill the bubble edge to edge (its corners
/// are theirs), a caption under them shares its line with the time when short, and a photo
/// with no caption carries the time over its corner.
fn image_bubble(s: &State, k: &Kit, m: &Msg, show_sender: bool, fill: Color, fg: Color, meta: El) -> El {
    const MAX_W: f32 = 320.0;
    const MAX_H: f32 = 360.0;
    let photos: Vec<&Att> = m.atts.iter().filter(|a| matches!(a.kind, AttKind::Image | AttKind::Video)).collect();
    let others: Vec<&Att> = m.atts.iter().filter(|a| !matches!(a.kind, AttKind::Image | AttKind::Video)).collect();
    let width = photos.iter().map(|a| visual_size(s, a, MAX_W, MAX_H).0).fold(0.0, f32::max).max(180.0);
    let mut b = col().w(width).radius(18.0).fill(fill).clip_rounded(18.0);
    if show_sender {
        b = b.child(sender_name(s, k, m, s.dark.get()).px(12.0).pt(7.0).pb(5.0));
    }
    if let Some(q) = &m.quote {
        b = b.child(quote_block(s, k, m, q, fg).mx(6.0).mt(6.0).mb(4.0));
    }
    let caption = !m.body.is_empty() || !others.is_empty();
    let last = photos.len().saturating_sub(1);
    for (i, a) in photos.iter().enumerate() {
        let mut p = if a.kind == AttKind::Video { video_tile(s, k, a, MAX_W, MAX_H, Some(width)) } else { visual(s, k, a, MAX_W, MAX_H, Some(width), Some(0.0)) };
        let loaded = s.images.get(&a.key).is_some_and(|img| img.is_ready()) || shows_frame(s, a);
        if i == last && !caption && loaded {
            let mut pill = row().gap(3.0).px(7.0).py(2.0).radius(10.0).center_y().fill(Color::BLACK.alpha(0.45))
                .child(text(m.time_label()).font(k.ty.text_xsmall).color(Color::WHITE));
            if m.mine && let Some(g) = status_glyph(k, &m.status, Color::WHITE, Color::BLACK.alpha(0.45)) {
                pill = pill.child(g);
            }
            p = p.padding(8.0).justify_end().items_end().child(pill);
        }
        b = b.child(if i > 0 { p.mt(2.0) } else { p });
    }
    for a in others {
        let card = if a.kind == AttKind::Voice { voice_player(s, k, a, fg, None) } else { chip(s, k, a, fg) };
        b = b.child(card.mx(8.0).mt(6.0));
    }
    if !m.body.is_empty() {
        let z = s.prefs.text_scale;
        let body = body_text(s, m, fg, z);
        let short = !m.body.contains('\n') && m.body.chars().count() <= 14;
        b = b.child(if short {
            row().px(12.0).py(7.0).gap(10.0).items_end().child(body.grow(1.0).min_w(0.0)).child(meta.pb(1.0))
        } else {
            col().px(12.0).pt(7.0).pb(7.0).gap(2.0).child(body).child(meta)
        });
    } else if caption || !photos.iter().any(|a| s.images.get(&a.key).is_some_and(|i| i.is_ready()) || shows_frame(s, a)) {
        b = b.child(row().px(12.0).py(6.0).justify_end().child(meta));
    }
    if let Status::Failed(e) = &m.status {
        b = b.child(text(trf!("发送失败：{e}", "Not sent: {e}")).font(k.ty.text_xsmall).color(fg).wrap_anywhere().px(12.0).pb(if s.can_retry(m) { 2.0 } else { 7.0 }));
        if s.can_retry(m) {
            b = b.child(retry(m, fg).mx(12.0).mb(7.0));
        }
    }
    b
}

/// "重试发送" under a message that didn't go (Signal's "Retry Send").
fn retry(m: &Msg, fg: Color) -> El {
    let id = m.id.clone();
    let label = tr!("重试发送", "Retry Send");
    row().key(format!("retry-{}", m.id)).self_start().gap(4.0).center_y().px(8.0).py(3.0).radius(8.0).fill(fg.alpha(0.14)).hover(fg.alpha(0.22))
        .role("button").label(label).focusable(true)
        .on_press(move |s: &mut State| s.retry_send(&id))
        .child(text(label).font(super::ts(12.0, 650.0)).color(fg))
}

/// A call's line, as Signal shows it: what call, when, and calling back ("回拨" for theirs,
/// "重拨" for ours, "回到通话" while on a call with them).
fn call_line(s: &State, k: &Kit, m: &Msg, kind: model::NoticeKind) -> El {
    use model::NoticeKind as N;
    let missed = kind == N::MissedCall;
    let tint = if missed { k.c.danger.fg } else { k.c.text_base };
    let video = model::is_video_call_line(&m.body);
    let mut line = row().key(format!("call-line-{}", m.id)).gap(10.0).center_y().py(6.0).pl(14.0).pr(8.0).radius(14.0).max_w(520.0).fill(k.c.bg_button_neutral)
        .child(icon(if video { &icons::VIDEO } else { &icons::PHONE }, 16.0).color(tint))
        .child(text(m.body.clone()).font(k.ty.text_xsmall_medium).color(tint).wrap_anywhere().min_w(0.0))
        .child(text(m.time_label()).font(k.ty.text_xsmall).color(k.c.text_muted));
    // One person's chat only (a group's call line has no one to call back).
    let peer = s.selected.as_deref().and_then(|key| key.strip_prefix("c:")).unwrap_or_default().to_string();
    let call = s.calls.call.as_ref().filter(|c| !matches!(c.phase, crate::call::Phase::Ended { .. }));
    type Action = Option<(&'static str, fn(&mut State))>;
    let action: Action = match call {
        Some(c) if c.peer == peer && crate::ui::calling::on_screen(c) => Some((tr!("回到通话", "Return to call"), |s: &mut State| s.call_full = true)),
        Some(_) => None,
        // A video call's line calls back with video, as Signal's does.
        None if !peer.is_empty() && s.can_call() => Some((if kind == N::CallOut { tr!("重拨", "Call again") } else { tr!("回拨", "Call back") }, if video { |s: &mut State| s.start_video_call() } else { |s: &mut State| s.start_call() })),
        None => None,
    };
    if let Some((label, go)) = action {
        line = line.child(el().px(10.0).py(5.0).radius(10.0).fill(k.c.text_base.alpha(0.08)).hover(k.c.text_base.alpha(0.14))
            .role("button").label(label).focusable(true)
            .on_press(go)
            .child(text(label).font(super::ts(12.0, 650.0)).color(k.c.text_base)));
    } else {
        line = line.pr(14.0);
    }
    line
}

/// The quoted message inside a reply: author, words (or what was quoted, in italics) and the
/// quoted photo's thumbnail. Click jumps to the original.
fn quote_block(s: &State, k: &Kit, m: &Msg, q: &model::Quote, fg: Color) -> El {
    let target = format!("{}-{}", q.target_ts, q.target_aci);
    let quoting_me = q.target_aci == s.account.aci;
    let deep = accent().mix(Color::BLACK, 0.35);
    // On my bubble, `fg` is the ink that reads on it; on an accent fill, the ink for that.
    let ink = if m.mine { fg } else { ink_on(accent()) };
    let (bar, bg) = match (quoting_me, m.mine) {
        (true, true) => (ink.alpha(0.85), deep),
        (true, false) => (ink.alpha(0.85), accent()),
        (false, true) => (ink.alpha(0.85), Color::BLACK.alpha(0.18)),
        (false, false) => (accent(), fg.alpha(0.12)),
    };
    let words = if q.label { rune::TextStyle { italic: true, ..k.ty.small } } else { k.ty.small };
    let text_color = if quoting_me || m.mine { ink } else { fg };
    // The thumbnail the quote carries, else the original's photo if it is loaded here.
    let photo = q
        .thumb
        .as_ref()
        .and_then(|a| s.images.get(&a.key))
        .or_else(|| {
            s.msgs
                .iter()
                .find(|o| o.ts == q.target_ts && o.sender_aci == q.target_aci)
                .and_then(|o| o.atts.iter().find(|a| a.is_visual()))
                .and_then(|a| s.images.get(&a.key))
        })
        .filter(|i| i.is_ready());
    let mut r = row().radius(10.0).fill(bg).clip_rounded(10.0).role("button").label(tr!("跳到被引用的消息", "Go to the quoted message")).focusable(true)
        .on_press_tx(move |_: &mut State, tx: &mut Tx| tx.scroll_center(target.clone()))
        .child(el().w(4.0).fill(bar).self_stretch())
        .child(
            col().px(8.0).py(6.0).min_w(0.0).max_w(440.0)
                .child(text(q.author.clone()).font(k.ty.small_medium).color(text_color))
                .child(text(q.text.clone()).font(words).color(text_color.alpha(0.9)).wrap_anywhere().max_lines(2)),
        );
    if let Some(img) = photo {
        r = r.child(el().size(48.0, 48.0).pixels(img.pixels()).self_stretch());
    }
    r
}

/// Fit `(w, h)` inside `max_w × max_h`, keeping the aspect ratio.
fn fit(w: f32, h: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    let s = (max_w / w).min(max_h / h).min(1.0);
    ((w * s).max(40.0), (h * s).max(40.0))
}

/// A photo or sticker: the decoded image once ready, a sized placeholder until then.
/// The size a photo or sticker draws at inside `max_w × max_h`.
fn first_frame<'a>(s: &'a State, a: &Att) -> Option<&'a rune::Thumbnail> {
    s.thumbs.get(&a.key).and_then(|t| t.frame(0)).filter(|f| f.is_ready())
}

/// A video shows its first frame (or, a GIF, itself).
fn shows_frame(s: &State, a: &Att) -> bool {
    a.kind == AttKind::Video && (s.gifs.contains_key(&a.key) || first_frame(s, a).is_some())
}

/// A video in a bubble: its first frame with a play button; a click plays it large. A GIF
/// loops silently in place while sr has focus (its frame, without the button, otherwise).
/// Not downloaded yet: its size, and a click downloads and plays.
fn video_tile(s: &State, k: &Kit, a: &Att, max_w: f32, max_h: f32, exact_w: Option<f32>) -> El {
    let (mut w, mut h) = visual_size(s, a, max_w, max_h);
    if let Some(ew) = exact_w {
        h = (h * ew / w).min(max_h * 1.4);
        w = ew;
    }
    let att = a.clone();
    let tile = el().size(w, h).fill(Color::BLACK).center().role("button").focusable(true);
    if let Some(p) = s.gifs.get(&a.key) {
        return tile.label("GIF").video(p, rune::SurfaceFit::Fill).on_press(move |s: &mut State| s.play_video(&att));
    }
    let frame = first_frame(s, a);
    if a.is_gif()
        && let Some(f) = frame
    {
        return tile.label("GIF").pixels_fit(f.pixels(), rune::SurfaceFit::Fill).on_press(move |s: &mut State| s.play_video(&att));
    }
    let mut tile = tile.label(tr!("播放视频", "Play video")).on_press(move |s: &mut State| s.play_video(&att));
    if let Some(f) = frame {
        tile = tile.pixels_fit(f.pixels(), rune::SurfaceFit::Fill);
    }
    let note = if s.expired.contains(&a.key) {
        Some(tr!("视频已过期（服务器不再保留）", "Video expired (no longer on the server)").to_string())
    } else if s.failed.contains(&a.key) {
        Some(tr!("下载失败，点击重试", "Download failed; click to retry").to_string())
    } else if s.fetching.contains(&a.key) {
        Some(tr!("下载中…", "Downloading…").to_string())
    } else if !s.media_files.contains_key(&a.key) && a.local.is_none() {
        Some(trf!("视频 · {}", "Video · {}", model::human_size(a.size)))
    } else {
        None
    };
    let mut middle = col().gap(8.0).items_center()
        .child(el().size(48.0, 48.0).radius(24.0).center().fill(Color::BLACK.alpha(0.55)).child(icon(&icons::PLAY, 20.0).color(Color::WHITE)));
    if let Some(n) = note {
        middle = middle.child(row().px(8.0).py(2.0).radius(9.0).fill(Color::BLACK.alpha(0.55)).child(text(n).font(k.ty.text_xsmall).color(Color::WHITE)));
    }
    tile.child(middle)
}

fn visual_size(s: &State, a: &Att, max_w: f32, max_h: f32) -> (f32, f32) {
    let img = s.images.get(&a.key).filter(|i| i.is_ready());
    let frame = first_frame(s, a).and_then(|f| f.size()).map(|(w, h)| (w as f32, h as f32));
    let natural = a.dims.map(|(w, h)| (w as f32, h as f32)).or_else(|| img.and_then(|i| i.size()).map(|[w, h]| (w as f32, h as f32))).or(frame);
    match natural {
        Some((w, h)) => fit(w, h, max_w, max_h),
        None if a.kind == AttKind::Sticker => (max_w, max_h),
        None => (240.0, 180.0),
    }
}

/// `exact_w`: draw exactly this wide (height from the aspect ratio), to fill a bubble.
fn visual(s: &State, k: &Kit, a: &Att, max_w: f32, max_h: f32, exact_w: Option<f32>, radius: Option<f32>) -> El {
    let img = s.images.get(&a.key).filter(|i| i.is_ready());
    let (mut w, mut h) = visual_size(s, a, max_w, max_h);
    if let Some(ew) = exact_w {
        h = (h * ew / w).min(max_h * 1.4);
        w = ew;
    }
    let radius = radius.unwrap_or(if a.kind == AttKind::Sticker { 0.0 } else { 14.0 });
    let base = el().size(w, h).radius(radius).role("button").label(a.label()).focusable(true);
    let att = a.clone();
    let loaded = img.is_some();
    // A photo opens large in the app (zoom, pan, rotate); a sticker opens its pack, as in
    // Signal; other things open as before.
    let base = base.on_press(move |s: &mut State| {
        if let Some(st) = &att.sticker {
            if !loaded {
                s.load_att(&att);
            }
            s.open_sticker_pack(st);
        } else if !loaded {
            s.load_att(&att);
        } else if att.kind == AttKind::Image && s.images.get(&att.key).is_some_and(|i| i.is_ready()) {
            s.view_image(&att.key);
        } else {
            s.open_att(&att);
        }
    });
    match img {
        Some(i) => base.pixels(i.pixels()),
        None => {
            let note = if s.expired.contains(&a.key) {
                tr!("图片已过期（服务器不再保留）", "Image expired (no longer on the server)")
            } else if s.failed.contains(&a.key) {
                tr!("加载失败，点击重试", "Couldn't load; click to retry")
            } else if s.fetching.contains(&a.key) || s.prefs.auto_download_images {
                tr!("加载中…", "Loading…")
            } else {
                tr!("点击加载", "Click to load")
            };
            base.fill(k.c.hover).center().child(text(note).font(k.ty.text_xsmall).color(k.c.text_muted))
        }
    }
}

/// A link preview inside a bubble: image, title, summary and site; a click opens the link.
fn link_card(s: &State, k: &Kit, p: &model::LinkPreview, fg: Color) -> El {
    let url = p.url.clone();
    let mut card = row().gap(10.0).padding(8.0).radius(12.0).fill(fg.alpha(0.08)).hover(fg.alpha(0.13)).max_w(460.0)
        .role("link").label(if p.title.is_empty() { p.url.clone() } else { p.title.clone() }).focusable(true)
        .on_press(move |_: &mut State| {
            let _ = std::process::Command::new("open").arg(&url).spawn();
        });
    if let Some(img) = p.image.as_ref().and_then(|a| s.images.get(&a.key)).filter(|i| i.is_ready()) {
        card = card.child(el().size(72.0, 72.0).radius(8.0).pixels(img.pixels()));
    }
    let mut words = col().gap(3.0).grow(1.0).min_w(0.0);
    if !p.title.is_empty() {
        words = words.child(text(p.title.clone()).font(k.ty.small_medium).color(fg).wrap_anywhere().max_lines(2));
    }
    if !p.description.is_empty() {
        words = words.child(text(p.description.clone()).font(k.ty.small).color(fg.alpha(0.85)).wrap_anywhere().max_lines(3));
    }
    words = words.child(text(p.domain()).font(k.ty.text_xsmall).color(fg.alpha(0.6)));
    card.child(words)
}

/// A voice note: play/pause, waveform (played part solid), elapsed or total time, and the
/// message time beside it (`meta`) when the note is the whole message.
fn voice_player(s: &State, k: &Kit, a: &Att, fg: Color, meta: Option<El>) -> El {
    let info = s.voice.get(&a.key);
    let player = s.players.get(&a.key);
    let playing = s.playing.as_deref() == Some(a.key.as_str());
    let duration = info.map(|i| i.duration).or_else(|| player.and_then(|p| p.duration()).map(|d| d as f32)).unwrap_or(0.0);
    let elapsed = player.map_or(0.0, |p| p.time() as f32);
    let progress = if duration > 0.0 && (playing || elapsed > 0.05) { (elapsed / duration).clamp(0.0, 1.0) } else { 0.0 };
    let att = a.clone();
    let button = el().size(36.0, 36.0).radius(18.0).center().fill(fg.alpha(0.92)).role("button")
        .label(if playing { tr!("暂停", "Pause") } else { tr!("播放语音", "Play voice message") }).focusable(true)
        .on_press(move |s: &mut State| s.toggle_voice(&att))
        .child(rune::icon(if playing { &icons::PAUSE } else { &icons::PLAY }, 16.0).color(if fg == Color::WHITE { accent() } else { k.c.bg_base }));
    let bars: Vec<f32> = info.map(|i| i.bars.clone()).unwrap_or_else(|| vec![0.15; crate::voice::BARS]);
    let mut wave = row().gap(2.0).items_center().h(30.0).grow(1.0).min_w(0.0);
    for (i, b) in bars.iter().enumerate() {
        let played = (i as f32 + 0.5) / bars.len() as f32 <= progress;
        wave = wave.child(el().w(2.5).h(3.0 + b * 25.0).radius(1.25).fill(if played { fg } else { fg.alpha(0.4) }));
    }
    let clock = if s.expired.contains(&a.key) {
        tr!("已过期", "Expired").to_string()
    } else if s.fetching.contains(&a.key) && info.is_none() {
        tr!("下载中…", "Downloading…").to_string()
    } else if playing || progress > 0.0 {
        crate::voice::clock(elapsed)
    } else if duration > 0.0 {
        crate::voice::clock(duration)
    } else {
        tr!("语音消息", "Voice message").to_string()
    };
    let mut labels = row().gap(8.0).center_y().pl(46.0).child(text(clock).font(k.ty.text_xsmall).color(fg.alpha(0.8)));
    if playing {
        // Signal's speed pill while a note plays.
        let rate = s.voice_rate;
        let label = if rate < 1.25 { "1×" } else if rate < 1.75 { "1.5×" } else { "2×" };
        labels = labels.child(
            row().px(6.0).h(18.0).radius(9.0).center_y().fill(fg.alpha(0.15)).hover(fg.alpha(0.25)).role("button").label(tr!("播放速度", "Playback speed")).focusable(true)
                .on_press(|s: &mut State| s.cycle_voice_rate())
                .child(text(label).font(k.ty.text_xsmall_medium).color(fg)),
        );
    }
    labels = labels.child(el().grow(1.0));
    if let Some(meta) = meta {
        labels = labels.child(meta);
    }
    let mut player = col().gap(2.0).child(row().gap(10.0).center_y().child(button).child(wave)).child(labels);
    if playing {
        let muted = s.is_media_muted();
        let vol = s.effective_volume();
        let pct = (vol * 100.0).round() as u32;
        let mute_btn = el().size(22.0, 22.0).radius(11.0).center().hover(fg.alpha(0.15)).role("button")
            .label(if muted { tr!("打开声音", "Unmute") } else { tr!("静音", "Mute") })
            .help(if muted { tr!("打开声音", "Unmute") } else { tr!("静音", "Mute") })
            .focusable(true)
            .on_press(|s: &mut State| s.toggle_media_mute())
            .child(icon(if muted { &icons::MUTED } else { &icons::VOLUME }, 14.0).color(fg.alpha(0.85)));
        let vol_row = row().pl(46.0).pt(2.0).gap(6.0).center_y()
            .child(mute_btn)
            .child(super::volume_slider(vol, fg, 20.0, 9.0).grow(1.0).min_w(60.0))
            .child(text(format!("{pct}%")).font(k.ty.text_xsmall).color(fg.alpha(0.75)));
        player = player.child(vol_row);
    }
    match voice_words(s, k, a, fg) {
        Some(words) => player.child(words.pt(4.0)),
        None => player,
    }
}

/// Under a voice message: its words; or that they're coming, didn't come, or (through xAI,
/// which hears only what it's asked to) "转文字".
fn voice_words(s: &State, k: &Kit, a: &Att, fg: Color) -> Option<El> {
    if !s.prefs.stt_on || s.expired.contains(&a.key) {
        return None;
    }
    if let Some(words) = s.ai.texts.get(&a.key) {
        return Some(text(words.clone()).font(k.ty.small).color(fg.alpha(0.92)).wrap().selectable(true).max_w(420.0));
    }
    if s.ai.transcribing.contains(&a.key) {
        return Some(text(tr!("正在转文字…", "Transcribing…")).font(k.ty.text_xsmall).color(fg.alpha(0.7)));
    }
    let failed = s.ai.failed.get(&a.key);
    if failed.is_none() && s.prefs.stt == crate::ai::Stt::Local {
        return None;
    }
    let att = a.clone();
    let label = if failed.is_some() { tr!("重新转文字", "Transcribe again") } else { tr!("转文字", "Transcribe") };
    let mut line = row().gap(8.0).center_y()
        .child(row().px(8.0).h(22.0).radius(11.0).center_y().fill(fg.alpha(0.14)).hover(fg.alpha(0.22)).role("button").label(label).focusable(true)
            .on_press(move |s: &mut State| s.ask_transcript(&att))
            .child(text(label).font(k.ty.text_xsmall_medium).color(fg)));
    if let Some(e) = failed {
        line = line.child(text(trf!("没转成：{e}", "Didn't work: {e}")).font(k.ty.text_xsmall).color(fg.alpha(0.7)).truncate().min_w(0.0));
    }
    Some(line)
}

/// Voice, video and files: a card; a click downloads and opens it with the default app.
fn chip(s: &State, k: &Kit, a: &Att, fg: Color) -> El {
    let glyph = match a.kind {
        AttKind::Voice => "🎤",
        AttKind::Video => "🎬",
        _ => "📄",
    };
    let title = match a.kind {
        AttKind::Voice => tr!("语音消息", "Voice message").to_string(),
        _ => a.name.clone().unwrap_or_else(|| a.label()),
    };
    let sub = if s.expired.contains(&a.key) {
        tr!("已过期，服务器不再保留", "Expired; no longer on the server").to_string()
    } else if s.fetching.contains(&a.key) {
        tr!("下载中…", "Downloading…").to_string()
    } else if s.failed.contains(&a.key) {
        tr!("下载失败，点击重试", "Download failed; click to retry").to_string()
    } else {
        trf!("{} · 点击打开", "{} · click to open", model::human_size(a.size))
    };
    let att = a.clone();
    row().gap(10.0).center_y().px(8.0).py(6.0).radius(12.0).fill(fg.alpha(0.08)).hover(fg.alpha(0.14))
        .role("button").label(title.clone()).focusable(true)
        .on_press(move |s: &mut State| s.open_att(&att))
        .child(text(glyph).font(crate::ui::ts(22.0, 400.0)))
        .child(
            col().min_w(0.0).max_w(260.0)
                .child(text(title).font(k.ty.small_medium).color(fg).truncate())
                .child(text(sub).font(k.ty.text_xsmall).color(fg.alpha(0.7))),
        )
}

fn round_button(k: &Kit, glyph: &'static rune::Icon, label: &str, active: bool) -> El {
    el().size(34.0, 34.0).radius(17.0).center().hover(k.c.hover).role("button").label(label.to_string()).focusable(true)
        .fill(if active { k.c.pressed } else { Color::TRANSPARENT })
        .child(icon(glyph, 22.0).color(k.c.text_muted))
}

/// A message request, as Signal asks it: share your name and photo with them? Until then they
/// don't learn you've read anything.
fn request_bar(s: &State, k: &Kit, t: &ThreadRow) -> El {
    let name = s.title_of(&t.key, &t.title);
    let ask = if t.is_group {
        trf!("要加入「{name}」吗？加入后，群成员可以看到你的名称和头像，在你接受前，他们不会知道你已经看过消息。", "Join “{name}”? Members will see your name and photo. Until you accept, they won't know you've seen their messages.")
    } else {
        trf!("允许{name}给你发消息，并与对方分享你的名称和头像吗？在你接受前，对方不会知道你已经看过消息。", "Let {name} message you and share your name and photo with them? Until you accept, they won't know you've seen their messages.")
    };
    let (k1, k2, k3) = (t.key.clone(), t.key.clone(), t.key.clone());
    col().px(20.0).py(14.0).gap(12.0).items_center()
        .child(text(ask).font(k.ty.small).color(k.c.text_muted).wrap_anywhere().align(rune::Align::Center).max_w(560.0))
        .child(row().gap(10.0)
            .child(rune_kit::Button::new(tr!("屏蔽", "Block")).variant(rune_kit::ButtonVariant::Neutral).on_press(move |s: &mut State| s.set_blocked(&k1, true)).build(k))
            .child(rune_kit::Button::new(tr!("删除", "Delete")).variant(rune_kit::ButtonVariant::Neutral).on_press(move |s: &mut State| s.delete_request(&k2)).build(k))
            .child(rune_kit::Button::new(tr!("接受", "Accept")).variant(rune_kit::ButtonVariant::Contrast).on_press(move |s: &mut State| s.accept_request(&k3)).build(k)))
}

/// Choosing messages: how many, then forward, delete here, or stop.
fn selection_bar(k: &Kit, n: usize) -> El {
    let button = |label: &str, glyph: &'static rune::Icon, on: bool| {
        row().gap(6.0).px(12.0).py(7.0).radius(10.0).center_y().hover(k.c.hover).role("button").label(label.to_string()).focusable(true)
            .child(icon(glyph, 18.0).color(if on { k.c.text_base } else { k.c.text_muted }))
            .child(text(label.to_string()).font(k.ty.small_medium).color(if on { k.c.text_base } else { k.c.text_muted }))
    };
    row().px(16.0).py(12.0).gap(8.0).center_y()
        .child(el().size(30.0, 30.0).radius(15.0).center().hover(k.c.hover).role("button").label(tr!("取消选择", "Cancel selection")).focusable(true)
            .on_press(|s: &mut State| s.selecting = None)
            .child(icon(&icons::CLOSE, 18.0).color(k.c.text_muted)))
        .child(text(trf!("已选择 {n} 条", "{n} selected")).font(k.ty.small_medium).color(k.c.text_base).grow(1.0))
        .child(button(tr!("转发", "Forward"), &icons::EXTERNAL, n > 0).on_press(|s: &mut State| s.forward_selected()))
        .child(button(tr!("删除", "Delete"), &icons::CLOSE, n > 0).on_press(|s: &mut State| s.delete_selected()))
}

/// A blocked chat takes no messages either way, as in Signal: why, and the way out.
fn blocked_bar(k: &Kit, t: &ThreadRow) -> El {
    let key = t.key.clone();
    let what = if t.is_group { tr!("你已屏蔽此群组，解除屏蔽后才能收发消息。", "You blocked this group. Unblock it to send and receive messages.") } else { tr!("你已屏蔽此联系人，解除屏蔽后才能互发消息。", "You blocked this person. Unblock them to message each other.") };
    col().px(16.0).py(14.0).gap(10.0).items_center()
        .child(text(what).font(k.ty.small).color(k.c.text_muted))
        .child(rune_kit::Button::new(tr!("解除屏蔽", "Unblock")).variant(rune_kit::ButtonVariant::Neutral).on_press(move |s: &mut State| s.set_blocked(&key, false)).build(k))
}

/// The side of a staged file's square.
const TILE: f32 = 84.0;

/// Pick files to go with the next send.
fn choose_files(tx: &mut Tx) {
    let options = rune::FileDialogOptions { title: tr!("选择要发送的文件", "Choose files to send").into(), ..Default::default() };
    tx.open_files(options, |s: &mut State, result, _tx| match result {
        Ok(Some(paths)) => s.stage(&paths),
        Ok(None) => {}
        Err(e) => s.notice = Some(trf!("打开文件失败：{e}", "Couldn't open files: {e}")),
    });
}

/// A staged file: its picture filling the square, or a file icon and its name; a ✕ in the
/// corner takes it off.
fn staged_tile(s: &State, k: &Kit, i: usize, p: &std::path::Path) -> El {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let face = match s.images.get(&format!("local:{}", p.display())).filter(|i| i.is_ready()) {
        Some(img) => el().size(TILE, TILE).radius(10.0).clip_rounded(10.0).pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
        None => col().size(TILE, TILE).radius(10.0).fill(k.c.bg_button_neutral).border(1.0, k.c.border_base).center().gap(6.0).px(8.0)
            .child(icon(&icons::NOTE, 24.0).color(k.c.text_muted))
            .child(text(name.clone()).font(k.ty.text_xsmall).color(k.c.text_base).truncate().max_w(TILE - 16.0)),
    };
    let remove = trf!("移除 {name}", "Remove {name}");
    el().size(TILE, TILE).label(name.clone()).help(name)
        .child(face)
        .child(
            el().pin(None, Some(6.0), Some(6.0), None).size(20.0, 20.0).radius(10.0).fill(Color::BLACK.alpha(0.6)).center()
                .role("button").label(remove.clone()).help(remove).focusable(true)
                .on_press(move |s: &mut State| {
                    if i < s.staged.len() {
                        s.staged.remove(i);
                    }
                })
                .child(icon(&icons::CLOSE, 12.0).color(Color::WHITE)),
        )
}

fn send_button(press: fn(&mut State)) -> El {
    el().size(34.0, 34.0).radius(17.0).fill(accent()).center().role("button").label(tr!("发送", "Send")).focusable(true)
        .on_press(press)
        .child(icon(&icons::SEND, 18.0).color(ink_on(accent())))
}

/// Recording a voice message: cancel, a blinking red dot with the time, the input level
/// scrolling in from the right, and send.
fn recording_bar(k: &Kit, r: &crate::VoiceRec) -> El {
    const SHOWN: usize = 72;
    let elapsed = r.rec.elapsed() as f32;
    let live = r.rec.state() == rune::RecorderState::Recording;
    let red = rune::oklch(0.63, 0.2, 25.0);
    let dot = el().size(10.0, 10.0).radius(5.0).fill(if live && elapsed.fract() > 0.6 { red.alpha(0.25) } else { red });
    let mut wave = row().gap(2.0).items_center().justify_end().h(28.0).grow(1.0).min_w(0.0).clip_fade(24.0, 0.0, 0.0, 0.0);
    let from = r.levels.len().saturating_sub(SHOWN);
    for _ in r.levels.len()..SHOWN {
        wave = wave.child(el().w(2.5).h(3.0).radius(1.25).fill(k.c.text_muted.alpha(0.35)));
    }
    for l in &r.levels[from..] {
        wave = wave.child(el().w(2.5).h(3.0 + l.clamp(0.0, 1.0) * 25.0).radius(1.25).fill(k.c.text_base.alpha(0.75)));
    }
    let pill = row().grow(1.0).min_w(0.0).h(36.0).px(14.0).gap(10.0).radius(18.0).fill(k.c.bg_button_neutral).center_y()
        .child(dot)
        .child(text(if live || elapsed > 0.0 { crate::voice::clock(elapsed.floor()) } else { tr!("正在打开麦克风…", "Opening the microphone…").to_string() }).font(k.ty.small).color(k.c.text_base))
        .child(wave);
    let cancel = el().size(34.0, 34.0).radius(17.0).center().hover(k.c.hover).role("button").label(tr!("取消录音", "Cancel recording")).focusable(true).help(tr!("取消", "Cancel"))
        .on_press(|s: &mut State| s.cancel_recording())
        .child(icon(&icons::CLOSE, 20.0).color(k.c.text_muted));
    // Stop: keep it as a draft to listen to before sending.
    let stop = el().size(34.0, 34.0).radius(17.0).center().hover(k.c.hover).role("button").label(tr!("停止并试听", "Stop and review")).focusable(true).help(tr!("停止并试听", "Stop and review"))
        .on_press(|s: &mut State| s.stop_to_draft())
        .child(el().size(12.0, 12.0).radius(2.5).fill(k.c.text_base));
    row().px(12.0).py(12.0).gap(8.0).center_y().child(cancel).child(pill).child(stop).child(send_button(|s: &mut State| s.finish_recording()))
}

fn composer(s: &State, k: &Kit) -> El {
    let field = TextArea::new(&s.composer)
        .placeholder(if s.prefs.cmd_enter_sends { tr!("消息（⌘回车发送）", "Message (⌘Return to send)") } else { tr!("消息", "Messages") })
        .plain()
        .spellcheck(s.prefs.spellcheck)
        .on_key(|s: &mut State, key: &rune::KeyEvent, _: &mut Tx| s.composer_key(key))
        .on_change(|s: &mut State, _: &mut Tx| s.composer_changed())
        .auto_grow(1, 8)
        .width(None)
        .on_edit(|s: &mut State| &mut s.composer)
        .on_submit(|s: &mut State, _: &mut Tx| s.send())
        // Pastes as in Signal: files wait to be sent, text from elsewhere comes as words only.
        // (On the builder: these reach the inner editor only from here, not from the built El.)
        .on_input_paste(|s: &mut State, content: &rune::ClipboardContent, _: &mut Tx| s.paste_into_composer(content))
        .on_input_copy(|s: &mut State, _cut, _: &mut Tx| {
            s.composer_copy = Some(s.composer.selected().to_owned());
            None
        })
        .build(k)
        .key("composer");
    let pill = row().grow(1.0).min_w(0.0).px(14.0).py(6.0).radius(18.0).fill(k.c.bg_button_neutral).center_y().child(field);
    let emoji = round_button(k, &icons::SMILE, tr!("表情", "Emoji"), s.emoji_open).key(super::picker::ANCHOR).on_press(|s: &mut State| s.toggle_picker());
    let attach = round_button(k, &icons::PLUS, tr!("发送附件", "Attach"), false).on_press_tx(|_: &mut State, tx: &mut Tx| choose_files(tx));
    // Editing changes words only: no attaching then, as in Signal.
    let mut bar = row().px(12.0).py(12.0).gap(8.0).center_y().child(emoji).child(pill).children(s.editing.is_none().then_some(attach));
    if !s.composer.text.trim().is_empty() || !s.staged.is_empty() {
        bar = bar.child(send_button(|s: &mut State| s.send()));
    } else if s.editing.is_none() {
        // An empty composer offers a voice message instead, as in Signal.
        bar = bar.child(round_button(k, &icons::MIC, tr!("录制语音消息", "Record a voice message"), false).help(tr!("语音消息", "Voice message")).on_press(|s: &mut State| s.start_recording()));
    }
    if let Some(r) = &s.recording {
        bar = recording_bar(k, r);
    } else if let Some(a) = &s.voice_draft {
        // The draft: listen, then send or throw away.
        let pill = row().grow(1.0).min_w(0.0).px(8.0).py(4.0).radius(18.0).fill(k.c.bg_button_neutral).child(voice_player(s, k, a, k.c.text_base, None).grow(1.0));
        let delete = el().size(34.0, 34.0).radius(17.0).center().hover(k.c.hover).role("button").label(tr!("删除语音", "Delete voice message")).focusable(true).help(tr!("删除", "Delete"))
            .on_press(|s: &mut State| s.discard_draft())
            .child(icon(&icons::CLOSE, 20.0).color(k.c.text_muted));
        bar = row().px(12.0).py(12.0).gap(8.0).center_y().child(delete).child(pill).child(send_button(|s: &mut State| s.send_draft()));
    }
    let mut out = col();
    if !s.staged.is_empty() {
        // Signal's staging row: a square per file (a picture fills it), each with its ✕, then
        // a + to add more.
        let mut tiles = row().gap(8.0).flex_wrap().grow(1.0).min_w(0.0);
        for (i, p) in s.staged.iter().enumerate() {
            tiles = tiles.child(staged_tile(s, k, i, p));
        }
        let add = tr!("添加更多文件", "Add more files");
        tiles = tiles.child(
            el().size(TILE, TILE).radius(10.0).center().border(1.0, k.c.border_strong).hover(k.c.hover).role("button").label(add).help(add).focusable(true)
                .on_press_tx(|_: &mut State, tx: &mut Tx| choose_files(tx))
                .child(icon(&icons::PLUS, 22.0).color(k.c.text_muted)),
        );
        // Signal's close button for the whole row: none of them goes.
        let clear = tr!("全部移除", "Remove all");
        let close_all = el().key("staged-clear").size(28.0, 28.0).radius(14.0).center().hover(k.c.hover).role("button").label(clear).help(clear).focusable(true)
            .on_press(|s: &mut State| s.staged.clear())
            .child(icon(&icons::CLOSE, 16.0).color(k.c.text_muted));
        out = out.child(row().mx(16.0).mt(10.0).gap(8.0).child(tiles).child(close_all));
    }
    if let Some(e) = &s.editing {
        out = out.child(
            row().mx(16.0).mt(8.0).px(10.0).py(6.0).gap(10.0).radius(10.0).fill(k.c.bg_base).center_y()
                .child(el().w(3.0).h(32.0).radius(1.5).fill(accent()))
                .child(col().grow(1.0).min_w(0.0)
                    .child(text(tr!("编辑消息", "Editing message")).font(k.ty.small_medium).color(k.c.text_base))
                    .child(text(e.body.clone()).font(k.ty.small).color(k.c.text_muted).truncate()))
                .child(el().size(24.0, 24.0).radius(12.0).center().hover(k.c.hover).role("button").label(tr!("取消编辑", "Cancel editing")).focusable(true)
                    .on_press(|s: &mut State| s.end_edit())
                    .child(text("✕").font(k.ty.small).color(k.c.text_muted))),
        );
    }
    if let Some(sg) = &s.suggest {
        // "@" members or ":" emoji: arrows choose, Return or Tab puts it in, as in Signal.
        let mut list = col().mx(16.0).mt(8.0).py(4.0).radius(12.0).fill(k.c.surface_raised).border(1.0, k.c.border_base);
        for (i, (label, value)) in sg.items.iter().enumerate() {
            let on = i == sg.sel;
            let mut line = row().mx(4.0).px(10.0).py(6.0).gap(10.0).radius(8.0).center_y()
                .fill(if on { k.c.pressed } else { Color::TRANSPARENT }).hover(k.c.hover)
                .role("option").label(label.clone()).focusable(false)
                .on_press(move |s: &mut State| s.accept_suggest(i));
            line = if sg.mention {
                let key = format!("c:{value}");
                line.child(avatar(k, &key, label, false, 26.0, s.avatars.get(&key))).child(text(label.clone()).font(k.ty.small_medium).color(k.c.text_base))
            } else {
                line.child(text(value.clone()).font(crate::ui::ts(20.0, 400.0))).child(text(label.clone()).font(k.ty.small).color(k.c.text_muted))
            };
            list = list.child(line);
        }
        out = out.child(list);
    }
    if let Some(r) = &s.replying {
        let what = if r.body.is_empty() { r.preview() } else { r.body.clone() };
        out = out.child(
            row().mx(16.0).mt(8.0).px(10.0).py(6.0).gap(10.0).radius(10.0).fill(k.c.bg_base).center_y()
                .child(el().w(3.0).h(32.0).radius(1.5).fill(accent()))
                .child(col().grow(1.0).min_w(0.0)
                    .child(text(trf!("回复 {}", "Replying to {}", r.sender)).font(k.ty.small_medium).color(k.c.text_base))
                    .child(text(what).font(k.ty.small).color(k.c.text_muted).truncate()))
                .child(el().size(24.0, 24.0).radius(12.0).center().hover(k.c.hover).role("button").label(tr!("取消回复", "Cancel reply")).focusable(true)
                    .on_press(|s: &mut State| s.replying = None)
                    .child(text("✕").font(k.ty.small).color(k.c.text_muted))),
        );
    }
    out.child(bar)
}


/// A message body with Signal's formatting: mentions, bold, italic, strikethrough, monospace and
/// spoilers (hidden until clicked); a deleted message's placeholder in italics.
fn body_text(s: &State, m: &Msg, fg: Color, z: f32) -> El {
    use rune::text::Span;
    use model::RangeKind as K;
    let font = crate::ui::ts(14.0 * z, 400.0).lh(20.0 * z);
    if m.is_deleted_placeholder() {
        return text(m.body.clone()).font(font.italic()).color(fg.alpha(0.7)).wrap_anywhere();
    }
    let body_fg = if m.deleted { fg.alpha(0.8) } else { fg };
    let mut t = text(m.body.clone()).font(font).color(body_fg).wrap_anywhere().selectable(true);
    let links = model::find_links(&m.body);
    if m.ranges.is_empty() && links.is_empty() {
        return t;
    }
    let revealed = s.revealed.contains(&m.id);
    let mut spans: Vec<Span> = m
        .ranges
        .iter()
        .filter(|r| r.end <= m.body.len() && m.body.is_char_boundary(r.start) && m.body.is_char_boundary(r.end))
        .map(|r| {
            let span = Span::new(r.start, r.end);
            match r.kind {
                K::Bold => span.bold(),
                K::Italic => Span { italic: true, ..span },
                K::Strike => Span { color: Some(fg.alpha(0.5)), ..span },
                // The mono face has no Chinese: Chinese code stays in the body face, boxed.
                K::Mono => Span { mono: m.body[r.start..r.end].is_ascii(), bg: Some(fg.alpha(0.12)), bg_pad: 2.0, ..span },
                K::Mention => Span { weight: Some(600.0), bg: Some(fg.alpha(0.14)), bg_pad: 2.0, ..span },
                K::Spoiler if revealed => Span { bg: Some(fg.alpha(0.1)), bg_pad: 1.0, ..span },
                K::Spoiler => Span { color: Some(Color::TRANSPARENT), bg: Some(fg.alpha(0.55)), bg_pad: 1.0, ..span },
            }
        })
        .collect();
    if m.ranges.iter().any(|r| r.kind == K::Spoiler) {
        let id = m.id.clone();
        t = t.on_press(move |s: &mut State| {
            if !s.revealed.remove(&id) {
                s.revealed.insert(id.clone());
            }
        });
    }
    // Web addresses: underlined, and opened in the browser when clicked, as in Signal. Not
    // while a spoiler hides them.
    let hidden = |r: &std::ops::Range<usize>| !revealed && m.ranges.iter().any(|x| x.kind == K::Spoiler && x.start < r.end && r.start < x.end);
    let mut linked = false;
    for (range, url) in links.into_iter().filter(|(r, _)| !hidden(r)) {
        spans.push(Span::new(range.start, range.end).underline(fg));
        t = t.link(rune::Link::new(range, url.clone()).href(url));
        linked = true;
    }
    if linked {
        t = t.on_link(|_: &mut State, url: &str, _: &mut Tx| crate::open_link(url));
    }
    spans.sort_by_key(|s| s.start);
    t.spans(spans)
}

//! The Agent chat: what AI agents on this Mac did in sr, and the messages they asked to send,
//! each waiting there for "发送" or "不发".

use rune::{Color, El, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::{TITLEBAR, accent, icons, ts};
use crate::agent::{Entry, SendState, What};
use crate::{SettingsPage, State, model};

/// The Agent chat's face: a robot on a plain disc.
pub fn face(k: &Kit, size: f32) -> El {
    el().size(size, size).radius(size / 2.0).fill(k.c.bg_button_neutral).center().child(icon(&icons::BOT, size * 0.52).color(k.c.text_base))
}

/// One entry's line in the list's preview.
pub fn preview(e: &Entry) -> String {
    let who = &e.client;
    match &e.what {
        What::Connected => trf!("{who} 连上了", "{who} connected"),
        What::Listed => trf!("{who} 看了聊天列表", "{who} looked at the chat list"),
        What::Read { title, count, .. } => trf!("{who} 读了 {title} 的 {count} 条消息", "{who} read {count} messages in {title}"),
        What::Searched { query, hits } => trf!("{who} 搜了「{query}」，找到 {hits} 条", "{who} searched for \"{query}\": {hits} found"),
        What::Tended { title, new, sent, secs, error, .. } => match error {
            Some(e) => trf!("托管 {title}：{who} 没跑成（{e}）", "Looking after {title}: {who} didn't run ({e})"),
            None if *sent > 0 => trf!("托管 {title}：{who} 看了 {new} 条新消息，回了 {sent} 条（{secs} 秒）", "Looking after {title}: {who} read {new} new, replied {sent} ({secs} s)"),
            None => trf!("托管 {title}：{who} 看了 {new} 条新消息，没回（{secs} 秒）", "Looking after {title}: {who} read {new} new, no reply ({secs} s)"),
        },
        What::Send { title, state, .. } => match state {
            SendState::Waiting => trf!("{who} 想给 {title} 发消息", "{who} wants to message {title}"),
            SendState::Sending { .. } => trf!("正在发给 {title}", "Sending to {title}"),
            SendState::Sent { .. } => trf!("{who} 给 {title} 发了消息", "{who} messaged {title}"),
            SendState::Declined => trf!("没发给 {title}：你拒绝了", "Not sent to {title}: you declined"),
            SendState::Editing => trf!("给 {title} 的消息放进了输入框", "The message to {title} went to its composer"),
            SendState::Failed(_) => trf!("给 {title} 的消息没发出去", "The message to {title} didn't go"),
            SendState::Dropped => trf!("给 {title} 的消息没处理（sr 退出了）", "The message to {title} wasn't answered (sr quit)"),
        },
    }
}

/// The Agent chat's row at the top of the list.
pub fn list_row(s: &State) -> El {
    let k = super::kit(s.dark.get());
    let selected = s.selected.as_deref() == Some(crate::agent::KEY);
    let last = s.agent.log.last();
    let waiting = s.agent.waiting();
    let name = row().gap(6.0).center_y()
        .child(text("Agent").font(ts(15.0, 650.0)).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
        .child(text(last.map(|e| model::list_time(e.at)).unwrap_or_default()).font(ts(12.0, 400.0)).color(k.c.text_muted));
    let line = if s.agent.connected.is_empty() && last.is_none() {
        tr!("让本机的 AI agent 读和发消息", "Let AI agents on this Mac read and send").to_string()
    } else {
        last.map(preview).unwrap_or_default()
    };
    let mut second = row().gap(6.0).center_y().child(text(line).font(ts(13.0, 400.0)).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0));
    if waiting > 0 {
        second = second.child(el().px(6.0).h(18.0).min_w(18.0).radius(9.0).fill(accent()).center()
            .child(text(waiting.to_string()).font(k.ty.text_xsmall_medium).color(super::theme::ink_on(accent()))));
    }
    let body = row().mx(8.0).px(10.0).py(10.0).gap(12.0).center_y().radius(12.0)
        .fill(if selected { k.c.pressed } else { Color::TRANSPARENT })
        .hover(k.c.hover)
        .role("button").label("Agent").focusable(true)
        .on_press(|s: &mut State| s.select(crate::agent::KEY))
        .child(face(&k, 50.0))
        .child(col().grow(1.0).min_w(0.0).gap(4.0).child(name).child(second));
    col().w_full().py(1.0).child(body)
}

/// The Agent chat in the conversation's place.
pub fn view(s: &State, k: &Kit) -> El {
    let names: Vec<&String> = s.agent.connected.keys().collect();
    let (status, live) = if !s.prefs.agent_on {
        (tr!("agent 访问已关闭", "Agent access is off").to_string(), false)
    } else if let Some(e) = &s.agent.error {
        (trf!("没能打开连接：{e}", "Couldn't open the connection: {e}"), false)
    } else if names.is_empty() {
        (tr!("没有 agent 连着 · 只在这台 Mac 上", "No agent connected · this Mac only").to_string(), false)
    } else {
        let list = names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join("、");
        (trf!("{list} 已连接 · 只在这台 Mac 上", "{list} connected · this Mac only"), true)
    };
    let titles = col().gap(1.0).min_w(0.0)
        .child(text("Agent").font(ts(14.0, 650.0)).color(k.c.text_base))
        .child(text(status).font(k.ty.text_xsmall).color(if live { rune::oklch(0.68, 0.14, 150.0) } else { k.c.text_muted }).truncate());
    let mut header = row().key("header").h(TITLEBAR).px(16.0).gap(10.0).center_y().window_drag();
    if !s.list_shown() {
        let label = tr!("聊天列表 (⌃⌘S)", "Chat list (⌃⌘S)");
        header = header.child(el().size(34.0, 34.0).radius(17.0).center().hover(k.c.hover).role("button").label(label).focusable(true)
            .on_press(|s: &mut State| s.toggle_list())
            .child(icon(if s.one_column() { &icons::BACK } else { &icons::SIDEBAR }, 22.0).color(k.c.text_muted)));
    }
    header = header.child(face(k, 32.0)).child(titles).child(el().grow(1.0))
        .child(Button::new(tr!("设置", "Settings")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.open_settings_page(SettingsPage::Ai)).build(k));

    let mut feed = col().w_full().gap(10.0).px(24.0).py(16.0).items_center();
    if s.agent.log.is_empty() {
        feed = feed.child(empty(s, k));
    }
    // Messages sent or asked for are cards; everything between two cards (runs that didn't
    // reply, reads, connections) is a row of small squares, its words on hover.
    let mut last_day = None;
    let mut run: Vec<&Entry> = Vec::new();
    for e in &s.agent.log {
        let day = model::day_label(e.at);
        if last_day.as_ref() != Some(&day) {
            if !run.is_empty() {
                feed = feed.child(squares(s, k, &std::mem::take(&mut run)));
            }
            feed = feed.child(text(day.clone()).font(k.ty.text_xsmall_medium).color(k.c.text_muted).py(6.0));
            last_day = Some(day);
        }
        if matches!(e.what, What::Send { .. }) {
            if !run.is_empty() {
                feed = feed.child(squares(s, k, &std::mem::take(&mut run)));
            }
            feed = feed.child(entry(s, k, e));
        } else {
            run.push(e);
        }
    }
    if !run.is_empty() {
        feed = feed.child(squares(s, k, &run));
    }
    let foot = text(tr!("绿：托管看了没回 · 蓝：回了 · 黄：agent 读或搜 · 红：没跑成。点方块或卡片上的「详情」看它看了什么、为什么。只记在这台 Mac 上；设置 → AI 里管。", "Green: looked, no reply · blue: replied · yellow: an agent read or searched · red: didn't run. Click a square, or a card's Details, for what it saw and why. Kept on this Mac only; Settings → AI."))
        .font(k.ty.text_xsmall).color(k.c.text_muted).wrap().px(24.0).pb(14.0).pt(6.0);
    col().grow(1.0).h_full().min_w(0.0).fill(k.c.page)
        .child(header)
        .child(col().key("agent-feed").grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: true }).child(feed))
        .child(row().w_full().justify_center().child(foot.max_w(560.0)))
}

/// Nothing yet: how to connect one.
fn empty(s: &State, k: &Kit) -> El {
    let mut c = col().w_full().max_w(520.0).gap(10.0).padding(18.0).radius(14.0).fill(k.c.bg_base)
        .child(text(tr!("还没有 agent 用过 sr", "No agent has used sr yet")).font(k.ty.ui_medium).color(k.c.text_base));
    if s.prefs.agent_on {
        c = c.child(text(tr!("在终端运行你用的 agent 那一行，它就能读你选中的聊天、帮你发消息：", "Run the line for your agent in a terminal, and it can read the chats you picked and send for you:")).font(k.ty.small).color(k.c.text_muted).wrap())
            .child(super::settings::connect_lines(s, k));
    } else {
        c = c.child(text(tr!("先在 设置 → AI 里打开「允许 AI agent 访问 sr」。", "First turn on \"Allow AI agents\" in Settings → AI.")).font(k.ty.small).color(k.c.text_muted).wrap())
            .child(Button::new(tr!("打开设置", "Open Settings")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.open_settings_page(SettingsPage::Ai)).build(k));
    }
    c
}

/// A square's colour: green a run that looked and didn't need to reply, blue one that replied,
/// yellow an agent reading or searching, red a run that didn't work, grey a connection.
fn square_color(k: &Kit, e: &Entry) -> Color {
    match &e.what {
        What::Tended { error: Some(_), .. } => k.c.danger.fg,
        What::Tended { sent, .. } if *sent > 0 => accent(),
        What::Tended { .. } => rune::oklch(0.72, 0.15, 150.0),
        What::Listed | What::Read { .. } | What::Searched { .. } => rune::oklch(0.82, 0.14, 85.0),
        _ => k.c.text_muted.alpha(0.6),
    }
}

/// What happened between two cards: a square each; a click on one shows what it was under the
/// row (its words on hover too), "全部展开" lists them all. The time span under them, and, only
/// if one didn't run, that.
fn squares(s: &State, k: &Kit, run: &[&Entry]) -> El {
    let first_id = run.first().map(|e| e.id).unwrap_or(0);
    let listed = s.agent_listed.contains(&first_id);
    let mut row_ = row().gap(3.0).wrap().justify_center().max_w(520.0);
    for e in run {
        let words = format!("{} · {}", model::list_time(e.at), preview(e));
        let color = square_color(k, e);
        let id = e.id;
        let mut sq = el().size(12.0, 12.0).radius(3.0).fill(color).hover(color.alpha(0.6)).role("button").label(words.clone()).help(words).focusable(true)
            .on_press(move |s: &mut State| s.agent_open = if s.agent_open == Some(id) { None } else { Some(id) });
        if s.agent_open == Some(id) {
            sq = sq.border(2.0, k.c.text_base);
        }
        row_ = row_.child(sq);
    }
    let (first, last) = (run.first().map(|e| e.at).unwrap_or(0), run.last().map(|e| e.at).unwrap_or(0));
    let span = if run.len() > 1 && model::list_time(first) != model::list_time(last) { format!("{} – {}", model::list_time(first), model::list_time(last)) } else { model::list_time(last) };
    let failed = run.iter().filter(|e| matches!(e.what, What::Tended { error: Some(_), .. })).count();
    let mut under = row().gap(8.0).center_y().child(text(span).font(k.ty.text_xsmall).color(k.c.text_muted.alpha(0.8)));
    if failed > 0 {
        under = under.child(text(trf!("{failed} 次没跑成", "{failed} didn't run")).font(k.ty.text_xsmall_medium).color(k.c.danger.fg));
    }
    if run.len() > 1 {
        let label = if listed { tr!("收起", "Fold") } else { tr!("全部展开", "List all") };
        under = under.child(el().px(6.0).py(1.0).radius(6.0).hover(k.c.hover).role("button").label(label).focusable(true)
            .on_press(move |s: &mut State| {
                if !s.agent_listed.remove(&first_id) {
                    s.agent_listed.insert(first_id);
                }
            })
            .child(text(label).font(k.ty.text_xsmall_medium).color(accent())));
    }
    let mut out = col().w_full().items_center().gap(6.0).py(4.0).child(row_).child(under);
    if listed {
        let mut lines = col().w_full().max_w(560.0).gap(2.0);
        for e in run {
            let id = e.id;
            let open = s.agent_open == Some(id);
            lines = lines.child(row().w_full().gap(8.0).px(8.0).py(4.0).radius(8.0).center_y().hover(k.c.hover).fill(if open { k.c.pressed } else { Color::TRANSPARENT })
                .role("button").label(preview(e)).focusable(true)
                .on_press(move |s: &mut State| s.agent_open = if s.agent_open == Some(id) { None } else { Some(id) })
                .child(el().size(8.0, 8.0).radius(2.0).fill(square_color(k, e)))
                .child(text(format!("{} · {}", model::list_time(e.at), preview(e))).font(k.ty.text_xsmall).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0)));
        }
        out = out.child(lines);
    }
    if let Some(e) = run.iter().find(|e| Some(e.id) == s.agent_open) {
        out = out.child(details(s, k, e));
    }
    out
}

/// What one entry was, in full: for a run, what it was given (the new messages, the person's
/// instructions, the model), how long it took, and what it said or why it failed.
fn details(s: &State, k: &Kit, e: &Entry) -> El {
    let label = |t: &str| text(t.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_muted);
    let body = |t: String| text(t).font(k.ty.small).color(k.c.text_base).wrap().selectable(true);
    let mut c = col().w_full().max_w(560.0).gap(8.0).padding(14.0).radius(12.0).fill(k.c.bg_base)
        .child(row().gap(8.0).center_y()
            .child(text(preview(e)).font(k.ty.small_medium).color(k.c.text_base).wrap().grow(1.0).min_w(0.0))
            .child(text(model::list_time(e.at)).font(k.ty.text_xsmall).color(k.c.text_muted)));
    match &e.what {
        What::Tended { seen, note, model: m, secs, said, error, running, .. } => {
            let how = if *running { tr!("正在运行…", "Running…").to_string() } else { trf!("用时 {secs} 秒", "took {secs} s") };
            c = c.child(text(format!("{} · {} · {how}", e.client, if m.is_empty() { "—" } else { m.as_str() })).font(k.ty.text_xsmall).color(k.c.text_muted));
            c = c.child(label(&trf!("它看到的新消息（{}）", "New messages it saw ({})", seen.len())));
            let mut list = col().w_full().gap(3.0).px(10.0).py(8.0).radius(8.0).fill(k.c.page);
            if seen.is_empty() {
                list = list.child(text(tr!("（这次没记下）", "(not recorded for this one)")).font(k.ty.text_xsmall).color(k.c.text_muted));
            }
            for line in seen {
                list = list.child(text(line.clone()).font(k.ty.text_xsmall).color(k.c.text_base).wrap().selectable(true));
            }
            c = c.child(list).child(label(tr!("你的说明", "Your instructions"))).child(body(if note.trim().is_empty() { tr!("（没写：只在明显需要你回时才回）", "(none: reply only where a reply is clearly expected)").into() } else { note.clone() }));
            if !said.is_empty() {
                c = c.child(label(tr!("它说", "It said"))).child(body(said.clone()));
            }
            if let Some(err) = error {
                c = c.child(label(tr!("没跑成", "Didn't run"))).child(text(err.clone()).font(k.ty.small).color(k.c.danger.fg).wrap_anywhere().selectable(true));
            }
        }
        What::Send { tended: true, .. } => {
            c = c.child(body(tr!("这是托管运行发出的回复。那次运行在更新之前，sr 当时没记下它看到了哪些消息；点下面「在聊天里看上下文」，能看到它前面的原消息。", "A reply from a looked-after chat's run. That run was before the update, when sr didn't keep what it saw; \"See it in the chat\" below shows the messages before it.").to_string()));
        }
        What::Send { run: None, .. } => {
            c = c.child(body(trf!("{} 在它自己的会话里发起（通过 MCP）。sr 只知道它在这之前读过、搜过什么：", "{} asked for this in its own session (over MCP). sr knows only what it read and searched before:", e.client)));
            let before: Vec<&Entry> = s.agent.log.iter().filter(|x| x.client == e.client && x.at <= e.at && e.at - x.at < 30 * 60_000 && matches!(x.what, What::Read { .. } | What::Searched { .. } | What::Listed)).collect();
            if before.is_empty() {
                c = c.child(text(tr!("（之前 30 分钟里没有）", "(nothing in the 30 minutes before)")).font(k.ty.text_xsmall).color(k.c.text_muted));
            }
            for x in before {
                c = c.child(text(format!("{} · {}", model::list_time(x.at), preview(x))).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
            }
        }
        _ => {}
    }
    c
}

fn entry(s: &State, k: &Kit, e: &Entry) -> El {
    let time = model::list_time(e.at);
    let What::Send { chat, title, text: words, state, tended, run } = &e.what else {
        let failed = matches!(&e.what, What::Tended { error: Some(_), .. });
        let mut line = text(format!("{time} · {}", preview(e))).font(k.ty.text_xsmall).color(if failed { k.c.danger.fg } else { k.c.text_muted }).wrap().max_w(560.0);
        // What the agent said it did, under its line.
        if let What::Tended { said, error: None, .. } = &e.what
            && !said.is_empty()
        {
            line = col().items_center().gap(2.0).max_w(560.0).child(line).child(text(said.clone()).font(k.ty.text_xsmall).color(k.c.text_muted.alpha(0.8)).wrap());
        }
        return line;
    };
    let who = &e.client;
    let head = match state {
        SendState::Waiting if *tended => trf!("托管：{who} 想回 {title}", "Looking after {title}: {who} wants to reply"),
        SendState::Waiting => trf!("{who} 想给 {title} 发", "{who} wants to send to {title}"),
        SendState::Dropped => trf!("{who} 想给 {title} 发（sr 退出前没处理）", "{who} wanted to send to {title} (not answered before sr quit)"),
        _ if *tended => trf!("托管：{who} 给 {title} 的回复", "Looking after {title}: {who}'s reply"),
        _ => trf!("{who} 给 {title} 的消息", "{who}'s message to {title}"),
    };
    let note = match state {
        SendState::Waiting | SendState::Dropped => None,
        SendState::Sending { .. } => Some(tr!("正在发送…", "Sending…").to_string()),
        SendState::Sent { auto: true, .. } => Some(tr!("已发送（不用确认）", "Sent (without asking)").to_string()),
        SendState::Sent { auto: false, .. } => Some(tr!("已发送 · 你点了发送", "Sent · you confirmed it").to_string()),
        SendState::Declined => Some(tr!("没发 · 你拒绝了", "Not sent · you declined").to_string()),
        SendState::Editing => Some(tr!("放进了输入框，由你改了再发", "Put in the composer for you to change and send").to_string()),
        SendState::Failed(err) => Some(trf!("没发出去：{err}", "Didn't go: {err}")),
    };
    let open = matches!(state, SendState::Waiting | SendState::Dropped);
    let mut card = col().w_full().max_w(520.0).gap(10.0).padding(14.0).radius(14.0).fill(k.c.bg_base);
    if open {
        card = card.border(1.0, accent());
    }
    // "详情": what it answers (the run it came from), or, from an agent's own session, what
    // it had read before.
    let id = e.id;
    let showing = s.agent_open == Some(id);
    let more = tr!("详情", "Details");
    card = card
        .child(row().gap(8.0).center_y()
            .child(text(head).font(k.ty.small_medium).color(k.c.text_base).grow(1.0).min_w(0.0).wrap())
            .child(text(time).font(k.ty.text_xsmall).color(k.c.text_muted))
            .child(el().px(8.0).py(3.0).radius(8.0).fill(if showing { k.c.pressed } else { Color::TRANSPARENT }).hover(k.c.hover).role("button").label(more).focusable(true)
                .on_press(move |s: &mut State| s.agent_open = if s.agent_open == Some(id) { None } else { Some(id) })
                .child(text(if showing { tr!("收起", "Hide") } else { more }).font(k.ty.text_xsmall_medium).color(accent()))))
        .child(col().w_full().px(12.0).py(9.0).radius(10.0).fill(k.c.page)
            .child(text(words.clone()).font(k.ty.ui).color(k.c.text_base).wrap().selectable(true)));
    if showing {
        // Its run: linked, or (a reply from before runs were linked) the same agent's run on
        // the same chat that ended soonest after it.
        let found = run.and_then(|r| s.agent.get(r)).or_else(|| {
            tended.then(|| s.agent.log.iter().filter(|x| x.client == e.client && x.at >= e.at && x.at - e.at < 10 * 60_000 && matches!(&x.what, What::Tended { chat: c, .. } if c == chat)).min_by_key(|x| x.at)).flatten()
        });
        card = card.child(details(s, k, found.unwrap_or(e)));
        // The reply where it was sent, with what came before it.
        if let SendState::Sent { ts: sent_at, .. } = state {
            let hit = crate::model::SearchHit { thread: chat.clone(), id: format!("{sent_at}-{}", s.account.aci), ts: *sent_at, sender: String::new(), sender_aci: s.account.aci.clone(), mine: true, body: words.clone() };
            let label = tr!("在聊天里看上下文", "See it in the chat");
            card = card.child(row().child(el().px(10.0).py(5.0).radius(10.0).fill(k.c.text_base.alpha(0.08)).hover(k.c.text_base.alpha(0.14)).role("button").label(label).focusable(true)
                .on_press(move |s: &mut State| s.open_hit(&hit))
                .child(text(label).font(ts(12.0, 650.0)).color(k.c.text_base))));
        }
    }
    if open {
        let id = e.id;
        card = card.child(row().gap(8.0).justify_end()
            .child(Button::new(tr!("不发", "Don't send")).variant(ButtonVariant::Neutral).on_press(move |s: &mut State| s.agent_answer(id, Some(false))).build(k))
            .child(Button::new(tr!("改一下再发", "Edit first")).variant(ButtonVariant::Neutral).on_press(move |s: &mut State| s.agent_answer(id, None)).build(k))
            .child(Button::new(tr!("发送", "Send")).variant(ButtonVariant::Contrast).on_press(move |s: &mut State| s.agent_answer(id, Some(true))).build(k)));
    } else if let Some(note) = note {
        let chat = chat.clone();
        let failed = matches!(state, SendState::Failed(_));
        let mut line = row().gap(10.0).center_y().child(text(note).font(k.ty.text_xsmall).color(if failed { k.c.danger.fg } else { k.c.text_muted }).wrap().grow(1.0).min_w(0.0));
        if s.threads.iter().any(|t| t.key == chat) {
            let label = tr!("打开聊天", "Open chat");
            line = line.child(el().px(10.0).py(5.0).radius(10.0).fill(k.c.text_base.alpha(0.08)).hover(k.c.text_base.alpha(0.14))
                .role("button").label(label).focusable(true)
                .on_press(move |s: &mut State| s.select(&chat))
                .child(text(label).font(ts(12.0, 650.0)).color(k.c.text_base)));
        }
        card = card.child(line);
    }
    card
}

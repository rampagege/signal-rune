//! Looking after a chat ("托管"): the panel beside the chat (its menu → 托管…), and the list of
//! chats being looked after in Settings → AI.

use rune::{El, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, Switch, TextArea};

use super::{TITLEBAR, avatar::avatar, icons, ts};
use crate::agent::What;
use crate::tend::{Engine, GAPS, Tier, Trigger};
use crate::{SettingsPage, State, model};

pub const WIDTH: f32 = 340.0;

/// The last run on a chat, in words.
pub fn last_run(s: &State, key: &str) -> Option<String> {
    s.agent.log.iter().rev().find_map(|e| match &e.what {
        What::Tended { chat, new, sent, error, .. } if chat == key => Some(match error {
            Some(_) => trf!("上一次 {} · 没跑成", "Last {} · didn't run", model::list_time(e.at)),
            None if *sent > 0 => trf!("上一次 {} · 看了 {new} 条，回了 {sent} 条", "Last {} · read {new}, replied {sent}", model::list_time(e.at)),
            None => trf!("上一次 {} · 看了 {new} 条，没回", "Last {} · read {new}, no reply", model::list_time(e.at)),
        }),
        _ => None,
    })
}

/// Under the chat's name while an agent looks after it.
pub fn header_line(s: &State, k: &Kit, key: &str) -> Option<El> {
    let t = s.tend_of(key).filter(|_| s.prefs.agent_on)?;
    let green = rune::oklch(0.72, 0.14, 150.0);
    let words = if s.tender.running(key) { trf!("{} 正在看…", "{} is looking…", t.engine.name()) } else { trf!("{} 托管中", "Looked after by {}", t.engine.name()) };
    Some(row().gap(4.0).center_y().child(icon(&icons::BOT, 12.0).color(green)).child(text(words).font(k.ty.text_xsmall).color(green).truncate()))
}

/// The panel beside the chat.
pub fn panel(s: &State, k: &Kit, key: &str) -> El {
    let t = s.prefs.tended.get(key).cloned().unwrap_or_default();
    let on = t.on;
    let head = row().h(TITLEBAR).px(16.0).gap(10.0).center_y().window_drag()
        .child(text(tr!("托管这个聊天", "Look after this chat")).font(ts(16.0, 700.0)).color(k.c.text_base).grow(1.0))
        .child({
            let key = key.to_string();
            Switch::new(on).on_toggle(move |s: &mut State| s.set_tend(&key, |t| t.on = !t.on)).build(k)
        })
        .child(el().size(28.0, 28.0).radius(14.0).center().hover(k.c.hover).role("button").label(tr!("关闭", "Close")).focusable(true)
            .on_press(|s: &mut State| s.tend_open = false)
            .child(icon(&icons::CLOSE, 14.0).color(k.c.text_muted)));
    let mut body = col().w_full().px(18.0).pb(16.0).gap(16.0)
        .child(text(tr!("有新消息时，sr 在后台叫 agent 来看，照你的说明处理。它只能读、只能回这个聊天，不能执行命令。", "When new messages come, sr has an agent look at them in the background and do as you say here. It can read and reply in this chat only, and runs no commands.")).font(k.ty.small).color(k.c.text_muted).wrap());
    if !s.prefs.agent_on {
        body = body.child(col().w_full().gap(8.0).padding(12.0).radius(10.0).fill(k.c.bg_button_neutral)
            .child(text(tr!("agent 访问关着，托管不会运行。", "Agent access is off, so nothing runs.")).font(k.ty.small_medium).color(k.c.text_base).wrap())
            .child(Button::new(tr!("打开 设置 → AI", "Open Settings → AI")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.open_settings_page(SettingsPage::Ai)).build(k)));
    }
    let names: Vec<&str> = Engine::ALL.iter().map(|e| e.name()).collect();
    let current = Engine::ALL.iter().position(|e| *e == t.engine);
    let who = {
        let key = key.to_string();
        col().gap(6.0)
            .child(text(tr!("谁来处理", "Who looks")).font(k.ty.small).color(k.c.text_muted))
            .child(row().child(SegmentedControl::new(&names, current).fit()
                .on_pick(move |s: &mut State, i, _: &mut Tx| { let e = Engine::ALL[i]; s.set_tend(&key, |t| t.engine = e); s.check_agy() })
                .build(k)))
            .child(text(trf!("用你在这台 Mac 上登录的 {}，每次运行用它的额度。", "Uses {} as you're logged in on this Mac; each run counts against it.", t.engine.name())).font(k.ty.text_xsmall).color(k.c.text_muted).wrap())
    };
    let model = {
        let key = key.to_string();
        let tiers = [tr!("实惠", "Affordable"), tr!("均衡", "Balanced"), tr!("跟 agent 设置", "Agent's own")];
        let current = Tier::ALL.iter().position(|x| *x == t.tier);
        let using = match t.engine.model(t.tier) {
            Some((m, Some(effort))) => trf!("用 {m}（推理 {effort}）。", "Uses {m} (reasoning {effort})."),
            Some((m, None)) => trf!("用 {m}。", "Uses {m}."),
            None => trf!("用你在 {} 里设的模型。", "Uses the model set in {}.", t.engine.name()),
        };
        let hint = if t.tier == Tier::Affordable { tr!("看聊天、回一句话，用便宜快的就够了。", "Reading a chat and writing a line rarely needs more.") } else { "" };
        col().gap(6.0)
            .child(text(tr!("模型", "Model")).font(k.ty.small).color(k.c.text_muted))
            .child(row().child(SegmentedControl::new(&tiers, current).fit()
                .on_pick(move |s: &mut State, i, _: &mut Tx| { let tier = Tier::ALL[i]; s.set_tend(&key, |t| t.tier = tier) })
                .build(k)))
            .child(text(format!("{using}{hint}")).font(k.ty.text_xsmall).color(k.c.text_muted).wrap())
    };
    // When it's called: in a group, only messages to me by default; and how often at most.
    let group = s.threads.iter().find(|x| x.key == key).is_some_and(|x| x.is_group);
    let mut when = col().gap(6.0).child(text(tr!("什么时候叫它", "When it's called")).font(k.ty.small).color(k.c.text_muted));
    if group {
        let key = key.to_string();
        let current = Some(usize::from(t.trigger == Trigger::Every));
        when = when.child(row().child(SegmentedControl::new(&[tr!("@我或回复我时", "@me or replies to me"), tr!("每条新消息", "Every new message")], current).fit()
            .on_pick(move |s: &mut State, i, _: &mut Tx| { let trigger = if i == 1 { Trigger::Every } else { Trigger::Mentioned }; s.set_tend(&key, |t| t.trigger = trigger) })
            .build(k)));
    }
    let gaps = [tr!("随时", "Any time"), tr!("10 分钟", "10 min"), tr!("1 小时", "1 hour")];
    let current = GAPS.iter().position(|g| *g == t.gap_min);
    {
        let key = key.to_string();
        when = when.child(row().gap(10.0).center_y()
            .child(text(tr!("最多每隔", "At most every")).font(k.ty.small).color(k.c.text_muted))
            .child(SegmentedControl::new(&gaps, current).fit()
            .on_pick(move |s: &mut State, i, _: &mut Tx| { let gap = GAPS[i]; s.set_tend(&key, |t| t.gap_min = gap) })
            .build(k))
            .child(text(tr!("看一次", "")).font(k.ty.small).color(k.c.text_muted)));
    }
    let hint = if group && t.trigger == Trigger::Mentioned {
        tr!("别的消息先攒着，等有人 @你 或回复你时一起交给它，不额外花钱。", "Other messages wait, and go along when someone @mentions you or replies to you; they cost nothing meanwhile.")
    } else {
        tr!("一阵消息算一次：安静 20 秒后才叫它。", "A burst counts once: it's called after 20 s of quiet.")
    };
    when = when.child(text(hint).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
    let note = col().gap(6.0)
        .child(text(tr!("说明", "Instructions")).font(k.ty.small).color(k.c.text_muted))
        .child(TextArea::new(&s.tend_note)
            .placeholder(tr!("比如：替我回答周六徒步的安排（时间、地点、带什么）。拿不准的别回，提醒我。", "For example: answer questions about Saturday's hike (time, place, what to bring). If unsure, don't reply; tell me."))
            .width(None)
            .auto_grow(4, 10)
            .on_edit(|s: &mut State| &mut s.tend_note)
            .on_change(|s: &mut State, _: &mut Tx| s.save_tend_note())
            .build(k)
            .key("tend-note"));
    let alone = t.engine.may_send_alone();
    let hint = if !alone {
        trf!("{} 在托管时还能读这台 Mac 上的文件，所以它的回复总是先放进 Agent 对话等你确认。", "{} can still read files on this Mac while it looks, so its replies always wait for you in the Agent chat.", t.engine.name())
    } else if t.auto_send {
        tr!("开着：回复直接以你的名义发出。", "On: replies go out as you, at once.").to_string()
    } else {
        tr!("关着：回复先放进 Agent 对话，等你点发送。", "Off: replies wait in the Agent chat for you to press Send.").to_string()
    };
    let send = row().w_full().gap(12.0).center_y()
        .child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(tr!("回复直接发", "Send replies without asking")).font(k.ty.ui_medium).color(k.c.text_base))
            .child(text(hint).font(k.ty.text_xsmall).color(if alone && t.auto_send { k.c.danger.fg } else { k.c.text_muted }).wrap()))
        .child({
            let key = key.to_string();
            Switch::new(alone && t.auto_send).disabled(!alone).on_toggle(move |s: &mut State| s.set_tend(&key, |t| t.auto_send = !t.auto_send)).build(k)
        });
    // Antigravity takes no MCP server for one run: it needs sr added to it, once.
    if t.engine == Engine::Antigravity {
        let line = match &s.agy_sr {
            Some(Ok(true)) => text(tr!("Antigravity 已接上 sr。", "Antigravity has sr.")).font(k.ty.text_xsmall).color(k.c.text_muted),
            Some(Ok(false)) => col().gap(6.0)
                .child(text(tr!("Antigravity 还没接上 sr：它只能用加给它的 MCP，托管前要加一次。", "Antigravity doesn't have sr yet: it only uses MCP servers added to it, so add sr once.")).font(k.ty.text_xsmall).color(k.c.danger.fg).wrap())
                .child(row().child(Button::new(tr!("接上 sr", "Add sr")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.connect_agy()).build(k))),
            Some(Err(e)) => text(trf!("没能检查 Antigravity：{e}", "Couldn't check Antigravity: {e}")).font(k.ty.text_xsmall).color(k.c.danger.fg).wrap_anywhere(),
            None => el(),
        };
        body = body.child(line);
    }
    body = body.child(who).child(model).child(when).child(note).child(send);
    let last = last_run(s, key).unwrap_or_else(|| if on { tr!("还没跑过：等下一条新消息。", "Hasn't run yet: waits for the next new message.").into() } else { String::new() });
    col().key("tend-panel").w(WIDTH).h_full().fill(k.c.bg_base)
        .child(head)
        .child(col().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(body))
        .child(text(last).font(k.ty.text_xsmall).color(k.c.text_muted).wrap().px(18.0).pb(14.0))
}

/// Settings → AI: the chats being looked after; a click opens one with its panel.
pub fn settings_card(s: &State, k: &Kit, card: El) -> El {
    let mut card = card.child(col().gap(2.0)
        .child(text(tr!("托管的聊天", "Chats looked after")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(trf!("有新消息时 sr 叫 agent 来处理。在聊天右上 ⋯ →「托管…」里打开和设置。全部加起来每小时最多 {} 次。", "When new messages come, sr has an agent handle them. Turn it on and set it up in the chat's ⋯ → Look after…; at most {} runs an hour in all.", crate::tend::PER_HOUR)).font(k.ty.text_xsmall).color(k.c.text_muted).wrap()));
    let mut any = false;
    for t in s.threads.iter().filter(|t| s.tend_of(&t.key).is_some()) {
        any = true;
        let title = s.title_of(&t.key, &t.title);
        let engine = s.tend_of(&t.key).map(|x| x.engine.name()).unwrap_or_default();
        let key = t.key.clone();
        card = card.child(row().w_full().gap(10.0).center_y().px(8.0).py(6.0).radius(10.0).hover(k.c.hover).role("button").label(title.clone()).focusable(true)
            .on_press(move |s: &mut State| s.open_tend(&key))
            .child(avatar(k, &t.key, &title, t.is_self, 30.0, s.avatars.get(&t.key)))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(text(title).font(k.ty.ui_medium).color(k.c.text_base).truncate())
                .child(text(format!("{engine} · {}", last_run(s, &t.key).unwrap_or_else(|| tr!("还没跑过", "Hasn't run yet").into()))).font(k.ty.text_xsmall).color(k.c.text_muted).truncate()))
            .child(icon(&icons::CHEVRON_RIGHT, 14.0).color(k.c.text_muted)));
    }
    if !any {
        card = card.child(text(tr!("还没有托管的聊天。", "No chat is looked after yet.")).font(k.ty.small).color(k.c.text_muted).py(4.0));
    }
    card
}

//! The call on screen: a bar over the chats with who it is with, where the call is, and the
//! buttons that apply. Plain for now; the look comes once calls work.

use rune::{El, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::avatar::avatar;
use crate::State;
use crate::call::{Phase, ended_text};

pub fn bar(s: &State, k: &Kit) -> Option<El> {
    let c = s.calls.call.as_ref()?;
    let key = format!("c:{}", c.peer);
    let known = s.threads.iter().find(|t| t.key == key).map(|t| t.title.clone());
    let name = s.title_of(&key, known.as_deref().unwrap_or(tr!("未知联系人", "Unknown contact")));
    let status = match c.phase {
        Phase::Starting if c.incoming => tr!("来电…", "Incoming call…").to_string(),
        Phase::Starting => tr!("正在呼叫…", "Calling…").to_string(),
        Phase::Ringing if c.incoming => tr!("语音来电", "Incoming voice call").to_string(),
        Phase::Ringing => tr!("对方响铃中…", "Ringing…").to_string(),
        Phase::Connecting => tr!("正在连接…", "Connecting…").to_string(),
        Phase::Connected { since } => {
            let clock = crate::voice::clock(since.elapsed().as_secs_f32());
            match (c.muted, c.relayed) {
                (true, _) => trf!("{clock} · 已静音", "{clock} · Muted"),
                (false, Some(true)) => trf!("{clock} · 经中继", "{clock} · Relayed"),
                _ => clock,
            }
        }
        Phase::Ended { .. } => ended_text(c),
    };
    let who_key = key.clone();
    let who = row().gap(10.0).center_y().min_w(0.0).grow(1.0).role("button").label(name.clone()).focusable(true)
        .on_press(move |s: &mut State| {
            s.settings_open = false;
            s.select(&who_key);
        })
        .child(avatar(k, &key, &name, false, 32.0, s.avatars.get(&key)))
        .child(col().gap(1.0).min_w(0.0)
            .child(text(name).font(super::ts(14.0, 650.0)).color(k.c.text_base).truncate())
            .child(text(status).font(k.ty.text_xsmall).color(k.c.text_muted).truncate()));
    let button = |label: &str, variant: ButtonVariant| Button::new(label.to_string()).variant(variant);
    let mut buttons = row().gap(8.0).center_y();
    match c.phase {
        Phase::Ringing if c.incoming => {
            buttons = buttons
                .child(button(tr!("拒接", "Decline"), ButtonVariant::Danger).on_press(|s: &mut State| s.call_hangup()).build(k))
                .child(button(tr!("接听", "Answer"), ButtonVariant::Contrast).on_press(|s: &mut State| s.call_accept()).build(k));
        }
        Phase::Ended { .. } => {}
        _ => {
            if matches!(c.phase, Phase::Connecting | Phase::Connected { .. }) {
                let label = if c.muted { tr!("取消静音", "Unmute") } else { tr!("静音", "Mute") };
                buttons = buttons.child(button(label, ButtonVariant::Neutral).on_press(|s: &mut State| s.call_mute()).build(k));
            }
            let label = if c.incoming && c.phase == Phase::Starting { tr!("拒接", "Decline") } else { tr!("挂断", "Hang up") };
            buttons = buttons.child(button(label, ButtonVariant::Danger).on_press(|s: &mut State| s.call_hangup()).build(k));
        }
    }
    Some(col().key("call-bar").w_full()
        .child(row().h(56.0).px(16.0).gap(12.0).center_y().fill(k.c.surface_raised).child(who).child(buttons))
        .child(el().h(1.0).w_full().fill(k.c.border_base)))
}

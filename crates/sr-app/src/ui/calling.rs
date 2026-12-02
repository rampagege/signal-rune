//! The call on screen, as Signal Desktop draws it: a card at the top of the window for a call
//! coming in; the call screen in the chat's place (the person large on their colour, or their
//! video, with ours in a corner; the controls in a bar below); and, made small, a pill over the
//! chat so it can be used meanwhile. Dark whatever the theme, as Signal's are.

use rune::{Color, El, Icon, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Placement, popover};

use super::avatar::{avatar, tint};
use super::{TITLEBAR, icons, ts};
use crate::State;
use crate::call::{Call, Devices, Media, Phase, ended_text};

fn hex(s: &str) -> Color {
    rune::color::hex(s).unwrap_or(Color::BLACK)
}

/// The call's own colours (Signal's call screen is dark in either theme).
struct Ink {
    page: Color,
    surface: Color,
    button: Color,
    button_hover: Color,
    text: Color,
    muted: Color,
    red: Color,
    red_hover: Color,
    green: Color,
    green_hover: Color,
    live: Color,
    warn: Color,
}

fn ink() -> Ink {
    Ink {
        page: hex("#141518"),
        surface: hex("#2a2b2f"),
        button: hex("#44464c"),
        button_hover: hex("#53565d"),
        text: hex("#eff0f2"),
        muted: hex("#b8bbc0"),
        red: hex("#e5484d"),
        red_hover: hex("#cf3d42"),
        green: hex("#2e9e48"),
        green_hover: hex("#278a3e"),
        live: hex("#8fd6a0"),
        warn: hex("#ffb4a8"),
    }
}

/// A call that has the call screen (or the pill): ours, or theirs once answered. One coming in
/// has the card until then, and goes without a screen when it isn't answered.
pub fn on_screen(c: &Call) -> bool {
    !c.incoming || c.answered
}

/// Who the call is with: their chat's key and name.
fn who(s: &State, c: &Call) -> (String, String) {
    let key = format!("c:{}", c.peer);
    let known = s.threads.iter().find(|t| t.key == key).map(|t| t.title.clone());
    let name = s.title_of(&key, known.as_deref().unwrap_or(tr!("未知联系人", "Unknown contact")));
    (key, name)
}

/// A call with video: placed or offered as one, or a camera on since.
fn with_video(c: &Call) -> bool {
    c.media == Media::Video || c.camera || c.remote_video
}

/// "语音来电" or "视频来电".
fn incoming_label(c: &Call) -> &'static str {
    if c.media == Media::Video { tr!("视频来电", "Incoming video call") } else { tr!("语音来电", "Incoming voice call") }
}

/// Where the call is, in Signal's words; the clock once connected.
fn status(c: &Call) -> String {
    match c.phase {
        Phase::Starting | Phase::Connecting => tr!("正在连接…", "Connecting…").to_string(),
        Phase::Ringing if c.incoming => incoming_label(c).to_string(),
        Phase::Ringing => tr!("响铃中…", "Ringing…").to_string(),
        Phase::Connected { since } => crate::voice::clock(since.elapsed().as_secs_f32()),
        Phase::Ended { .. } => ended_text(c),
    }
}

fn ended(c: &Call) -> bool {
    matches!(c.phase, Phase::Ended { .. })
}

/// A round button of the call's.
fn round(size: f32, fill: Color, hover: Color, glyph: &'static Icon, glyph_color: Color, label: &str) -> El {
    el().size(size, size).radius(size / 2.0).center().fill(fill).hover(hover)
        .role("button").label(label.to_string()).help(label.to_string()).focusable(true)
        .child(icon(glyph, (size * 0.46).round()).color(glyph_color))
}

/// The microphone: on, or crossed out on white when muted (as Signal draws it).
fn mic_button(c: &Call, size: f32) -> El {
    let i = ink();
    let (label, glyph, fill, hover, color) = if c.muted {
        (tr!("取消静音", "Unmute"), &icons::MIC_OFF, i.text, Color::WHITE, i.page)
    } else {
        (tr!("静音", "Mute"), &icons::MIC, i.button, i.button_hover, i.text)
    };
    round(size, fill, hover, glyph, color, label).key("call-mic").on_press(|s: &mut State| s.call_mute())
}

/// Our camera: on, or crossed out on white when off (as the microphone is).
fn camera_button(c: &Call, size: f32) -> El {
    let i = ink();
    let (label, glyph, fill, hover, color) = if c.camera {
        (tr!("关闭摄像头", "Turn off camera"), &icons::VIDEO, i.button, i.button_hover, i.text)
    } else {
        (tr!("开启摄像头", "Turn on camera"), &icons::VIDEO_OFF, i.text, Color::WHITE, i.page)
    };
    round(size, fill, hover, glyph, color, label).key("call-camera").on_press(|s: &mut State| s.call_camera())
}

/// A call coming in: a card at the top of the window, whatever is open, with decline and answer.
pub fn incoming(s: &State, k: &Kit) -> Option<El> {
    let c = s.calls.call.as_ref().filter(|c| c.incoming && c.phase == Phase::Ringing)?;
    let i = ink();
    let (key, name) = who(s, c);
    let (ww, _) = s.window_size.get();
    let w = (ww - 24.0).clamp(280.0, 520.0);
    let open_key = key.clone();
    let person = row().grow(1.0).min_w(0.0).gap(12.0).center_y().role("button").label(name.clone()).focusable(true)
        .on_press(move |s: &mut State| {
            s.settings_open = false;
            s.select(&open_key);
        })
        .child(avatar(k, &key, &name, false, 48.0, s.avatars.get(&key)))
        .child(col().min_w(0.0).gap(3.0)
            .child(text(name.clone()).font(ts(16.0, 700.0)).color(i.text).truncate())
            .child(text(incoming_label(c)).font(ts(13.0, 400.0)).color(i.muted).truncate()));
    let video = c.media == Media::Video;
    let label = if video { trf!("{name}的视频来电", "Video call from {name}") } else { trf!("{name}的语音来电", "Voice call from {name}") };
    let mut card = row().key("call-incoming").w(w).h(76.0).px(14.0).gap(12.0).center_y().radius(16.0)
        .fill(i.surface).border(1.0, Color::WHITE.alpha(0.06)).shadow(12.0, 32.0, Color::BLACK.alpha(0.45))
        .label(label)
        .child(person)
        .child(round(44.0, i.red, i.red_hover, &icons::HANGUP, Color::WHITE, tr!("拒绝", "Decline")).key("call-decline").on_press(|s: &mut State| s.call_hangup()));
    // A video call: answered with our camera off too (Signal's three buttons).
    if video {
        card = card
            .child(round(44.0, i.button, i.button_hover, &icons::VIDEO_OFF, i.text, tr!("接听但不开视频", "Answer call without video")).key("call-answer-audio").on_press(|s: &mut State| s.call_accept_without_video()))
            .child(round(44.0, i.green, i.green_hover, &icons::VIDEO_FILL, Color::WHITE, tr!("视频接听", "Answer call with video")).key("call-answer").on_press(|s: &mut State| s.call_accept()));
    } else {
        card = card.child(round(44.0, i.green, i.green_hover, &icons::PHONE_FILL, Color::WHITE, tr!("接听来电", "Answer call")).key("call-answer").on_press(|s: &mut State| s.call_accept()));
    }
    // Clear of the window's buttons at the top left: below them when the window is too narrow.
    let x = ((ww - w) / 2.0).max(12.0);
    Some(card.absolute(x, if x < 84.0 { TITLEBAR } else { 12.0 }))
}

/// The call screen, in the chat's place: who, where the call is, and the controls. With video:
/// theirs fills it, ours in a corner (or, before theirs comes, ours fills it behind who and
/// where the call is, as Signal's does while a video call rings).
pub fn screen(s: &State, k: &Kit) -> Option<El> {
    let c = s.calls.call.as_ref().filter(|c| s.call_full && on_screen(c))?;
    let i = ink();
    let (key, name) = who(s, c);
    let over = ended(c);
    let theirs = c.remote_video && !over && s.calls.video.theirs.latest().is_some();
    let ours = c.camera && !over;
    let mut middle = col().grow(1.0).min_h(0.0).w_full();
    if theirs {
        middle = middle.child(el().key("call-video-theirs").grow(1.0).w_full().min_h(0.0).native_surface(&s.calls.video.theirs, rune::SurfaceFit::Fit));
    } else {
        let mut who_card = col().grow(1.0).min_h(0.0).w_full().items_center().justify_center().gap(10.0).pb(24.0)
            .child(avatar(k, &key, &name, false, 112.0, s.avatars.get(&key)))
            .child(text(name.clone()).font(ts(24.0, 700.0)).color(i.text).pt(8.0).truncate())
            .child(text(status(c)).font(ts(15.0, 400.0)).color(if over { i.warn } else { i.muted }));
        if c.remote_video && !over {
            who_card = who_card.child(text(tr!("正在等待对方的画面…", "Waiting for their video…")).font(ts(13.0, 400.0)).color(i.muted));
        } else if with_video(c) && !c.remote_video && matches!(c.phase, Phase::Connected { .. }) {
            who_card = who_card.child(text(tr!("对方的摄像头已关闭", "Their camera is off")).font(ts(13.0, 400.0)).color(i.muted));
        }
        middle = middle.child(who_card);
    }
    if c.muted && !over {
        middle = middle.child(row().w_full().justify_center().pb(12.0).child(el().px(12.0).py(6.0).radius(12.0).fill(Color::BLACK.alpha(0.45))
            .child(text(tr!("麦克风已关闭", "Your mic is off")).font(ts(13.0, 500.0)).color(i.text))));
    }
    // Ours in the corner over theirs (mirrored, as a mirror is).
    if ours && theirs {
        middle = middle.child(el().key("call-video-ours").size(PREVIEW_W, PREVIEW_W * 0.75).radius(12.0).clip_rounded(12.0).fill(Color::BLACK)
            .border(1.0, Color::WHITE.alpha(0.12)).shadow(6.0, 20.0, Color::BLACK.alpha(0.4))
            .native_surface(&s.calls.video.ours, rune::SurfaceFit::Fill)
            .pin(None, None, Some(16.0), Some(12.0)));
    }
    let small = tr!("最小化通话", "Minimize call");
    let top = row().h(TITLEBAR).w_full().px(16.0).center_y().justify_end().window_drag()
        .child(round(36.0, Color::WHITE.alpha(0.1), Color::WHITE.alpha(0.18), &icons::PIP, i.text, small).key("call-minimize").on_press(|s: &mut State| s.toggle_call_view()));
    let mut page = col().key("call-screen").grow(1.0).h_full().min_w(0.0).fill(i.page);
    if ours && !theirs {
        // Ours behind it all, dimmed so the words over it read.
        page = page.child(el().key("call-video-ours").absolute(0.0, 0.0).w_full().h_full().native_surface(&s.calls.video.ours, rune::SurfaceFit::Fill))
            .child(el().absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.55)));
    } else if !theirs {
        let glow = tint(&key);
        page = page.radial_gradient([0.5, 0.38], 460.0, [(0.0, glow.alpha(0.55)), (0.55, glow.alpha(0.14)), (1.0, glow.alpha(0.0))]);
    }
    Some(page
        .child(top)
        .child(middle)
        .child(row().w_full().px(24.0).pb(24.0).pt(if theirs { 12.0 } else { 0.0 }).justify_center().child(controls(s, c, &name))))
}

/// Our camera's preview over theirs: its width (4:3, as the camera's frames are).
const PREVIEW_W: f32 = 200.0;

/// The bar under the call: who and how long, then devices, microphone and end.
fn controls(s: &State, c: &Call, name: &str) -> El {
    let i = ink();
    let line = match c.phase {
        Phase::Connected { .. } if with_video(c) => trf!("视频通话 · {}", "Video call · {}", status(c)),
        Phase::Connected { .. } => trf!("语音通话 · {}", "Voice call · {}", status(c)),
        _ => status(c),
    };
    let info = col().grow(1.0).min_w(0.0).gap(2.0)
        .child(text(name.to_string()).font(ts(14.0, 700.0)).color(i.text).truncate())
        .child(text(line).font(ts(13.0, 400.0)).color(i.muted).truncate());
    let mut bar = row().key("call-controls").w_full().max_w(560.0).h(76.0).pl(20.0).pr(14.0).gap(12.0).center_y().radius(20.0).fill(i.surface).child(info);
    if !ended(c) {
        let devices = tr!("通话设置", "Call settings");
        let open = s.call_device_menu;
        bar = bar
            .child(round(44.0, if open { i.button_hover } else { i.button }, i.button_hover, &icons::VOLUME, i.text, devices).key(DEVICES).on_press(|s: &mut State| s.call_device_menu = !s.call_device_menu))
            .child(camera_button(c, 44.0))
            .child(mic_button(c, 44.0))
            .child(el().key("call-end").h(44.0).px(22.0).radius(22.0).center().fill(i.red).hover(i.red_hover)
                .role("button").label(tr!("结束呼叫", "End call")).help(tr!("结束呼叫", "End call")).focusable(true)
                .on_press(|s: &mut State| s.call_hangup())
                .child(text(tr!("结束", "End")).font(ts(15.0, 700.0)).color(Color::WHITE)));
    }
    bar
}

/// The call made small: a pill over the chat, so the chat can be used meanwhile.
fn pill(s: &State, k: &Kit) -> Option<El> {
    let c = s.calls.call.as_ref().filter(|c| !s.call_full && on_screen(c))?;
    let i = ink();
    let (key, name) = who(s, c);
    let over = ended(c);
    let tone = match c.phase {
        Phase::Connected { .. } if c.muted => i.warn,
        Phase::Connected { .. } => i.live,
        Phase::Ended { .. } => i.warn,
        _ => i.muted,
    };
    let line = if c.muted && !over { trf!("{} · 已静音", "{} · Muted", status(c)) } else { status(c) };
    let open_key = key.clone();
    let person = row().grow(1.0).min_w(0.0).gap(10.0).center_y().role("button").label(name.clone()).focusable(true)
        .on_press(move |s: &mut State| {
            s.settings_open = false;
            s.select(&open_key);
        })
        .child(avatar(k, &key, &name, false, 36.0, s.avatars.get(&key)))
        .child(col().min_w(0.0).gap(1.0)
            .child(text(name.clone()).font(ts(14.0, 700.0)).color(i.text).truncate())
            .child(text(line).font(ts(12.0, 500.0)).color(tone).truncate()));
    let full = tr!("全屏通话", "Fullscreen call");
    let mut p = row().key("call-pill").w_full().max_w(380.0).h(56.0).pl(10.0).pr(8.0).gap(8.0).center_y().radius(28.0)
        .fill(i.surface).border(1.0, Color::WHITE.alpha(0.06)).shadow(10.0, 28.0, Color::BLACK.alpha(0.4))
        .label(trf!("与{name}通话中", "Call with {name}"))
        .child(person)
        .child(round(36.0, i.button, i.button_hover, &icons::EXPAND, i.text, full).key("call-expand").on_press(|s: &mut State| s.toggle_call_view()));
    if !over {
        p = p.child(mic_button(c, 36.0))
            .child(round(36.0, i.red, i.red_hover, &icons::HANGUP, Color::WHITE, tr!("结束呼叫", "End call")).key("call-end").on_press(|s: &mut State| s.call_hangup()));
    }
    Some(p)
}

/// `main` with the call's pill floating at its top (over the part `left` points in: the chat,
/// beside the list), when the call is made small.
pub fn with_pill(s: &State, k: &Kit, main: El, left: f32) -> El {
    match pill(s, k) {
        Some(p) => col().grow(1.0).h_full().min_w(0.0)
            .child(main)
            .child(row().pin(Some(left), Some(TITLEBAR + 8.0), Some(0.0), None).px(12.0).justify_center().child(p)),
        None => main,
    }
}

const DEVICES: &str = "call-devices";

/// "通话设置" over the call: the microphone and speakers to use, switched at once.
pub fn device_menu(s: &State, k: &Kit) -> Vec<El> {
    if !s.call_device_menu || !s.calls.call.as_ref().is_some_and(|c| s.call_full && on_screen(c) && !ended(c)) {
        return Vec::new();
    }
    let scrim = rune_kit::scrim("call-devices-scrim", |s: &mut State| s.call_device_menu = false);
    let body = match &s.calls.devices {
        Some(d) => device_lists(k, d, |s: &mut State, mic, id: &str| s.pick_call_device(mic, id), |s: &mut State, id: &str| s.pick_call_camera(id)),
        None => col().child(text(tr!("正在查找设备…", "Finding devices…")).font(k.ty.small).color(k.c.text_muted)),
    };
    let panel = col().key("call-devices-menu").w(300.0).padding(12.0).gap(4.0).child(body);
    vec![scrim, popover::anchored(k, popover::raised(k, panel, 14.0), DEVICES, Placement::Top, 10.0)]
}

/// The microphones, speakers and cameras, each with a tick at the one in use;
/// `pick(state, mic, id)`, `pick_camera(state, id)`.
pub fn device_lists(k: &Kit, d: &Devices, pick: fn(&mut State, bool, &str), pick_camera: fn(&mut State, &str)) -> El {
    let mut list = col().w_full().gap(2.0);
    for (mic, title, all, current) in [(true, tr!("麦克风", "Microphone"), &d.inputs, &d.input), (false, tr!("扬声器", "Speakers"), &d.outputs, &d.output)] {
        list = list.child(text(title).font(k.ty.text_xsmall_medium).color(k.c.text_muted).px(8.0).pt(if mic { 2.0 } else { 10.0 }).pb(4.0));
        let mut any = false;
        for dev in Devices::named(all) {
            any = true;
            let on = current.as_deref() == Some(dev.id.as_str());
            let id = dev.id.clone();
            list = list.child(row().h(32.0).px(8.0).gap(8.0).radius(8.0).center_y().hover(k.c.hover)
                .role("menuitemradio").label(dev.name.clone()).focusable(true)
                .on_press(move |s: &mut State| pick(s, mic, &id))
                .child(el().w(16.0).children(on.then(|| icon(&icons::TICK, 16.0).color(k.c.text_base))))
                .child(text(dev.name.clone()).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).min_w(0.0)));
        }
        if !any {
            list = list.child(text(tr!("无可用设备", "No devices available")).font(k.ty.small).color(k.c.text_muted).px(8.0));
        }
    }
    let cameras: Vec<&crate::call::Device> = Devices::named(&d.cameras).collect();
    if !cameras.is_empty() {
        list = list.child(text(tr!("摄像头", "Camera")).font(k.ty.text_xsmall_medium).color(k.c.text_muted).px(8.0).pt(10.0).pb(4.0));
        for dev in cameras {
            let on = d.camera.as_deref() == Some(dev.id.as_str());
            let id = dev.id.clone();
            list = list.child(row().h(32.0).px(8.0).gap(8.0).radius(8.0).center_y().hover(k.c.hover)
                .role("menuitemradio").label(dev.name.clone()).focusable(true)
                .on_press(move |s: &mut State| pick_camera(s, &id))
                .child(el().w(16.0).children(on.then(|| icon(&icons::TICK, 16.0).color(k.c.text_base))))
                .child(text(dev.name.clone()).font(k.ty.small).color(k.c.text_base).truncate().grow(1.0).min_w(0.0)));
        }
    }
    list
}

/// "允许访问摄像头": a video call needs it, and macOS has it refused for sr.
pub fn camera_dialog(s: &State, k: &Kit) -> Vec<El> {
    if !s.camera_needed {
        return Vec::new();
    }
    let panel = col().key("camera-needed").w(380.0).padding(20.0).gap(12.0)
        .child(text(tr!("允许访问摄像头", "Allow access to your camera")).font(ts(16.0, 650.0)).color(k.c.text_base).wrap())
        .child(text(tr!("视频通话需要摄像头。请在「系统设置 > 隐私与安全性 > 摄像头」中打开 sr，然后再试一次。", "Video calls need the camera. Turn on sr in System Settings > Privacy & Security > Camera, then try again.")).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(row().gap(8.0).justify_end().pt(6.0)
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.camera_needed = false).build(k))
            .child(Button::new(tr!("打开系统设置", "Open System Settings")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.open_camera_settings()).build(k)));
    super::dialog(k, "camera-needed", panel, |s| s.camera_needed = false)
}

/// "允许访问麦克风": a call needs it, and macOS has it refused for sr.
pub fn mic_dialog(s: &State, k: &Kit) -> Vec<El> {
    if !s.mic_needed {
        return Vec::new();
    }
    let panel = col().key("mic-needed").w(380.0).padding(20.0).gap(12.0)
        .child(text(tr!("允许访问麦克风", "Allow access to your microphone")).font(ts(16.0, 650.0)).color(k.c.text_base).wrap())
        .child(text(tr!("通话需要麦克风。请在「系统设置 > 隐私与安全性 > 麦克风」中打开 sr，然后再试一次。", "Calls need the microphone. Turn on sr in System Settings > Privacy & Security > Microphone, then try again.")).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(row().gap(8.0).justify_end().pt(6.0)
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.mic_needed = false).build(k))
            .child(Button::new(tr!("打开系统设置", "Open System Settings")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.open_mic_settings()).build(k)));
    super::dialog(k, "mic-needed", panel, |s| s.mic_needed = false)
}

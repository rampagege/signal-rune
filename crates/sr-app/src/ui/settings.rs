//! Settings: category list on the left, the chosen page on the right.

use rune::{Color, El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, Select, SelectAppearance, Switch, TextInput};

use super::avatar::avatar;
use super::{TITLEBAR, icons, theme};
use crate::prefs::{Preview, Theme};
use crate::{SettingsPage, State};

const PAGES: &[(SettingsPage, &str, &str)] = &[
    (SettingsPage::Account, "账户与设备", "Account & device"),
    (SettingsPage::General, "通用", "General"),
    (SettingsPage::Notifications, "提醒", "Notifications"),
    (SettingsPage::Appearance, "外观", "Appearance"),
    (SettingsPage::Chats, "聊天", "Chats"),
    (SettingsPage::Calls, "通话", "Calls"),
    (SettingsPage::Privacy, "隐私与安全", "Privacy & security"),
    (SettingsPage::Ai, "AI", "AI"),
    (SettingsPage::About, "关于", "About"),
];

/// A page's name in the interface language.
fn page_name(zh: &'static str, en: &'static str) -> &'static str {
    if crate::i18n::en() { en } else { zh }
}

pub fn page(s: &State, k: &Kit) -> El {
    // The list of pages beside the page; in a one-column window, one in the other's place.
    let one = s.one_column();
    if one && s.settings_menu {
        return nav(s, k);
    }
    let mut bar = row().h(TITLEBAR).w_full().px(16.0).center_y().window_drag();
    if one {
        let label = tr!("设置", "Settings");
        bar = bar.child(el().key("settings-back").size(34.0, 34.0).radius(17.0).center().hover(k.c.hover).role("button").label(label).help(label).focusable(true)
            .on_press(|s: &mut State| s.settings_menu = true)
            .child(rune::icon(&super::icons::BACK, 22.0).color(k.c.text_muted)));
    }
    let content = col().grow(1.0).h_full().min_w(0.0).fill(k.c.page)
        .child(bar)
        .child(col().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).items_center().px(if one { 16.0 } else { 0.0 }).child(detail(s, k)));
    if one { content } else { row().grow(1.0).h_full().min_w(0.0).child(nav(s, k)).child(content) }
}

fn masked(number: &str) -> String {
    let n: Vec<char> = number.chars().collect();
    if n.len() <= 6 {
        return number.to_string();
    }
    let head: String = n[..n.len() - 4].iter().take(4).collect();
    let tail: String = n[n.len() - 4..].iter().collect();
    format!("{head} •••• {tail}")
}

fn nav(s: &State, k: &Kit) -> El {
    let me = row().mx(8.0).px(10.0).py(10.0).gap(12.0).radius(12.0).center_y().fill(k.c.pressed)
        .child(avatar(k, &s.account.aci, tr!("我", "Me"), false, 44.0, s.avatars.get("me")))
        .child(
            col().min_w(0.0).gap(2.0)
                .child(text(tr!("本机 · sr (Mac)", "This Mac · sr")).font(crate::ui::ts(14.0, 650.0)).color(k.c.text_base))
                .child(text(masked(&s.account.number)).font(k.ty.text_xsmall).color(k.c.text_muted)),
        );
    let mut list = col().gap(2.0).pt(8.0);
    for (p, zh, en) in PAGES {
        let label = &page_name(zh, en);
        let p = *p;
        let active = s.settings_page == p;
        list = list.child(
            row().mx(8.0).px(12.0).py(9.0).radius(10.0).hover(k.c.hover)
                .fill(if active { k.c.pressed } else { Color::TRANSPARENT })
                .role("button").label(label.to_string()).focusable(true)
                .on_press(move |s: &mut State| {
                    s.settings_page = p;
                    s.settings_menu = false;
                    // An action's note belongs to the page it was made on.
                    s.settings_note.clear();
                    s.unlink_armed = false;
                    s.relink_armed = false;
                    if p == SettingsPage::Calls {
                        s.list_call_devices();
                    }
                    if p == SettingsPage::Ai {
                        s.load_ai_edits();
                    }
                })
                .child(text(*label).font(k.ty.ui_medium).color(k.c.text_base)),
        );
    }
    let side = if s.one_column() { col().grow(1.0).min_w(0.0) } else { col().w(320.0) };
    side.h_full().fill(k.c.bg_base)
        .child(row().h(TITLEBAR).px(20.0).center_y().window_drag().child(text(tr!("设置", "Settings")).font(crate::ui::ts(17.0, 700.0)).color(k.c.text_base)))
        .child(me)
        .child(list)
}

fn card(k: &Kit) -> El {
    col().w_full().padding(16.0).gap(12.0).radius(14.0).fill(k.c.bg_base)
}

fn setting(k: &Kit, title: &str, hint: &str, control: El) -> El {
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0).child(text(title.to_string()).font(k.ty.ui_medium).color(k.c.text_base));
    if !hint.is_empty() {
        words = words.child(text(hint.to_string()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
    }
    row().w_full().gap(16.0).center_y().child(words).child(control)
}

fn info(k: &Kit, label: &str, value: String) -> El {
    row().w_full().gap(16.0)
        .child(text(label.to_string()).font(k.ty.small).color(k.c.text_muted).w(110.0))
        .child(text(value).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).min_w(0.0).selectable(true))
}

fn detail(s: &State, k: &Kit) -> El {
    let title = PAGES.iter().find(|(p, ..)| *p == s.settings_page).map(|(_, zh, en)| page_name(zh, en)).unwrap_or("");
    let mut body = col().w_full().max_w(640.0).gap(14.0).pb(40.0)
        .child(text(title).font(crate::ui::ts(20.0, 700.0)).color(k.c.text_base).pb(4.0));
    body = match s.settings_page {
        SettingsPage::Account => account(s, k, body),
        SettingsPage::General => general(s, k, body),
        SettingsPage::Notifications => notifications(s, k, body),
        SettingsPage::Appearance => appearance(s, k, body),
        SettingsPage::Chats => chats(s, k, body),
        SettingsPage::Calls => calls(s, k, body),
        SettingsPage::Privacy => privacy(s, k, body),
        SettingsPage::Ai => ai(s, k, body),
        SettingsPage::About => about(s, k, body),
    };
    if !s.settings_note.is_empty() {
        // Whole, however long (an error's reason is at its end), and copyable.
        body = body.child(text(s.settings_note.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap_anywhere().selectable(true));
    }
    body
}

fn account(s: &State, k: &Kit, body: El) -> El {
    let store = crate::backend::store_path();
    let size: u64 = std::fs::read_dir(store.parent().unwrap_or(&store))
        .map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("presage.db3")).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0);
    let unlink = Button::new(if s.unlink_armed { tr!("再点一次确认解除关联", "Click again to unlink") } else { tr!("解除关联并退出", "Unlink and quit") })
        .variant(if s.unlink_armed { ButtonVariant::Danger } else { ButtonVariant::Outline })
        .on_press(|s: &mut State| s.unlink())
        .build(k);
    // Our profile: face, name and about; name and about can change here (the photo on the phone).
    let profile = match (&s.profile_edit, &s.my_profile) {
        (Some((g, f, a)), _) => {
            let field = |label: &str, edit: &rune::TextEdit, pick: fn(&mut State) -> &mut rune::TextEdit| {
                col().gap(4.0)
                    .child(text(label.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
                    .child(TextInput::new(edit).width(None).on_edit(move |s: &mut State| pick(s)).build(k))
            };
            card(k).child(
                col().px(14.0).py(12.0).gap(10.0)
                    .child(field(tr!("名字", "First name"), g, |s| &mut s.profile_edit.as_mut().expect("editing").0))
                    .child(field(tr!("姓氏（可不填）", "Last name (optional)"), f, |s| &mut s.profile_edit.as_mut().expect("editing").1))
                    .child(field(tr!("简介", "About"), a, |s| &mut s.profile_edit.as_mut().expect("editing").2))
                    .child(row().gap(8.0).justify_end()
                        .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.profile_edit = None).build(k))
                        .child(Button::new(tr!("保存", "Save")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.save_profile()).build(k))),
            )
        }
        (None, p) => {
            let (name, about) = match p {
                Some((g, f, a, e)) => (format!("{g} {f}").trim().to_string(), format!("{e} {a}").trim().to_string()),
                None => (tr!("正在读取…", "Loading…").to_string(), String::new()),
            };
            // Click the face: a new photo, or none.
            let has_photo = s.avatars.contains_key("me");
            let face = el().key("my-face").radius(28.0).role("button").label(tr!("更换头像", "Change photo")).help(tr!("更换头像", "Change photo")).focusable(true)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    let mut menu = rune::PopupMenu::new().item(rune::PopupItem::new("pick", tr!("选择照片…", "Choose a photo…")).symbol("photo"));
                    if has_photo {
                        menu = menu.item(rune::PopupItem::new("remove", tr!("移除头像", "Remove photo")).symbol("trash"));
                    }
                    tx.popup_menu(menu, "my-face", |s: &mut State, picked, tx| match picked.as_deref() {
                        Some("pick") => s.pick_my_avatar(tx),
                        Some("remove") => s.remove_my_avatar(),
                        _ => {}
                    });
                })
                .child(avatar(k, "me", &name, false, 56.0, s.avatars.get("me")))
                .child(el().size(22.0, 22.0).radius(11.0).fill(k.c.bg_button_neutral).border(1.5, k.c.bg_base).center().absolute(36.0, 36.0)
                    .child(rune::icon(&icons::MEDIA, 13.0).color(k.c.text_base)));
            let mut words = col().gap(3.0).grow(1.0).min_w(0.0).child(text(name).font(crate::ui::ts(17.0, 650.0)).color(k.c.text_base));
            words = words.child(text(if about.is_empty() { tr!("添加简介", "Add an About").to_string() } else { about }).font(k.ty.small).color(k.c.text_muted).wrap());
            card(k).child(
                row().px(14.0).py(12.0).gap(14.0).center_y().child(face).child(words)
                    .child(Button::new(tr!("编辑", "Edit")).variant(ButtonVariant::Outline).on_press(|s: &mut State| s.edit_profile()).build(k)),
            )
        }
    };
    body.child(profile).child(
        card(k)
            .child(info(k, tr!("设备名", "Device name"), "sr (Mac)".into()))
            .child(info(k, tr!("设备编号", "Device ID"), if s.account.device_id > 0 { s.account.device_id.to_string() } else { "—".into() }))
            .child(info(k, tr!("手机号", "Phone number"), masked(&s.account.number)))
            .child(info(k, tr!("账号 ID", "Account ID"), s.account.aci.clone()))
            .child(info(k, tr!("连接", "Connection"), if s.unlinked { tr!("未连接：这台 Mac 已不再关联", "Unlinked: this Mac is no longer linked").into() } else { s.status.clone() })),
    )
    .child(
        card(k)
            .child(info(k, tr!("本地库", "Local store"), store.display().to_string()))
            .child(info(k, tr!("大小", "Size"), crate::model::human_size(size.min(u64::from(u32::MAX)) as u32)))
            .child(info(k, tr!("会话 / 联系人", "Chats / contacts"), format!("{} / {}", s.threads.len(), s.contacts.len()))),
    )
    .child(
        card(k)
            .child(setting(k, tr!("转移历史消息", "Transfer history"), tr!("解除关联后重启并重新扫码；扫码后在手机上选「转移消息记录」，手机会把历史打包发过来。本地库先归档到 _Archive。", "Unlinks, restarts and shows a new code; after scanning, choose “Transfer message history” on the phone and it sends the history over. The local store is archived to _Archive first."),
                Button::new(if s.relink_armed { tr!("再点一次：解除关联并重新扫码", "Click again: unlink and link anew") } else { tr!("重新关联并转移历史", "Relink with history") })
                    .variant(if s.relink_armed { ButtonVariant::Danger } else { ButtonVariant::Outline })
                    .on_press(|s: &mut State| s.relink_with_history())
                    .build(k)))
            .child(setting(k, tr!("解除关联", "Unlink"), tr!("从你的账号里移除这台设备。本地库会归档到 _Archive（不删除），下次启动需要重新扫码。", "Removes this device from your account. The local store is archived to _Archive (not deleted); link again at the next launch."), unlink))
            .children(s.unlink_failed.then(|| setting(k, tr!("仍然在本机重新关联", "Relink on this Mac anyway"), tr!("解除关联没能连上服务器。可以只在这台 Mac 上重新开始：本地库归档到 _Archive（不删除），重启后扫码。旧的这台设备请在手机 Signal → 设置 → 已关联设备 里删掉。", "Unlinking couldn't reach the server. You can start again on this Mac only: the local store is archived to _Archive (not deleted) and sr restarts to show a new code. Remove the old device on your phone: Signal → Settings → Linked devices."),
                Button::new(if s.relink_here_armed { tr!("再点一次：归档并重新扫码", "Click again: archive and link anew") } else { tr!("在本机重新关联", "Relink here") })
                    .variant(if s.relink_here_armed { ButtonVariant::Danger } else { ButtonVariant::Outline })
                    .on_press(|s: &mut State| s.relink_here())
                    .build(k)))),
    )
}

fn general(s: &State, k: &Kit, body: El) -> El {
    let bundled = crate::prefs::bundle_path();
    use crate::prefs::Language;
    let langs = [Language::System, Language::Chinese, Language::English];
    let lang = langs.iter().position(|l| *l == s.prefs.language);
    let language = card(k).child(setting(k, tr!("语言", "Language"), tr!("跟随系统时：系统是中文就用中文，否则用英文。", "System: Chinese when macOS is in Chinese, English otherwise."),
        SegmentedControl::new(&[tr!("跟随系统", "System"), "中文", "English"], lang).fit()
            .on_pick(move |s: &mut State, i, _: &mut Tx| s.set_language(langs[i]))
            .build(k)));
    let body = body.child(language);
    let mut c = card(k)
        .child(setting(k, tr!("开机启动", "Open at login"), tr!("登录 macOS 后在后台打开 sr，开始收消息。", "Opens sr in the background when you log in, so messages arrive."),
            Switch::new(s.prefs.launch_at_login).on_toggle(|s: &mut State| { let on = !s.prefs.launch_at_login; s.set_launch_at_login(on) }).build(k)))
        .child(setting(k, tr!("关闭窗口后留在菜单栏", "Keep running in the menu bar"), tr!("关掉窗口时 sr 继续在后台运行、收消息和发通知；从菜单栏或 Dock 再打开。关闭此项则关窗即退出。", "Closing the window leaves sr running in the background, receiving and notifying; reopen it from the menu bar or the Dock. Off: closing the window quits."),
            Switch::new(s.prefs.close_to_menubar).on_toggle(|s: &mut State| s.set_prefs(|p| p.close_to_menubar = !p.close_to_menubar)).build(k)))
        .child(setting(k, tr!("菜单栏图标", "Menu bar icon"), tr!("在菜单栏显示 sr 图标和未读数，点击打开窗口。", "Shows sr and the unread count in the menu bar; click to open the window."),
            Switch::new(s.prefs.menubar_icon).on_toggle(|s: &mut State| { let on = !s.prefs.menubar_icon; s.set_menubar_icon(on) }).build(k)));
    c = c.child(info(k, tr!("运行方式", "Running as"), match bundled {
        Some(p) => trf!("已安装的应用：{}", "Installed app: {}", p.display()),
        None => tr!("开发版可执行文件（通知和开机启动需要用 scripts/install-app.sh 安装成 sr.app）", "Development binary (notifications and launch at login need sr.app from scripts/install-app.sh)").into(),
    }));
    body.child(c)
}

fn notifications(s: &State, k: &Kit, body: El) -> El {
    let preview = match s.prefs.notify_preview {
        Preview::NameAndText => 0,
        Preview::NameOnly => 1,
        Preview::Nothing => 2,
    };
    let available = crate::shell::notifications_available();
    let mut c = card(k)
        .child(setting(k, tr!("系统通知", "Notifications"), tr!("窗口不在前台、或不是当前会话时，新消息弹出通知。点通知直接打开那个会话。", "Notifies new messages when sr isn't in front or the chat isn't open; a click opens that chat."),
            Switch::new(s.prefs.notify).on_toggle(|s: &mut State| s.set_prefs(|p| p.notify = !p.notify)).build(k)))
        .child(setting(k, tr!("通知显示", "Show in notifications"), "", SegmentedControl::new(&[tr!("名字和内容", "Name and message"), tr!("只显示名字", "Name only"), tr!("都不显示", "Nothing")], Some(preview)).fit()
            .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.notify_preview = [Preview::NameAndText, Preview::NameOnly, Preview::Nothing][i]))
            .build(k)))
        .child(setting(k, tr!("提示音", "Sound"), "",
            Switch::new(s.prefs.notify_sound).on_toggle(|s: &mut State| s.set_prefs(|p| p.notify_sound = !p.notify_sound)).build(k)))
        .child(setting(k, tr!("Dock 未读数", "Dock badge"), tr!("在 Dock 图标上显示未读消息数。", "Shows the unread count on the Dock icon."),
            Switch::new(s.prefs.dock_badge).on_toggle(|s: &mut State| s.set_prefs(|p| p.dock_badge = !p.dock_badge)).build(k)))
        .child(setting(k, tr!("测试", "Test"), "", Button::new(tr!("发一条测试通知", "Send a test notification")).on_press(|s: &mut State| s.test_notification()).build(k)));
    if !available {
        c = c.child(text(tr!("⚠️ 当前不能发通知：macOS 只给打包好的应用发通知。运行 scripts/install-app.sh 安装成 ~/Applications/sr.app 后从那里启动。", "⚠️ Notifications are off: macOS only lets bundled apps notify. Install with scripts/install-app.sh and launch ~/Applications/sr.app."))
            .font(k.ty.text_xsmall).color(k.c.warning.fg).wrap());
    }
    body.child(c)
}

fn appearance(s: &State, k: &Kit, body: El) -> El {
    let mode = match s.prefs.theme {
        Theme::System => 0,
        Theme::Light => 1,
        Theme::Dark => 2,
    };
    const SCALES: [f32; 4] = [0.9, 1.0, 1.15, 1.3];
    let scale = SCALES.iter().position(|v| (*v - s.prefs.text_scale).abs() < 0.01).unwrap_or(1);
    let dark = s.dark.get();
    // The themes, four to a row, each as a small sr window in its colours.
    let mut gallery = col().gap(14.0);
    for chunk in theme::PRESETS.chunks(4) {
        let mut line = row().gap(12.0);
        for p in chunk {
            line = line.child(theme_card(s, k, p, dark));
        }
        gallery = gallery.child(line);
    }
    // Accents: the theme's own, then a few picked over it.
    let current = theme::Theme::from_prefs(&s.prefs);
    let own = theme::Theme { accent: None, ..current }.accent(dark);
    let mut swatches = row().gap(10.0).center_y().child(swatch(k, tr!("跟随主题", "The theme's own"), own, None, s.prefs.accent.is_none()));
    for (zh, en, hex) in theme::ACCENTS {
        let on = s.prefs.accent.as_deref() == Some(hex);
        swatches = swatches.child(swatch(k, if crate::i18n::en() { en } else { zh }, rune::color::hex(hex).unwrap_or(own), Some(hex), on));
    }
    body.child(
        card(k)
            .child(setting(k, tr!("明暗", "Light or dark"), "", SegmentedControl::new(&[tr!("跟随系统", "System"), tr!("浅色", "Light"), tr!("深色", "Dark")], Some(mode)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.theme = [Theme::System, Theme::Light, Theme::Dark][i]))
                .build(k)))
            .child(text(tr!("主题", "Theme")).font(k.ty.ui_medium).color(k.c.text_base))
            .child(gallery)
            .child(setting(k, tr!("强调色", "Accent colour"), tr!("按钮、链接、未读数和你发出的气泡。", "Buttons, links, unread counts and the bubbles you send."), swatches))
            .child(setting(k, tr!("聊天字号", "Text size"), tr!("消息和会话列表的文字大小。", "Size of messages and the chat list."), SegmentedControl::new(&[tr!("小", "Small"), tr!("标准", "Default"), tr!("大", "Large"), tr!("特大", "Larger")], Some(scale)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.text_scale = SCALES[i]))
                .build(k))),
    )
}

/// A theme as a small sr window in its colours (rail, list, chat with bubbles both ways), its
/// name under it; a click picks it.
fn theme_card(s: &State, k: &Kit, p: &'static theme::Preset, dark: bool) -> El {
    let t = theme::Theme { preset: p.id, ..theme::Theme::from_prefs(&s.prefs) };
    let pk = t.kit(dark);
    let (other, mine) = (pk.c.bg_button_neutral, t.mine(dark));
    let bar = |w: f32| el().w(w).h(4.0).radius(2.0).fill(pk.c.text_muted.alpha(0.6));
    let bubble = |w: f32, fill: Color, end: bool| {
        let b = el().w(w).h(9.0).radius(4.5).fill(fill);
        if end { row().w_full().justify_end().child(b) } else { row().w_full().child(b) }
    };
    let window = row().size(136.0, 84.0).radius(10.0).clip_rounded(10.0)
        .child(el().w(12.0).h_full().fill(pk.c.bg_deep))
        .child(col().w(40.0).h_full().fill(pk.c.bg_base).px(6.0).pt(12.0).gap(7.0).child(bar(26.0)).child(bar(20.0)).child(bar(24.0)))
        .child(
            col().grow(1.0).h_full().fill(pk.c.page).px(7.0).py(9.0).gap(5.0).justify_end()
                .child(bubble(38.0, other, false))
                .child(bubble(30.0, mine, true))
                .child(bubble(44.0, other, false))
                .child(bubble(24.0, mine, true)),
        );
    let on = theme::Theme::from_prefs(&s.prefs).preset == p.id;
    let name = if crate::i18n::en() { p.en } else { p.zh };
    let id = p.id;
    col().gap(6.0).items_center().role("button").label(name).focusable(true)
        .on_press(move |s: &mut State| s.set_prefs(|prefs| prefs.look = id.into()))
        .child(el().padding(2.0).radius(12.0).border(2.0, if on { super::accent() } else { Color::TRANSPARENT }).child(window.border(1.0, k.c.border_base)))
        .child(text(name).font(if on { k.ty.small_medium } else { k.ty.small }).color(if on { k.c.text_base } else { k.c.text_muted }))
}

/// One accent to pick: a dot in it, ringed when picked. `None` follows the theme.
fn swatch(k: &Kit, label: &str, color: Color, value: Option<&'static str>, on: bool) -> El {
    el().size(30.0, 30.0).radius(15.0).center().border(2.0, if on { color } else { Color::TRANSPARENT })
        .hover(k.c.hover).role("button").label(label.to_string()).help(label.to_string()).focusable(true)
        .on_press(move |s: &mut State| s.set_prefs(|p| p.accent = value.map(str::to_string)))
        .child(el().size(22.0, 22.0).radius(11.0).fill(color))
}

fn chats(s: &State, k: &Kit, body: El) -> El {
    body.child(
        card(k)
            .child(setting(k, tr!("⌘回车发送", "Send with ⌘Return"), tr!("打开后回车换行、⌘回车发送；关闭时回车发送、Shift+回车换行。", "On: Return adds a line and ⌘Return sends. Off: Return sends and Shift+Return adds a line."),
                Switch::new(s.prefs.cmd_enter_sends).on_toggle(|s: &mut State| s.set_prefs(|p| p.cmd_enter_sends = !p.cmd_enter_sends)).build(k)))
            .child(setting(k, tr!("拼写检查", "Spell check"), tr!("在输入框里标出拼错的英文单词。", "Marks misspelled English words while you type."),
                Switch::new(s.prefs.spellcheck).on_toggle(|s: &mut State| s.set_prefs(|p| p.spellcheck = !p.spellcheck)).build(k)))
            .child(setting(k, tr!("自动下载图片和贴纸", "Download images and stickers automatically"), tr!("关闭后需要点一下才加载，省流量。", "Off: click to load them, saving data."),
                Switch::new(s.prefs.auto_download_images).on_toggle(|s: &mut State| s.set_prefs(|p| p.auto_download_images = !p.auto_download_images)).build(k))),
    )
    .child(
        card(k)
            .child(info(k, tr!("附件缓存", "Attachment cache"), trf!("{} · 加密保存在本机，重启后不用重新下载", "{} · kept encrypted on this Mac, so nothing downloads again after a restart", crate::model::human_size(crate::cache::size().min(u64::from(u32::MAX)) as u32))))
            .child(info(k, tr!("位置", "Location"), crate::cache::dir().display().to_string())),
    )
}

fn privacy(s: &State, k: &Kit, body: El) -> El {
    const MINUTES: [u32; 5] = [0, 1, 5, 15, 60];
    let after = MINUTES.iter().position(|m| *m == s.prefs.lock_after_min).unwrap_or(2);
    let mut lock = card(k).child(setting(k, tr!("应用锁", "App lock"), tr!("启动时、以及离开窗口一段时间后，要求输入本地库口令。", "Asks for the local store passphrase at launch and after you've been away."),
        Switch::new(s.prefs.app_lock).on_toggle(|s: &mut State| s.set_prefs(|p| p.app_lock = !p.app_lock)).build(k)));
    if s.prefs.app_lock {
        lock = lock
            .child(setting(k, tr!("离开多久后锁定", "Lock after"), "", SegmentedControl::new(&[tr!("立即", "Immediately"), tr!("1 分钟", "1 minute"), tr!("5 分钟", "5 minutes"), tr!("15 分钟", "15 minutes"), tr!("1 小时", "1 hour")], Some(after)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.lock_after_min = MINUTES[i]))
                .build(k)))
            .child(setting(k, tr!("立即锁定", "Lock now"), "", Button::new(tr!("锁定", "Lock")).on_press(|s: &mut State| s.lock_now()).build(k)));
    }
    let keychain = if s.keychain_saved {
        card(k).child(setting(k, tr!("钥匙串自动解锁", "Unlock with the Keychain"), tr!("口令保存在 macOS 钥匙串里，启动时自动解锁（开了应用锁时仍会要求输入）。", "Keeps the passphrase in the macOS Keychain to unlock at launch (the app lock still asks)."),
            Button::new(tr!("从钥匙串移除", "Remove from the Keychain")).on_press(|s: &mut State| s.forget_passphrase()).build(k)))
    } else {
        card(k)
            .child(setting(k, tr!("钥匙串自动解锁", "Unlock with the Keychain"), tr!("未开启：每次启动都要输入口令。输入口令保存到钥匙串即可开启。", "Off: sr asks for the passphrase at every launch. Enter it below and save it to the Keychain to turn this on."), el()))
            .child(
                row().gap(10.0).center_y()
                    .child(TextInput::new(&s.keychain_edit).placeholder(tr!("本地库口令", "Local store passphrase")).secure().width(Some(260.0))
                        .on_edit(|s: &mut State| &mut s.keychain_edit)
                        .on_submit(|s: &mut State, _: &mut Tx| s.save_passphrase())
                        .build(k))
                    .child(Button::new(tr!("保存到钥匙串", "Save to the Keychain")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.save_passphrase()).build(k)),
            )
    };
    let receipts = card(k)
        .child(setting(k, tr!("发送已读回执", "Read receipts"), tr!("看过消息后告诉对方。和手机上的设置同步，在这里改也会改到手机。", "Let people know you've read their messages. Shared with your phone: changing it here changes it there."),
            Switch::new(s.read_receipts).on_toggle(|s: &mut State| { let (r, t) = (!s.read_receipts, s.typing_indicators); s.set_privacy(r, t) }).build(k)))
        .child(setting(k, tr!("输入状态指示", "Typing indicators"), tr!("打字时让对方看到「正在输入…」，也显示对方的输入状态。和手机同步。", "Show “typing…” while you type, and see when others type. Shared with your phone."),
            Switch::new(s.typing_indicators).on_toggle(|s: &mut State| { let (r, t) = (s.read_receipts, !s.typing_indicators); s.set_privacy(r, t) }).build(k)));
    let deleted = card(k).child(setting(k, tr!("保留被删除消息的原文", "Keep deleted messages"),
        tr!("有人「为所有人删除」消息后，仍在这台 Mac 上保留原文，标为已删除。关闭时和 Signal 一样只显示「此消息已删除」，之后被删的消息不再留原文。",
            "When someone deletes a message for everyone, keep what it said on this Mac, marked as deleted. Off: as in Signal, only “This message was deleted” shows, and messages deleted from then on aren't kept."),
        Switch::new(s.prefs.keep_deleted).on_toggle(|s: &mut State| s.set_keep_deleted(!s.prefs.keep_deleted)).build(k)));
    body.child(lock).child(keychain).child(receipts).child(deleted)
}

/// The line that connects an agent to this sr (this program, run with `mcp`): small tabs to
/// pick the agent (Claude Code first), its line, and a copy button.
pub fn connect_lines(s: &State, k: &Kit) -> El {
    let all = crate::agent::connect_commands();
    let names: Vec<&str> = all.iter().map(|(agent, _)| *agent).collect();
    let i = s.agent_tab.min(all.len() - 1);
    let line = all[i].1.clone();
    col().w_full().gap(8.0)
        .child(row().child(SegmentedControl::new(&names, Some(i)).fit().on_pick(|s: &mut State, i, _: &mut Tx| s.agent_tab = i).build(k)))
        .child(row().w_full().gap(10.0).center_y()
            .child(col().grow(1.0).min_w(0.0).px(10.0).py(8.0).radius(8.0).fill(k.c.page)
                .child(text(line.clone()).font(rune::TextStyle { family: rune::Family::SystemMono, ..k.ty.text_xsmall }).color(k.c.text_base).wrap_anywhere().selectable(true)))
            .child(Button::new(tr!("复制", "Copy")).variant(ButtonVariant::Neutral).on_press_tx(move |_: &mut State, tx: &mut Tx| tx.copy(line.clone())).build(k)))
}

/// The two ways agents help, in a line each, so it's clear what needs doing for which.
fn uses(k: &Kit) -> El {
    let way = |title: &str, words: &str| col().w_full().gap(2.0)
        .child(text(title.to_string()).font(k.ty.small_medium).color(k.c.text_base))
        .child(text(words.to_string()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
    col().w_full().gap(10.0)
        .child(way(tr!("① 托管聊天", "① Look after a chat"), tr!("有人 @你 或回复你时，sr 叫 agent 看一眼，替你回或提醒你。在那个聊天右上 ⋯ →「托管…」打开。下面有一个「已装」就能用，Claude Code 和 Codex 不用连接。", "When someone @mentions you or replies to you, sr has an agent look, and reply or tell you. Turn it on in that chat's ⋯ → Look after…. Any agent below marked installed will do; Claude Code and Codex need no connecting.")))
        .child(way(tr!("② 在终端里用 agent", "② Use an agent in a terminal"), tr!("在 Claude Code 等里直接说「看看某某群今天聊了啥」「帮我回 Alice」。要把 sr 连到那个 agent 一次（点「连接」），然后新开一个会话。", "Ask Claude Code and the like directly: \"what did the hiking group say today\", \"reply to Alice\". Connect sr to that agent once (Connect), then start a new session.")))
}

/// The agents on this Mac: installed or not, connected or not, and "连接" for those that aren't;
/// the commands by hand (other agents, or to copy) folded away.
fn agents(s: &State, k: &Kit) -> El {
    let mut c = col().w_full().gap(8.0).child(text(tr!("这台 Mac 上的 agent", "Agents on this Mac")).font(k.ty.small_medium).color(k.c.text_base));
    if s.clis.is_empty() {
        c = c.child(text(tr!("正在查找…", "Looking…")).font(k.ty.text_xsmall).color(k.c.text_muted));
    }
    for (cli, st) in &s.clis {
        let cli = *cli;
        let (status, color) = match (st.installed, st.connected) {
            (false, _) => (tr!("没装", "Not installed"), k.c.text_muted.alpha(0.7)),
            (true, true) => (tr!("已装 · 已连接", "Installed · connected"), rune::oklch(0.72, 0.15, 150.0)),
            (true, false) if cli == crate::agent::Cli::Agy => (tr!("已装 · 没连接（托管也要连接）", "Installed · not connected (needed to look after chats too)"), k.c.warning.fg),
            (true, false) => (tr!("已装 · 没连接（托管能用）", "Installed · not connected (looking after chats works)"), k.c.text_muted),
        };
        let mut line = row().w_full().gap(10.0).center_y().px(10.0).py(8.0).radius(10.0).fill(k.c.page)
            .child(text(cli.name()).font(k.ty.ui_medium).color(if st.installed { k.c.text_base } else { k.c.text_muted }).w(120.0))
            .child(text(status).font(k.ty.text_xsmall).color(color).grow(1.0).min_w(0.0).wrap());
        if st.installed && !st.connected {
            line = line.child(Button::new(tr!("连接", "Connect")).variant(ButtonVariant::Contrast).on_press(move |s: &mut State| s.connect(cli)).build(k));
        }
        c = c.child(line);
    }
    if let Some(note) = &s.cli_note {
        c = c.child(text(note.clone()).font(k.ty.text_xsmall).color(k.c.danger.fg).wrap_anywhere());
    }
    let label = if s.agent_manual { tr!("收起手动连接", "Hide manual setup") } else { tr!("手动连接（其他 agent，或想自己复制命令）", "Manual setup (other agents, or to copy the command)") };
    c = c.child(row().child(el().px(6.0).py(2.0).radius(6.0).hover(k.c.hover).role("button").label(label).focusable(true)
        .on_press(|s: &mut State| s.agent_manual = !s.agent_manual)
        .child(text(label).font(k.ty.text_xsmall_medium).color(super::accent()))));
    if s.agent_manual {
        c = c.child(connect_lines(s, k))
            .child(text(tr!("在终端运行对应那一行；任何支持 MCP 的 agent 都能用「其他」那一行。连上后新开一个会话。", "Run the line for yours in a terminal; any MCP agent takes the Others line. Start a new session afterwards.")).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
    }
    c
}

/// AI features: who summarizes unread messages (this Mac, or a provider with the person's key),
/// and whether and by whom voice messages turn into words.
fn features(s: &State, k: &Kit) -> El {
    use crate::ai::{Provider, Stt};
    let p = s.prefs.ai_provider;
    let names: Vec<&str> = Provider::ALL.iter().map(|x| x.name()).collect();
    let mut card = card(k)
        .child(text(tr!("未读总结和语音转文字", "Unread summaries and voice to text")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(row().w_full().gap(12.0).center_y()
            .child(text(tr!("总结用", "Summaries by")).font(k.ty.small).color(k.c.text_muted).w(96.0))
            .child(SegmentedControl::new(&names, Provider::ALL.iter().position(|x| *x == p)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| { s.set_prefs(|x| x.ai_provider = Provider::ALL[i]); s.load_ai_edits() })
                .build(k)));
    let field = |label: &str, input: El| row().w_full().gap(12.0).center_y().child(text(label.to_string()).font(k.ty.small).color(k.c.text_muted).w(96.0)).child(input);
    if p == Provider::Local {
        let (words, color) = match &s.ai.local {
            Some(Ok(_)) => (tr!("这台 Mac 上可用：离线、免费，消息不离开这台 Mac。模型小，偶尔会出错。", "Works on this Mac: offline, free, nothing leaves it. A small model; it can be wrong now and then.").to_string(), k.c.text_muted),
            Some(Err(e)) => (trf!("这台 Mac 用不了本机模型（{e}）。要 macOS 26 以上并打开 Apple Intelligence；也可以改用下面的服务。", "This Mac can't run the on-device model ({e}). It needs macOS 26 or later with Apple Intelligence on; or use a service."), k.c.danger.fg),
            None => (String::new(), k.c.text_muted),
        };
        if !words.is_empty() {
            card = card.child(text(words).font(k.ty.text_xsmall).color(color).wrap());
        }
    } else {
        if p == Provider::Custom {
            card = card.child(field(tr!("地址", "Address"), TextInput::new(&s.ai_base_edit).placeholder("https://…/v1").width(Some(360.0))
                .on_edit(|s: &mut State| &mut s.ai_base_edit).on_change(|s: &mut State, _: &mut Tx| s.save_ai_edits()).build(k)));
        }
        card = card
            .child(field("API key", TextInput::new(&s.ai_key_edit).placeholder(tr!("粘贴 key", "Paste the key")).secure().width(Some(360.0))
                .on_edit(|s: &mut State| &mut s.ai_key_edit).on_change(|s: &mut State, _: &mut Tx| s.save_ai_edits()).build(k)))
            .child(field(tr!("模型", "Model"), TextInput::new(&s.ai_model_edit).placeholder(if p.default_model().is_empty() { tr!("模型名", "Model name") } else { p.default_model() }).width(Some(360.0))
                .on_edit(|s: &mut State| &mut s.ai_model_edit).on_change(|s: &mut State, _: &mut Tx| s.save_ai_edits()).build(k)))
            .child(text(trf!("点「总结」时，那个聊天的未读消息会发给 {}。不填模型就用它便宜的那个。key 存在加密缓存里。", "When you press Summarize, that chat's unread messages go to {}. With no model set, its affordable one is used. The key is kept in the encrypted cache.", p.vendor())).font(k.ty.text_xsmall).color(k.c.danger.fg).wrap());
    }
    card = card.child(el().h(1.0).w_full().fill(k.c.border_base))
        .child(setting(k, tr!("语音转文字", "Voice to text"), tr!("语音消息下面显示文字；托管的 agent 也能读到。", "Voice messages show their words; agents looking after a chat read them too."),
            Switch::new(s.prefs.stt_on).on_toggle(|s: &mut State| s.set_prefs(|p| p.stt_on = !p.stt_on)).build(k)));
    if s.prefs.stt_on {
        let stt = s.prefs.stt;
        card = card.child(row().w_full().gap(12.0).center_y()
            .child(text(tr!("转文字用", "Transcribed by")).font(k.ty.small).color(k.c.text_muted).w(96.0))
            .child(SegmentedControl::new(&[tr!("本机", "This Mac"), "Grok"], Some(usize::from(stt == Stt::Grok))).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| { s.set_prefs(|p| p.stt = if i == 1 { Stt::Grok } else { Stt::Local }); s.load_ai_edits() })
                .build(k)));
        let hint = if stt == Stt::Local {
            tr!("收到就转，离线、免费，约 1 秒；会自动判断是中文还是英文。", "Transcribed as they arrive: offline, free, about a second; Chinese or English, it works out which.")
        } else {
            tr!("点语音下的「转文字」才转；那条语音会发给 xAI。", "Only when you press Transcribe under a voice message; that message goes to xAI.")
        };
        card = card.child(text(hint).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
        if stt == Stt::Grok && p != Provider::Grok {
            card = card.child(field(tr!("xAI 的 key", "xAI key"), TextInput::new(&s.stt_key_edit).placeholder(tr!("粘贴 key", "Paste the key")).secure().width(Some(360.0))
                .on_edit(|s: &mut State| &mut s.stt_key_edit).on_change(|s: &mut State, _: &mut Tx| s.save_ai_edits()).build(k)));
        }
    }
    card
}

/// AI: whether agents on this Mac may reach sr, which chats they see, and whether their
/// messages go without asking.
fn ai(s: &State, k: &Kit, body: El) -> El {
    let mut access = card(k)
        .child(setting(k, tr!("让 AI agent 帮你处理 Signal", "Let AI agents help with Signal"), tr!("用你这台 Mac 上已经在用的 Claude Code、Codex 或 Antigravity。只在这台 Mac 上，sr 开着时才行。", "With the Claude Code, Codex or Antigravity you already use on this Mac. This Mac only, while sr is open."),
            Switch::new(s.prefs.agent_on).on_toggle(|s: &mut State| { let on = !s.prefs.agent_on; s.set_agent_on(on) }).build(k)));
    if s.prefs.agent_on {
        if let Some(e) = &s.agent.error {
            access = access.child(text(trf!("没能打开连接：{e}", "Couldn't open the connection: {e}")).font(k.ty.text_xsmall).color(k.c.danger.fg).wrap_anywhere());
        }
        access = access.child(el().h(1.0).w_full().fill(k.c.border_base)).child(uses(k)).child(el().h(1.0).w_full().fill(k.c.border_base)).child(agents(s, k));
    }
    let mut body = body.child(features(s, k)).child(access);
    if !s.prefs.agent_on {
        return body;
    }
    let all = s.prefs.agent_all;
    let mut chats = card(k)
        .child(setting(k, tr!("能看的聊天", "Chats they see"), if all { tr!("所有聊天，包括以后新开的。", "Every chat, new ones too.") } else { tr!("只有你选的。", "Only those you pick.") },
            SegmentedControl::new(&[tr!("选中的聊天", "Chosen chats"), tr!("全部聊天", "All chats")], Some(usize::from(all))).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.agent_all = i == 1))
                .build(k)));
    if !all {
        let mut chips = row().w_full().gap(6.0).wrap();
        for key in &s.prefs.agent_chats {
            let title = s.threads.iter().find(|t| t.key == *key).map(|t| s.title_of(&t.key, &t.title)).unwrap_or_else(|| tr!("（不在列表里的聊天）", "(a chat not in the list)").into());
            let key = key.clone();
            let label = trf!("不再分享 {title}", "Stop sharing {title}");
            chips = chips.child(row().gap(6.0).center_y().pl(12.0).pr(6.0).h(30.0).radius(15.0).fill(k.c.bg_button_neutral)
                .child(text(title).font(k.ty.small).color(k.c.text_base))
                .child(el().size(20.0, 20.0).radius(10.0).center().hover(k.c.hover).role("button").label(label.clone()).help(label).focusable(true)
                    .on_press(move |s: &mut State| s.set_agent_chat(&key, false))
                    .child(rune::icon(&icons::CLOSE, 12.0).color(k.c.text_muted))));
        }
        chips = chips.child(row().center_y().px(12.0).h(30.0).radius(15.0).border(1.0, k.c.border_base).hover(k.c.hover)
            .role("button").label(tr!("添加聊天…", "Add chats…")).focusable(true)
            .on_press(|s: &mut State| { s.forward_query.clear(); s.agent_pick = true })
            .child(text(tr!("添加聊天…", "Add chats…")).font(k.ty.small).color(k.c.text_base)));
        chats = chats.child(chips);
    }
    let auto = s.prefs.agent_auto_send;
    let hint = if auto {
        tr!("开着：agent 发的消息直接发出，不再问你。对方看到的就是你发的。", "On: what agents send goes at once, without asking you. The other side sees it as yours.")
    } else {
        tr!("关着：agent 要发的消息先放在 Agent 对话里，你点「发送」才发。", "Off: what agents want to send waits in the Agent chat until you press Send.")
    };
    let mut words = col().grow(1.0).min_w(0.0).gap(2.0)
        .child(text(tr!("让 agent 直接发，不用我确认", "Let agents send without asking me")).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(hint).font(k.ty.text_xsmall).color(if auto { k.c.danger.fg } else { k.c.text_muted }).wrap());
    words = words.min_w(0.0);
    let send = card(k).child(row().w_full().gap(16.0).center_y().child(words)
        .child(Switch::new(auto).on_toggle(|s: &mut State| s.set_prefs(|p| p.agent_auto_send = !p.agent_auto_send)).build(k)));
    let log = card(k).child(setting(k, tr!("Agent 对话", "Agent chat"), tr!("agent 读过什么、发过什么，都记在聊天列表最上面的 Agent 对话里。", "What agents read and sent is written in the Agent chat at the top of the list."),
        row().gap(8.0)
            .child(Button::new(tr!("清空记录", "Clear")).variant(ButtonVariant::Outline).on_press(|s: &mut State| s.agent.clear()).build(k))
            .child(Button::new(tr!("打开", "Open")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.select(crate::agent::KEY)).build(k))));
    let tended = super::tend::settings_card(s, k, card(k));
    body = body.child(chats).child(send).child(tended).child(log);
    body
}

/// Calls: whether they ring here, their sounds, the devices, and relaying (Signal Desktop's
/// Settings > Calls).
fn calls(s: &State, k: &Kit, body: El) -> El {
    let ring = card(k)
        .child(setting(k, tr!("启用来电", "Enable incoming calls"), tr!("关闭后，打给你的电话不在这台 Mac 上响铃，只在聊天里留下未接来电。手机照常响铃。", "Off: calls to you don't ring on this Mac; the chat shows them as missed. Your phone still rings."),
            Switch::new(s.prefs.incoming_calls).on_toggle(|s: &mut State| s.set_prefs(|p| p.incoming_calls = !p.incoming_calls)).build(k)))
        .child(setting(k, tr!("播放通话铃声", "Play calling sounds"), tr!("来电铃声，以及呼叫时对方响铃的回铃音。", "The ringtone for calls coming in, and the ringback while a call you made rings."),
            Switch::new(s.prefs.call_sounds).on_toggle(|s: &mut State| s.set_prefs(|p| p.call_sounds = !p.call_sounds)).build(k)));
    let mut devices = card(k).child(text(tr!("设备", "Devices")).font(k.ty.ui_medium).color(k.c.text_base));
    match &s.call_devices {
        Some(Ok(d)) => {
            devices = devices
                .child(setting(k, tr!("麦克风", "Microphone"), "", device_select(s, k, d, "mic").trigger(k)))
                .child(setting(k, tr!("扬声器", "Speakers"), "", device_select(s, k, d, "speaker").trigger(k)))
                .child(setting(k, tr!("摄像头", "Camera"), "", device_select(s, k, d, "camera").trigger(k)));
        }
        Some(Err(e)) => devices = devices.child(text(trf!("无法列出设备：{e}", "Couldn't list the devices: {e}")).font(k.ty.text_xsmall).color(k.c.text_muted).wrap_anywhere()),
        None => devices = devices.child(text(tr!("正在查找设备…", "Finding devices…")).font(k.ty.text_xsmall).color(k.c.text_muted)),
    }
    devices = devices.child(text(tr!("在通话中也可以随时切换。拔掉选中的设备后，通话改用系统默认设备。", "You can switch during a call too. If the chosen one is unplugged, calls use the system's.")).font(k.ty.text_xsmall).color(k.c.text_muted).wrap());
    let relay = card(k)
        .child(setting(k, tr!("始终中继通话", "Always relay calls"), tr!("所有通话都经 Signal 的服务器中转，对方看不到你的 IP 地址，通话质量可能略降。还没接受的陌生人来电总是中继。只对这台设备生效。", "Relay every call through Signal's servers, so the other side never sees your IP address; call quality may drop a little. Calls with people you haven't accepted are always relayed. For this device only."),
            Switch::new(s.prefs.always_relay_calls).on_toggle(|s: &mut State| s.set_prefs(|p| p.always_relay_calls = !p.always_relay_calls)).build(k)));
    body.child(ring).child(devices).child(relay)
}

/// The microphone, speakers or camera list of Settings > Calls (`which`: "mic", "speaker",
/// "camera"), by name; the system's default is marked so.
fn device_select(s: &State, k: &Kit, d: &crate::call::Devices, which: &'static str) -> Select {
    let _ = k;
    let (all, current, default) = match which {
        "mic" => (&d.inputs, &d.input, &d.default_input),
        "speaker" => (&d.outputs, &d.output, &d.default_output),
        _ => (&d.cameras, &d.camera, &d.default_camera),
    };
    let named: Vec<&crate::call::Device> = crate::call::Devices::named(all).collect();
    let names: Vec<String> = named.iter().map(|x| if default.as_deref() == Some(x.id.as_str()) { trf!("{}（默认）", "{} (default)", x.name) } else { x.name.clone() }).collect();
    let chosen = named.iter().position(|x| current.as_deref() == Some(x.id.as_str())).map(|i| names[i].clone());
    let ids: Vec<String> = named.iter().map(|x| x.id.clone()).collect();
    let labels = names.clone();
    Select::new(format!("device-{which}"), &names)
        .appearance(SelectAppearance::Field)
        .width(260.0)
        .menu_width(300.0)
        .current(chosen.as_deref())
        .placeholder(tr!("无可用设备", "No devices available"))
        .open(s.device_select == Some(which))
        .on_toggle(move |s: &mut State| s.device_select = if s.device_select == Some(which) { None } else { Some(which) })
        .on_close(|s: &mut State| s.device_select = None)
        .on_choose(move |s: &mut State, name: &str, _: &mut Tx| {
            s.device_select = None;
            if let Some(i) = labels.iter().position(|l| l == name) {
                match which {
                    "camera" => s.pick_call_camera(&ids[i]),
                    _ => s.pick_call_device(which == "mic", &ids[i]),
                }
            }
        })
}

/// Settings' popups: the open device list of Settings > Calls.
pub fn layer(s: &State, k: &Kit) -> Vec<El> {
    let mut layer = Vec::new();
    if s.settings_page == SettingsPage::Calls
        && let (Some(which), Some(Ok(d))) = (s.device_select, &s.call_devices)
    {
        let _ = device_select(s, k, d, which).build(k, &mut layer);
    }
    layer
}

fn about(s: &State, k: &Kit, body: El) -> El {
    use crate::UpdateState as U;
    // Updates from the project's GitHub releases.
    let (status, action): (String, Option<El>) = match &s.update {
        U::Idle => (tr!("会在启动后和每 6 小时自动检查一次", "Checked after launch and every 6 hours").into(), Some(Button::new(tr!("检查更新", "Check for updates")).variant(ButtonVariant::Outline).on_press(|s: &mut State| s.check_update(true)).build(k))),
        U::Checking => (tr!("正在检查…", "Checking…").into(), None),
        U::UpToDate => (trf!("已是最新版本（{}）", "Up to date ({})", crate::update::current()), Some(Button::new(tr!("检查更新", "Check for updates")).variant(ButtonVariant::Outline).on_press(|s: &mut State| s.check_update(true)).build(k))),
        U::Available(r) => {
            let r2 = r.clone();
            (trf!("有新版本 {}", "Version {} is available", r.version), Some(Button::new(tr!("下载更新", "Download")).variant(ButtonVariant::Contrast).on_press(move |s: &mut State| s.download_update(r2.clone())).build(k)))
        }
        U::Downloading(v) => (trf!("正在下载 {v}…", "Downloading {v}…"), None),
        U::Ready { version, .. } => (trf!("{version} 已下载，重启后生效", "{version} is ready; restart to finish"), Some(Button::new(tr!("重启并更新", "Restart to update")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.restart_to_update()).build(k))),
        U::Failed(e) => (trf!("更新失败：{e}", "Update failed: {e}"), Some(Button::new(tr!("重试", "Retry")).variant(ButtonVariant::Outline).on_press(|s: &mut State| { s.update = crate::UpdateState::Idle; s.check_update(true) }).build(k))),
    };
    let mut updates = card(k).child(setting(k, tr!("软件更新", "Software update"), &status, action.unwrap_or_else(el)));
    if let U::Ready { notes, .. } | U::Available(crate::update::Release { notes, .. }) = &s.update
        && !notes.is_empty()
    {
        updates = updates.child(col().px(14.0).pb(12.0).child(text(crate::update::notes_for(notes, crate::i18n::en())).font(k.ty.small).color(k.c.text_muted).wrap()));
    }
    let updates = updates.child(setting(k, tr!("自动下载更新", "Download updates automatically"), tr!("有新版本时在后台下载并校验，重启时安装。", "Downloads and checks new versions in the background; they install on restart."),
        Switch::new(s.prefs.auto_update).on_toggle(|s: &mut State| s.set_prefs(|p| p.auto_update = !p.auto_update)).build(k)));
    body.child(
        card(k)
            .child(row().gap(12.0).center_y()
                .child(rune::icon(&icons::CHATS, 28.0).color(k.c.text_base))
                .child(text("sr").font(crate::ui::ts(18.0, 700.0)).color(k.c.text_base)))
            .child(info(k, tr!("版本", "Version"), env!("CARGO_PKG_VERSION").into()))
            .child(info(k, tr!("组成", "Built with"), tr!("presage（Signal 协议，AGPL-3.0）+ Rune（界面，MIT）", "presage (Signal protocol, AGPL-3.0) + Rune (UI, MIT)").into()))
            .child(info(k, tr!("许可", "License"), "AGPL-3.0-only".into()))
            .child(info(k, tr!("声明", "Notice"), tr!("自用的非官方客户端，与 Signal Messenger LLC 无关。", "An unofficial client for personal use, not affiliated with Signal Messenger LLC.").into())),
    )
    .child(updates)
}

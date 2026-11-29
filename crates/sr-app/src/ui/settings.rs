//! Settings: category list on the left, the chosen page on the right.

use rune::{Color, El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, Switch, TextInput};

use super::avatar::avatar;
use super::{TITLEBAR, icons};
use crate::prefs::{Preview, Theme};
use crate::{SettingsPage, State};

const PAGES: &[(SettingsPage, &str)] = &[
    (SettingsPage::Account, "账户与设备"),
    (SettingsPage::General, "通用"),
    (SettingsPage::Notifications, "提醒"),
    (SettingsPage::Appearance, "外观"),
    (SettingsPage::Chats, "聊天"),
    (SettingsPage::Privacy, "隐私与安全"),
    (SettingsPage::About, "关于"),
];

pub fn page(s: &State, k: &Kit) -> El {
    row().grow(1.0).h_full().min_w(0.0).child(nav(s, k)).child(
        col().grow(1.0).h_full().min_w(0.0).fill(k.c.page)
            .child(row().h(TITLEBAR).w_full().window_drag())
            .child(col().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).items_center().child(detail(s, k))),
    )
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
        .child(avatar(k, &s.account.aci, "我", false, 44.0, s.avatars.get("me")))
        .child(
            col().min_w(0.0).gap(2.0)
                .child(text("本机 · sr (Mac)").font(crate::ui::ts(14.0, 650.0)).color(k.c.text_base))
                .child(text(masked(&s.account.number)).font(k.ty.text_xsmall).color(k.c.text_muted)),
        );
    let mut list = col().gap(2.0).pt(8.0);
    for (p, label) in PAGES {
        let p = *p;
        let active = s.settings_page == p;
        list = list.child(
            row().mx(8.0).px(12.0).py(9.0).radius(10.0).hover(k.c.hover)
                .fill(if active { k.c.pressed } else { Color::TRANSPARENT })
                .role("button").label(label.to_string()).focusable(true)
                .on_press(move |s: &mut State| {
                    s.settings_page = p;
                    s.unlink_armed = false;
                    s.relink_armed = false;
                })
                .child(text(*label).font(k.ty.ui_medium).color(k.c.text_base)),
        );
    }
    col().w(320.0).h_full().fill(k.c.bg_base)
        .child(row().h(TITLEBAR).px(20.0).center_y().window_drag().child(text("设置").font(crate::ui::ts(17.0, 700.0)).color(k.c.text_base)))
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
    let title = PAGES.iter().find(|(p, _)| *p == s.settings_page).map(|(_, l)| *l).unwrap_or("");
    let mut body = col().w(640.0).gap(14.0).pb(40.0)
        .child(text(title).font(crate::ui::ts(20.0, 700.0)).color(k.c.text_base).pb(4.0));
    body = match s.settings_page {
        SettingsPage::Account => account(s, k, body),
        SettingsPage::General => general(s, k, body),
        SettingsPage::Notifications => notifications(s, k, body),
        SettingsPage::Appearance => appearance(s, k, body),
        SettingsPage::Chats => chats(s, k, body),
        SettingsPage::Privacy => privacy(s, k, body),
        SettingsPage::About => about(s, k, body),
    };
    if !s.settings_note.is_empty() {
        body = body.child(text(s.settings_note.clone()).font(k.ty.text_xsmall).color(k.c.text_muted));
    }
    body
}

fn account(s: &State, k: &Kit, body: El) -> El {
    let store = crate::backend::store_path();
    let size: u64 = std::fs::read_dir(store.parent().unwrap_or(&store))
        .map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("presage.db3")).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0);
    let unlink = Button::new(if s.unlink_armed { "再点一次确认解除关联" } else { "解除关联并退出" })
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
                    .child(field("名字", g, |s| &mut s.profile_edit.as_mut().expect("editing").0))
                    .child(field("姓氏（可不填）", f, |s| &mut s.profile_edit.as_mut().expect("editing").1))
                    .child(field("简介", a, |s| &mut s.profile_edit.as_mut().expect("editing").2))
                    .child(row().gap(8.0).justify_end()
                        .child(Button::new("取消").variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.profile_edit = None).build(k))
                        .child(Button::new("保存").variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.save_profile()).build(k))),
            )
        }
        (None, p) => {
            let (name, about) = match p {
                Some((g, f, a, e)) => (format!("{g} {f}").trim().to_string(), format!("{e} {a}").trim().to_string()),
                None => ("正在读取…".to_string(), String::new()),
            };
            // Click the face: a new photo, or none.
            let has_photo = s.avatars.contains_key("me");
            let face = el().key("my-face").radius(28.0).role("button").label("更换头像").help("更换头像").focusable(true)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    let mut menu = rune::PopupMenu::new().item(rune::PopupItem::new("pick", "选择照片…").symbol("photo"));
                    if has_photo {
                        menu = menu.item(rune::PopupItem::new("remove", "移除头像").symbol("trash"));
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
            words = words.child(text(if about.is_empty() { "添加简介".to_string() } else { about }).font(k.ty.small).color(k.c.text_muted).wrap());
            card(k).child(
                row().px(14.0).py(12.0).gap(14.0).center_y().child(face).child(words)
                    .child(Button::new("编辑").variant(ButtonVariant::Outline).on_press(|s: &mut State| s.edit_profile()).build(k)),
            )
        }
    };
    body.child(profile).child(
        card(k)
            .child(info(k, "设备名", "sr (Mac)".into()))
            .child(info(k, "设备编号", if s.account.device_id > 0 { s.account.device_id.to_string() } else { "—".into() }))
            .child(info(k, "手机号", masked(&s.account.number)))
            .child(info(k, "账号 ID", s.account.aci.clone()))
            .child(info(k, "连接", s.status.clone())),
    )
    .child(
        card(k)
            .child(info(k, "本地库", store.display().to_string()))
            .child(info(k, "大小", crate::model::human_size(size.min(u64::from(u32::MAX)) as u32)))
            .child(info(k, "会话 / 联系人", format!("{} / {}", s.threads.len(), s.contacts.len()))),
    )
    .child(
        card(k)
            .child(setting(k, "转移历史消息", "解除关联后重启并重新扫码；扫码后在手机上选「转移消息记录」，手机会把历史打包发过来。本地库先归档到 _Archive。",
                Button::new(if s.relink_armed { "再点一次：解除关联并重新扫码" } else { "重新关联并转移历史" })
                    .variant(if s.relink_armed { ButtonVariant::Danger } else { ButtonVariant::Outline })
                    .on_press(|s: &mut State| s.relink_with_history())
                    .build(k)))
            .child(setting(k, "解除关联", "从你的账号里移除这台设备。本地库会归档到 _Archive（不删除），下次启动需要重新扫码。", unlink)),
    )
}

fn general(s: &State, k: &Kit, body: El) -> El {
    let bundled = crate::prefs::bundle_path();
    let mut c = card(k)
        .child(setting(k, "开机启动", "登录 macOS 后在后台打开 sr，开始收消息。",
            Switch::new(s.prefs.launch_at_login).on_toggle(|s: &mut State| { let on = !s.prefs.launch_at_login; s.set_launch_at_login(on) }).build(k)))
        .child(setting(k, "关闭窗口后留在菜单栏", "关掉窗口时 sr 继续在后台运行、收消息和发通知；从菜单栏或 Dock 再打开。关闭此项则关窗即退出。",
            Switch::new(s.prefs.close_to_menubar).on_toggle(|s: &mut State| s.set_prefs(|p| p.close_to_menubar = !p.close_to_menubar)).build(k)))
        .child(setting(k, "菜单栏图标", "在菜单栏显示 sr 图标和未读数，点击打开窗口。",
            Switch::new(s.prefs.menubar_icon).on_toggle(|s: &mut State| { let on = !s.prefs.menubar_icon; s.set_menubar_icon(on) }).build(k)));
    c = c.child(info(k, "运行方式", match bundled {
        Some(p) => format!("已安装的应用：{}", p.display()),
        None => "开发版可执行文件（通知和开机启动需要用 scripts/install-app.sh 安装成 sr.app）".into(),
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
        .child(setting(k, "系统通知", "窗口不在前台、或不是当前会话时，新消息弹出通知。点通知直接打开那个会话。",
            Switch::new(s.prefs.notify).on_toggle(|s: &mut State| s.set_prefs(|p| p.notify = !p.notify)).build(k)))
        .child(setting(k, "通知显示", "", SegmentedControl::new(&["名字和内容", "只显示名字", "都不显示"], Some(preview)).fit()
            .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.notify_preview = [Preview::NameAndText, Preview::NameOnly, Preview::Nothing][i]))
            .build(k)))
        .child(setting(k, "提示音", "",
            Switch::new(s.prefs.notify_sound).on_toggle(|s: &mut State| s.set_prefs(|p| p.notify_sound = !p.notify_sound)).build(k)))
        .child(setting(k, "Dock 未读数", "在 Dock 图标上显示未读消息数。",
            Switch::new(s.prefs.dock_badge).on_toggle(|s: &mut State| s.set_prefs(|p| p.dock_badge = !p.dock_badge)).build(k)))
        .child(setting(k, "测试", "", Button::new("发一条测试通知").on_press(|s: &mut State| s.test_notification()).build(k)));
    if !available {
        c = c.child(text("⚠️ 当前不能发通知：macOS 只给打包好的应用发通知。运行 scripts/install-app.sh 安装成 ~/Applications/sr.app 后从那里启动。")
            .font(k.ty.text_xsmall).color(k.c.warning.fg).wrap());
    }
    body.child(c)
}

fn appearance(s: &State, k: &Kit, body: El) -> El {
    let theme = match s.prefs.theme {
        Theme::System => 0,
        Theme::Light => 1,
        Theme::Dark => 2,
    };
    const SCALES: [f32; 4] = [0.9, 1.0, 1.15, 1.3];
    let scale = SCALES.iter().position(|v| (*v - s.prefs.text_scale).abs() < 0.01).unwrap_or(1);
    body.child(
        card(k)
            .child(setting(k, "主题", "", SegmentedControl::new(&["跟随系统", "浅色", "深色"], Some(theme)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.theme = [Theme::System, Theme::Light, Theme::Dark][i]))
                .build(k)))
            .child(setting(k, "聊天字号", "消息和会话列表的文字大小。", SegmentedControl::new(&["小", "标准", "大", "特大"], Some(scale)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.text_scale = SCALES[i]))
                .build(k))),
    )
}

fn chats(s: &State, k: &Kit, body: El) -> El {
    body.child(
        card(k)
            .child(setting(k, "⌘回车发送", "打开后回车换行、⌘回车发送；关闭时回车发送、Shift+回车换行。",
                Switch::new(s.prefs.cmd_enter_sends).on_toggle(|s: &mut State| s.set_prefs(|p| p.cmd_enter_sends = !p.cmd_enter_sends)).build(k)))
            .child(setting(k, "拼写检查", "在输入框里标出拼错的英文单词。",
                Switch::new(s.prefs.spellcheck).on_toggle(|s: &mut State| s.set_prefs(|p| p.spellcheck = !p.spellcheck)).build(k)))
            .child(setting(k, "自动下载图片和贴纸", "关闭后需要点一下才加载，省流量。",
                Switch::new(s.prefs.auto_download_images).on_toggle(|s: &mut State| s.set_prefs(|p| p.auto_download_images = !p.auto_download_images)).build(k))),
    )
    .child(
        card(k)
            .child(info(k, "附件缓存", format!("{} · 加密保存在本机，重启后不用重新下载", crate::model::human_size(crate::cache::size().min(u64::from(u32::MAX)) as u32))))
            .child(info(k, "位置", crate::cache::dir().display().to_string())),
    )
}

fn privacy(s: &State, k: &Kit, body: El) -> El {
    const MINUTES: [u32; 5] = [0, 1, 5, 15, 60];
    let after = MINUTES.iter().position(|m| *m == s.prefs.lock_after_min).unwrap_or(2);
    let mut lock = card(k).child(setting(k, "应用锁", "启动时、以及离开窗口一段时间后，要求输入本地库口令。",
        Switch::new(s.prefs.app_lock).on_toggle(|s: &mut State| s.set_prefs(|p| p.app_lock = !p.app_lock)).build(k)));
    if s.prefs.app_lock {
        lock = lock
            .child(setting(k, "离开多久后锁定", "", SegmentedControl::new(&["立即", "1 分钟", "5 分钟", "15 分钟", "1 小时"], Some(after)).fit()
                .on_pick(|s: &mut State, i, _: &mut Tx| s.set_prefs(|p| p.lock_after_min = MINUTES[i]))
                .build(k)))
            .child(setting(k, "立即锁定", "", Button::new("锁定").on_press(|s: &mut State| s.lock_now()).build(k)));
    }
    let keychain = if s.keychain_saved {
        card(k).child(setting(k, "钥匙串自动解锁", "口令保存在 macOS 钥匙串里，启动时自动解锁（开了应用锁时仍会要求输入）。",
            Button::new("从钥匙串移除").on_press(|s: &mut State| s.forget_passphrase()).build(k)))
    } else {
        card(k)
            .child(setting(k, "钥匙串自动解锁", "未开启：每次启动都要输入口令。输入口令保存到钥匙串即可开启。", el()))
            .child(
                row().gap(10.0).center_y()
                    .child(TextInput::new(&s.keychain_edit).placeholder("本地库口令").secure().width(Some(260.0))
                        .on_edit(|s: &mut State| &mut s.keychain_edit)
                        .on_submit(|s: &mut State, _: &mut Tx| s.save_passphrase())
                        .build(k))
                    .child(Button::new("保存到钥匙串").variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.save_passphrase()).build(k)),
            )
    };
    let receipts = card(k)
        .child(setting(k, "发送已读回执", "看过消息后告诉对方。和手机上的设置同步，在这里改也会改到手机。",
            Switch::new(s.read_receipts).on_toggle(|s: &mut State| { let (r, t) = (!s.read_receipts, s.typing_indicators); s.set_privacy(r, t) }).build(k)))
        .child(setting(k, "输入状态指示", "打字时让对方看到「正在输入…」，也显示对方的输入状态。和手机同步。",
            Switch::new(s.typing_indicators).on_toggle(|s: &mut State| { let (r, t) = (s.read_receipts, !s.typing_indicators); s.set_privacy(r, t) }).build(k)));
    body.child(lock).child(keychain).child(receipts)
}

fn about(s: &State, k: &Kit, body: El) -> El {
    use crate::UpdateState as U;
    // Updates from the project's GitHub releases.
    let (status, action): (String, Option<El>) = match &s.update {
        U::Idle => ("会在启动后和每 6 小时自动检查一次".into(), Some(Button::new("检查更新").variant(ButtonVariant::Outline).on_press(|s: &mut State| s.check_update(true)).build(k))),
        U::Checking => ("正在检查…".into(), None),
        U::UpToDate => (format!("已是最新版本（{}）", crate::update::current()), Some(Button::new("检查更新").variant(ButtonVariant::Outline).on_press(|s: &mut State| s.check_update(true)).build(k))),
        U::Available(r) => {
            let r2 = r.clone();
            (format!("有新版本 {}", r.version), Some(Button::new("下载更新").variant(ButtonVariant::Contrast).on_press(move |s: &mut State| s.download_update(r2.clone())).build(k)))
        }
        U::Downloading(v) => (format!("正在下载 {v}…"), None),
        U::Ready { version, .. } => (format!("{version} 已下载，重启后生效"), Some(Button::new("重启并更新").variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.restart_to_update()).build(k))),
        U::Failed(e) => (format!("更新失败：{e}"), Some(Button::new("重试").variant(ButtonVariant::Outline).on_press(|s: &mut State| { s.update = crate::UpdateState::Idle; s.check_update(true) }).build(k))),
    };
    let mut updates = card(k).child(setting(k, "软件更新", &status, action.unwrap_or_else(el)));
    if let U::Ready { notes, .. } | U::Available(crate::update::Release { notes, .. }) = &s.update
        && !notes.is_empty()
    {
        updates = updates.child(col().px(14.0).pb(12.0).child(text(notes.clone()).font(k.ty.small).color(k.c.text_muted).wrap()));
    }
    let updates = updates.child(setting(k, "自动下载更新", "有新版本时在后台下载并校验，重启时安装。",
        Switch::new(s.prefs.auto_update).on_toggle(|s: &mut State| s.set_prefs(|p| p.auto_update = !p.auto_update)).build(k)));
    body.child(
        card(k)
            .child(row().gap(12.0).center_y()
                .child(rune::icon(&icons::CHATS, 28.0).color(k.c.text_base))
                .child(text("sr").font(crate::ui::ts(18.0, 700.0)).color(k.c.text_base)))
            .child(info(k, "版本", env!("CARGO_PKG_VERSION").into()))
            .child(info(k, "组成", "presage（Signal 协议，AGPL-3.0）+ Rune（界面，MIT）".into()))
            .child(info(k, "许可", "AGPL-3.0-only".into()))
            .child(info(k, "声明", "自用的非官方客户端，与 Signal Messenger LLC 无关。".into())),
    )
    .child(updates)
}

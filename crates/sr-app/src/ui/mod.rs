//! Screens: unlock, link (QR), main (nav rail | thread list | conversation) and settings.

mod agent;
mod tend;
mod avatar;
mod calling;
mod chat;
mod chat_menu;
mod details;
mod picker;
pub use picker::STICKER_HOLD;
pub(crate) use picker::shown as picker_shown;
pub use avatar::{Badge, member_colors};
mod icons;
mod msg_menu;
mod settings;
mod sidebar;
pub mod theme;

use rune::{Color, Cx, El, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextInput};

use crate::{Screen, State};

pub const TITLEBAR: f32 = 52.0;
/// Wide enough to hold the macOS traffic lights above it.
const RAIL: f32 = 76.0;

/// The first search result: (key, title, is_contact).
/// The chats in list order, as shown (for ⌘1–9 and stepping through them).
pub fn list_keys(s: &State) -> Vec<String> {
    sidebar::items(s).into_iter().filter_map(|it| match it {
        sidebar::Item::Thread(i) => Some(s.threads[i].key.clone()),
        _ => None,
    }).collect()
}

pub fn first_search_hit(s: &State) -> Option<(String, String, bool)> {
    sidebar::items(s).into_iter().find_map(|it| match it {
        sidebar::Item::Thread(i) => Some((s.threads[i].key.clone(), s.threads[i].title.clone(), false)),
        sidebar::Item::Contact(i) => Some((s.contacts[i].key.clone(), s.contacts[i].title.clone(), true)),
        sidebar::Item::Header(_) => None,
        sidebar::Item::Hit(_) | sidebar::Item::Archived(_) | sidebar::Item::Agent => None,
    })
}

/// The theme's accent: buttons, links, unread counts, the send button.
pub fn accent() -> Color {
    theme::accent()
}

/// The app icon, for `scripts/install-app.sh` (snap at 512 pt × 2 → 1024 px).
fn app_icon(s: &State) -> El {
    // assets/icon.svg, drawn on the macOS icon grid (an 824 pt tile on 1024): the whole canvas.
    match s.images.get("app-icon").filter(|i| i.is_ready()) {
        Some(img) => el().w_full().h_full().pixels(img.pixels()),
        None => el().w_full().h_full(),
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    if s.icon_mode {
        return app_icon(s);
    }
    if s.icons_preview {
        return sidebar::status_preview(s);
    }
    if let Some([w, h]) = cx.layout_size("root") {
        s.window_size.set((w, h));
    }
    s.dark.set(match s.prefs.theme {
        crate::prefs::Theme::System => cx.system_dark(),
        crate::prefs::Theme::Light => false,
        crate::prefs::Theme::Dark => true,
    });
    theme::set(theme::Theme::from_prefs(&s.prefs), s.dark.get());
    let k = kit(s.dark.get());
    let body = match s.screen {
        Screen::Starting => center(&k, text(tr!("正在打开本地库…", "Opening the local store…")).font(k.ty.body).color(k.c.text_muted)),
        Screen::Unlock => unlock(s, &k),
        Screen::Link => link(s, &k),
        Screen::Main if s.locked => locked(s, &k),
        Screen::Main => {
            // The list beside the chat; in a narrow window one of them; or the list put away.
            // A call's screen takes the chat's place (or, made small, floats over it).
            let (list, one) = (s.list_shown(), s.one_column());
            let main = if let Some(call) = calling::screen(s, &k) {
                let mut panes = row().grow(1.0).h_full().min_w(0.0);
                if list && !one && !s.settings_open {
                    panes = panes.child(sidebar::sidebar(s, &k));
                }
                panes.child(call)
            } else if s.settings_open {
                calling::with_pill(s, &k, settings::page(s, &k), 0.0)
            } else {
                let mut panes = row().grow(1.0).h_full().min_w(0.0);
                if list {
                    panes = panes.child(sidebar::sidebar(s, &k));
                }
                if !(list && one) {
                    panes = panes.child(chat::conversation(s, &k));
                }
                let beside = if list && !one { sidebar::WIDTH } else { 0.0 };
                calling::with_pill(s, &k, panes, beside)
            };
            let leading = cx.chrome_insets().leading;
            row().w_full().h_full().child(rail(s, &k, leading)).child(main)
        }
    };
    let main = s.screen == Screen::Main && !s.locked;
    let mut layer = if main && s.mic_needed {
        calling::mic_dialog(s, &k)
    } else if main && s.camera_needed {
        calling::camera_dialog(s, &k)
    } else if main && s.call_device_menu {
        calling::device_menu(s, &k)
    } else if main && s.settings_open && s.device_select.is_some() {
        settings::layer(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.video.is_some() {
        video_viewer(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.viewer.is_some() {
        viewer(s, &k, cx.is_reduced_motion())
    } else if s.screen == Screen::Main && !s.locked && s.confirm_block.is_some() {
        chat_menu::confirm_block(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.chat_menu.is_some() && !s.settings_open {
        chat_menu::layer(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.member_card.is_some() {
        member_card(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.msg_menu.is_some() {
        msg_menu::layer(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.confirm_delete_msg.is_some() {
        msg_menu::confirm_delete(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.forwarding.is_some() {
        forward_dialog(s, &k)
    } else if main && s.settings_open && s.agent_pick {
        agent_chats_dialog(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.info.is_some() {
        info_dialog(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.confirm_delete_chat.is_some() {
        confirm_delete(s, &k)
    } else if main && s.sticker_pack.is_some() {
        picker::pack_dialog(s, &k)
    } else if main && s.relink_ask {
        relink_dialog(&k)
    } else if s.screen == Screen::Main && !s.locked && s.group_edit.is_some() {
        group_edit_dialog(s, &k)
    } else if s.screen == Screen::Main && !s.locked && s.people_pick.is_some() {
        people_dialog(s, &k)
    } else if s.screen == Screen::Main && !s.locked && !s.settings_open {
        picker::layer(s, &k)
    } else {
        Vec::new()
    };
    // A call coming in shows over everything.
    if main && let Some(card) = calling::incoming(s, &k) {
        layer.push(card);
    }
    // ⌘V with no field focused: a copied picture or file still goes to the open chat.
    let root = col().key("root").w_full().h_full().fill(k.c.page).child(body).on_paste_content(|s: &mut State, content: &rune::ClipboardContent, _: &mut Tx| s.paste_outside(content));
    rune_kit::root(root, layer)
}

/// The nav rail sits under the traffic lights: as wide as they need, plus room.
fn rail(s: &State, k: &Kit, leading: f32) -> El {
    let item = |glyph: &'static rune::Icon, label: &str, active: bool| {
        el().size(44.0, 40.0).radius(10.0).center().role("button").label(label.to_string()).focusable(true)
            .fill(if active { k.c.pressed } else { Color::TRANSPARENT })
            .hover(k.c.hover)
            .child(icon(glyph, 22.0).color(if active { k.c.text_base } else { k.c.text_muted }))
    };
    col().w(RAIL.max(leading + 18.0)).h_full().items_center().pt(TITLEBAR).pb(14.0).gap(6.0).fill(k.c.bg_deep).window_drag()
        .child(item(&icons::CHATS, tr!("聊天", "Chats"), !s.settings_open).on_press(|s: &mut State| {
            // Already there: the list comes out if it was put away.
            if !s.settings_open {
                s.show_list();
            }
            s.settings_open = false;
        }))
        // The list is put away: its chats stay at hand here, as faces (in the list's order).
        .child(if !s.settings_open && !s.list_shown() { rail_faces(s) } else { el().grow(1.0) })
        .child(item(&icons::SETTINGS, tr!("设置", "Settings"), s.settings_open).on_press(|s: &mut State| {
            s.settings_open = !s.settings_open;
            s.settings_menu = true;
        }))
}

/// The chats as faces down the rail, each with its unread count; a click opens the chat.
fn rail_faces(s: &State) -> El {
    let order = sidebar::chats(s);
    let keys: Vec<String> = order.iter().map(|i| s.threads[*i].key.clone()).collect();
    let faces = col().key("rail-faces").growth(rune::GrowthSpec::default())
        .virtual_rows(
            order.len(),
            54.0,
            |s: &State, i| sidebar::chats(s).get(i).map(|t| s.threads[*t].key.clone()).unwrap_or_default().into(),
            |s: &State, i| match sidebar::chats(s).get(i) {
                Some(t) => rail_face(s, &s.threads[*t]),
                None => el(),
            },
        )
        .virtual_rows_version(keys);
    col().key("rail-chats").scroll(rune::ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).w_full().child(faces)
}

fn rail_face(s: &State, t: &crate::model::ThreadRow) -> El {
    let k = kit(s.dark.get());
    let title = s.title_of(&t.key, &t.title);
    let on = s.selected.as_deref() == Some(t.key.as_str());
    let key = t.key.clone();
    let mut cell = el().size(58.0, 52.0).radius(12.0).center().role("button").label(title.clone()).help(title.clone()).focusable(true)
        .fill(if on { k.c.pressed } else { Color::TRANSPARENT })
        .hover(k.c.hover)
        .on_press(move |s: &mut State| s.select(&key))
        .child(avatar::badged(avatar::avatar(&k, &t.key, &title, t.is_self, 42.0, s.avatars.get(&t.key)), 42.0, s.badges.get(&t.key), s.dark.get()));
    if t.unread > 0 {
        let fill = if s.is_muted(&t.key) { k.c.text_muted } else { accent() };
        cell = cell.child(el().px(5.0).h(17.0).min_w(17.0).radius(8.5).fill(fill).center().border(2.0, k.c.bg_deep).pin(None, Some(0.0), Some(2.0), None)
            .child(text(if t.unread > 99 { "99+".to_string() } else { t.unread.to_string() }).font(k.ty.text_xsmall_medium).color(theme::ink_on(fill))));
    }
    row().w_full().justify_center().py(1.0).child(cell)
}

fn locked(s: &State, k: &Kit) -> El {
    let field = TextInput::new(&s.lock_edit)
        .placeholder(tr!("本地库口令", "Local store passphrase"))
        .width(Some(300.0))
        .secure()
        .on_edit(|s: &mut State| &mut s.lock_edit)
        .on_submit(|s: &mut State, _: &mut Tx| s.try_unlock_screen())
        .build(k)
        .key("lock");
    let mut card = col().gap(14.0).w(360.0).padding(24.0).radius(14.0).fill(k.c.bg_base).items_center()
        .child(icon(&icons::NOTE, 36.0).color(k.c.text_muted))
        .child(text(tr!("sr 已锁定", "sr is locked")).font(k.ty.body_medium).color(k.c.text_base))
        .child(field)
        .child(Button::new(tr!("解锁", "Unlock")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.try_unlock_screen()).build(k));
    if let Some(e) = &s.lock_error {
        card = card.child(text(e.clone()).font(k.ty.small).color(k.c.danger.fg));
    }
    center(k, card)
}

fn center(k: &Kit, inner: El) -> El {
    // The whole page drags the window: there is no other titlebar on these screens.
    col().w_full().h_full().center().fill(k.c.page).window_drag().child(inner)
}

fn unlock(s: &State, k: &Kit) -> El {
    let field = TextInput::new(&s.passphrase)
        .placeholder(if s.new_store { tr!("设一个口令（至少 8 位）", "Choose a passphrase (8+ characters)") } else { tr!("本地库口令", "Local store passphrase") })
        .width(Some(320.0))
        .secure()
        .revealed(s.show_passphrase)
        .on_edit(|s: &mut State| &mut s.passphrase)
        .on_submit(|s: &mut State, _: &mut Tx| {
            if s.new_store { s.confirm.focused = true } else { s.unlock() }
        })
        .build(k)
        .key("passphrase");
    let (title, hint, action) = if s.new_store {
        (tr!("设置本地库口令", "Set a local store passphrase"), tr!("首次使用：消息和密钥会存在本机的加密数据库里。口令用来加密它，丢了就只能重新关联。", "First run: messages and keys live in an encrypted database on this Mac. The passphrase encrypts it; lose it and you'll have to link again."), tr!("创建并继续", "Create and continue"))
    } else {
        (tr!("解锁本地加密库", "Unlock the local store"), tr!("消息和密钥存在本机的加密数据库里。输入创建时设的口令。", "Messages and keys live in an encrypted database on this Mac. Enter the passphrase you chose."), tr!("解锁", "Unlock"))
    };
    let mut card = col().gap(14.0).w(380.0).padding(24.0).radius(14.0).fill(k.c.bg_base)
        .child(text(title).font(k.ty.body_medium).color(k.c.text_base))
        .child(text(hint).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(field);
    if s.new_store {
        card = card.child(
            TextInput::new(&s.confirm)
                .placeholder(tr!("再输一遍", "Enter it again"))
                .width(Some(320.0))
                .secure()
                .revealed(s.show_passphrase)
                .on_edit(|s: &mut State| &mut s.confirm)
                .on_submit(|s: &mut State, _: &mut Tx| s.unlock())
                .build(k)
                .key("confirm"),
        );
    }
    card = card
        .child(Switch::new(s.show_passphrase).label(tr!("显示口令", "Show passphrase")).on_toggle(|s: &mut State| s.show_passphrase = !s.show_passphrase).build(k))
        .child(Switch::new(s.remember).label(tr!("记在钥匙串里，下次自动解锁", "Keep it in the Keychain to unlock next time")).on_toggle(|s: &mut State| s.remember = !s.remember).build(k))
        .child(
            Button::new(if s.unlocking { tr!("处理中…", "Working…") } else { action })
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut State| s.unlock())
                .build(k),
        );
    if let Some(e) = &s.unlock_error {
        card = card.child(text(e.clone()).font(k.ty.small).color(k.c.danger.fg).wrap());
    }
    center(k, card)
}

fn link(s: &State, k: &Kit) -> El {
    let mut card = col().gap(14.0).padding(24.0).radius(14.0).fill(k.c.bg_base).items_center()
        .child(text(tr!("关联到你的 Signal 账号", "Link your Signal account")).font(k.ty.body_medium).color(k.c.text_base))
        .child(text(tr!("手机 Signal → 设置 → 已关联设备 → 关联新设备，扫下面的码。想带上历史消息，扫码后在手机上选「转移消息记录」。", "On your phone: Signal → Settings → Linked devices → Link new device, then scan this code. To bring your history, choose “Transfer message history” after scanning.")).font(k.ty.small).color(k.c.text_muted).wrap().max_w(380.0));
    card = match (&s.qr, &s.link_failed) {
        // Each code lives 90 s (the server's limit) and a new one follows: scanned, it is to be
        // confirmed on the phone within that.
        (Some(modules), _) => card.child(qr(modules))
            .child(text(tr!("每个码 90 秒内有效，过期会自动换新。扫码后请尽快在手机上确认。", "Each code works for 90 seconds, then a new one shows. Confirm on your phone soon after scanning.")).font(k.ty.text_xsmall).color(k.c.text_muted).wrap().max_w(360.0)),
        // The codes expired unscanned (each lives 90 s; a few came in turn): another on asking.
        (None, Some(None)) => card.child(Button::new(tr!("刷新二维码", "Refresh code")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.start_link()).build(k)),
        // It failed: Signal's words, what went wrong, and a retry.
        (None, Some(Some(e))) => card
            .child(text(tr!("无法加载此二维码。请检查您的网络连接并重试。", "The QR code couldn't load. Check your connection and try again.")).font(k.ty.small).color(k.c.text_base).wrap().max_w(360.0))
            .child(text(e.clone()).font(k.ty.text_xsmall).color(k.c.text_muted).wrap_anywhere().max_w(360.0))
            .child(Button::new(tr!("重试", "Retry")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.start_link()).build(k)),
        (None, None) if s.linking => card.child(text(s.status.clone()).font(k.ty.small).color(k.c.text_muted).wrap().max_w(360.0)),
        (None, None) => card.child(Button::new(tr!("生成关联二维码", "Show a linking code")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.start_link()).build(k)),
    };
    center(k, card)
}

/// QR modules as black runs on white, one element per run.
fn qr(modules: &[Vec<bool>]) -> El {
    const M: f32 = 5.0;
    const QUIET: f32 = 4.0 * M;
    let mut grid = col().padding(QUIET).fill(Color::WHITE).radius(8.0);
    for line in modules {
        let mut r = row().h(M);
        let mut x = 0;
        while x < line.len() {
            let dark = line[x];
            let start = x;
            while x < line.len() && line[x] == dark {
                x += 1;
            }
            r = r.child(el().w((x - start) as f32 * M).h(M).fill(if dark { Color::BLACK } else { Color::WHITE }));
        }
        grid = grid.child(r);
    }
    grid
}

/// The colour of Signal's "official chat" badge.
pub fn official_blue() -> rune::Color {
    rune::oklch(0.62, 0.2, 272.0)
}

/// A title with the official badge after it (Note to Self, as Signal marks it).
pub fn official_title(title: El, size: f32) -> El {
    // Icons take one tint, so the white tick is a second layer over the blue seal.
    let badge = el().size(size, size)
        .child(rune::icon(&icons::OFFICIAL, size).color(official_blue()).absolute(0.0, 0.0))
        .child(rune::icon(&icons::OFFICIAL_TICK, size).color(Color::WHITE).absolute(0.0, 0.0));
    row().gap(5.0).center_y().min_w(0.0).child(title).child(badge)
}

/// Chinese in Heiti SC, Latin in Inter. Rune can't draw PingFang (Signal Desktop's Chinese
/// font: Apple's `hvgl` outlines), and its stand-in, Hiragino Sans GB, centres full-width
/// ？ and ！ small; Heiti SC is PingFang's predecessor and sets them as PingFang does.
pub const UI_FAMILY: rune::Family = rune::Family::Named("Inter, Heiti SC");

/// A text style in the app's families. Heiti SC comes in Light and Medium only, and a regular
/// weight would match Medium: regular text asks for 300, which takes Heiti Light and (Inter
/// having no Light) Inter Regular.
pub const fn ts(size: f32, weight: f32) -> rune::TextStyle {
    rune::TextStyle::new(size, if weight < 450.0 { 300.0 } else { weight }).family(UI_FAMILY)
}

fn cjk(t: rune::TextStyle) -> rune::TextStyle {
    if !matches!(t.family, rune::Family::Sans) {
        return t;
    }
    rune::TextStyle { weight: if t.weight < 450.0 { 300.0 } else { t.weight }, family: UI_FAMILY, ..t }
}

/// The kit with the app's families in every text style (mono stays mono).
pub fn kit(dark: bool) -> Kit {
    let mut k = theme::kit(dark);
    let ty = &mut k.ty;
    for t in [
        &mut ty.ui, &mut ty.ui_medium, &mut ty.ui_compact, &mut ty.small, &mut ty.small_medium, &mut ty.body,
        &mut ty.body_medium, &mut ty.text_small, &mut ty.text_small_medium, &mut ty.text_xsmall, &mut ty.text_xsmall_medium,
    ] {
        *t = cjk(*t);
    }
    k
}

/// The photo viewer over everything: dark backdrop, the zoomable image with its zoom bar, and
/// turn / open-elsewhere buttons at the top right. ← and → step through the chat's photos.
fn viewer(s: &State, k: &Kit, reduced_motion: bool) -> Vec<El> {
    let Some(v) = &s.viewer else { return Vec::new() };
    // The whole picture once it decodes; the row's smaller one until then.
    let full = v.full.as_ref().filter(|i| i.is_ready());
    let Some(img) = full.or_else(|| s.images.get(&v.key).filter(|i| i.is_ready())) else {
        // Stepped to a picture no row has decoded: dark until it lands (Escape or a click closes).
        let wait = el().key("viewer-wait").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.88)).center()
            .modal(false, |s: &mut State| s.close_viewer())
            .on_press(|s: &mut State| s.close_viewer())
            .on_key(|s: &mut State, key: &rune::KeyEvent, _| match key.key {
                rune::Key::Left => {
                    s.step_view(-1);
                    true
                }
                rune::Key::Right => {
                    s.step_view(1);
                    true
                }
                _ => false,
            })
            .focusable(true).no_focus_ring().autofocus()
            .child(text(tr!("加载中…", "Loading…")).font(k.ty.small).color(Color::WHITE.alpha(0.7)));
        return vec![wait];
    };
    let px = v.turned.clone().unwrap_or_else(|| img.pixels().clone());
    // The row's smaller picture stands in at the whole one's size, so the view doesn't grow
    // when the whole one lands.
    let natural = if full.is_some() { [px.size().0 as f32, px.size().1 as f32] } else { crate::model::stand_in_size(px.size(), v.size) };
    let (ww, wh) = s.window_size.get();
    // Right-click: "复制图片", "图片另存为…" (Rune's picture menu, in the interface language).
    let mut menu = rune::ImageMenu::new(img);
    if let Some((bytes, name)) = s.viewer_source() {
        menu = menu.save_bytes(bytes).file_name(name);
    }
    let image = el().key(format!("viewer-{}-{}", v.key, v.quarter)).pixels(&px).image_menu(menu);
    let whole = img.clone();
    let preview = rune_kit::Preview::new(|s: &mut State| &mut s.zoom, natural, image)
        .icons(&icons::ZOOM_OUT, &icons::ZOOM_IN)
        .labels(tr!("缩小", "Zoom out"), tr!("适合窗口", "Fit"), tr!("放大", "Zoom in"), tr!("关闭", "Close"))
        .on_close(|s: &mut State, _| s.close_viewer())
        .on_key(move |s: &mut State, key: &rune::KeyEvent, tx: &mut Tx| match key.key {
            rune::Key::Left => {
                s.step_view(-1);
                true
            }
            rune::Key::Right => {
                s.step_view(1);
                true
            }
            // ⌘C copies the picture.
            _ if key.edit_command() == Some('c') => {
                tx.copy_image(&whole);
                true
            }
            _ => false,
        })
        .build(&s.zoom, k, [ww, wh], reduced_motion);
    let tool = |glyph: &'static rune::Icon, label: &str| {
        el().size(36.0, 36.0).radius(10.0).center().fill(k.c.layer_01).hover(k.c.hover).role("button").label(label.to_string()).help(label.to_string()).focusable(true)
            .child(icon(glyph, 20.0).color(k.c.text_base))
    };
    let key = v.key.clone();
    let tools = row().pin(None, Some(10.0), Some(14.0), None).gap(8.0)
        .child(tool(&icons::TURN_LEFT, tr!("向左旋转", "Rotate left")).on_press(|s: &mut State| s.turn_view(-1)))
        .child(tool(&icons::TURN_RIGHT, tr!("向右旋转", "Rotate right")).on_press(|s: &mut State| s.turn_view(1)))
        .child(tool(&icons::EXTERNAL, tr!("用其他应用打开", "Open in another app")).on_press(move |s: &mut State| {
            let att = s.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key).cloned();
            if let Some(a) = att {
                s.open_att(&a);
            }
        }));
    let backdrop = el().key("viewer-backdrop").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.88));
    // The buttons go inside the preview: it's modal, so a click outside it never reaches them
    // (and in a window it lands on the preview's backdrop, which closes it).
    vec![backdrop, preview.child(tools)]
}

/// Click-or-drag horizontal volume slider (`0.0..=1.0`), shared by the video overlay and
/// playing voice notes.
pub(super) fn volume_slider(vol: f32, fg: Color, hit_h: f32, knob: f32) -> El {
    let frac = vol.clamp(0.0, 1.0);
    let pct = (frac * 100.0).round() as u32;
    let tip = trf!("音量 {}%", "Volume {}%", pct);
    let track = row().h(knob).w_full().center_y()
        .child(el().h(4.0).grow(frac.max(0.0001)).radius(2.0).fill(fg))
        .child(el().size(knob, knob).radius(knob / 2.0).fill(fg))
        .child(el().h(4.0).grow((1.0 - frac).max(0.0001)).radius(2.0).fill(fg.alpha(0.28)));
    col().h(hit_h).justify_center().role("slider").label(tip.clone()).help(tip)
        .on_drag(|s: &mut State, d: &mut rune::Drag, _: &mut Tx| {
            let v = (d.x / d.w.max(1.0)).clamp(0.0, 1.0);
            s.set_media_volume(v, matches!(d.phase, rune::Phase::Up));
        })
        .child(track)
}

/// A video playing large: the picture (click pauses), then play/pause, time, a scrubber to
/// drag, mute + volume slider and open elsewhere; Space pauses, ← → skip 5 s, ↑ ↓ adjust
/// volume, M mutes, Esc closes.
fn video_viewer(s: &State, k: &Kit) -> Vec<El> {
    let Some(v) = &s.video else { return Vec::new() };
    let p = &v.player;
    let (ww, wh) = s.window_size.get();
    // Its size from the player once open; until then from the message, or its first frame.
    let (nw, nh) = p
        .natural_size()
        .or_else(|| s.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == v.key).and_then(|a| a.dims))
        .or_else(|| s.thumbs.get(&v.key).and_then(|t| t.frame(0)).and_then(|f| f.size()))
        .map_or((1280.0, 720.0), |(w, h)| (w.max(1) as f32, h.max(1) as f32));
    let scale = ((ww - 80.0) / nw).min((wh - 150.0) / nh).clamp(0.05, 2.0);
    let (w, h) = (nw * scale, nh * scale);
    let duration = p.duration().unwrap_or(0.0);
    let time = p.time().min(duration.max(p.time()));
    let frac = if duration > 0.0 { (time / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let playing = p.is_playing();
    let white = Color::WHITE;
    let button = |glyph: &'static rune::Icon, label: &str| {
        el().size(34.0, 34.0).radius(17.0).center().hover(white.alpha(0.15)).role("button").label(label.to_string()).help(label.to_string()).focusable(true)
            .child(icon(glyph, 20.0).color(white))
    };
    let picture = el().key(format!("video-{}", v.key)).size(w, h).video(p, rune::SurfaceFit::Fit)
        .on_press(|s: &mut State| s.toggle_video());
    // The scrubber: drag (or click) anywhere along it to seek.
    let seek = move |s: &mut State, d: &mut rune::Drag, _: &mut Tx| {
        let Some(v) = &s.video else { return };
        let Some(total) = v.player.duration() else { return };
        let at = (d.x / d.w.max(1.0)).clamp(0.0, 1.0) as f64 * total;
        match d.phase {
            rune::Phase::Up => v.player.seek(at),
            _ => v.player.seek_fast(at),
        }
    };
    let track = row().h(4.0).w_full().radius(2.0).fill(white.alpha(0.28))
        .child(el().h(4.0).grow(frac.max(0.0001)).radius(2.0).fill(white))
        .child(el().h(4.0).grow((1.0 - frac).max(0.0001)));
    let scrubber = col().grow(1.0).min_w(0.0).h(24.0).justify_center().role("slider").label(tr!("播放进度", "Position")).on_drag(seek).child(track);
    let muted = s.is_media_muted();
    let vol = s.effective_volume();
    let key = v.key.clone();
    let mut controls = row().w(w.clamp(480.0, 760.0)).px(10.0).py(6.0).gap(8.0).radius(14.0).fill(Color::BLACK.alpha(0.55)).center_y()
        .child(button(if playing { &icons::PAUSE } else { &icons::PLAY }, if playing { tr!("暂停", "Pause") } else { tr!("播放", "Play") }).autofocus().on_press(|s: &mut State| s.toggle_video()))
        .child(text(format!("{} / {}", crate::voice::clock(time as f32), crate::voice::clock(duration as f32))).font(k.ty.text_xsmall).color(white))
        .child(scrubber);
    if !v.gif {
        controls = controls.child(
            row().gap(4.0).center_y()
                .child(button(if muted { &icons::MUTED } else { &icons::VOLUME }, if muted { tr!("打开声音", "Unmute") } else { tr!("静音", "Mute") }).on_press(|s: &mut State| s.toggle_media_mute()))
                .child(volume_slider(vol, white, 24.0, 10.0).w(76.0)),
        );
    }
    let controls = controls.child(button(&icons::EXTERNAL, tr!("用其他应用打开", "Open in another app")).on_press(move |s: &mut State| {
        let att = s.msgs.iter().flat_map(|m| m.atts.iter()).find(|a| a.key == key).cloned();
        if let Some(a) = att {
            s.close_video();
            s.open_att(&a);
        }
    }));
    let close = el().size(36.0, 36.0).radius(10.0).center().fill(k.c.layer_01).hover(k.c.hover).role("button").label(tr!("关闭", "Close")).help(tr!("关闭", "Close")).focusable(true)
        .on_press(|s: &mut State| s.close_video())
        .child(icon(&icons::CLOSE, 20.0).color(k.c.text_base))
        .pin(None, Some(10.0), Some(14.0), None);
    let backdrop = el().key("video-backdrop").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.92))
        .on_press(|s: &mut State| s.close_video());
    let stage = col().key("video-stage").absolute(0.0, 0.0).w_full().h_full().center().gap(14.0)
        .modal(false, |s: &mut State| s.close_video())
        .on_key(|s: &mut State, key: &rune::KeyEvent, _| {
            let Some(v) = &s.video else { return false };
            let gif = v.gif;
            match &key.key {
                rune::Key::Text(t) if t == " " => s.toggle_video(),
                rune::Key::Left => v.player.seek((v.player.time() - 5.0).max(0.0)),
                rune::Key::Right => v.player.seek(v.player.time() + 5.0),
                rune::Key::Up if !gif => s.step_media_volume(0.1),
                rune::Key::Down if !gif => s.step_media_volume(-0.1),
                rune::Key::Text(t) if !gif && t.eq_ignore_ascii_case("m") => s.toggle_media_mute(),
                _ => return false,
            }
            true
        })
        .child(picture)
        .child(controls)
        .child(close);
    vec![backdrop, stage]
}

/// A search field's "×", as Signal's search fields have: shown while there's text; `field`
/// is the field, emptied with the caret kept in it, then `after` runs (a search to redo).
pub fn clearable(input: TextInput, edit: &rune::TextEdit, field: fn(&mut State) -> &mut rune::TextEdit, after: fn(&mut State)) -> TextInput {
    if edit.text.is_empty() {
        return input;
    }
    input.clear_button().on_action(move |s: &mut State, _: &mut Tx| {
        let e = field(s);
        *e = rune::TextEdit::new("");
        e.focused = true;
        after(s);
    })
}

fn dialog(k: &Kit, key: &str, panel: El, close: fn(&mut State)) -> Vec<El> {
    dialog_with(k, key, panel, close, false)
}

/// [`dialog`], kept 24 pt clear of the window's top and bottom (a panel that shrinks fits in
/// it). With `outside`, a click outside the panel closes it too: Signal's light dialogs do;
/// ones holding typing or a choice don't.
fn dialog_with(k: &Kit, key: &str, panel: El, close: fn(&mut State), outside: bool) -> Vec<El> {
    let backdrop = el().key(format!("{key}-backdrop")).absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45)).on_press(move |s: &mut State| close(s));
    vec![backdrop, col().key(format!("{key}-center")).absolute(0.0, 0.0).w_full().h_full().py(24.0).center().child(panel.radius(16.0).fill(k.c.surface_raised).border(1.0, k.c.border_base).modal(outside, close))]
}

/// A group member's card, as Signal shows it on their face: who they are, then a message, a
/// voice call, or their page (nickname, safety number, blocking).
fn member_card(s: &State, k: &Kit) -> Vec<El> {
    let Some((aci, name)) = &s.member_card else { return Vec::new() };
    let key = format!("c:{aci}");
    let title = s.title_of(&key, name);
    let face = avatar::badged(avatar::avatar(k, &key, &title, false, 88.0, s.avatars.get(&key)), 88.0, s.badges.get(&key), s.dark.get());
    let action = |glyph: &'static rune::Icon, label: &str| {
        col().gap(6.0).items_center().w(72.0).role("button").label(label.to_string()).focusable(true)
            .child(el().size(56.0, 40.0).radius(20.0).center().fill(k.c.text_base.alpha(0.1)).hover(k.c.text_base.alpha(0.16)).child(icon(glyph, 22.0).color(k.c.text_base)))
            .child(text(label.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_base))
    };
    let mut actions = row().gap(8.0).justify_center()
        .child(action(&icons::CHATS, tr!("消息", "Message")).key("card-message").autofocus().on_press(|s: &mut State| s.member_card_go(false, false)));
    if !s.is_blocked(&key) {
        actions = actions.child(action(&icons::PHONE, tr!("语音", "Voice")).key("card-call").on_press(|s: &mut State| s.member_card_go(true, false)));
    }
    let more = row().h(40.0).px(10.0).gap(12.0).radius(10.0).center_y().hover(k.c.hover).role("button").label(tr!("详细资料", "Details")).focusable(true)
        .on_press(|s: &mut State| s.member_card_go(false, true))
        .child(icon(&icons::PERSON, 20.0).color(k.c.text_muted))
        .child(col().gap(1.0)
            .child(text(tr!("详细资料", "Details")).font(k.ty.ui).color(k.c.text_base))
            .child(text(tr!("昵称、安全码、屏蔽", "Nickname, safety number, blocking")).font(k.ty.text_xsmall).color(k.c.text_muted)));
    let close = el().size(30.0, 30.0).radius(15.0).center().fill(k.c.text_base.alpha(0.1)).hover(k.c.text_base.alpha(0.16)).role("button").label(tr!("关闭", "Close")).focusable(true)
        .on_press(|s: &mut State| s.member_card = None)
        .child(icon(&icons::CLOSE, 18.0).color(k.c.text_base))
        .pin(None, Some(12.0), Some(12.0), None);
    let panel = col().key("member-card").w(320.0).padding(20.0).pt(28.0).gap(18.0)
        .child(col().gap(12.0).items_center()
            .child(face)
            .child(text(title).font(ts(22.0, 650.0)).color(k.c.text_base).truncate()))
        .child(actions)
        .child(el().h(1.0).w_full().fill(k.c.border_base))
        .child(more)
        .child(close);
    dialog(k, "member-card", panel, |s| s.member_card = None)
}

/// A group's name and description.
fn group_edit_dialog(s: &State, k: &Kit) -> Vec<El> {
    let Some((_, title, desc)) = &s.group_edit else { return Vec::new() };
    let panel = col().key("group-edit").w(400.0).padding(20.0).gap(12.0)
        .child(text(tr!("编辑群组", "Edit group")).font(ts(16.0, 650.0)).color(k.c.text_base))
        .child(col().gap(4.0).child(text(tr!("群名", "Name")).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
            .child(TextInput::new(title).width(None).on_edit(|s: &mut State| &mut s.group_edit.as_mut().expect("editing").1).build(k)))
        .child(col().gap(4.0).child(text(tr!("群简介", "Description")).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
            .child(rune_kit::TextArea::new(desc).auto_grow(2, 6).width(None).on_edit(|s: &mut State| &mut s.group_edit.as_mut().expect("editing").2).build(k)))
        .child(row().gap(8.0).justify_end().pt(6.0)
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.group_edit = None).build(k))
            .child(Button::new(tr!("保存", "Save")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.save_group_edit()).build(k)));
    dialog(k, "group-edit", panel, |s| s.group_edit = None)
}

/// Choosing people: a new group (its name, then who), or who to add to one.
fn people_dialog(s: &State, k: &Kit) -> Vec<El> {
    let Some(p) = &s.people_pick else { return Vec::new() };
    let q = p.query.text.trim().to_lowercase();
    let members: Vec<String> = p.add_to.as_ref().and_then(|g| s.members.get(g)).map(|l| l.iter().map(|(a, _)| format!("c:{a}")).collect()).unwrap_or_default();
    let mut list = col().gap(2.0);
    let mut n = 0;
    for c in &s.contacts {
        let name = s.title_of(&c.key, &c.title);
        if members.contains(&c.key) || c.key == format!("c:{}", s.account.aci) || (!q.is_empty() && !name.to_lowercase().contains(&q)) {
            continue;
        }
        n += 1;
        if n > 200 {
            break;
        }
        let on = p.chosen.contains(&c.key);
        let key = c.key.clone();
        let tick = if on {
            el().size(20.0, 20.0).radius(10.0).fill(accent()).center().child(icon(&icons::OFFICIAL_TICK, 18.0).color(theme::ink_on(accent())))
        } else {
            el().size(20.0, 20.0).radius(10.0).border(1.5, k.c.text_muted)
        };
        list = list.child(
            row().px(10.0).py(6.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("checkbox").label(name.clone()).focusable(true)
                .on_press(move |s: &mut State| s.toggle_pick(&key))
                .child(avatar::avatar(k, &c.key, &name, false, 34.0, s.avatars.get(&c.key)))
                .child(text(name).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
                .child(tick),
        );
    }
    let creating = p.add_to.is_none();
    let mut panel = col().key("people").w(420.0).h(560.0).padding(16.0).gap(10.0)
        .child(text(if creating { tr!("新建群组", "New group") } else { tr!("添加成员", "Add members") }).font(ts(16.0, 650.0)).color(k.c.text_base));
    if creating {
        panel = panel.child(TextInput::new(&p.title).placeholder(tr!("群名（必填）", "Group name (required)")).width(None).on_edit(|s: &mut State| &mut s.people_pick.as_mut().expect("picking").title).build(k));
    }
    let done = if creating { trf!("创建（{} 人）", "Create ({})", p.chosen.len()) } else { trf!("添加（{} 人）", "Add ({})", p.chosen.len()) };
    panel = panel
        .child(clearable(TextInput::new(&p.query).placeholder(tr!("搜索联系人", "Search contacts")).leading_icon(&rune_kit::glyphs::SEARCH).width(None).on_edit(|s: &mut State| &mut s.people_pick.as_mut().expect("picking").query), &p.query, |s| &mut s.people_pick.as_mut().expect("picking").query, |_| {}).build(k))
        .child(col().scroll(rune::ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(list))
        .child(row().gap(8.0).justify_end()
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.people_pick = None).build(k))
            .child(Button::new(done).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.finish_pick()).build(k)));
    dialog(k, "people", panel, |s| s.people_pick = None)
}

/// "删除聊天？": deleting is for this device only and can't be undone.
fn confirm_delete(s: &State, k: &Kit) -> Vec<El> {
    let Some(key) = s.confirm_delete_chat.clone() else { return Vec::new() };
    let title = s.threads.iter().find(|t| t.key == key).map(|t| s.title_of(&t.key, &t.title)).unwrap_or_default();
    let panel = col().key("confirm").w(360.0).padding(20.0).gap(12.0).radius(16.0).fill(k.c.surface_raised).border(1.0, k.c.border_base)
        .child(text(trf!("删除与「{title}」的聊天？", "Delete the chat with “{title}”?")).font(ts(16.0, 650.0)).color(k.c.text_base).wrap())
        .child(text(tr!("这会从此设备上删除这个聊天里的全部消息和附件，无法恢复。手机上的消息不受影响。", "Deletes every message and attachment in this chat from this device, for good. Your phone keeps its copy.")).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(row().gap(8.0).justify_end().pt(6.0)
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.confirm_delete_chat = None).build(k))
            .child(Button::new(tr!("删除", "Delete")).variant(ButtonVariant::Danger).on_press(move |s: &mut State| {
                s.confirm_delete_chat = None;
                s.delete_chat(&key);
            }).build(k)));
    let backdrop = el().key("confirm-backdrop").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45))
        .on_press(|s: &mut State| s.confirm_delete_chat = None);
    vec![backdrop, row().key("confirm-center").absolute(0.0, 0.0).w_full().h_full().center().child(panel.modal(false, |s: &mut State| s.confirm_delete_chat = None))]
}

/// From the "未连接" notice: relinking here starts over (the server has let this device go).
/// Signal asks whether to bring the phone's history; here the phone offers that when it
/// scans the code.
fn relink_dialog(k: &Kit) -> Vec<El> {
    let panel = col().key("relink").w(380.0).padding(20.0).gap(12.0)
        .child(text(tr!("重新关联这台 Mac？", "Relink this Mac?")).font(ts(16.0, 650.0)).color(k.c.text_base).wrap())
        .child(text(tr!(
            "这台 Mac 已经不在你的账号上了（比如账号换到了另一部手机，或者手机上移除了它）。重新关联：现在的消息记录归档到 _Archive（不删除），sr 重启后显示二维码，用手机扫码；扫码时手机可以把消息记录转过来。",
            "This Mac isn't on your account any more (the account moved to another phone, say, or the phone removed it). To relink: the messages here are archived to _Archive (not deleted), and sr restarts to show a code for your phone to scan; the phone can transfer your message history then."
        )).font(k.ty.small).color(k.c.text_muted).wrap())
        .child(row().gap(8.0).justify_end().pt(6.0)
            .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(|s: &mut State| s.relink_ask = false).build(k))
            .child(Button::new(tr!("重新关联", "Relink")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.relink_now()).build(k).autofocus()));
    dialog(k, "relink", panel, |s: &mut State| s.relink_ask = false)
}

/// "信息": when the message was sent, and (ours) who has it and who has read it.
fn info_dialog(s: &State, k: &Kit) -> Vec<El> {
    let Some((id, by)) = &s.info else { return Vec::new() };
    let Some(m) = s.msgs.iter().find(|m| m.id == *id) else { return Vec::new() };
    let when = chrono::DateTime::from_timestamp_millis(m.ts as i64).map(|d| d.with_timezone(&chrono::Local).format(tr!("%Y年%m月%d日 %H:%M:%S", "%Y-%m-%d %H:%M:%S")).to_string()).unwrap_or_default();
    let field = |label: &str, value: String| {
        row().gap(12.0).py(4.0).child(text(label.to_string()).font(k.ty.small).color(k.c.text_muted).w(72.0)).child(text(value).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).min_w(0.0))
    };
    let mut body = col().gap(4.0).child(field(if m.mine { tr!("发送时间", "Sent") } else { tr!("收到的消息", "Received") }, when));
    if !m.mine {
        body = body.child(field(tr!("发送者", "From"), m.sender.clone()));
    }
    if m.expire_secs > 0 {
        body = body.child(field(tr!("限时消息", "Disappearing messages"), crate::model::timer_label(m.expire_secs)));
    }
    if m.mine {
        // Each recipient's best state: a 1:1 chat's from the message itself too.
        let key = s.selected.clone().unwrap_or_default();
        let people: Vec<(String, String)> = if let Some(aci) = key.strip_prefix("c:") {
            let name = s.threads.iter().find(|t| t.key == key).map(|t| s.title_of(&t.key, &t.title)).unwrap_or_default();
            vec![(aci.to_string(), name)]
        } else {
            s.members.get(&key).map(|l| l.iter().filter(|(a, _)| *a != s.account.aci).cloned().collect()).unwrap_or_default()
        };
        let own = m.status.rank();
        let rank_of = |aci: &str| {
            let r = by.get(aci).copied().unwrap_or(0).max(1);
            if key.starts_with("c:") { r.max(own) } else { r }
        };
        for (rank, title) in [(3u8, tr!("已读", "Read")), (2, tr!("已送达", "Delivered")), (1, tr!("已发送", "Sent"))] {
            let list: Vec<&(String, String)> = people.iter().filter(|(a, _)| rank_of(a) == rank).collect();
            if list.is_empty() {
                continue;
            }
            body = body.child(text(format!("{title} · {}", list.len())).font(k.ty.text_xsmall_medium).color(k.c.text_muted).pt(12.0).pb(4.0));
            for (aci, name) in list {
                let face = format!("c:{aci}");
                body = body.child(row().gap(10.0).py(3.0).center_y().child(avatar::avatar(k, &face, name, false, 28.0, s.avatars.get(&face))).child(text(name.clone()).font(k.ty.small).color(k.c.text_base)));
            }
        }
        if let crate::model::Status::Failed(e) = &m.status {
            body = body.child(field(tr!("发送失败", "Not sent"), e.clone()));
        }
    }
    let panel = col().key("info").w(380.0).max_h(560.0).padding(16.0).gap(10.0).radius(16.0).fill(k.c.surface_raised).border(1.0, k.c.border_base)
        .child(row().center_y()
            .child(text(tr!("消息详情", "Message info")).font(ts(16.0, 650.0)).color(k.c.text_base).grow(1.0))
            .child(el().size(28.0, 28.0).radius(14.0).center().hover(k.c.hover).role("button").label(tr!("关闭", "Close")).focusable(true)
                .on_press(|s: &mut State| s.info = None)
                .child(icon(&icons::CLOSE, 16.0).color(k.c.text_muted))))
        .child(col().scroll(rune::ScrollSpec { stick_bottom: false }).min_h(0.0).child(body));
    let backdrop = el().key("info-backdrop").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45))
        .on_press(|s: &mut State| s.info = None);
    vec![backdrop, row().key("info-center").absolute(0.0, 0.0).w_full().h_full().center().child(panel.modal(false, |s: &mut State| s.info = None))]
}

/// Settings → AI → "添加聊天…": chats to share with agents, ticked on and off.
fn agent_chats_dialog(s: &State, k: &Kit) -> Vec<El> {
    let q = s.forward_query.text.trim().to_lowercase();
    let mut list = col().gap(2.0);
    for t in s.threads.iter().filter(|t| q.is_empty() || s.title_of(&t.key, &t.title).to_lowercase().contains(&q)).take(80) {
        let title = s.title_of(&t.key, &t.title);
        let shared = s.agent_may(&t.key);
        let key = t.key.clone();
        list = list.child(
            row().px(10.0).py(7.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("checkbox").label(title.clone()).focusable(true)
                .on_press(move |s: &mut State| s.set_agent_chat(&key, !shared))
                .child(avatar::avatar(k, &t.key, &title, t.is_self, 36.0, s.avatars.get(&t.key)))
                .child(text(title).font(k.ty.ui).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
                .child(if shared { icon(&icons::CHECK, 18.0).color(accent()) } else { el().size(18.0, 18.0) }),
        );
    }
    let search = TextInput::new(&s.forward_query)
        .placeholder(tr!("搜索会话", "Search chats"))
        .leading_icon(&rune_kit::glyphs::SEARCH)
        .width(None)
        .on_edit(|s: &mut State| &mut s.forward_query);
    let search = clearable(search, &s.forward_query, |s| &mut s.forward_query, |_| {}).build(k).key("agent-pick-search");
    let panel = col().key("agent-pick").w(400.0).h(520.0).padding(14.0).gap(10.0).radius(16.0).fill(k.c.surface_raised).border(1.0, k.c.border_base)
        .child(row().center_y()
            .child(text(tr!("分享给 agent 的聊天", "Chats shared with agents")).font(ts(16.0, 650.0)).color(k.c.text_base).grow(1.0))
            .child(Button::new(tr!("完成", "Done")).variant(ButtonVariant::Contrast).on_press(|s: &mut State| s.agent_pick = false).build(k)))
        .child(search)
        .child(col().scroll(rune::ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(list));
    let backdrop = el().key("agent-pick-backdrop").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45))
        .on_press(|s: &mut State| s.agent_pick = false);
    vec![backdrop, row().key("agent-pick-center").absolute(0.0, 0.0).w_full().h_full().center().child(panel)]
}

/// "转发到…": a centred chat picker with search; a click sends there.
fn forward_dialog(s: &State, k: &Kit) -> Vec<El> {
    let q = s.forward_query.text.trim().to_lowercase();
    let mut list = col().gap(2.0);
    let mut n = 0;
    for t in s.threads.iter() {
        let title = s.title_of(&t.key, &t.title);
        if !q.is_empty() && !title.to_lowercase().contains(&q) {
            continue;
        }
        n += 1;
        if n > 60 {
            break;
        }
        let key = t.key.clone();
        list = list.child(
            row().px(10.0).py(7.0).gap(12.0).center_y().radius(10.0).hover(k.c.hover).role("button").label(title.clone()).focusable(true)
                .on_press(move |s: &mut State| s.forward_to(&key))
                .child(avatar::avatar(k, &t.key, &title, t.is_self, 36.0, s.avatars.get(&t.key)))
                .child(text(title).font(k.ty.ui).color(k.c.text_base).truncate()),
        );
    }
    let search = TextInput::new(&s.forward_query)
        .placeholder(tr!("搜索会话", "Search chats"))
        .leading_icon(&rune_kit::glyphs::SEARCH)
        .width(None)
        .on_edit(|s: &mut State| &mut s.forward_query);
    let search = clearable(search, &s.forward_query, |s| &mut s.forward_query, |_| {}).build(k).key("forward-search");
    let panel = col().key("forward").w(400.0).h(520.0).padding(14.0).gap(10.0).radius(16.0).fill(k.c.surface_raised).border(1.0, k.c.border_base)
        .child(row().center_y()
            .child(text(tr!("转发到…", "Forward to…")).font(ts(16.0, 650.0)).color(k.c.text_base).grow(1.0))
            .child(el().size(28.0, 28.0).radius(14.0).center().hover(k.c.hover).role("button").label(tr!("取消", "Cancel")).focusable(true)
                .on_press(|s: &mut State| s.forwarding = None)
                .child(text("✕").font(k.ty.small).color(k.c.text_muted))))
        .child(search)
        .child(col().scroll(rune::ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(list));
    let backdrop = el().key("forward-backdrop").absolute(0.0, 0.0).w_full().h_full().fill(Color::BLACK.alpha(0.45))
        .on_press(|s: &mut State| s.forwarding = None);
    vec![backdrop, row().key("forward-center").absolute(0.0, 0.0).w_full().h_full().center().child(panel)]
}

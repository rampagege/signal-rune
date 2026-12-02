//! The composer's picker, as Signal Desktop draws it: a floating panel above the emoji button
//! with "表情符号", "贴纸" and "GIF" tabs, a search field, sections that scroll, and a category bar.

use std::sync::OnceLock;

use rune::{Color, Drag, El, GrowthSpec, Phase, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Placement, TextInput, popover};

use super::icons;
use crate::model::StickerRef;
use crate::{PickerTab, State};

pub const ANCHOR: &str = "emoji-btn";
/// Press a sticker this long to see it large; a shorter click sends it.
pub const STICKER_HOLD: std::time::Duration = std::time::Duration::from_millis(350);
const W: f32 = 352.0;
const H: f32 = 500.0;
const CELL: f32 = 40.0;
const PER_ROW: usize = 8;
const STK: f32 = 78.0;
const STK_PER_ROW: usize = 4;
const HEADER: f32 = 30.0;

/// The picker's layer entries (outside-press scrim, then the panel), empty while closed.
pub fn layer(s: &State, k: &Kit) -> Vec<El> {
    if !s.emoji_open {
        return Vec::new();
    }
    let scrim = rune_kit::scrim("picker-scrim", |s: &mut State| s.close_picker());
    let surface = popover::raised(k, panel(s, k), 16.0);
    // Reacting from a message's menu: where the menu was, kept inside the window.
    if let Some((_, x, y)) = &s.react_to {
        let (ww, wh) = s.window_size.get();
        let (x, y) = (x.min(ww - W - 8.0).max(8.0), y.min(wh - H - 8.0).max(8.0));
        return vec![scrim, surface.absolute(x, y)];
    }
    vec![scrim, popover::anchored(k, surface, ANCHOR, Placement::TopStart, 8.0)]
}

fn panel(s: &State, k: &Kit) -> El {
    let tab = |label: &'static str, t: PickerTab| {
        let on = s.picker_tab == t;
        el().grow(1.0).h(30.0).radius(15.0).center().role("tab").label(label).focusable(true)
            .fill(if on { k.c.pressed } else { Color::TRANSPARENT })
            .hover(k.c.hover)
            .on_press(move |s: &mut State| s.picker_tab(t))
            .child(text(label).font(if on { k.ty.small_medium } else { k.ty.small }).color(k.c.text_base))
    };
    let tabs = row().gap(4.0).px(10.0).pt(10.0).child(tab(tr!("表情符号", "Emoji"), PickerTab::Emoji)).child(tab(tr!("贴纸", "Stickers"), PickerTab::Sticker)).child(tab("GIF", PickerTab::Gif));
    let search = TextInput::new(&s.emoji_query)
        .placeholder(match s.picker_tab {
            PickerTab::Emoji => tr!("搜索表情符号", "Search emoji"),
            PickerTab::Sticker => tr!("搜索贴纸", "Search stickers"),
            PickerTab::Gif => tr!("搜索 GIPHY", "Search GIPHY"),
        })
        .leading_icon(&rune_kit::glyphs::SEARCH)
        .width(None)
        .on_edit(|s: &mut State| &mut s.emoji_query)
        .on_change(|s: &mut State, _: &mut Tx| s.picker_query_changed());
    let search = super::clearable(search, &s.emoji_query, |s| &mut s.emoji_query, State::picker_query_changed).build(k).key("picker-search");
    let (body, bar) = match s.picker_tab {
        PickerTab::Emoji => (emoji_body(s), emoji_bar(s, k)),
        PickerTab::Sticker => (sticker_body(s, k), sticker_bar(s, k)),
        PickerTab::Gif => (gif_body(s, k), gif_bar(s, k)),
    };
    // Reacting takes an emoji only: no sticker or GIF tabs.
    let mut panel = col().key("picker").w(W).h(H)
        .child(if s.react_to.is_some() { el().h(2.0) } else { tabs })
        .child(row().px(10.0).py(8.0).child(search))
        .child(col().key("picker-scroll").scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(body))
        .child(el().h(1.0).w_full().fill(k.c.border_base))
        .child(bar);
    if let Some(st) = &s.sticker_preview {
        // Held: the sticker large over the panel until the press lets go.
        // Whole (it moves) once that decodes; the cell's small one until then.
        let big_key = format!("big:{}", st.key());
        s.mount_images([big_key.as_str()]);
        let big = match s.images.get(&big_key).filter(|i| i.is_ready()).or_else(|| s.images.get(&st.key()).filter(|i| i.is_ready())) {
            Some(img) => el().size(240.0, 240.0).pixels(img.pixels()),
            None => el().size(240.0, 240.0).radius(24.0).fill(k.c.text_base.alpha(0.06)),
        };
        let mut col_ = col().gap(10.0).items_center().child(big);
        if !st.emoji.is_empty() {
            col_ = col_.child(text(st.emoji.clone()).font(crate::ui::ts(26.0, 400.0)));
        }
        panel = panel.child(el().key("sticker-preview").absolute(0.0, 0.0).w_full().h_full().radius(16.0).fill(k.c.surface_raised.alpha(0.92)).center().child(col_));
    }
    panel
}

fn header(k: &Kit, title: &str) -> El {
    row().h(HEADER).px(12.0).items_end().pb(6.0).child(text(title.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_muted))
}

// ---------- emoji ----------

/// Signal's sections: smileys and people together, then the rest of Unicode's groups.
const SECTIONS: [(&str, &str, &[emojis::Group]); 8] = [
    ("笑脸和人物", "Smileys & people", &[emojis::Group::SmileysAndEmotion, emojis::Group::PeopleAndBody]),
    ("动物和自然", "Animals & nature", &[emojis::Group::AnimalsAndNature]),
    ("食物和饮料", "Food & drink", &[emojis::Group::FoodAndDrink]),
    ("活动", "Activities", &[emojis::Group::Activities]),
    ("旅行和地点", "Travel & places", &[emojis::Group::TravelAndPlaces]),
    ("物品", "Objects", &[emojis::Group::Objects]),
    ("符号", "Symbols", &[emojis::Group::Symbols]),
    ("旗帜", "Flags", &[emojis::Group::Flags]),
];

fn section_icon(i: usize) -> &'static rune::Icon {
    [&icons::CAT_SMILEY, &icons::CAT_ANIMAL, &icons::CAT_FOOD, &icons::CAT_ACTIVITY, &icons::CAT_TRAVEL, &icons::CAT_OBJECT, &icons::CAT_SYMBOL, &icons::CAT_FLAG][i]
}

#[derive(Clone)]
enum Line {
    /// Section title; the key is what the category bar scrolls to.
    Header(String, String),
    Emoji(Vec<&'static str>),
    Sticker(Vec<StickerRef>),
    Note(String),
}

/// Drawn by the system's emoji font (newer code points show as empty boxes).
pub(crate) fn shown(e: &&'static emojis::Emoji) -> bool {
    e.unicode_version() <= emojis::UnicodeVersion::new(16, 0)
}

/// The sections as lines of eight, built once per language.
fn emoji_lines() -> &'static Vec<(String, Line)> {
    static ZH: OnceLock<Vec<(String, Line)>> = OnceLock::new();
    static EN: OnceLock<Vec<(String, Line)>> = OnceLock::new();
    let english = crate::i18n::en();
    (if english { &EN } else { &ZH }).get_or_init(|| {
        let mut out = Vec::new();
        for (i, (zh, en, groups)) in SECTIONS.iter().enumerate() {
            let title = if english { en } else { zh };
            out.push((format!("eh-{i}"), Line::Header((*title).into(), format!("eh-{i}"))));
            let all: Vec<&'static str> = groups.iter().flat_map(|g| g.emojis()).filter(shown).map(|e| e.as_str()).collect();
            for (n, chunk) in all.chunks(PER_ROW).enumerate() {
                out.push((format!("er-{i}-{n}"), Line::Emoji(chunk.to_vec())));
            }
        }
        out
    })
}

/// Lines to show: search hits, or recent ones then every section.
fn emoji_view(s: &State) -> Vec<(String, Line)> {
    let q = s.emoji_query.text.trim().to_lowercase();
    if !q.is_empty() {
        let hits: Vec<&'static str> = emojis::iter()
            .filter(shown)
            .filter(|e| e.name().contains(q.as_str()) || e.shortcodes().any(|c| c.contains(q.as_str())) || e.as_str() == q)
            .map(|e| e.as_str())
            .collect();
        if hits.is_empty() {
            return vec![("none".into(), Line::Note(tr!("没有找到表情符号（可用英文名搜索，如 smile、heart）", "No emoji found (search by English name, like smile or heart)").into()))];
        }
        return hits.chunks(PER_ROW).enumerate().map(|(n, c)| (format!("hit-{n}"), Line::Emoji(c.to_vec()))).collect();
    }
    let mut out = Vec::new();
    let recent: Vec<&'static str> = s.prefs.recent_emoji.iter().filter_map(|e| emojis::get(e)).map(|e| e.as_str()).collect();
    if !recent.is_empty() {
        out.push(("eh-recent".into(), Line::Header(tr!("最近使用", "Recent").into(), "eh-recent".into())));
        for (n, c) in recent.chunks(PER_ROW).enumerate() {
            out.push((format!("er-recent-{n}"), Line::Emoji(c.to_vec())));
        }
    }
    out.extend(emoji_lines().iter().cloned());
    out
}

fn line_el(s: &State, index: usize, line: &Line) -> El {
    let k = crate::ui::kit(s.dark.get());
    match line {
        Line::Header(title, key) => header(&k, title).key(key.clone()),
        Line::Note(t) => row().px(14.0).py(16.0).child(text(t.clone()).font(k.ty.small).color(k.c.text_muted).wrap()),
        Line::Emoji(list) => {
            let mut r = row().px(8.0);
            for e in list {
                // In the chosen skin tone, where the emoji takes one.
                let e: &'static str = emojis::get(e).map_or(e, |x| crate::toned(x, s.prefs.skin_tone));
                r = r.child(
                    el().size(CELL, CELL).radius(8.0).center().hover(k.c.hover).role("button").label(e.to_string()).focusable(true)
                        .on_press(move |s: &mut State| s.pick_emoji(e))
                        .child(text(e).font(crate::ui::ts(27.0, 400.0))),
                );
            }
            r
        }
        Line::Sticker(list) => {
            let mut r = row().px(8.0).gap(4.0);
            for (col_i, st) in list.iter().enumerate() {
                let st2 = st.clone();
                // Signal's sticker gesture: a click sends; holding shows it large until release.
                let mut cell = el().size(STK, STK).radius(10.0).center().hover(k.c.hover).role("button")
                    .label(if st.emoji.is_empty() { tr!("贴纸", "Stickers").to_string() } else { trf!("贴纸 {}", "Sticker {}", st.emoji) })
                    .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                        Phase::Down => {
                            s.sticker_press = Some((st2.clone(), std::time::Instant::now()));
                            tx.wake_after(STICKER_HOLD);
                        }
                        Phase::Move => {
                            // Sliding while held previews whichever sticker is under the pointer.
                            let moved = d.dx.abs() >= 6.0 || d.dy.abs() >= 6.0;
                            if s.sticker_press.is_some()
                                && (s.sticker_preview.is_some() || moved)
                                && let Some(under) = sticker_under(s, index, col_i, d.x, d.y)
                            {
                                s.sticker_preview = Some(under);
                            }
                        }
                        Phase::Up => {
                            let previewed = s.sticker_preview.take().is_some();
                            let pressed = s.sticker_press.take().is_some();
                            let still = d.dx.abs() < 6.0 && d.dy.abs() < 6.0;
                            if pressed && !previewed && still && !d.cancelled() {
                                s.send_sticker(st2.clone());
                            }
                        }
                    });
                // Decoded while the picker shows it.
                let key = st.key();
                s.mount_images([key.as_str()]);
                cell = match s.images.get(&key).filter(|i| i.is_ready()) {
                    Some(img) => cell.child(el().size(STK - 10.0, STK - 10.0).pixels(img.pixels())),
                    None => cell.child(el().size(STK - 24.0, STK - 24.0).radius(10.0).fill(k.c.text_base.alpha(0.06))),
                };
                r = r.child(cell);
            }
            r
        }
    }
}

fn lines_list(s: &State, lines: Vec<(String, Line)>, version: impl std::hash::Hash + 'static) -> El {
    let count = lines.len();
    let tab = s.picker_tab;
    col().key("picker-lines").growth(GrowthSpec::default()).pb(6.0)
        .virtual_rows(
            count,
            CELL,
            move |s: &State, i| view_for(s, tab).get(i).map(|(k, _)| k.clone()).unwrap_or_default().into(),
            move |s: &State, i| view_for(s, tab).get(i).map(|(_, l)| line_el(s, i, l)).unwrap_or_else(el),
        )
        .virtual_rows_version(version)
}

fn view_for(s: &State, tab: PickerTab) -> Vec<(String, Line)> {
    match tab {
        PickerTab::Emoji => emoji_view(s),
        PickerTab::Sticker => sticker_view(s),
        PickerTab::Gif => Vec::new(),
    }
}

fn emoji_body(s: &State) -> El {
    let lines = emoji_view(s);
    lines_list(s, lines, ("emoji", s.emoji_query.text.clone(), s.prefs.recent_emoji.clone(), s.prefs.skin_tone))
}

fn bar_button(k: &Kit, label: &str, child: El, target: String) -> El {
    el().size(34.0, 34.0).radius(9.0).center().hover(k.c.hover).role("button").label(label.to_string()).help(label.to_string()).focusable(true)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            s.emoji_query.clear();
            tx.scroll_key_to(target.clone(), 0.0);
        })
        .child(child)
}

/// Signal's skin tone choice: a hand in the current tone; a click opens the six.
const TONES: [&str; 6] = ["✋", "✋🏻", "✋🏼", "✋🏽", "✋🏾", "✋🏿"];

fn emoji_bar(s: &State, k: &Kit) -> El {
    let tone = s.prefs.skin_tone.min(5) as usize;
    let tones = el().key("skin-tone").size(30.0, 30.0).radius(8.0).center().hover(k.c.hover).role("button").label(tr!("肤色", "Skin tone")).help(tr!("肤色", "Skin tone")).focusable(true)
        .on_press_tx(|_: &mut State, tx: &mut Tx| {
            let mut menu = rune::PopupMenu::new();
            for (i, t) in TONES.iter().enumerate() {
                menu = menu.item(rune::PopupItem::new(i.to_string(), t.to_string()));
            }
            tx.popup_menu(menu, "skin-tone", |s: &mut State, picked, _| {
                if let Some(i) = picked.and_then(|p| p.parse::<u8>().ok()) {
                    s.prefs.skin_tone = i;
                    s.prefs.save();
                }
            });
        })
        .child(text(TONES[tone]).font(crate::ui::ts(19.0, 400.0)));
    let mut bar = row().h(48.0).px(8.0).center_y().justify_between().child(tones);
    if !s.prefs.recent_emoji.is_empty() {
        bar = bar.child(bar_button(k, tr!("最近使用", "Recent"), icon(&icons::CAT_RECENT, 21.0).color(k.c.text_muted), "eh-recent".into()));
    }
    for (i, (zh, en, _)) in SECTIONS.iter().enumerate() {
        let title = if crate::i18n::en() { en } else { zh };
        bar = bar.child(bar_button(k, title, icon(section_icon(i), 21.0).color(k.c.text_muted), format!("eh-{i}")));
    }
    bar
}

// ---------- stickers ----------

fn sticker_view(s: &State) -> Vec<(String, Line)> {
    let q = s.emoji_query.text.trim().to_lowercase();
    let mut out = Vec::new();
    if s.sticker_packs.is_empty() && s.sticker_recent.is_empty() {
        let note = if s.stickers_loading() { tr!("正在载入贴纸…", "Loading stickers…") } else { tr!("还没有贴纸包。在手机上安装或在聊天里收到贴纸后，这里会显示。", "No sticker packs yet. Install some on your phone, or receive stickers in a chat, and they show here.") };
        return vec![("none".into(), Line::Note(note.into()))];
    }
    if q.is_empty() && !s.sticker_recent.is_empty() {
        out.push(("sh-recent".into(), Line::Header(tr!("最近使用", "Recent").into(), "sh-recent".into())));
        for (n, c) in s.sticker_recent.chunks(STK_PER_ROW).enumerate() {
            out.push((format!("sr-recent-{n}"), Line::Sticker(c.to_vec())));
        }
    }
    for p in &s.sticker_packs {
        let stickers: Vec<StickerRef> = if q.is_empty() || p.title.to_lowercase().contains(&q) {
            p.stickers.clone()
        } else {
            p.stickers.iter().filter(|st| st.emoji.contains(q.as_str())).cloned().collect()
        };
        if stickers.is_empty() {
            continue;
        }
        let hk = format!("sh-{}", p.id);
        out.push((hk.clone(), Line::Header(if p.title.is_empty() { tr!("贴纸包", "Sticker pack").into() } else { p.title.clone() }, hk)));
        for (n, c) in stickers.chunks(STK_PER_ROW).enumerate() {
            out.push((format!("sr-{}-{n}", p.id), Line::Sticker(c.to_vec())));
        }
    }
    if out.is_empty() {
        out.push(("none".into(), Line::Note(tr!("没有找到贴纸", "No stickers found").into())));
    }
    out
}

fn sticker_body(s: &State, _k: &Kit) -> El {
    let lines = sticker_view(s);
    let ready = s.images.keys().filter(|k| k.starts_with("stk:")).count();
    lines_list(s, lines, ("sticker", s.emoji_query.text.clone(), s.sticker_recent.len(), s.sticker_packs.len(), ready))
}

/// The sticker under a point given relative to the cell at (`line`, `col`), from the shelf's
/// fixed geometry: rows of `STK` cells 4 apart after 8 of padding, headers `HEADER` tall.
fn sticker_under(s: &State, line: usize, col: usize, x: f32, y: f32) -> Option<StickerRef> {
    let lines = sticker_view(s);
    let height = |l: &Line| match l {
        Line::Header(..) => HEADER,
        _ => STK,
    };
    let top_of = |n: usize| lines.iter().take(n).map(|(_, l)| height(l)).sum::<f32>();
    let px = col as f32 * (STK + 4.0) + x;
    let py = top_of(line) + y;
    if px < 0.0 || py < 0.0 {
        return None;
    }
    let mut top = 0.0;
    for (_, l) in &lines {
        let h = height(l);
        if py < top + h {
            let Line::Sticker(list) = l else { return None };
            let c = (px / (STK + 4.0)).floor() as usize;
            let inside = px - c as f32 * (STK + 4.0) < STK;
            return list.get(c).filter(|_| inside).cloned();
        }
        top += h;
    }
    None
}

fn sticker_bar(s: &State, k: &Kit) -> El {
    let mut bar = row().h(48.0).px(8.0).gap(4.0).center_y();
    if !s.sticker_recent.is_empty() {
        bar = bar.child(bar_button(k, tr!("最近使用", "Recent"), icon(&icons::CAT_RECENT, 21.0).color(k.c.text_muted), "sh-recent".into()));
    }
    for p in &s.sticker_packs {
        let cover = p.cover.as_ref().or(p.stickers.first()).map(|c| c.key());
        s.mount_images(cover.as_deref());
        let face = cover.as_ref().and_then(|c| s.images.get(c)).filter(|i| i.is_ready());
        let child = match face {
            Some(img) => el().size(26.0, 26.0).pixels(img.pixels()),
            None => el().size(22.0, 22.0).radius(6.0).fill(k.c.text_base.alpha(0.08)),
        };
        bar = bar.child(bar_button(k, &p.title, child, format!("sh-{}", p.id)));
    }
    row().w_full().child(col().scroll_x().grow(1.0).min_w(0.0).child(bar))
}

// ---------- GIFs ----------

const GIF_GAP: f32 = 6.0;
const GIF_W: f32 = (W - 20.0 - GIF_GAP) / 2.0;

/// Two columns, each GIF into the shorter one (as Signal lays them out); a still until the
/// pointer is over it, then its preview plays; a click sends it.
fn gif_body(s: &State, k: &Kit) -> El {
    let mut cols = [col().gap(GIF_GAP).w(GIF_W), col().gap(GIF_GAP).w(GIF_W)];
    let mut heights = [0.0f32; 2];
    for g in &s.gif_results {
        let (pw, ph) = (g.preview_size.0.max(1) as f32, g.preview_size.1.max(1) as f32);
        let h = (GIF_W * ph / pw).clamp(60.0, 320.0);
        let (id, id2, gif) = (g.id.clone(), g.id.clone(), g.clone());
        let mut cell = el().w(GIF_W).h(h).radius(8.0).clip_rounded(8.0).fill(k.c.text_base.alpha(0.06)).role("button").label(if g.title.is_empty() { "GIF".to_string() } else { g.title.clone() }).focusable(true)
            .on_hover_change(move |s: &mut State, inside, _: &mut Tx| s.gif_hovered(&id, inside))
            .on_press(move |s: &mut State| s.send_gif(&gif));
        let playing = s.gif_hover.as_deref() == Some(id2.as_str());
        if let Some(p) = s.gif_previews.get(&g.id).filter(|_| playing) {
            cell = cell.video(p, rune::SurfaceFit::Fill);
        } else if let Some(img) = s.images.get(&format!("gifstill:{}", g.id)).filter(|i| i.is_ready()) {
            cell = cell.pixels_fit(img.pixels(), rune::SurfaceFit::Fill);
        }
        let i = if heights[0] <= heights[1] { 0 } else { 1 };
        heights[i] += h + GIF_GAP;
        cols[i] = std::mem::replace(&mut cols[i], col()).child(cell);
    }
    let [left, right] = cols;
    let mut body = col().px(10.0).pb(10.0).gap(10.0).child(row().gap(GIF_GAP).items_start().child(left).child(right));
    let note = |t: String| row().w_full().justify_center().py(16.0).child(text(t).font(k.ty.small).color(k.c.text_muted).wrap());
    if let Some(e) = &s.gifs_error {
        body = body.child(note(trf!("载入失败：{e}", "Couldn't load: {e}"))).child(
            row().w_full().justify_center().child(rune_kit::Button::new(tr!("重试", "Retry")).variant(rune_kit::ButtonVariant::Neutral).on_press(|s: &mut State| s.load_gifs(0)).build(k)),
        );
    } else if s.gifs_loading {
        body = body.child(note(tr!("正在载入…", "Loading…").into()));
    } else if s.gif_results.is_empty() {
        body = body.child(note(tr!("没有找到 GIF", "No GIFs found").into()));
    } else if s.gifs_more {
        body = body.child(row().w_full().justify_center().child(rune_kit::Button::new(tr!("加载更多", "Load more")).variant(rune_kit::ButtonVariant::Ghost).on_press(|s: &mut State| s.more_gifs()).build(k)));
    }
    // Giphy asks for its name beside its results.
    body.child(row().w_full().justify_center().child(text(tr!("由 GIPHY 提供", "Powered by GIPHY")).font(k.ty.text_xsmall).color(k.c.text_muted)))
}

/// Signal's quick picks: trending, then moods.
fn gif_bar(s: &State, k: &Kit) -> El {
    let mut bar = row().h(44.0).px(8.0).gap(2.0).center_y();
    let typed = !s.emoji_query.text.trim().is_empty();
    for (i, (zh, en, _)) in crate::gif::CATEGORIES.iter().enumerate() {
        let label = if crate::i18n::en() { en } else { zh };
        let on = !typed && s.gif_cat == i;
        bar = bar.child(
            el().h(28.0).px(7.0).radius(14.0).center().role("tab").label(label.to_string()).focusable(true)
                .fill(if on { k.c.pressed } else { Color::TRANSPARENT })
                .hover(k.c.hover)
                .on_press(move |s: &mut State| s.set_gif_cat(i))
                .child(text(label.to_string()).font(if on { k.ty.text_xsmall_medium } else { k.ty.text_xsmall }).color(k.c.text_base)),
        );
    }
    bar
}

// ---------- A pack's preview ----------

const PACK_CELL: f32 = 72.0;
const PACK_GAP: f32 = 10.0;
const PACK_PER_ROW: usize = 5;

/// Signal's "表情包" preview, from a sticker in a chat: the pack's cover, title, author and
/// count, its link to copy, and every sticker in it (a placeholder until each one lands).
pub fn pack_dialog(s: &State, k: &Kit) -> Vec<El> {
    let Some(pv) = &s.sticker_pack else { return Vec::new() };
    // Signal's header floats: no title shown, the close button over the top right corner.
    let close = el().size(30.0, 30.0).radius(15.0).center().fill(k.c.text_base.alpha(0.1)).hover(k.c.text_base.alpha(0.16)).role("button").label(tr!("关闭", "Close")).focusable(true)
        .on_press(|s: &mut State| s.sticker_pack = None)
        .child(icon(&icons::CLOSE, 18.0).color(k.c.text_base))
        .pin(None, Some(12.0), Some(12.0), None);
    let note = |t: &str, c: Color| row().w_full().justify_center().py(24.0).child(text(t.to_string()).font(k.ty.small).color(c).wrap());
    let body = match &pv.pack {
        None if pv.failed => note(tr!("无法打开表情包。请在检查网络连接后重试。", "Error opening sticker pack. Check your internet connection and try again."), k.c.danger.fg),
        None => note(tr!("正在载入…", "Loading…"), k.c.text_muted),
        Some(p) => pack_body(s, k, p, pv.copied),
    };
    // The whole body scrolls in a panel no taller than the window leaves.
    let mut panel = col().key("sticker-pack").label(tr!("表情包", "Sticker Pack")).w(PACK_PER_ROW as f32 * (PACK_CELL + PACK_GAP) - PACK_GAP + 48.0).max_h(680.0).shrink().min_h(0.0)
        .child(col().key("sticker-pack-scroll").scroll(ScrollSpec { stick_bottom: false }).shrink().min_h(0.0).child(body.px(24.0).pt(48.0).pb(20.0)));
    // A pack not installed: "添加表情" installs it (here and on the phone).
    if pv.pack.as_ref().is_some_and(|p| !p.installed) {
        let add = Button::new(if pv.busy { tr!("正在添加…", "Adding…") } else { tr!("添加表情", "Add Stickers") })
            .variant(ButtonVariant::Contrast).disabled(pv.busy)
            .on_press(|s: &mut State| s.install_pack(true)).build(k);
        panel = panel.child(row().w_full().justify_end().px(24.0).pt(4.0).pb(20.0).child(add));
    }
    let mut out = super::dialog_with(k, "sticker-pack", panel.child(close), |s| s.sticker_pack = None, true);
    if pv.confirm_remove {
        out.extend(confirm_remove(k));
    }
    out
}

/// "移除" asks first, in Signal's words: the pack may not come back without its message.
fn confirm_remove(k: &Kit) -> Vec<El> {
    let no = |s: &mut State| {
        if let Some(pv) = s.sticker_pack.as_mut() {
            pv.confirm_remove = false;
        }
    };
    let buttons = row().gap(8.0).justify_end().pt(6.0)
        .child(Button::new(tr!("取消", "Cancel")).variant(ButtonVariant::Neutral).on_press(no).build(k))
        .child(Button::new(tr!("卸载", "Uninstall")).variant(ButtonVariant::Danger).on_press(|s: &mut State| s.install_pack(false)).build(k));
    let panel = col().key("confirm-pack").w(380.0).padding(20.0).gap(12.0)
        .child(text(tr!("如果您没有原始信息，可能无法重新安装此表情包。", "You may not be able to re-install this sticker pack if you no longer have the source message.")).font(k.ty.ui).color(k.c.text_base).wrap())
        .child(buttons);
    super::dialog(k, "confirm-pack", panel, no)
}

fn pack_body(s: &State, k: &Kit, p: &crate::model::PackView, copied: bool) -> El {
    let keys: Vec<String> = p.cover.iter().chain(p.stickers.iter()).map(StickerRef::key).collect();
    s.mount_images(keys.iter().map(String::as_str));
    let picture = |st: &StickerRef, size: f32| match s.images.get(&st.key()).filter(|i| i.is_ready()) {
        Some(img) => el().size(size, size).pixels(img.pixels()),
        None => el().size(size, size).radius(8.0).fill(k.c.text_base.alpha(0.06)),
    };
    let mut out = col().w_full().items_center();
    if let Some(c) = p.cover.as_ref().or(p.stickers.first()) {
        out = out.child(picture(c, 80.0).mb(16.0));
    }
    out = out.child(text(p.title.clone()).font(super::ts(18.0, 650.0)).color(k.c.text_base).wrap().mb(8.0));
    if !p.author.is_empty() {
        out = out.child(text(p.author.clone()).font(k.ty.ui).color(k.c.text_muted));
    }
    let n = p.stickers.len();
    let count = if n == 1 { tr!("1 个表情", "1 sticker").to_string() } else { trf!("{n} 个表情", "{n} stickers") };
    out = out.child(text(count).font(k.ty.ui).color(k.c.text_muted).mb(12.0));
    let (id, key) = (p.id.clone(), p.stickers.first().map(|st| st.pack_key.clone()).unwrap_or_default());
    let label = if copied { tr!("链接已复制", "Link copied") } else { tr!("链接", "Link") };
    let link = stacked(k, &icons::LINK, label).key("pack-link").on_press_tx(move |s: &mut State, tx: &mut Tx| {
        tx.copy(crate::model::sticker_link(&id, &key));
        if let Some(pv) = s.sticker_pack.as_mut() {
            pv.copied = true;
        }
    });
    let mut actions = row().gap(12.0).justify_center().child(link);
    if p.installed {
        actions = actions.child(stacked(k, &icons::MINUS_CIRCLE, tr!("移除", "Remove")).key("pack-remove").on_press(|s: &mut State| {
            if let Some(pv) = s.sticker_pack.as_mut().filter(|pv| !pv.busy) {
                pv.confirm_remove = true;
            }
        }));
    }
    out = out.child(actions);
    let mut grid = col().gap(PACK_GAP).mt(16.0);
    for chunk in p.stickers.chunks(PACK_PER_ROW) {
        let mut r = row().gap(PACK_GAP);
        for st in chunk {
            let label = if st.emoji.is_empty() { tr!("不带表情符号的表情", "Sticker without an emoji").to_string() } else { st.emoji.clone() };
            r = r.child(picture(st, PACK_CELL).role("img").label(label));
        }
        grid = grid.child(r);
    }
    out.child(grid)
}

/// Signal's stacked button: a round icon over its label.
fn stacked(k: &Kit, glyph: &'static rune::Icon, label: &str) -> El {
    col().gap(6.0).items_center().min_w(72.0).role("button").label(label.to_string()).focusable(true)
        .child(el().size(48.0, 48.0).radius(24.0).center().fill(k.c.text_base.alpha(0.1)).hover(k.c.text_base.alpha(0.16)).child(icon(glyph, 22.0).color(k.c.text_base)))
        .child(text(label.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_base))
}

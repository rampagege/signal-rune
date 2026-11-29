//! The window, laid out as the GPUI spike's: conversation sidebar | toolbar, open
//! conversation (header, virtualized message list, composer) and a status line.

use fixtures::{ConversationKind, Message, Sender};
use rune::{Cx, El, GrowthSpec, ScrollSpec, Tx, col, el, memo, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextArea};

use crate::State;

/// Largest bubble width: the GPUI spike's 80% of the conversation pane at the bench size.
const BUBBLE_MAX_W: f32 = 0.8 * (1200.0 - 320.0);

pub fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = Kit::neutral(s.dark);
    let body = row().w_full().h_full().fill(k.c.page)
        .child(sidebar(s, &k))
        .child(
            col().grow(1.0).min_w(0.0).h_full()
                .child(toolbar(&k))
                .child(conversation(s, &k))
                .child(status(s, &k)),
        );
    rune_kit::root(body, Vec::new())
}

fn sidebar(s: &State, k: &Kit) -> El {
    let mut items = col().key("conversations").px(8.0).gap(4.0);
    for (i, c) in s.dataset.conversations.iter().enumerate() {
        let last = c.last_message();
        let preview = last
            .map(|m| if m.body.is_empty() { "Photo".to_string() } else { m.body.lines().next().unwrap_or_default().to_string() })
            .unwrap_or_default();
        let time = last.map(Message::time_label).unwrap_or_default();
        let icon = if c.kind == ConversationKind::Group { "Group · " } else { "" };
        let initials: String = c.title.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
        let avatar = el().size(28.0, 28.0).radius(14.0).fill(k.c.bg_accent).center()
            .child(text(initials).font(k.ty.text_xsmall_medium).color(k.c.text_contrast));
        let mut item = row().key(format!("conv-{}", c.id.0)).px(8.0).py(8.0).gap(12.0).radius(8.0).w_full()
            .role("button").label(c.title.clone()).focusable(true).hover(k.c.hover)
            .on_press(move |s: &mut State| s.open_conversation(i))
            .child(avatar)
            .child(
                col().grow(1.0).min_w(0.0)
                    .child(
                        row().gap(8.0)
                            .child(text(c.title.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate().grow(1.0).min_w(0.0))
                            .child(text(time).font(k.ty.text_xsmall).color(k.c.text_muted)),
                    )
                    .child(text(format!("{icon}{preview}")).font(k.ty.small).color(k.c.text_muted).truncate()),
            );
        if i == s.open {
            item = item.fill(k.c.pressed);
        }
        items = items.child(item);
    }
    col().key("sidebar").w(320.0).h_full().fill(k.c.bg_base)
        .child(text("Copiale · Rune spike").font(k.ty.body_medium).color(k.c.text_base).px(16.0).py(12.0))
        .child(col().scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(items))
}

fn toolbar(k: &Kit) -> El {
    let mut bar = row().px(16.0).py(8.0).gap(8.0).center_y().fill(k.c.bg_base);
    for name in ["System", "Catppuccin Latte", "Catppuccin Mocha", "Gruvbox Dark"] {
        bar = bar.child(Button::new(name).variant(ButtonVariant::Ghost).build(k));
    }
    bar.child(Button::new("Load theme…").build(k))
        .child(el().grow(1.0))
        .child(Switch::new(false).label("Live feed (50 msg/s)").build(k))
}

fn conversation(s: &State, k: &Kit) -> El {
    let c = &s.dataset.conversations[s.open];
    let subtitle = format!("{} members · {} of {} messages loaded", c.members.len() + 1, s.loaded(), c.messages.len());
    let header = row().key("header").px(16.0).py(8.0).gap(12.0).center_y()
        .child(text(c.title.clone()).font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(subtitle).font(k.ty.small).color(k.c.text_muted).truncate().min_w(0.0));

    let offset = s.offset.clone();
    let rows = col().key("rows").growth(GrowthSpec::default())
        .virtual_rows(
            s.loaded(),
            80.0,
            |s: &State, i| format!("m{}", s.dataset.conversations[s.open].messages[s.window_start + i].id.0).into(),
            |s: &State, i| message_row(s, s.window_start + i),
        )
        .virtual_rows_version(s.open)
        .on_visible_rows(|s: &mut State, r| s.visible_rows(r))
        .selection_group(true);
    let list = col().key("scroller").scroll(ScrollSpec::stick_bottom()).grow(1.0).min_h(0.0)
        .on_scroll_offset(move |p| offset.set(p.offset[1]))
        .child(rows);
    let mut list_area = col().grow(1.0).min_h(0.0).child(list);
    if s.loading {
        list_area = list_area.child(
            row().w_full().center().absolute(0.0, 8.0)
                .child(text("Loading older messages…").font(k.ty.text_xsmall).color(k.c.text_muted)),
        );
    }

    let composer = TextArea::new(&s.composer)
        .placeholder("Message")
        .auto_grow(1, 8)
        .width(None)
        .on_edit(|s: &mut State| &mut s.composer)
        .on_submit(|s: &mut State, _: &mut Tx| s.send())
        .build(k)
        .key("composer");
    col().grow(1.0).min_h(0.0)
        .child(header)
        .child(list_area)
        .child(row().px(16.0).py(12.0).child(composer))
}

fn status(s: &State, k: &Kit) -> El {
    row().px(16.0).py(4.0).gap(16.0)
        .child(text(format!("{} messages", s.dataset.message_count())).font(k.ty.text_xsmall).color(k.c.text_muted))
}

/// One row: optional day separator plus a bubble, as the GPUI spike's `MessageRow`.
fn message_row(s: &State, ix: usize) -> El {
    let c = &s.dataset.conversations[s.open];
    let m = &c.messages[ix];
    let previous = ix.checked_sub(1).map(|p| &c.messages[p]);
    memo(format!("m{}", m.id.0), s.dark, || {
        let k = Kit::neutral(s.dark);
        let outgoing = m.sender == Sender::Me;
        let (bg, fg) = if outgoing { (k.c.bg_accent, k.c.text_contrast) } else { (k.c.bg_button_neutral, k.c.text_base) };
        let mut bubble = col().min_w(0.0).max_w(BUBBLE_MAX_W).gap(4.0).px(12.0).py(8.0).radius(12.0).fill(bg);
        if !outgoing && c.kind == ConversationKind::Group {
            bubble = bubble.child(text(s.dataset.sender_name(m.sender).to_string()).font(k.ty.small_medium).color(k.c.text_accent));
        }
        if let Some(reply) = m.reply_to.and_then(|id| c.position(id)).map(|p| &c.messages[p]) {
            let excerpt: String = if reply.body.is_empty() { "Photo".into() } else { reply.body.chars().take(140).collect() };
            bubble = bubble.child(
                row().radius(6.0).fill(fg.alpha(0.08))
                    .child(el().w(2.0).fill(k.c.border_focus).self_stretch())
                    .child(
                        col().px(8.0).py(4.0).min_w(0.0)
                            .child(text(s.dataset.sender_name(reply.sender).to_string()).font(k.ty.small_medium).color(fg))
                            .child(text(excerpt).font(k.ty.small).color(fg).wrap().max_lines(2)),
                    ),
            );
        }
        if !m.body.is_empty() {
            bubble = bubble.child(text(m.body.clone()).font(k.ty.body).color(fg).wrap().selectable(true));
        }
        let mut footer = row().justify_end().gap(8.0);
        if !m.reactions.is_empty() {
            let reactions = m.reactions.iter().map(|r| format!("{} {}", r.emoji, r.count)).collect::<Vec<_>>().join("  ");
            footer = footer.child(text(reactions).font(k.ty.text_xsmall).color(fg.alpha(0.7)));
        }
        bubble = bubble.child(footer.child(text(m.time_label()).font(k.ty.text_xsmall).color(fg.alpha(0.7))));

        let mut r = col().w_full().px(16.0).py(4.0);
        let day = m.date_label();
        if previous.is_none_or(|p| p.date_label() != day) {
            r = r.child(row().w_full().justify_center().py(8.0).child(text(day).font(k.ty.text_xsmall).color(k.c.text_muted)));
        }
        let line = row().w_full();
        r.child(if outgoing { line.justify_end().child(bubble) } else { line.child(bubble) })
    })
}

//! Spike: a Signal-style chat window on Rune, fixture data only (no network, no account).
//!
//! Checks the UI-side risks: a long virtualized timeline (4000 messages) that stays smooth, and a
//! composer where CJK input-method composition works and Return sends.
//!
//! ```sh
//! cargo run -p sr-ui                                   # window
//! cargo run -p sr-ui -- --snap out/chat-dark.png --scene dark --settle
//! cargo test -p sr-ui --release -- --nocapture         # IME + timeline tests, scroll timings
//! ```

#![forbid(unsafe_code)]

mod fixture;
#[cfg(test)]
mod tests;

use fixture::{Conv, Msg};
use rune::{AppSpec, Color, Cx, El, GrowthSpec, ScrollSpec, TextEdit, Tx, col, memo, oklch, row, text};
use rune_kit::{Kit, TextArea};

pub const LONG_THREAD: usize = 4000;

pub struct State {
    pub dark: bool,
    pub convs: Vec<Conv>,
    pub selected: usize,
    pub composer: TextEdit,
    pub sent: u64,
}

impl Default for State {
    fn default() -> Self {
        let mut composer = TextEdit::new("");
        composer.focused = true;
        State { dark: true, convs: fixture::conversations(LONG_THREAD), selected: 0, composer, sent: 0 }
    }
}

impl State {
    pub fn thread(&self) -> &[Msg] {
        &self.convs[self.selected].messages
    }

    /// Return in the composer: append the text as an outgoing message.
    pub fn send(&mut self) {
        let body = self.composer.text.trim_end().to_string();
        if body.trim().is_empty() {
            return;
        }
        self.sent += 1;
        let conv = &mut self.convs[self.selected];
        let id = format!("{}-out{}", conv.id, self.sent);
        conv.messages.push(Msg { id, mine: true, body, time: "now".into() });
        self.composer.clear();
    }
}

fn signal_blue() -> Color {
    oklch(0.56, 0.19, 263.0)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = Kit::neutral(s.dark);
    let body = row().w_full().h_full().fill(k.c.page).child(sidebar(s, &k)).child(conversation(s, &k));
    rune_kit::root(body, Vec::new())
}

fn sidebar(s: &State, k: &Kit) -> El {
    let rows = col().key("convs").growth(GrowthSpec::default()).virtual_rows(
        s.convs.len(),
        60.0,
        |s: &State, i| s.convs[i].id.as_str().into(),
        |s: &State, i| conv_row(s, i),
    );
    col().key("sidebar").w(300.0).h_full().fill(k.c.bg_base)
        .child(text("Chats").font(k.ty.body_medium).color(k.c.text_base).px(16.0).py(14.0))
        .child(col().scroll(ScrollSpec { stick_bottom: false }).grow(1.0).min_h(0.0).child(rows))
}

fn conv_row(s: &State, i: usize) -> El {
    let k = Kit::neutral(s.dark);
    let c = &s.convs[i];
    let id = c.id.clone();
    let last = c.messages.last().map(|m| m.body.as_str()).unwrap_or("");
    let selected = i == s.selected;
    let mut r = col().px(16.0).py(10.0).gap(2.0).w_full()
        .role("button").label(c.name.clone()).focusable(true)
        .hover(k.c.hover)
        .on_press(move |s: &mut State| {
            if let Some(i) = s.convs.iter().position(|c| c.id == id) {
                s.selected = i;
                s.convs[i].unread = 0;
            }
        })
        .child(text(c.name.clone()).font(k.ty.ui_medium).color(k.c.text_base).truncate())
        .child(text(last.to_string()).font(k.ty.small).color(k.c.text_muted).truncate());
    if selected {
        r = r.fill(k.c.pressed);
    }
    r
}

fn conversation(s: &State, k: &Kit) -> El {
    let conv = &s.convs[s.selected];
    let header = row().key("header").h(52.0).px(20.0).center_y().fill(k.c.bg_base)
        .child(text(conv.name.clone()).font(k.ty.body_medium).color(k.c.text_base));
    let timeline = col().key("timeline").growth(GrowthSpec::default())
        .virtual_rows(
            s.thread().len(),
            56.0,
            |s: &State, i| s.thread()[i].id.as_str().into(),
            |s: &State, i| {
                let m = &s.thread()[i];
                memo(&m.id, s.dark, || bubble(m, s.dark))
            },
        )
        .virtual_rows_version(&conv.id)
        .virtual_rows_append_only()
        .selection_group(true);
    let composer = TextArea::new(&s.composer)
        .placeholder("发消息 / Message")
        .auto_grow(1, 6)
        .width(None)
        .on_edit(|s: &mut State| &mut s.composer)
        .on_submit(|s: &mut State, _: &mut Tx| s.send())
        .build(k)
        .key("composer");
    col().grow(1.0).h_full().min_w(0.0)
        .child(header)
        .child(col().key("scroller").scroll(ScrollSpec::stick_bottom()).grow(1.0).min_h(0.0).child(timeline))
        .child(row().px(16.0).py(12.0).fill(k.c.bg_base).child(composer))
}

fn bubble(m: &Msg, dark: bool) -> El {
    let k = Kit::neutral(dark);
    let (fill, fg) = if m.mine { (signal_blue(), k.c.white) } else { (k.c.bg_button_neutral, k.c.text_base) };
    let b = col().max_w(520.0).px(12.0).py(8.0).gap(2.0).radius(16.0).fill(fill)
        .child(text(m.body.clone()).font(k.ty.body).color(fg).wrap().selectable(true))
        .child(text(m.time.clone()).font(k.ty.text_xsmall).color(fg.alpha(0.7)));
    // Row padding, not gaps: virtual rows need internal spacing.
    let r = row().w_full().px(20.0).py(3.0);
    if m.mine { r.justify_end().child(b) } else { r.child(b) }
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: &[
            ("dark", |s| s.dark = true),
            ("light", |s| s.dark = false),
            ("group", |s| s.selected = 1),
        ],
        ..AppSpec::new("signal-rune spike", (1100.0, 760.0), State::default, view)
    }
}

fn main() {
    rune::run(spec());
}

//! Themes: how the window is coloured. A theme has a light and a dark look; whether the window
//! is light or dark is chosen apart (Settings → Appearance: system, light, dark), so any theme
//! follows the system. "Default" is Rune's neutral palette, as sr looked before themes; the
//! others name sr's surfaces and Rune derives the rest (hover, borders, secondary text) from
//! them (`Kit::from_palette`).
//!
//! The theme in use is set once a frame (`set`, from `view`) and read wherever colours are
//! drawn (`kit`, `accent`), as the light/dark choice already is.

use std::cell::RefCell;

use rune::Color;
use rune_kit::{Kit, PaletteSeed};

/// One look of a theme. Hex colours, `#rrggbb`.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The navigation rail (`bg_deep`).
    pub rail: &'static str,
    /// The chat list and panels (`bg_base`).
    pub list: &'static str,
    /// Behind the messages (`page`).
    pub chat: &'static str,
    pub text: &'static str,
    /// Buttons, links, unread counts, the send button.
    pub accent: &'static str,
    /// What I send, in a chat without a colour of its own.
    pub mine: &'static str,
    /// What others send (`bg_button_neutral`).
    pub other: &'static str,
}

pub struct Preset {
    pub id: &'static str,
    pub zh: &'static str,
    pub en: &'static str,
    /// `None`: Rune's neutral palette (Default).
    pub looks: Option<(Look, Look)>,
}

const fn look(rail: &'static str, list: &'static str, chat: &'static str, text: &'static str, accent: &'static str, mine: &'static str, other: &'static str) -> Look {
    Look { rail, list, chat, text, accent, mine, other }
}

/// The themes, Default first. Each: (light, dark).
pub const PRESETS: [Preset; 8] = [
    Preset { id: "default", zh: "默认", en: "Default", looks: None },
    Preset {
        id: "paper",
        zh: "纸张",
        en: "Paper",
        looks: Some((
            look("#e6dccb", "#efe8da", "#f6f1e7", "#3a3226", "#a65a2e", "#a65a2e", "#e9e0cf"),
            look("#17130f", "#221d18", "#1c1814", "#ece3d3", "#d08a55", "#6b4a2c", "#2c261f"),
        )),
    },
    Preset {
        id: "ink",
        zh: "墨黑",
        en: "Ink",
        looks: Some((
            look("#f4f4f5", "#ffffff", "#ffffff", "#000000", "#0a58d8", "#0a58d8", "#efeff1"),
            look("#000000", "#000000", "#000000", "#f5f5f5", "#4c8dff", "#1f5fd6", "#161618"),
        )),
    },
    Preset {
        id: "forest",
        zh: "松林",
        en: "Forest",
        looks: Some((
            look("#dde7da", "#eaf0e8", "#f4f7f3", "#1d2a1f", "#2f7d4f", "#2f7d4f", "#e2eadf"),
            look("#0e1511", "#17211a", "#121a15", "#e4eee6", "#4fb37a", "#2e6b48", "#1f2b23"),
        )),
    },
    Preset {
        id: "dusk",
        zh: "暮紫",
        en: "Dusk",
        looks: Some((
            look("#e5ddf2", "#efeaf7", "#f7f5fb", "#241d33", "#6b4fd8", "#6b4fd8", "#ebe6f5"),
            look("#110e19", "#1b1728", "#15121f", "#ece8f7", "#9a82ff", "#5b45c2", "#251f36"),
        )),
    },
    Preset {
        id: "coral",
        zh: "珊瑚",
        en: "Coral",
        looks: Some((
            look("#f9e1d8", "#fdeee8", "#fff8f5", "#33201a", "#c44a2b", "#c44a2b", "#f8e6df"),
            look("#170f0d", "#231916", "#1c1412", "#f6e9e4", "#ff8a66", "#b8462a", "#2f221e"),
        )),
    },
    Preset {
        id: "celadon",
        zh: "青瓷",
        en: "Celadon",
        looks: Some((
            look("#d9e9e6", "#e7f1ef", "#f3f8f7", "#17302c", "#2a7f74", "#2a7f74", "#e0edea"),
            look("#0b1413", "#142220", "#0f1a19", "#e2f1ee", "#52c2b3", "#276f66", "#1b2d2a"),
        )),
    },
    Preset {
        id: "contrast",
        zh: "高对比",
        en: "High contrast",
        looks: Some((
            look("#ffffff", "#ffffff", "#ffffff", "#000000", "#0037b3", "#0037b3", "#e6e6e6"),
            look("#000000", "#000000", "#000000", "#ffffff", "#ffd400", "#ffd400", "#262626"),
        )),
    },
];

/// Accent colours offered over a theme's own (Settings → Appearance), as (zh, en, hex).
pub const ACCENTS: [(&str, &str, &str); 6] = [
    ("蓝", "Blue", "#346be2"),
    ("绿", "Green", "#2f7d4f"),
    ("紫", "Purple", "#6b4fd8"),
    ("橙红", "Orange red", "#c44a2b"),
    ("青", "Teal", "#2a7f74"),
    ("棕", "Brown", "#a65a2e"),
];

/// Signal's blue: Default's accent.
pub fn signal_blue() -> Color {
    rune::oklch(0.56, 0.19, 263.0)
}

fn color(hex: &str) -> Color {
    rune::color::hex(hex).unwrap_or(Color::BLACK)
}

/// The theme with this id; Default for an unknown one.
pub fn preset(id: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[0])
}

/// What the window is drawn with: a theme, light or dark, and an accent picked over the theme's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub preset: &'static str,
    pub accent: Option<Color>,
}

impl Default for Theme {
    fn default() -> Self {
        Theme { preset: PRESETS[0].id, accent: None }
    }
}

impl Theme {
    pub fn from_prefs(p: &crate::prefs::Prefs) -> Theme {
        Theme { preset: preset(&p.look).id, accent: p.accent.as_deref().and_then(rune::color::hex) }
    }

    fn look(&self, dark: bool) -> Option<Look> {
        preset(self.preset).looks.map(|(light, night)| if dark { night } else { light })
    }

    pub fn accent(&self, dark: bool) -> Color {
        self.accent.unwrap_or_else(|| self.look(dark).map_or_else(signal_blue, |l| color(l.accent)))
    }

    /// What I send in, in a chat without a colour of its own: the accent picked, else the theme's.
    pub fn mine(&self, dark: bool) -> Color {
        self.accent.unwrap_or_else(|| self.look(dark).map_or_else(signal_blue, |l| color(l.mine)))
    }

    pub fn kit(&self, dark: bool) -> Kit {
        let Some(l) = self.look(dark) else { return Kit::neutral(dark) };
        let mut k = Kit::from_palette(PaletteSeed { bg: color(l.list), fg: color(l.text), accent: self.accent(dark) });
        k.c.page = color(l.chat);
        k.c.bg_deep = color(l.rail);
        k.c.bg_button_neutral = color(l.other);
        k
    }
}

/// Text or an icon on `fill`: white, unless white would be hard to read there and black reads
/// better.
pub fn ink_on(fill: Color) -> Color {
    let l = fill.luminance();
    let (white, black) = (1.05 / (l + 0.05), (l + 0.05) / 0.05);
    if white >= 4.5 || white >= black { Color::WHITE } else { Color::BLACK }
}

thread_local! {
    static CURRENT: RefCell<(Theme, bool)> = RefCell::new((Theme::default(), false));
    /// The last kit built, for the theme and lightness it was built for.
    static KIT: RefCell<Option<((Theme, bool), Kit)>> = const { RefCell::new(None) };
}

/// The theme this frame is drawn with (from `view`).
pub fn set(theme: Theme, dark: bool) {
    CURRENT.with(|c| *c.borrow_mut() = (theme, dark));
}

pub fn current() -> Theme {
    CURRENT.with(|c| c.borrow().0)
}

/// The kit for the theme in use, light or dark.
pub fn kit(dark: bool) -> Kit {
    let theme = current();
    KIT.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((key, k)) = cache.as_ref()
            && *key == (theme, dark)
        {
            return k.clone();
        }
        let k = theme.kit(dark);
        *cache = Some(((theme, dark), k.clone()));
        k
    })
}

/// The accent of the theme in use.
pub fn accent() -> Color {
    CURRENT.with(|c| {
        let (theme, dark) = *c.borrow();
        theme.accent(dark)
    })
}

/// What I send in, in a chat without a colour of its own.
pub fn mine() -> Color {
    CURRENT.with(|c| {
        let (theme, dark) = *c.borrow();
        theme.mine(dark)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        let (x, y) = (a.luminance(), b.luminance());
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// Default is sr as it looked before themes: Rune's neutral palette and Signal's blue.
    #[test]
    fn default_is_the_look_before_themes() {
        let t = Theme::default();
        for dark in [false, true] {
            let (a, b) = (t.kit(dark), Kit::neutral(dark));
            assert_eq!((a.c.page, a.c.bg_base, a.c.bg_deep, a.c.text_base), (b.c.page, b.c.bg_base, b.c.bg_deep, b.c.text_base));
            assert_eq!(t.accent(dark), signal_blue());
        }
    }

    /// Every theme reads: text on its surfaces, and on both kinds of bubble.
    #[test]
    fn every_theme_reads() {
        for p in &PRESETS[1..] {
            let (light, dark) = p.looks.unwrap();
            for l in [light, dark] {
                for surface in [l.rail, l.list, l.chat, l.other] {
                    assert!(contrast(color(l.text), color(surface)) >= 7.0, "{}: text on {surface}", p.id);
                }
                let mine = color(l.mine);
                assert!(contrast(ink_on(mine), mine) >= 4.5, "{}: text on my bubbles", p.id);
                let accent = color(l.accent);
                assert!(contrast(ink_on(accent), accent) >= 4.5, "{}: the send button", p.id);
                // Links and unread counts use the accent on the list and chat.
                assert!(contrast(accent, color(l.chat)) >= 3.0, "{}: the accent on the chat", p.id);
            }
        }
    }

    #[test]
    fn a_picked_accent_colours_buttons_and_my_bubbles() {
        let green = rune::color::hex("#2f7d4f").unwrap();
        let t = Theme { preset: "dusk", accent: Some(green) };
        assert_eq!((t.accent(false), t.mine(true)), (green, green));
        assert_eq!(t.kit(false).c.bg_accent, green);
        assert_eq!(Theme { preset: "dusk", accent: None }.mine(true), color("#5b45c2"));
    }

    #[test]
    fn ink_reads_on_pale_and_deep_fills() {
        assert_eq!(ink_on(color("#ffd400")), Color::BLACK);
        assert_eq!(ink_on(color("#346be2")), Color::WHITE);
        assert_eq!(ink_on(signal_blue()), Color::WHITE);
    }

    #[test]
    fn an_unknown_theme_is_default() {
        assert_eq!(preset("gone").id, "default");
        let mut p = crate::prefs::Prefs::default();
        p.look = "forest".into();
        p.accent = Some("#c44a2b".into());
        let t = Theme::from_prefs(&p);
        assert_eq!((t.preset, t.accent), ("forest", rune::color::hex("#c44a2b")));
    }
}

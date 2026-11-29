//! Avatars: a coloured circle with initials (no profile photos yet), or the Note to Self glyph.

use rune::{Color, El, el, icon, oklch, text};
use rune_kit::Kit;

use super::icons;

/// A person's name colour in group chats, stable per ACI (as Signal colours senders).
pub fn name_color(aci: &str, dark: bool) -> Color {
    oklch(if dark { 0.74 } else { 0.55 }, 0.14, hue(aci))
}

/// A stable hue per thread key, so a person keeps their colour.
fn hue(key: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in key.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16777619);
    }
    (h % 360) as f32
}

/// First character for CJK names; first letters of the first two words otherwise.
fn initials(name: &str) -> String {
    let name = name.trim();
    let Some(first) = name.chars().next() else { return "?".into() };
    // CJK or mixed names ("Alice 王"): one character reads best.
    if !name.is_ascii() {
        return first.to_uppercase().to_string();
    }
    name.split_whitespace()
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

/// `photo`: the profile or group avatar, drawn over the initials once decoded.
pub fn avatar(k: &Kit, key: &str, title: &str, is_self: bool, size: f32, photo: Option<&rune::Image>) -> El {
    let circle = el().size(size, size).radius(size / 2.0).center();
    if is_self {
        return circle.fill(k.c.text_base.alpha(0.14)).child(icon(&icons::NOTE, size * 0.55).color(k.c.text_base.alpha(0.75)));
    }
    if let Some(img) = photo {
        // A face still decoding draws as an empty disc, not initials that flash away.
        return if img.error().is_some() {
            initials_disc(circle, key, title, size)
        } else if img.is_ready() {
            circle.fill(oklch(0.58, 0.11, hue(key))).pixels(img.pixels())
        } else {
            circle.fill(oklch(0.58, 0.11, hue(key)).alpha(0.35))
        };
    }
    initials_disc(circle, key, title, size)
}

fn initials_disc(circle: El, key: &str, title: &str, size: f32) -> El {
    let font = crate::ui::ts(size * 0.4, 600.0);
    circle
        .fill(oklch(0.58, 0.11, hue(key)))
        .child(text(initials(title)).font(font).color(Color::WHITE))
}

/// A donor badge: its name, and Signal's artwork for dark and light themes.
#[derive(Clone)]
pub struct Badge {
    pub name: String,
    pub dark: rune::Image,
    pub light: rune::Image,
}

/// An avatar with the person's donor badge at its lower right, as Signal shows it.
pub fn badged(avatar: El, size: f32, badge: Option<&Badge>, dark: bool) -> El {
    let Some(b) = badge else { return avatar };
    let img = if dark { &b.dark } else { &b.light };
    if !img.is_ready() {
        return avatar;
    }
    let d = (size * 0.44).round().max(12.0);
    let at = size - d + 2.0;
    el().size(size, size)
        .child(avatar)
        .child(el().size(d, d).pixels(img.pixels()).absolute(at, at).help(b.name.clone()))
}

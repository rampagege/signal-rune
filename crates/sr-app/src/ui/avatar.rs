//! Avatars: a coloured circle with initials (no profile photos yet), or the Note to Self glyph.

use rune::{Color, El, el, icon, oklch, text};
use rune_kit::Kit;

use super::icons;

/// The colours of names in a group chat, as Signal Desktop assigns them (nothing the server
/// sends: each client works them out the same way). The group's members, sorted by ACI, take
/// these hues in turn, round again after 36.
const NAME_HUES: [u16; 36] = [200, 120, 300, 10, 210, 330, 230, 180, 30, 340, 270, 90, 0, 150, 240, 40, 160, 280, 80, 320, 20, 140, 260, 60, 350, 100, 290, 130, 220, 50, 170, 250, 70, 190, 310, 110];

/// Signal's contact colours by hue (000, 010, … 350): for a light and a dark background.
const NAME_COLORS: [(u32, u32); 36] = [
    (0xd00b0b, 0xff7070), (0xc13215, 0xff6f52), (0xb34209, 0xf57a3d), (0x9c5711, 0xd5920b), (0x866118, 0xd68f00), (0x76681e, 0xb89b0a),
    (0x6b6b24, 0xa4a437), (0x5e6e0c, 0x8faa09), (0x4b7000, 0x74ad00), (0x3d7406, 0x5eb309), (0x2d7906, 0x42b309), (0x2d761e, 0x43b42d),
    (0x067906, 0x0ab80a), (0x32763e, 0x4baf5c), (0x06792d, 0x0ab844), (0x007a3d, 0x00b85c), (0x067953, 0x00b87a), (0x067462, 0x09b397),
    (0x007575, 0x00b2b2), (0x077288, 0x00aed1), (0x006da3, 0x00a7fa), (0x5b6976, 0x8ba1b6), (0x2662d9, 0x7da1e8), (0x2e51ff, 0x8599ff),
    (0x5151f6, 0x9494ff), (0x6447f5, 0xa18ff9), (0x7a3df5, 0xaf8af9), (0x8f2af4, 0xbf80ff), (0xa20ced, 0xcf7cf8), (0xaf0bd0, 0xe06ef7),
    (0xb814b8, 0xf65af6), (0xc20aa3, 0xf75fdd), (0xc70a88, 0xf76ec9), (0xcc0066, 0xf76eb2), (0xd00b4d, 0xff6b9c), (0xd00b2c, 0xf77389),
];

/// Each member's place in the group's name colours: by ACI, in order. (Signal Desktop
/// compares the ACIs as strings; they are lower-case hex, so bytes compare the same.)
pub fn member_colors<'a>(acis: impl IntoIterator<Item = &'a String>) -> std::collections::HashMap<String, usize> {
    let mut sorted: Vec<&String> = acis.into_iter().collect();
    sorted.sort();
    sorted.dedup();
    sorted.into_iter().enumerate().map(|(i, aci)| (aci.clone(), i)).collect()
}

/// The name colour of the member at `place` (someone who isn't a member has the first, as
/// in Signal Desktop).
pub fn name_color(place: usize, dark: bool) -> Color {
    let (light, on_dark) = NAME_COLORS[usize::from(NAME_HUES[place % NAME_HUES.len()] / 10)];
    rune::color::hex(&format!("#{:06x}", if dark { on_dark } else { light })).unwrap_or(Color::WHITE)
}

/// A stable hue per thread key, so a person keeps their colour.
fn hue(key: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in key.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(16777619);
    }
    (h % 360) as f32
}

/// A person's or chat's colour (their avatar's, without a photo): what the call screen glows with.
pub fn tint(key: &str) -> Color {
    oklch(0.58, 0.11, hue(key))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// As Signal Desktop: members in ACI order take the hues 200, 120, 300, 010, … in turn.
    #[test]
    fn group_names_take_signals_colours_in_aci_order() {
        let acis: Vec<String> = ["c0", "0a", "f1", "5b", "0a"].iter().map(|a| format!("{a}000000-0000-4000-8000-000000000000")).collect();
        let places = member_colors(&acis);
        let place = |prefix: &str| places[&format!("{prefix}000000-0000-4000-8000-000000000000")];
        assert_eq!((place("0a"), place("5b"), place("c0"), place("f1")), (0, 1, 2, 3), "by ACI, each once");
        // First: hue 200 (blue); fourth: hue 010 (orange-red). Dark and light backgrounds differ.
        let hex = |c: Color| c.hex();
        assert_eq!(hex(name_color(0, true)), "#00a7faff");
        assert_eq!(hex(name_color(0, false)), "#006da3ff");
        assert_eq!(hex(name_color(3, true)), "#ff6f52ff");
        assert_eq!(hex(name_color(1, true)), "#0ab80aff");
        // The thirty-seventh member starts over.
        assert_eq!(name_color(36, true), name_color(0, true));
        // Every hue is used once in a round.
        let mut hues = NAME_HUES.to_vec();
        hues.sort();
        assert_eq!(hues, (0..36).map(|i| i * 10).collect::<Vec<u16>>());
    }
}

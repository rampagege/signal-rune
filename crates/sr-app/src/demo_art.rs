//! Pictures for the README scene, drawn here (nobody's photo, nothing downloaded): a mountain
//! sunrise for a shared photo, and a round "summit" sticker.

use image::{Rgba, RgbaImage};

type Rgb = [f32; 3];

fn hex(c: u32) -> Rgb {
    [((c >> 16) & 0xff) as f32 / 255.0, ((c >> 8) & 0xff) as f32 / 255.0, (c & 0xff) as f32 / 255.0]
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn png(img: &RgbaImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let _ = img.write_to(&mut out, image::ImageFormat::Png);
    out.into_inner()
}

/// A ridge line, 0..1 across: sharp peaks (folded sines), different for each `seed`.
fn ridge(u: f32, seed: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let fold = |f: f32, p: f32| 1.0 - (u * tau * f + p).sin().abs();
    0.55 * fold(0.9, seed) + 0.28 * fold(2.3, seed * 1.7) + 0.12 * fold(5.1, seed * 0.6) + 0.05 * fold(11.0, seed * 2.9)
}

fn sky(v: f32) -> Rgb {
    let stops = [(0.0, hex(0x1f2a5a)), (0.28, hex(0x6a4f93)), (0.46, hex(0xe98a6a)), (0.58, hex(0xfcd39b))];
    let mut c = stops[0].1;
    for w in stops.windows(2) {
        c = mix(c, w[1].1, smooth(w[0].0, w[1].0, v));
    }
    c
}

/// A sunrise over four ranges of mountains, nearest with pines, as a PNG.
pub fn sunrise(w: u32, h: u32) -> Vec<u8> {
    let (fw, fh) = (w as f32, h as f32);
    let sun = (0.64 * fw, 0.47 * fh);
    let sun_r = 0.05 * fw;
    // (base height, rise, colour, seed): far to near.
    let ranges = [(0.60, 0.22, hex(0xa07fa9), 1.1), (0.68, 0.20, hex(0x70598c), 2.4), (0.78, 0.17, hex(0x40365f), 3.8), (0.90, 0.12, hex(0x1d1b36), 5.3)];
    let tops: Vec<Vec<f32>> = ranges.iter().map(|(base, rise, _, seed)| (0..w).map(|x| fh * (base - rise * ridge(x as f32 / fw, *seed))).collect()).collect();
    let spacing = fw / 70.0;
    let mut img = RgbaImage::new(w, h);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut c = sky(fy / fh);
        let d = ((fx - sun.0).powi(2) + (fy - sun.1).powi(2)).sqrt();
        c = mix(c, hex(0xffe3b0), (1.0 - d / (0.4 * fw)).max(0.0).powi(2) * 0.55);
        c = mix(c, hex(0xfff3d8), sun_r - d + 0.5);
        for (i, (base, rise, colour, _)) in ranges.iter().enumerate() {
            let top = tops[i][x as usize];
            if fy + 1.0 < top {
                continue;
            }
            // Lit at the crest, deeper below; the far ones fade into the haze.
            let depth = ((fy - top) / (0.25 * fh)).clamp(0.0, 1.0);
            let mut m = mix(*colour, [colour[0] * 0.78, colour[1] * 0.78, colour[2] * 0.82], depth);
            m = mix(m, sky(base - rise * 0.5), 0.3 * (3 - i) as f32 / 3.0);
            c = mix(c, m, fy - top + 0.5);
        }
        // Pines on the nearest ridge.
        let near = &tops[3];
        let slot = (fx / spacing).floor();
        for k in [slot - 1.0, slot, slot + 1.0] {
            let tx = (k + 0.5) * spacing + (k * 12.9898).sin() * spacing * 0.3;
            if tx < 0.0 || tx >= fw {
                continue;
            }
            let tall = spacing * (1.6 + 0.9 * ((k * 78.233).sin() * 0.5 + 0.5));
            let base = near[tx as usize] + 2.0;
            let tip = base - tall;
            if fy > tip && fy < base + 1.0 {
                let half = (fy - tip) / tall * spacing * 0.42;
                c = mix(c, hex(0x15142a), half - (fx - tx).abs() + 0.5);
            }
        }
        *px = Rgba([(c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, 255]);
    }
    png(&img)
}

/// Inside the triangle `a b c` (either winding).
fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let side = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2, d3) = (side(a, b, p), side(b, c, p), side(c, a, p));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

/// One point of the sticker, in 0..1 units: its colour and cover, or nothing.
fn sticker_at(u: f32, v: f32) -> Option<(Rgb, f32)> {
    let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
    if d > 0.47 {
        // A soft shadow under the white edge.
        let s = ((u - 0.5).powi(2) + (v - 0.515).powi(2)).sqrt();
        let a = (1.0 - smooth(0.455, 0.49, s)) * 0.35;
        return (a > 0.0).then_some((hex(0x000000), a));
    }
    if d > 0.425 {
        return Some(([1.0, 1.0, 1.0], 1.0));
    }
    let mut c = mix(hex(0x8fd0ff), hex(0xffe0b5), smooth(0.1, 0.75, v));
    let sd = ((u - 0.66).powi(2) + (v - 0.36).powi(2)).sqrt();
    if sd < 0.085 {
        c = hex(0xffc93c);
    }
    let back = ((0.14, 0.80), (0.44, 0.34), (0.78, 0.80));
    if in_triangle((u, v), back.0, back.1, back.2) {
        c = if v < 0.46 { hex(0xf7f9ff) } else { hex(0x3f8f7f) };
    }
    let front = ((0.38, 0.84), (0.64, 0.47), (0.96, 0.84));
    if in_triangle((u, v), front.0, front.1, front.2) {
        c = if v < 0.555 { hex(0xffffff) } else { hex(0x2b6e62) };
    }
    if v > 0.76 {
        c = hex(0x67b86a);
    }
    Some((c, 1.0))
}

/// A round sticker: two snowy peaks and the sun, white-edged, on a clear ground, as a PNG.
pub fn summit_sticker(size: u32) -> Vec<u8> {
    let f = size as f32;
    let mut img = RgbaImage::new(size, size);
    for (x, y, px) in img.enumerate_pixels_mut() {
        // Four samples a pixel: smooth edges.
        let (mut rgb, mut cover) = ([0.0f32; 3], 0.0f32);
        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            if let Some((c, a)) = sticker_at((x as f32 + dx) / f, (y as f32 + dy) / f) {
                for i in 0..3 {
                    rgb[i] += c[i] * a;
                }
                cover += a;
            }
        }
        if cover > 0.0 {
            *px = Rgba([(rgb[0] / cover * 255.0) as u8, (rgb[1] / cover * 255.0) as u8, (rgb[2] / cover * 255.0) as u8, (cover / 4.0 * 255.0) as u8]);
        }
    }
    png(&img)
}

/// A voice note's bars: a few words' worth of rise and fall.
pub fn voice_bars(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let words = (t * 31.0).sin().abs() * 0.6 + (t * 7.0 + 1.0).sin().abs() * 0.4;
            let breath = smooth(0.0, 0.08, t) * (1.0 - smooth(0.9, 1.0, t));
            (0.12 + 0.85 * words * breath).clamp(0.05, 1.0)
        })
        .collect()
}

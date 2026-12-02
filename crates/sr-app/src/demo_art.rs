//! Pictures for the README scene, drawn here (nobody's photo, nothing downloaded): a mountain
//! sunrise for a shared photo, and a voice note's bars.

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

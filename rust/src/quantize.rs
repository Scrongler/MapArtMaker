//! Picks a map color and shade for every pixel. Same rules as ../../javascript/src/quantize.ts.
use crate::data::rgb_of;
use std::sync::LazyLock;

#[derive(Clone)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    /// Red, green, blue, alpha per pixel.
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stair { Off, Classic, Valley, Full }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Match { Oklab, Cielab, Rgb }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dither { None, Floyd, Atkinson, Burkes, Sierra, Bayer2, Bayer4 }

#[derive(Clone, Copy)]
pub struct QuantizeOptions {
    pub stair: Stair,
    pub matching: Match,
    pub dither: Dither,
    /// 0 to 1.
    pub strength: f64,
    /// Most height steps between the lowest and highest colored block.
    pub max_steps: i32,
}

static LINEAR: LazyLock<[f64; 256]> = LazyLock::new(|| std::array::from_fn(|c| {
    let v = c as f64 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}));

fn to_space(space: Match, [r, g, b]: [u8; 3]) -> [f64; 3] {
    let [lr, lg, lb] = [r, g, b].map(|c| LINEAR[c as usize]);
    match space {
        Match::Rgb => [r as f64, g as f64, b as f64],
        Match::Oklab => {
            let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
            let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
            let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();
            [
                0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
                1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
                0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
            ]
        }
        Match::Cielab => {
            let f = |t: f64| if t > 216.0 / 24389.0 { t.cbrt() } else { ((24389.0 / 27.0) * t + 16.0) / 116.0 };
            let x = f((0.4124564 * lr + 0.3575761 * lg + 0.1804375 * lb) / 0.95047);
            let y = f(0.2126729 * lr + 0.7151522 * lg + 0.072175 * lb);
            let z = f((0.0193339 * lr + 0.119192 * lg + 0.9503041 * lb) / 1.08883);
            [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
        }
    }
}

/// Error diffusion: steps right, rows down, share of the error.
fn diffusion(d: Dither) -> &'static [(i32, usize, f64)] {
    match d {
        Dither::Floyd => &[(1, 0, 7.0 / 16.0), (-1, 1, 3.0 / 16.0), (0, 1, 5.0 / 16.0), (1, 1, 1.0 / 16.0)],
        Dither::Atkinson => &[(1, 0, 0.125), (2, 0, 0.125), (-1, 1, 0.125), (0, 1, 0.125), (1, 1, 0.125), (0, 2, 0.125)],
        Dither::Burkes => &[(1, 0, 8.0 / 32.0), (2, 0, 4.0 / 32.0), (-2, 1, 2.0 / 32.0), (-1, 1, 4.0 / 32.0), (0, 1, 8.0 / 32.0), (1, 1, 4.0 / 32.0), (2, 1, 2.0 / 32.0)],
        Dither::Sierra => &[(1, 0, 0.5), (-1, 1, 0.25), (0, 1, 0.25)],
        _ => &[],
    }
}
/// How far, out of 255, ordered dithering may push a channel in total.
const ORDERED_SPREAD: f64 = 64.0;
fn ordered(d: Dither, x: usize, z: usize) -> Option<f64> {
    const TWO: [[u8; 2]; 2] = [[0, 2], [3, 1]];
    const FOUR: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    match d {
        Dither::Bayer2 => Some((TWO[z % 2][x % 2] as f64 + 0.5) / 4.0 - 0.5),
        Dither::Bayer4 => Some((FOUR[z % 4][x % 4] as f64 + 0.5) / 16.0 - 0.5),
        _ => None,
    }
}

pub struct Picked {
    /// Index into the colors, or -1 where the pixel is empty.
    pub pick: Vec<i16>,
    /// 0-3.
    pub shade: Vec<u8>,
}

/// `colors` are base map colors. Only shades that the blocks can really make at that spot are considered,
/// so the build never has to be corrected later.
pub fn quantize(img: &Pixels, colors: &[u8], o: QuantizeOptions) -> Picked {
    let (width, height) = (img.width, img.height);
    let rgb: [Vec<[u8; 3]>; 4] = std::array::from_fn(|s| colors.iter().map(|c| rgb_of(c * 4 + s as u8)).collect());
    let targets: [Vec<[f64; 3]>; 4] = std::array::from_fn(|s| rgb[s].iter().map(|c| to_space(o.matching, *c)).collect());
    let kernel = diffusion(o.dither);
    // Errors reach at most two rows down, so three rows are enough.
    let mut error = vec![0f32; if kernel.is_empty() { 0 } else { width * 3 * 3 }];
    let mut pick = vec![-1i16; width * height];
    let mut shade = vec![0u8; width * height];
    // Per column. Valley: steps in the current climb (+) or descent (-). Classic: current, lowest and highest level.
    let (mut run, mut low, mut high) = (vec![0i32; width], vec![0i32; width], vec![0i32; width]);

    for z in 0..height {
        for x in 0..width {
            let p = z * width + x;
            if img.data[p * 4 + 3] < 128 {
                (run[x], low[x], high[x]) = (0, 0, 0);
                continue;
            }
            let gap_north = z > 0 && pick[p - width] < 0;
            let shades: &[u8] = if o.stair == Stair::Full {
                &[0, 1, 2, 3]
            } else if gap_north {
                &[2] // higher than whatever lies below the gap, so the map always draws it lighter
            } else if o.stair == Stair::Off {
                &[1]
            } else {
                let valley = o.stair == Stair::Valley;
                let up = if valley { run[x] < o.max_steps } else { run[x] + 1 - low[x] <= o.max_steps };
                let down = if valley { -run[x] < o.max_steps } else { high[x] - run[x] + 1 <= o.max_steps };
                match (up, down) { (true, true) => &[1, 2, 0], (true, false) => &[1, 2], (false, true) => &[1, 0], _ => &[1] }
            };

            let push = ordered(o.dither, x, z).map_or(0.0, |v| v * ORDERED_SPREAD * o.strength);
            let wanted: [f64; 3] = std::array::from_fn(|c| {
                let carried = if kernel.is_empty() { 0.0 } else { error[((z % 3) * width + x) * 3 + c] as f64 };
                (img.data[p * 4 + c] as f64 + push + carried + 0.5).floor().clamp(0.0, 255.0)
            });
            let t = to_space(o.matching, wanted.map(|v| v as u8));
            let (mut min, mut best, mut best_shade) = (f64::INFINITY, 0, 1u8);
            for &s in shades {
                for (i, c) in targets[s as usize].iter().enumerate() {
                    let (a, b, d) = (c[0] - t[0], c[1] - t[1], c[2] - t[2]);
                    let distance = a * a + b * b + d * d;
                    if distance < min { (min, best, best_shade) = (distance, i, s); }
                }
            }
            pick[p] = best as i16;
            shade[p] = best_shade;

            if !gap_north {
                if o.stair == Stair::Valley {
                    match best_shade { 2 => run[x] = run[x].max(0) + 1, 0 => run[x] = run[x].min(0) - 1, _ => {} }
                } else if best_shade != 1 {
                    run[x] += best_shade as i32 - 1;
                    low[x] = low[x].min(run[x]);
                    high[x] = high[x].max(run[x]);
                }
            }
            let got = rgb[best_shade as usize][best];
            for &(dx, dz, share) in kernel {
                let nx = x as i32 + dx;
                if nx < 0 || nx as usize >= width || z + dz >= height { continue; }
                let q = (((z + dz) % 3) * width + nx as usize) * 3;
                for c in 0..3 {
                    let miss = (wanted[c] - got[c] as f64) * o.strength;
                    error[q + c] = (error[q + c] as f64 + miss * share) as f32;
                }
            }
        }
        if !kernel.is_empty() {
            error[(z % 3) * width * 3..(z % 3 + 1) * width * 3].fill(0.0);
        }
    }
    Picked { pick, shade }
}

/// Sliders from -100 to 100; 0 changes nothing.
pub fn adjust(img: &mut Pixels, brightness: f64, contrast: f64, saturation: f64) {
    if brightness == 0.0 && contrast == 0.0 && saturation == 0.0 { return; }
    let (c, s, lift) = (1.0 + contrast / 100.0, 1.0 + saturation / 100.0, brightness * 1.28);
    for px in img.data.chunks_exact_mut(4) {
        let grey = 0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64;
        for v in &mut px[..3] {
            *v = ((grey + (*v as f64 - grey) * s - 128.0) * c + 128.0 + lift).round_ties_even().clamp(0.0, 255.0) as u8;
        }
    }
}

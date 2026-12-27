//! Opens pictures and scales them to the size of the map.
use crate::quantize::Pixels;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::io::Cursor;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit { Crop, Stretch, Pad }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Framing {
    pub fit: Fit,
    /// 1 to 8, for Crop.
    pub zoom: f64,
    /// Middle of the crop, 0 to 1 across and down.
    pub center: [f64; 2],
    pub bars: [u8; 3],
    /// Color behind see-through parts, or None to leave them empty.
    pub fill: Option<[u8; 3]>,
}

pub struct Picture {
    pub name: String,
    /// The file as it was opened, for saving projects.
    pub file: Vec<u8>,
    /// Colors are multiplied by alpha, so see-through edges scale without dark fringes.
    full: RgbaImage,
    /// A smaller copy, quick enough to redraw while dragging.
    small: Option<RgbaImage>,
}

const SMALL: u32 = 1024;

impl Picture {
    pub fn open(name: &str, file: Vec<u8>) -> Result<Self, String> {
        let decode = || -> image::ImageResult<DynamicImage> {
            let mut decoder = ImageReader::new(Cursor::new(&file)).with_guessed_format()?.into_decoder()?;
            let turned = decoder.orientation()?;
            let mut img = DynamicImage::from_decoder(decoder)?; // GIF: first frame
            img.apply_orientation(turned);
            Ok(img)
        };
        let mut full = decode()
            .map_err(|_| format!("\"{name}\" could not be opened as a picture. Use a PNG, JPG, WEBP or GIF file."))?
            .into_rgba8();
        for px in full.pixels_mut() {
            let a = px[3] as u32;
            if a < 255 { for c in 0..3 { px[c] = ((px[c] as u32 * a + 127) / 255) as u8; } }
        }
        let (w, h) = full.dimensions();
        let small = (w.max(h) > SMALL).then(|| {
            let shrink = SMALL as f64 / w.max(h) as f64;
            let size = [w, h].map(|v| ((v as f64 * shrink).round() as usize).max(1));
            let data = resample(&full, [0.0, 0.0, w as f64, h as f64], size);
            RgbaImage::from_raw(size[0] as u32, size[1] as u32, data).unwrap()
        });
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let clean: String = stem.chars().filter(|c| c.is_alphanumeric() || " _-".contains(*c)).collect();
        let clean = clean.trim();
        Ok(Self { name: if clean.is_empty() { "map-art".into() } else { clean.into() }, file, full, small })
    }

    /// The part of the picture that Crop keeps: x, y, width, height as fractions. Also returns the center, moved inside.
    pub fn crop(&self, shape: f64, f: &Framing) -> ([f64; 4], [f64; 2]) {
        let (w, h) = (self.full.width() as f64, self.full.height() as f64);
        let cw = w.min(h * shape) / f.zoom;
        let part = [cw / w, cw / shape / h];
        let center: [f64; 2] = std::array::from_fn(|i| f.center[i].min(1.0 - part[i] / 2.0).max(part[i] / 2.0));
        ([center[0] - part[0] / 2.0, center[1] - part[1] / 2.0, part[0], part[1]], center)
    }

    pub fn draw(&self, width: usize, height: usize, f: &Framing, quick: bool) -> Pixels {
        let source = if quick { self.small.as_ref().unwrap_or(&self.full) } else { &self.full };
        let (sw, sh) = (source.width() as f64, source.height() as f64);
        let (mut from, mut to) = ([0.0, 0.0, sw, sh], [0, 0, width, height]);
        match f.fit {
            Fit::Crop => {
                let [x, y, w, h] = self.crop(width as f64 / height as f64, f).0;
                from = [x * sw, y * sh, w * sw, h * sh];
            }
            Fit::Pad => {
                let (w, h) = (self.full.width() as f64, self.full.height() as f64);
                let scale = (width as f64 / w).min(height as f64 / h);
                let (w, h) = (((w * scale).round() as usize).clamp(1, width), ((h * scale).round() as usize).clamp(1, height));
                to = [(width - w) / 2, (height - h) / 2, w, h];
            }
            Fit::Stretch => {}
        }
        let scaled = resample(source, from, [to[2], to[3]]);
        let [r, g, b] = f.bars;
        let mut data = [r, g, b, 255].repeat(width * height);
        for y in 0..to[3] {
            for x in 0..to[2] {
                let s: [u8; 4] = scaled[(y * to[2] + x) * 4..][..4].try_into().unwrap();
                let a = s[3] as u32;
                let px = match f.fill {
                    Some(fill) => [0, 1, 2].map(|c| (s[c] as u32 + (fill[c] as u32 * (255 - a) + 127) / 255).min(255) as u8),
                    None => [0, 1, 2].map(|c| if a == 0 { 0 } else { ((s[c] as u32 * 255 + a / 2) / a).min(255) as u8 }),
                };
                let at = ((y + to[1]) * width + x + to[0]) * 4;
                data[at..at + 3].copy_from_slice(&px);
                data[at + 3] = if f.fill.is_some() { 255 } else { s[3] };
            }
        }
        Pixels { width, height, data }
    }
}

/// For each target pixel along one side: the first source pixel and how much each one counts.
fn weights(start: f64, length: f64, target: usize, limit: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = length / target as f64;
    let reach = scale.max(1.0); // shrinking blends every source pixel in; enlarging blends neighbours
    (0..target).map(|i| {
        let middle = start + (i as f64 + 0.5) * scale;
        let first = ((middle - reach).floor().max(0.0) as usize).min(limit - 1);
        let last = ((middle + reach).ceil() as usize).clamp(first + 1, limit);
        let mut w: Vec<f32> = (first..last).map(|p| (1.0 - ((p as f64 + 0.5 - middle) / reach).abs()).max(0.0) as f32).collect();
        let sum: f32 = w.iter().sum();
        if sum > 0.0 { w.iter_mut().for_each(|v| *v /= sum) } else { w[0] = 1.0 }
        (first, w)
    }).collect()
}

/// Scales part of a picture smoothly. `from` is x, y, width, height and may fall between pixels.
fn resample(img: &RgbaImage, from: [f64; 4], [tw, th]: [usize; 2]) -> Vec<u8> {
    let (sw, sh) = (img.width() as usize, img.height() as usize);
    let across = weights(from[0], from[2], tw, sw);
    let down = weights(from[1], from[3], th, sh);
    let raw = img.as_raw();
    let mut out = Vec::with_capacity(tw * th * 4);
    let mut row = vec![0f32; sw * 4];
    for (first, w) in down {
        row.fill(0.0);
        for (i, weight) in w.iter().enumerate().filter(|(_, w)| **w > 0.0) {
            let line = &raw[(first + i) * sw * 4..][..sw * 4];
            row.iter_mut().zip(line).for_each(|(sum, v)| *sum += *v as f32 * weight);
        }
        for (first, w) in &across {
            let mut px = [0f32; 4];
            for (i, weight) in w.iter().enumerate() {
                for c in 0..4 { px[c] += row[(first + i) * 4 + c] * weight; }
            }
            out.extend(px.map(|v| (v + 0.5) as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
        let mut png = Cursor::new(vec![]);
        RgbaImage::from_fn(w, h, |x, y| image::Rgba(f(x, y))).write_to(&mut png, image::ImageFormat::Png).unwrap();
        Picture::open("my: pic.v2.png", png.into_inner()).unwrap()
    }
    const PLAIN: Framing = Framing { fit: Fit::Crop, zoom: 1.0, center: [0.5; 2], bars: [9, 8, 7], fill: None };

    #[test]
    fn same_size_is_unchanged_and_not_mirrored() {
        let colors = |x: u32, y: u32| [x as u8, y as u8, (x * y) as u8, 255];
        let out = picture(128, 128, colors).draw(128, 128, &PLAIN, false);
        for (i, px) in out.data.chunks(4).enumerate() { assert_eq!(px, colors(i as u32 % 128, i as u32 / 128)); }
    }

    #[test]
    fn crop_pad_fill_and_soft_edges() {
        // Left third red, middle green, right blue: 300 x 100.
        let bars = picture(300, 100, |x, _| [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]][x as usize / 100]);
        assert_eq!(bars.name, "my picv2");
        let at = |p: &Pixels, x: usize, y: usize| p.data[(y * p.width + x) * 4..][..4].to_vec();
        assert_eq!(at(&bars.draw(100, 100, &PLAIN, false), 50, 50), [0, 255, 0, 255]);
        assert_eq!(at(&bars.draw(100, 100, &Framing { center: [0.0, 0.5], ..PLAIN }, false), 50, 50), [255, 0, 0, 255]);
        let pad = bars.draw(90, 90, &Framing { fit: Fit::Pad, ..PLAIN }, false);
        assert_eq!((at(&pad, 45, 5), at(&pad, 5, 45), at(&pad, 85, 45)), (vec![9, 8, 7, 255], vec![255, 0, 0, 255], vec![0, 0, 255, 255]));
        assert_eq!(at(&bars.draw(90, 30, &Framing { fit: Fit::Stretch, ..PLAIN }, false), 85, 5), [0, 0, 255, 255]);
        // White next to nothing must stay white while shrinking, not turn grey.
        let edge = picture(200, 200, |x, _| if x < 99 { [255; 4] } else { [0; 4] });
        let half = edge.draw(100, 100, &PLAIN, false);
        assert!(half.data.chunks(4).all(|p| p[3] == 0 || p[0] >= 250));
        assert_eq!(at(&edge.draw(100, 100, &Framing { fill: Some([1, 2, 3]), ..PLAIN }, false), 90, 5), [1, 2, 3, 255]);
    }

    #[test]
    fn refuses_other_files() {
        assert!(Picture::open("notes.txt", b"hello".to_vec()).err().unwrap().contains("could not be opened"));
    }
}

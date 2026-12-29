//! The slow work, done away from the window: building a map and writing files. Same rules as ../../javascript/src/worker.ts.
use crate::build::*;
use crate::data::*;
use crate::export::*;
use crate::picture::{Framing, Picture};
use crate::quantize::{adjust, Dither, Match, Pixels, Stair};
use std::sync::Arc;

pub struct Job {
    pub picture: Arc<Picture>,
    pub framing: Framing,
    /// Size in pixels.
    pub width: usize,
    pub height: usize,
    pub version: &'static Version,
    pub choices: Choices,
    pub banned: Vec<String>,
    pub support: String,
    pub swaps: Swaps,
    /// Only for the picture in full size.
    pub spots: Spots,
    /// The scaled picture out of a project, used instead of scaling again when the size fits.
    pub fixed: Option<Arc<Pixels>>,
    /// Brightness, contrast, saturation.
    pub sliders: [f64; 3],
    pub options: BuildOptions,
}

pub struct Made {
    pub width: usize,
    pub height: usize,
    /// Map color IDs, or 0 where empty.
    pub colors: Vec<u8>,
    /// Missing when the colors cannot be made with blocks.
    pub build: Option<Build>,
    /// The fingerprint of the build.
    pub print: u32,
    pub tops: Vec<Top>,
    pub parts: Parts,
    data_version: i32,
}

/// The picture at the size of the map, before the sliders.
pub fn scaled(job: &Job) -> Pixels {
    match job.fixed.as_ref().filter(|p| (p.width, p.height) == (job.width, job.height)) {
        Some(p) => Pixels::clone(p),
        None => job.picture.draw(job.width, job.height, &job.framing, false),
    }
}

fn pixels(job: &Job) -> Pixels {
    let mut img = scaled(job);
    adjust(&mut img, job.sliders[0], job.sliders[1], job.sliders[2]);
    img
}

pub fn run(job: &Job) -> Result<Made, String> { make(job, &pixels(job), job.options) }

/// The same picture and settings in several styles.
pub fn compare(job: &Job, styles: &[(Dither, Match)]) -> Result<Vec<Made>, String> {
    let img = pixels(job);
    styles.iter().map(|&(dither, matching)| make(job, &img, BuildOptions { dither, matching, ..job.options })).collect()
}

fn make(job: &Job, img: &Pixels, options: BuildOptions) -> Result<Made, String> {
    let blocks = resolve_choices(job.version, &job.choices, &job.banned);
    let mut made = Made { width: img.width, height: img.height, colors: vec![], build: None, print: 0, tops: vec![], parts: Parts::default(), data_version: job.version.data_version };
    if options.stair == Stair::Full {
        let colors: Vec<u8> = (0..COLORS).filter(|c| *c == WATER || blocks[*c].is_some()).map(|c| c as u8).collect();
        made.colors = file_only_colors(img, &colors, options);
        return Ok(made);
    }
    let support = resolve_support(job.version, &job.support, &job.banned)?;
    let usable = |id: &str| job.version.blocks.iter().find(|b| b.id == id && !job.banned.contains(&b.id));
    let changes = Changes {
        swap: job.swaps.iter().filter_map(|(from, to)| Some((from.as_str(), usable(to)?))).collect(),
        paint: job.spots.iter().filter_map(|(&i, id)| Some((i, usable(id)?))).collect(),
    };
    let build = make_changed_build(img, &blocks.into_iter().flatten().collect::<Vec<_>>(), support, options, &changes)?;
    made.tops = top_blocks(&build);
    made.colors = map_colors(&build, &made.tops);
    made.parts = parts_lists(&build);
    made.print = fingerprint(&build);
    made.build = Some(build);
    Ok(made)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format { Litematic, Nbt, Dat }

/// The file name to offer for a save.
pub fn file_name(name: &str, made: &Made, format: Format, split: bool, first_map: u32) -> String {
    let several = made.width * made.height > MAP * MAP;
    match format {
        Format::Dat if several => format!("{name}_dat.zip"),
        Format::Dat => map_dat_name(first_map, made.data_version),
        Format::Litematic if split && several => format!("{name}_litematic.zip"),
        Format::Nbt if split && several => format!("{name}_nbt.zip"),
        Format::Litematic => format!("{name}.litematic"),
        Format::Nbt => format!("{name}.nbt"),
    }
}

/// The finished file. `now` is in milliseconds.
pub fn save(made: &Made, name: &str, format: Format, split: bool, first_map: u32, now: i64) -> Result<Vec<u8>, String> {
    let (columns, rows) = (made.width / MAP, made.height / MAP);
    let write = |b: &Build, title: &str| Ok::<_, String>(gzip(&match format {
        Format::Nbt => structure_nbt(b, made.data_version),
        _ => litematic(b, made.data_version, title, now)?,
    }));
    if format != Format::Dat {
        let build = made.build.as_ref().ok_or("These colors only work as map files. Choose another staircasing mode to save blocks.")?;
        if !split || columns * rows == 1 { return write(build, name); }
        let mut files = vec![];
        for (row, column) in (0..rows * columns).map(|i| (i / columns, i % columns)) {
            let title = format!("{name}_row{}_col{}", row + 1, column + 1);
            let kind = if format == Format::Nbt { "nbt" } else { "litematic" };
            files.push((format!("{title}.{kind}"), write(&map_part(build, column, row), &title)?));
        }
        return Ok(zip(&files));
    }
    let mut files: Vec<(String, Vec<u8>)> = (0..rows * columns).map(|i| {
        let map: Vec<u8> = (0..MAP).flat_map(|z| {
            let at = (i / columns * MAP + z) * made.width + i % columns * MAP;
            &made.colors[at..at + MAP]
        }).copied().collect();
        (map_dat_name(first_map + i as u32, made.data_version), gzip(&map_dat(&map, made.data_version)))
    }).collect();
    Ok(if files.len() == 1 { files.remove(0).1 } else { zip(&files) })
}

/// The finished map as a PNG picture.
pub fn preview_png(made: &Made) -> Vec<u8> {
    let data = made.colors.iter().flat_map(|c| { let [r, g, b] = rgb_of(*c); [r, g, b, if *c < 4 { 0 } else { 255 }] }).collect();
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_raw(made.width as u32, made.height as u32, data).unwrap().write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Fit;

    #[test]
    fn saves_every_format_from_one_job() {
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_fn(300, 200, |x, y| image::Rgba([x as u8, y as u8, 90, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut job = Job {
            picture: Arc::new(Picture::open("a.png", png.into_inner()).unwrap()),
            framing: Framing { fit: Fit::Crop, zoom: 1.0, center: [0.5; 2], bars: [0; 3], fill: None },
            width: 2 * MAP, height: MAP, version: &versions()[1], choices: Choices::new(), banned: vec![], support: "stone".into(), swaps: Swaps::new(), spots: Spots::new(), fixed: None, sliders: [0.0; 3],
            options: BuildOptions { stair: Stair::Valley, matching: Match::Oklab, dither: Dither::Floyd, strength: 1.0, max_height: 384, under_all: false },
        };
        let made = run(&job).unwrap();
        let names = |bytes: &[u8]| { let text = String::from_utf8_lossy(bytes).into_owned(); ["a_row1_col1.nbt", "a_row1_col2.nbt", "7.dat", "8.dat"].map(|n| text.contains(n)) };
        assert_eq!(names(&save(&made, "a", Format::Nbt, true, 7, 0).unwrap()), [true, true, false, false]);
        assert_eq!(names(&save(&made, "a", Format::Dat, false, 7, 0).unwrap()), [false, false, true, true]);
        assert_eq!(save(&made, "a", Format::Litematic, false, 0, 0).unwrap()[..2], [0x1f, 0x8b]);
        assert_eq!(file_name("a", &made, Format::Litematic, true, 0), "a_litematic.zip");
        let shown = image::load_from_memory(&preview_png(&made)).unwrap().into_rgba8();
        assert_eq!(shown.get_pixel(200, 50).0[..3], rgb_of(made.colors[50 * 256 + 200]));
        let styles = [(Dither::None, Match::Rgb), (Dither::Floyd, Match::Oklab)];
        let compared = compare(&job, &styles).unwrap();
        assert!(compared[1].colors == made.colors && compared[0].colors != made.colors);
        (job.width, job.height) = (MAP, MAP / 3); // small versions are not whole maps
        assert_eq!(compare(&job, &styles).unwrap()[0].colors.len(), MAP * (MAP / 3));
        (job.width, job.height) = (2 * MAP, MAP);
        job.options.stair = Stair::Full;
        let made = run(&job).unwrap();
        assert!(save(&made, "a", Format::Nbt, false, 0, 0).unwrap_err().contains("only work as map files"));
        assert!(save(&made, "a", Format::Dat, false, 0, 0).is_ok());
    }
}

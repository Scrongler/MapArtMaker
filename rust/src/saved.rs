//! Settings, presets and projects on disk, in the same format as the original app, so files open in both.
use crate::build::BuildOptions;
use crate::data::{versions, Block, Choices, Spots, Swaps, Version, COLORS};
use crate::quantize::Pixels;
use std::io::{Read, Write};
use crate::picture::{Fit, Framing};
use crate::quantize::{Dither, Match, Stair};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const STAIRS: [(Stair, &str, &str); 4] = [
    (Stair::Off, "off", "Off (flat)"), (Stair::Classic, "classic", "On (classic)"), (Stair::Valley, "valley", "On (valley)"), (Stair::Full, "full", "All 4 shades (map files only)"),
];
pub const FITS: [(Fit, &str, &str); 3] = [(Fit::Crop, "crop", "Crop"), (Fit::Stretch, "stretch", "Stretch"), (Fit::Pad, "pad", "Pad")];
pub const MATCHES: [(Match, &str, &str); 3] = [(Match::Oklab, "oklab", "Oklab"), (Match::Cielab, "cielab", "CIELAB"), (Match::Rgb, "rgb", "RGB")];
pub const DITHERS: [(Dither, &str, &str); 7] = [
    (Dither::None, "none", "None"), (Dither::Floyd, "floyd", "Floyd-Steinberg"), (Dither::Atkinson, "atkinson", "Atkinson"), (Dither::Burkes, "burkes", "Burkes"),
    (Dither::Sierra, "sierra", "Sierra Lite"), (Dither::Bayer2, "bayer2", "Ordered 2×2"), (Dither::Bayer4, "bayer4", "Ordered 4×4"),
];
pub const UNDERS: [(bool, &str, &str); 2] = [(false, "needed", "Where needed"), (true, "all", "Every block")];

#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub version: String,
    pub columns: u32,
    pub rows: u32,
    pub fit: Fit,
    pub zoom: f64,
    pub bars: [u8; 3],
    pub map_grid: bool,
    pub chunk_grid: bool,
    /// Shows the map as it hangs in the game.
    pub wall: bool,
    pub stair: Stair,
    pub max_height: i32,
    pub under_all: bool,
    pub support: String,
    pub matching: Match,
    pub dither: Dither,
    pub strength: i32,
    /// Brightness, contrast, saturation: -100 to 100.
    pub sliders: [i32; 3],
    pub fill: bool,
    pub fill_color: [u8; 3],
    pub split: bool,
    pub first_map: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: versions()[0].id.clone(), columns: 1, rows: 1, fit: Fit::Crop, zoom: 1.0, bars: [0; 3], map_grid: true, chunk_grid: false, wall: false,
            stair: Stair::Off, max_height: 384, under_all: false, support: "cobblestone".into(), matching: Match::Oklab, dither: Dither::Floyd,
            strength: 100, sliders: [0; 3], fill: false, fill_color: [255; 3], split: false, first_map: 0,
        }
    }
}

fn key_of<T: PartialEq + Copy>(list: &[(T, &'static str, &str)], v: T) -> &'static str {
    list.iter().find(|(t, ..)| *t == v).map_or("", |(_, key, _)| key)
}

impl Settings {
    pub fn version(&self) -> &'static Version {
        versions().iter().find(|v| v.id == self.version).unwrap_or(&versions()[0])
    }
    pub fn framing(&self, center: [f64; 2]) -> Framing {
        Framing { fit: self.fit, zoom: self.zoom, center, bars: self.bars, fill: self.fill.then_some(self.fill_color) }
    }
    pub fn options(&self) -> BuildOptions {
        BuildOptions { stair: self.stair, matching: self.matching, dither: self.dither, strength: self.strength as f64 / 100.0, max_height: self.max_height, under_all: self.under_all }
    }

    fn to_form(&self) -> Value {
        let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
        json!({
            "version": self.version, "columns": self.columns.to_string(), "rows": self.rows.to_string(), "fit": key_of(&FITS, self.fit),
            "zoom": self.zoom.to_string(), "padColor": hex(self.bars), "mapGrid": self.map_grid, "chunkGrid": self.chunk_grid, "wall": self.wall, "stair": key_of(&STAIRS, self.stair),
            "maxHeight": self.max_height.to_string(), "under": key_of(&UNDERS, self.under_all), "support": self.support, "match": key_of(&MATCHES, self.matching),
            "dither": key_of(&DITHERS, self.dither), "strength": self.strength.to_string(), "brightness": self.sliders[0].to_string(),
            "contrast": self.sliders[1].to_string(), "saturation": self.sliders[2].to_string(), "fill": if self.fill { "color" } else { "empty" },
            "fillColor": hex(self.fill_color), "split": self.split, "firstMap": self.first_map.to_string(),
        })
    }

    /// Takes over every stored value that makes sense and keeps the current one for the rest.
    fn read_form(&mut self, form: &Value) {
        let text = |k: &str| form[k].as_str();
        fn number<T: std::str::FromStr + PartialOrd>(text: Option<&str>, low: T, high: T, out: &mut T) {
            if let Some(v) = text.and_then(|t| t.parse().ok()) { *out = if v < low { low } else if v > high { high } else { v }; }
        }
        fn choice<T: Copy>(text: Option<&str>, list: &[(T, &str, &str)], out: &mut T) {
            if let Some((v, ..)) = list.iter().find(|(_, key, _)| Some(*key) == text) { *out = *v; }
        }
        let color = |text: Option<&str>, out: &mut [u8; 3]| {
            if let Some(v) = text.and_then(|t| t.strip_prefix('#')).filter(|t| t.len() == 6).and_then(|t| u32::from_str_radix(t, 16).ok()) { *out = [(v >> 16) as u8, (v >> 8) as u8, v as u8]; }
        };
        let flag = |k: &str, out: &mut bool| if let Some(v) = form[k].as_bool() { *out = v };
        if let Some(v) = text("version").filter(|t| versions().iter().any(|v| v.id == *t)) { self.version = v.into(); }
        if let Some(v) = text("support") { self.support = v.into(); }
        number(text("columns"), 1, 100, &mut self.columns);
        number(text("rows"), 1, 100, &mut self.rows);
        number(text("zoom"), 1.0, 8.0, &mut self.zoom);
        if !self.zoom.is_finite() { self.zoom = 1.0; }
        number(text("maxHeight"), 2, 384, &mut self.max_height);
        number(text("strength"), 0, 100, &mut self.strength);
        for (i, k) in ["brightness", "contrast", "saturation"].into_iter().enumerate() { number(text(k), -100, 100, &mut self.sliders[i]); }
        number(text("firstMap"), 0, 2_000_000_000, &mut self.first_map);
        choice(text("fit"), &FITS, &mut self.fit);
        choice(text("stair"), &STAIRS, &mut self.stair);
        choice(text("under"), &UNDERS, &mut self.under_all);
        choice(text("match"), &MATCHES, &mut self.matching);
        choice(text("dither"), &DITHERS, &mut self.dither);
        choice(text("fill"), &[(false, "empty", ""), (true, "color", "")], &mut self.fill);
        color(text("padColor"), &mut self.bars);
        color(text("fillColor"), &mut self.fill_color);
        flag("mapGrid", &mut self.map_grid);
        flag("chunkGrid", &mut self.chunk_grid);
        flag("wall", &mut self.wall);
        flag("split", &mut self.split);
    }
}

fn choices_json(choices: &Choices) -> Value {
    choices.iter().map(|(c, id)| (c.to_string(), json!(id))).collect::<Map<_, _>>().into()
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Preset { pub choices: Choices, pub banned: Vec<String>, pub support: String }
impl Preset {
    fn to_json(&self) -> Value { json!({ "choices": choices_json(&self.choices), "banned": self.banned, "support": self.support }) }
    /// Checks a preset from a file before anything uses it.
    fn read(v: &Value) -> Option<Self> {
        let known: HashSet<&str> = versions().iter().flat_map(|v| &v.blocks).map(|b: &Block| b.id.as_str()).collect();
        let choices = v["choices"].as_object()?.iter().filter_map(|(c, id)| {
            let c = c.parse::<u8>().ok().filter(|c| (1..COLORS as u8).contains(c))?;
            if id.is_null() { return Some((c, None)); }
            id.as_str().filter(|id| known.contains(id)).map(|id| (c, Some(id.into())))
        }).collect();
        let banned = v["banned"].as_array()?.iter().filter_map(|b| b.as_str()).filter(|b| known.contains(b)).map(Into::into).collect();
        Some(Self { choices, banned, support: v["support"].as_str()?.into() })
    }
    pub fn to_file(&self, name: &str) -> String {
        let mut v = self.to_json();
        v["name"] = name.into();
        serde_json::to_string_pretty(&v).unwrap()
    }
    pub fn from_file(text: &str, file_name: &str) -> Option<(String, Self)> {
        let v: Value = serde_json::from_str(text).ok()?;
        let name = v["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(file_name.trim_end_matches(".json"));
        Some((name.chars().take(40).collect(), Self::read(&v)?))
    }
}

/// The colors for buttons and highlights, as on the website: key, nothing, name.
pub const ACCENTS: [(&str, &str, &str); 5] = [("grass", "", "Grass"), ("diamond", "", "Diamond"), ("redstone", "", "Redstone"), ("gold", "", "Gold"), ("amethyst", "", "Amethyst")];
pub const BACKGROUNDS: [(&str, &str, &str); 4] = [("paper", "", "Paper"), ("stone", "", "Stone bricks"), ("planks", "", "Planks"), ("plain", "", "Plain")];

/// Painted blocks. `place` says which part of the picture they were painted on.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Paint { pub place: String, pub spots: Spots }

/// The scaled picture inside a project: gzip, then base64. The website reads and writes the same.
fn pack(p: &Pixels) -> Value {
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    let bytes = z.write_all(&p.data).and_then(|_| z.finish()).expect("writing to memory cannot fail");
    json!({ "width": p.width, "height": p.height, "data": STANDARD.encode(bytes) })
}
/// None when there is nothing, or it is damaged: then the picture is scaled again.
fn unpack(v: &Value) -> Option<Pixels> {
    let (width, height) = (v["width"].as_u64()? as usize, v["height"].as_u64()? as usize);
    let size = width.checked_mul(height)?.checked_mul(4).filter(|n| *n <= 256 * 4 << 14)?;
    let zipped = STANDARD.decode(v["data"].as_str()?).ok()?;
    let mut data = vec![];
    flate2::read::GzDecoder::new(&zipped[..]).take(size as u64 + 1).read_to_end(&mut data).ok()?;
    (data.len() == size).then_some(Pixels { width, height, data })
}

/// Everything the window remembers. A project is the same without the presets and the look, plus the picture.
#[derive(Clone, PartialEq, Debug)]
pub struct State {
    pub settings: Settings,
    pub choices: Choices,
    pub banned: Vec<String>,
    pub swaps: Swaps,
    pub paint: Paint,
    /// How many of each block the user already owns.
    pub have: BTreeMap<String, u64>,
    /// Collected items.
    pub ticked: BTreeSet<String>,
    /// Finished sections, and the fingerprint of the build they belong to.
    pub finished: BTreeSet<usize>,
    pub finished_build: u32,
    /// Where to build: X, Z and the height of the lowest block.
    pub place: [i32; 3],
    pub presets: BTreeMap<String, Preset>,
    /// The last picture, as its name and size, and the middle of its crop.
    pub crop: (String, [f64; 2]),
    /// "light dark" follows the computer.
    pub theme: String,
    /// Keys from `ACCENTS` and `BACKGROUNDS`.
    pub accent: &'static str,
    pub background: &'static str,
}
impl Default for State {
    fn default() -> Self {
        Self { settings: Settings::default(), choices: Choices::new(), banned: vec![], swaps: Swaps::new(), paint: Paint::default(), have: BTreeMap::new(), ticked: BTreeSet::new(), finished: BTreeSet::new(), finished_build: 0, place: [0, 0, 100], presets: BTreeMap::new(), crop: (String::new(), [0.5; 2]), theme: "light dark".into(), accent: ACCENTS[0].0, background: BACKGROUNDS[0].0 }
    }
}

fn read_presets(v: &Value) -> Option<BTreeMap<String, Preset>> {
    Some(v["presets"].as_object()?.iter().filter_map(|(n, p)| Some((n.clone(), Preset::read(p)?))).collect())
}
/// Brings the presets changed in this window (`before` to `mine`) into the stored settings, which another window may have changed too.
pub fn merge_presets(before: &BTreeMap<String, Preset>, mine: &BTreeMap<String, Preset>, stored: &str) -> BTreeMap<String, Preset> {
    let Some(mut out) = serde_json::from_str(stored).ok().and_then(|v| read_presets(&v)) else { return mine.clone() };
    for name in before.keys().chain(mine.keys()).filter(|n| before.get(*n) != mine.get(*n)) {
        match mine.get(name) { Some(p) => out.insert(name.clone(), p.clone()), None => out.remove(name) };
    }
    out
}

const APP: &str = "map-art-generator";

pub struct OpenedProject { pub picture_name: String, pub picture: Vec<u8>, pub center: [f64; 2], pub pixels: Option<Pixels> }

impl State {
    fn shared(&self) -> Value {
        json!({ "form": self.settings.to_form(), "choices": choices_json(&self.choices), "banned": self.banned, "swaps": self.swaps, "paint": self.paint_json(), "have": self.have, "ticked": self.ticked, "finished": { "build": self.finished_build, "sections": self.finished }, "place": self.place.map(|v| v.to_string()) })
    }
    fn paint_json(&self) -> Value {
        let mut spots: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, id) in &self.paint.spots { spots.entry(id).or_default().push(*i); }
        json!({ "place": self.paint.place, "spots": spots })
    }
    fn read_shared(&mut self, v: &Value) {
        self.settings.read_form(&v["form"]);
        if let Some(s) = v["swaps"].as_object() { self.swaps = s.iter().filter_map(|(a, b)| Some((a.clone(), b.as_str()?.into()))).collect(); }
        if let Some(spots) = v["paint"]["spots"].as_object() {
            let spots = spots.iter().flat_map(|(id, all)| all.as_array().into_iter().flatten().filter_map(move |i| Some((i.as_u64()? as usize, id.clone())))).collect();
            self.paint = Paint { place: v["paint"]["place"].as_str().unwrap_or_default().into(), spots };
        }
        if let Some(h) = v["have"].as_object() { self.have = h.iter().filter_map(|(id, n)| Some((id.clone(), n.as_u64().filter(|n| *n > 0)?))).collect(); }
        if let Some(p) = Preset::read(&json!({ "choices": v["choices"], "banned": v["banned"], "support": "" })) { (self.choices, self.banned) = (p.choices, p.banned); }
        if let Some(t) = v["ticked"].as_array() { self.ticked = t.iter().filter_map(|t| t.as_str().map(Into::into)).collect(); }
        if let Some(s) = v["finished"]["sections"].as_array() {
            self.finished = s.iter().filter_map(|n| n.as_u64().map(|n| n as usize)).collect();
            self.finished_build = v["finished"]["build"].as_u64().unwrap_or(0) as u32;
        }
        for (i, out) in self.place.iter_mut().enumerate() {
            if let Some(n) = v["place"][i].as_str().and_then(|t| t.parse::<f64>().ok()).filter(|n| n.abs() <= 30_000_000.0) { *out = n.floor() as i32; }
        }
    }

    pub fn to_json(&self) -> String {
        let mut v = self.shared();
        v["presets"] = self.presets.iter().map(|(n, p)| (n.clone(), p.to_json())).collect::<Map<_, _>>().into();
        v["crop"] = json!({ "picture": self.crop.0, "x": self.crop.1[0], "y": self.crop.1[1] });
        v["theme"] = self.theme.clone().into();
        (v["accent"], v["background"]) = (self.accent.into(), self.background.into());
        v.to_string()
    }
    pub fn from_json(text: &str) -> Self {
        let mut s = Self::default();
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        s.read_shared(&v);
        s.presets = read_presets(&v).unwrap_or_default();
        if let (Some(name), Some(x), Some(y)) = (v["crop"]["picture"].as_str(), v["crop"]["x"].as_f64(), v["crop"]["y"].as_f64()) { s.crop = (name.into(), [x, y]); }
        if let Some(t) = v["theme"].as_str().filter(|t| ["light dark", "light", "dark"].contains(t)) { s.theme = t.into(); }
        if let Some(a) = ACCENTS.iter().find(|a| v["accent"] == a.0) { s.accent = a.0; }
        if let Some(b) = BACKGROUNDS.iter().find(|b| v["background"] == b.0) { s.background = b.0; }
        s
    }

    pub fn to_project(&self, picture_name: &str, picture: &[u8], center: [f64; 2], pixels: Option<&Pixels>) -> String {
        let mut v = self.shared();
        v["paint"].as_object_mut().unwrap().remove("place");
        if let Some(p) = pixels { v["pixels"] = pack(p); }
        let mime = image::guess_format(picture).map_or("application/octet-stream", |f| f.to_mime_type());
        v["app"] = APP.into();
        v["center"] = json!({ "x": center[0], "y": center[1] });
        v["picture"] = json!({ "name": picture_name, "data": format!("data:{mime};base64,{}", STANDARD.encode(picture)) });
        v.to_string()
    }
    /// Reads a project into the current state and returns the picture inside. Changes nothing when it is not a project.
    pub fn open_project(&mut self, text: &str) -> Option<OpenedProject> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v["app"] != APP { return None; }
        let (_, data) = v["picture"]["data"].as_str()?.strip_prefix("data:")?.split_once(";base64,")?;
        let picture = STANDARD.decode(data).ok()?;
        self.read_shared(&v);
        let at = |k: &str| v["center"][k].as_f64().filter(|c| (0.0..=1.0).contains(c)).unwrap_or(0.5);
        Some(OpenedProject { picture_name: v["picture"]["name"].as_str().unwrap_or("picture").into(), picture, center: [at("x"), at("y")], pixels: unpack(&v["pixels"]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed() -> State {
        let mut s = State::default();
        s.settings = Settings {
            version: "1.21.4".into(), columns: 3, rows: 2, fit: Fit::Pad, zoom: 2.35, bars: [1, 2, 3], map_grid: false, chunk_grid: true, wall: true, stair: Stair::Valley, max_height: 40,
            under_all: true, support: "stone".into(), matching: Match::Rgb, dither: Dither::Bayer4, strength: 55, sliders: [5, -6, 7], fill: true, fill_color: [9, 8, 7], split: true, first_map: 12,
        };
        s.choices = [(8, Some("white_carpet".to_string())), (9, None)].into();
        s.banned = vec!["stone".into()];
        s.swaps = [("sand".to_string(), "stone".to_string())].into();
        s.paint.spots = [(3, "dirt".to_string()), (9, "stone".to_string())].into();
        s.have = [("stone".to_string(), 5)].into();
        s.ticked = ["cobblestone".to_string()].into();
        (s.finished, s.finished_build) = ([0, 63].into(), 4_000_000_000);
        s.place = [-500, 70, 12];
        s
    }

    #[test]
    fn settings_presets_and_projects_come_back_unchanged() {
        let mut s = changed();
        s.theme = "dark".into();
        (s.accent, s.background) = ("gold", "planks");
        s.crop = ("cat.png 3".into(), [0.3, 0.7]);
        s.presets.insert("Mine".into(), Preset { choices: s.choices.clone(), banned: s.banned.clone(), support: "granite".into() });
        assert_eq!(State::from_json(&s.to_json()), s);
        assert_eq!(State::from_json(r#"{ "accent": "pink", "background": 3 }"#), State::default());
        let (name, p) = Preset::from_file(&s.presets["Mine"].to_file("Mine"), "x.json").unwrap();
        assert_eq!((name.as_str(), &p), ("Mine", &s.presets["Mine"]));

        let pixels = Pixels { width: 2, height: 1, data: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let text = changed().to_project("cat.png", &[1, 2, 3], [0.25, 0.75], Some(&pixels));
        let mut fresh = State::default();
        let opened = fresh.open_project(&text).unwrap();
        assert_eq!((opened.picture_name.as_str(), opened.picture, opened.center), ("cat.png", vec![1, 2, 3], [0.25, 0.75]));
        assert_eq!(fresh, changed());
        assert_eq!(opened.pixels.unwrap().data, pixels.data);
    }

    #[test]
    fn presets_from_two_windows_are_both_kept() {
        let all = |list: &[(&str, &str)]| -> BTreeMap<String, Preset> { list.iter().map(|(n, s)| (n.to_string(), Preset { support: s.to_string(), ..Preset::default() })).collect() };
        // Here: b changed, c deleted, d new. In the other window: a deleted, e new.
        let (before, mine) = (all(&[("a", "1"), ("b", "1"), ("c", "1")]), all(&[("a", "1"), ("b", "2"), ("d", "1")]));
        let stored = State { presets: all(&[("b", "1"), ("c", "1"), ("e", "1")]), ..State::default() }.to_json();
        assert_eq!(merge_presets(&before, &mine, &stored), all(&[("b", "2"), ("d", "1"), ("e", "1")]));
        assert_eq!(merge_presets(&before, &mine, "damaged"), mine);
    }

    /// The text is what the website writes. Reading and writing it both ways means a preset opens in either version.
    #[test]
    fn presets_are_the_same_file_as_on_the_website() {
        let website = r#"{ "name": "Mine", "choices": { "5": null, "8": "white_wool" }, "banned": ["sand"], "support": "stone" }"#;
        let (name, preset) = Preset::from_file(website, "x.json").unwrap();
        assert_eq!((name.as_str(), &preset.choices[&5], preset.choices[&8].as_deref()), ("Mine", &None, Some("white_wool")));
        let ours: Value = serde_json::from_str(&preset.to_file(&name)).unwrap();
        assert_eq!(ours, serde_json::from_str::<Value>(website).unwrap());
    }
    #[test]
    fn damaged_or_foreign_files_change_nothing() {
        for junk in ["", "null", "[]", "{\"app\":\"x\"}", "{\"app\":\"map-art-generator\",\"picture\":{\"data\":\"https://x\"}}"] {
            assert_eq!(State::from_json(junk), State::default());
            assert!(State::default().open_project(junk).is_none());
            assert!(Preset::from_file(junk, "a.json").is_none());
        }
        let odd = r##"{"form":{"columns":"9999","rows":"-4","zoom":"NaN","stair":"up","padColor":"#zz","version":"0.1","strength":5},"choices":{"0":"stone","77":null,"8":"nonsense"},"banned":["nonsense",4]}"##;
        assert_eq!(State::from_json(odd), State { settings: Settings { columns: 100, ..Settings::default() }, ..State::default() });
    }
}

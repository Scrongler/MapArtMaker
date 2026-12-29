//! Block icons: our own drawings, or real textures from Mojang or the user's own game file. Same rules as ../../javascript/src/icons.ts and jar.ts.
use crate::data::{rgb_of, versions, Block};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::sync::LazyLock;

pub const ICON: usize = 16;
/// Red, green, blue, alpha for 16 x 16 pixels.
pub type Icon = Vec<u8>;

/// 0 in the middle to 7 at the edge.
fn ring(x: i32, y: i32) -> i32 { (2 * x - 15).abs().max((2 * y - 15).abs()) / 2 }
fn brick(x: i32, y: i32) -> bool { y % 4 == 3 || (x + (y >> 2) * 4) % 8 == 7 }
fn crack(x: i32, y: i32) -> bool { x == 5 + (y * 7) % 3 + (y >> 2) || (y > 7 && x == 14 - (y >> 1)) }

/// Brightness of one pixel, or 0 for see-through. The first pattern that fits the name is used.
fn paint(id: &str, x: i32, y: i32, n: f64) -> f64 {
    let has = |parts: &[&str]| parts.iter().any(|p| id.contains(p));
    let pick = |test: bool, yes: f64, no: f64| if test { yes } else { no };
    let edge = |k: i32| x % k == 0 || y % k == 0;
    let wooden_slab = || id.strip_suffix("_slab").is_some_and(|wood| {
        ["oak", "spruce", "birch", "jungle", "acacia", "mangrove", "cherry", "bamboo", "crimson", "warped", "poplar"].iter().any(|w| wood.ends_with(w))
    });
    if has(&["glazed"]) { [1.0, 0.62, 0.82, 0.5][((ring(x, y) + if x > y { 2 } else { 0 }) & 3) as usize] }
    else if has(&["glass"]) { if edge(15) { 0.9 } else { pick(x + y == 9 || x + y == 10, 1.0, 0.0) } }
    else if has(&["wool", "carpet"]) { 0.78 + pick((x + (y >> 1)) & 3 == 0, 0.0, 0.16) + n * 0.06 }
    else if has(&["concrete_powder", "gravel"]) || id.ends_with("sand") { 0.68 + n * 0.32 }
    else if has(&["concrete"]) { 0.92 }
    else if has(&["leaves", "cobweb", "roots", "grate"]) { pick(n < 0.25, 0.0, 0.55 + n * 0.45) }
    else if has(&["planks", "mosaic", "bookshelf", "_plate"]) || wooden_slab() { pick(y % 4 == 3 || x == ((y >> 2) * 5 + 3) % 16, 0.55, 0.85 + n * 0.1) }
    else if has(&["_wood", "hyphae"]) {
        if has(&["stripped_"]) { pick(x % 5 == 0, 0.82, 0.95) + pick(y % 5 == 0, -0.04, 0.0) + n * 0.04 }
        else { pick(x % 4 == 0, 0.5, 0.75) + pick(y % 7 == x % 7, 0.12, 0.0) + n * 0.06 }
    }
    else if has(&["stripped"]) { pick(ring(x, y) & 1 == 1, 0.8, 1.0) }
    else if has(&["_log", "_stem", "bamboo_block", "basalt", "hay", "pillar"]) { match ring(x, y) { 7 => 0.45, r if r & 1 == 1 => 0.78, _ => 0.95 } }
    else if has(&["chiseled", "lodestone", "lamp", "bulb"]) { match ring(x, y) { 7 => 0.55, 4 => 0.62, 0 | 1 => 0.7, _ => 0.94 } }
    else if has(&["cracked"]) { if crack(x, y) { 0.3 } else { pick(brick(x, y), 0.58, 0.92) } }
    else if has(&["cut_", "tile"]) { if x % 8 == 7 || y % 8 == 7 { 0.55 } else { pick(edge(8), 1.05, 0.88) } }
    else if has(&["brick"]) { pick(brick(x, y), 0.58, 0.92) }
    else if has(&["smooth", "polished", "quartz", "terracotta"]) || id.ends_with("_block") { if x == 0 || y == 0 { 1.12 } else { pick(x == 15 || y == 15, 0.65, 0.86 + n * 0.08) } }
    else if has(&["cobble"]) { pick((x + (y >> 1)) % 5 == 0 || (y + (x >> 2)) % 5 == 0, 0.6, 0.85 + n * 0.15) }
    else if has(&["candle"]) { if x > 5 && x < 10 && y > 5 { 0.95 } else { pick(x == 7 && y > 2, 0.4, 0.0) } }
    else { 0.7 + n * 0.3 }
}

/// Colored specks for blocks whose map color says little about how they look.
const SPECKS: [(&str, [u8; 3]); 17] = [
    ("coal_ore", [35, 35, 35]), ("copper_ore", [224, 115, 77]), ("diamond_ore", [93, 236, 245]), ("emerald_ore", [23, 221, 98]),
    ("gold_ore", [252, 238, 75]), ("gilded", [252, 238, 75]), ("iron_ore", [226, 186, 156]), ("lapis_ore", [45, 95, 215]),
    ("redstone_ore", [255, 30, 30]), ("quartz_ore", [236, 228, 218]), ("ancient_debris", [140, 105, 92]), ("crying", [150, 60, 240]),
    ("respawn_anchor", [150, 60, 240]), ("magma", [255, 140, 30]), ("sculk", [20, 175, 180]), ("mossy", [90, 125, 50]), ("shroomlight", [255, 190, 90]),
];

/// Rows left empty at the top, so slabs, carpets and plates look like what they are.
fn top_row(id: &str) -> usize {
    if id.ends_with("_slab") { 8 } else if id.ends_with("_carpet") || id.ends_with("_plate") { 12 } else { 0 }
}

fn drawing(id: &str, color: u8) -> Icon {
    let rgb = rgb_of(color * 4 + 2);
    let specks = SPECKS.iter().find(|(part, _)| id.contains(part)).map(|(_, c)| *c);
    let mut seed = id.bytes().fold(7u32, |s, c| s.wrapping_mul(31).wrapping_add(c as u32));
    let mut out = vec![0; ICON * ICON * 4];
    for (i, px) in out.chunks_mut(4).enumerate() {
        let (x, y) = ((i % ICON) as i32, (i / ICON) as i32);
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let m = if (y as usize) < top_row(id) { 0.0 } else { paint(id, x, y, (seed >> 16) as f64 / 65536.0) };
        if m == 0.0 { continue; }
        // The added part keeps the pattern visible on black blocks, where brightness alone would not show.
        let shaded = rgb.map(|v| (v as f64 * m + (m - 0.8) * 50.0).round().clamp(0.0, 255.0) as u8);
        let speck = ((x >> 1) * 5 + (y >> 1) * 3) % 11 < 2;
        px[..3].copy_from_slice(&specks.filter(|_| speck).unwrap_or(shaded));
        px[3] = 255;
    }
    out
}

/// Every block of every version once, newest version first.
pub fn all_blocks() -> BTreeMap<&'static str, &'static Block> {
    let mut all = BTreeMap::new();
    for v in versions() { for b in &v.blocks { all.entry(b.id.as_str()).or_insert(b); } }
    all
}

pub fn drawings() -> BTreeMap<String, Icon> {
    all_blocks().values().map(|b| (b.id.clone(), drawing(&b.id, b.color))).collect()
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![];
    // No real texture or model comes near this size; a damaged file could.
    flate2::read::DeflateDecoder::new(data).take(16 << 20).read_to_end(&mut out).ok()?;
    Some(out)
}

/// A Minecraft game file (.jar, which is a ZIP).
struct Jar { bytes: Vec<u8>, entries: HashMap<String, (u16, usize, usize)> }
impl Jar {
    fn open(bytes: Vec<u8>) -> Option<Self> {
        let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize);
        let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
        let end = (0..=bytes.len().checked_sub(22)?).rev().find(|at| u32_at(*at) == Some(0x06054b50))?;
        let mut entries = HashMap::new();
        let mut at = u32_at(end + 16)?;
        for _ in 0..u16_at(end + 10)? {
            if u32_at(at)? != 0x02014b50 { return None; }
            let length = u16_at(at + 28)?;
            let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + length)?).into_owned();
            entries.insert(name, (u16_at(at + 10)? as u16, u32_at(at + 20)?, u32_at(at + 42)?));
            at += 46 + length + u16_at(at + 30)? + u16_at(at + 32)?;
        }
        Some(Self { bytes, entries })
    }
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let (method, size, at) = *self.entries.get(path)?;
        let u16_at = |at: usize| Some(u16::from_le_bytes(self.bytes.get(at..at + 2)?.try_into().ok()?) as usize);
        let start = at + 30 + u16_at(at + 26)? + u16_at(at + 28)?;
        let data = self.bytes.get(start..start.checked_add(size)?)?;
        if method == 0 { return Some(data.to_vec()); }
        inflate(data)
    }
    fn json(&self, path: &str) -> Option<Value> { serde_json::from_slice(&self.read(path)?).ok() }
}

fn path_of(id: &str, folder: &str, kind: &str) -> String {
    format!("assets/minecraft/{folder}/{}.{kind}", id.replacen("minecraft:", "", 1))
}

/// Finds the picture on top of a block, the side a map shows, by following the game's own block models.
fn top_texture(jar: &Jar, b: &Block) -> Option<String> {
    if b.id == "white_candle" { return Some(path_of("item/white_candle", "textures", "png")); } // its block picture is a cut-out sheet
    let state = jar.json(&path_of(&b.id, "blockstates", "json"))?;
    let fits = |key: &str| key.is_empty() || key.split(',').all(|p| p.split_once('=').is_some_and(|(k, v)| b.props.iter().any(|(pk, pv)| pk == k && pv == v)));
    let pick = match state.get("variants").and_then(Value::as_object) {
        Some(all) => all.iter().find(|(key, _)| fits(key))?.1,
        None => &state["multipart"][0]["apply"],
    };
    let pick = if pick.is_array() { &pick[0] } else { pick };
    let mut next = pick["model"].as_str().map(str::to_owned);
    let mut textures: HashMap<String, Value> = HashMap::new();
    let mut elements: Option<Vec<Value>> = None;
    for _ in 0..20 {
        let Some(name) = next else { break };
        let model = jar.json(&path_of(&name, "models", "json")).unwrap_or_default();
        for (k, v) in model["textures"].as_object().into_iter().flatten() { textures.entry(k.clone()).or_insert_with(|| v.clone()); } // the child wins
        elements = elements.or_else(|| model["elements"].as_array().cloned());
        next = model["parent"].as_str().map(str::to_owned);
    }
    let elements = elements?;
    let height = |e: &Value| e["to"][1].as_f64().unwrap_or(0.0);
    let mut top: Option<&Value> = None;
    for e in elements.iter().filter(|e| e["faces"]["up"].is_object()) { if top.is_none_or(|t| height(e) > height(t)) { top = Some(e); } }
    let face = match top { Some(e) => &e["faces"]["up"], None => elements.first()?["faces"].as_object()?.values().next()? };
    let mut name = face["texture"].clone();
    for _ in 0..20 {
        match name.as_str().and_then(|n| n.strip_prefix('#')) { Some(key) => name = textures.get(key)?.clone(), None => break }
    }
    let name = name.as_str().or(name["sprite"].as_str())?; // 26.1 and newer may wrap the name in an object
    (!name.starts_with('#')).then(|| path_of(name, "textures", "png"))
}

/// Grey textures that the game colors itself. From 26.3's BlockColors and its color maps, for a plains biome.
fn tint(id: &str) -> Option<[u8; 3]> {
    Some(match id {
        "grass_block" => [0x91, 0xbd, 0x59],
        "spruce_leaves" => [0x61, 0x99, 0x61],
        "birch_leaves" => [0x80, 0xa7, 0x55],
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "mangrove_leaves" => [0x77, 0xab, 0x2f],
        _ => return None,
    })
}

/// Takes the real textures out of a game file. Blocks it does not have are left out.
pub fn from_game_file(bytes: Vec<u8>) -> Option<BTreeMap<String, Icon>> {
    let jar = Jar::open(bytes)?;
    to_icons(|b| jar.read(&top_texture(&jar, b)?))
}

/// Where each picture sits in Mojang's own game file. Positions only, no artwork.
static MOJANG: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../javascript/src/mojang-textures.json")).unwrap());
fn mojang(key: &str) -> usize { MOJANG[key].as_u64().unwrap() as usize }
pub fn download_mb() -> f64 { mojang("length") as f64 / 1e6 }

/// Fetches the part of Mojang's game file that holds the block pictures, with the curl that comes with Windows.
pub fn from_mojang() -> Result<BTreeMap<String, Icon>, String> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let (start, length) = (mojang("start"), mojang("length"));
    let curl = std::path::Path::new(&std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\curl.exe");
    let failed = || "The real block textures could not be loaded, so you see drawings. Start the app again with internet to retry.".to_owned();
    let out = std::process::Command::new(curl)
        .args(["--silent", "--fail", "--proto", "=https", "--connect-timeout", "15", "--max-time", "120", "--max-filesize", &length.to_string(), "--range", &format!("{start}-{}", start + length - 1)])
        .arg(MOJANG["url"].as_str().unwrap())
        .creation_flags(NO_WINDOW).output().map_err(|_| failed())?;
    let piece = &out.stdout[..];
    if !out.status.success() || piece.len() != length { return Err(failed()); }
    to_icons(|b| {
        let place = &MOJANG["blocks"][&b.id];
        let (at, size) = (place[0].as_u64()? as usize, place[1].as_u64()? as usize);
        inflate(piece.get(at..at + size)?)
    }).ok_or_else(failed)
}

fn to_icons(picture_of: impl Fn(&Block) -> Option<Vec<u8>>) -> Option<BTreeMap<String, Icon>> {
    let mut found = BTreeMap::new();
    for b in all_blocks().values() {
        let Some(img) = picture_of(b).and_then(|png| image::load_from_memory(&png).ok()) else { continue };
        let img = img.into_rgba8();
        let side = img.width().min(img.height()) as usize; // animated ones are tall: first frame
        let tint = tint(&b.id).unwrap_or([255; 3]);
        let mut out = vec![0; ICON * ICON * 4];
        for (i, px) in out.chunks_mut(4).enumerate().skip(top_row(&b.id) * ICON) {
            let from = img.get_pixel(((i % ICON) * side / ICON) as u32, ((i / ICON) * side / ICON) as u32);
            for c in 0..3 { px[c] = (from[c] as u32 * tint[c] as u32 / 255) as u8; }
            px[3] = from[3];
        }
        found.insert(b.id.clone(), out);
    }
    (!found.is_empty()).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_block_has_a_visible_drawing() {
        let all = drawings();
        assert!(all.len() > 500);
        for (id, icon) in &all { assert!(icon.chunks(4).filter(|p| p[3] > 0).count() >= 24, "{id}"); }
    }

    #[test]
    fn refuses_files_that_are_not_a_game_file() {
        for junk in [vec![], b"just some text, long enough to look inside".to_vec(), crate::export::zip(&[("a".into(), vec![1])])] {
            assert!(from_game_file(junk).is_none());
        }
    }

    /// Uses the internet: set MOJANG_JAR to the path of the same game file (26.4.1) to compare with.
    #[test]
    #[ignore = "needs the internet and MOJANG_JAR"]
    fn the_download_gives_the_same_icons_as_the_whole_game_file() {
        let path = std::env::var("MOJANG_JAR").unwrap();
        let mut whole = from_game_file(std::fs::read(path).unwrap()).unwrap();
        whole.remove("white_candle"); // its picture is stored far away from the rest, so it keeps its drawing
        let loaded = from_mojang().unwrap();
        assert!(loaded.len() > 500 && loaded == whole);
    }

    /// Needs a real game file: set MINECRAFT_JAR to its path.
    #[test]
    #[ignore = "needs MINECRAFT_JAR"]
    fn reads_every_texture_from_a_real_game_file() {
        let path = std::env::var("MINECRAFT_JAR").unwrap();
        let found = from_game_file(std::fs::read(path).unwrap()).unwrap();
        let version = versions().iter().find(|v| v.id == "26.3").unwrap();
        let missing: Vec<_> = version.blocks.iter().filter(|b| !found.contains_key(&b.id)).map(|b| &b.id).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}

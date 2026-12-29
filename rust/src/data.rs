//! Blocks, colors and presets. Same rules as ../../javascript/src/data.ts, and the same block list.
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub id: String,
    /// Block state properties, such as axis = y.
    pub props: Vec<(String, String)>,
    /// Base map color, 1-61.
    pub color: u8,
    pub stack: u32,
    /// 0: can hold other blocks up. 1: stays by itself. 2: falls or pops off without a block below.
    pub kind: u8,
}

pub struct Version {
    pub id: String,
    pub data_version: i32,
    pub blocks: Vec<Block>,
}

struct Data {
    colors: Vec<u32>,
    versions: Vec<Version>,
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    let raw: Value = serde_json::from_str(include_str!("../../javascript/src/blocks.json")).unwrap();
    let block = |b: &Value| Block {
        id: b[0].as_str().unwrap().into(),
        props: b[1].as_str().unwrap().split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect(),
        color: b[2].as_u64().unwrap() as u8,
        stack: b[3].as_u64().unwrap() as u32,
        kind: b[4].as_u64().unwrap() as u8,
    };
    Data {
        colors: raw["colors"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap() as u32).collect(),
        versions: raw["versions"].as_object().unwrap().iter().map(|(id, v)| Version {
            id: id.clone(),
            data_version: v["dataVersion"].as_i64().unwrap() as i32,
            blocks: v["blocks"].as_array().unwrap().iter().map(block).collect(),
        }).collect(),
    }
});

pub fn versions() -> &'static [Version] {
    &DATA.versions
}

/// Which game versions each entry covers.
pub fn version_name(id: &str) -> &str {
    match id {
        "26.1.2" => "26.1 to 26.1.2",
        "1.21.10" => "1.21.9 / 1.21.10",
        "1.21.8" => "1.21.6 to 1.21.8",
        "1.21.3" => "1.21.2 / 1.21.3",
        "1.21.1" => "1.21 / 1.21.1",
        _ => id,
    }
}

pub const COLORS: usize = 62;
pub const WATER: usize = 12;
/// All supported versions have a 384 block tall overworld.
pub const WORLD_HEIGHT: i32 = 384;

/// The game's multipliers for shades 0-3: darker, normal, lighter, darkest (map files only).
const SHADES: [u32; 4] = [180, 220, 255, 135];

/// Color ID (base x 4 + shade) to red, green, blue.
pub fn rgb_of(color_id: u8) -> [u8; 3] {
    let base = DATA.colors[(color_id >> 2) as usize];
    let m = SHADES[(color_id & 3) as usize];
    [base >> 16, base >> 8, base].map(|c| ((c & 255) * m / 255) as u8)
}

const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
const PLAIN: [&str; 17] = [
    "grass_block", "smooth_sandstone", "mushroom_stem", "redstone_block", "packed_ice", "iron_block", "oak_leaves", "clay", "granite",
    "cobblestone", "oak_planks", "quartz_block", "prismarine_bricks", "spruce_planks", "netherrack", "deepslate", "glowstone",
];
/// Usual choice per color: easy to get, plain full blocks first.
const FAVOURITES: [fn(&str) -> bool; 4] = [
    |id| PLAIN.contains(&id),
    |id| ["_wool", "_terracotta"].iter().any(|end| id.strip_suffix(end).is_some_and(|dye| DYES.contains(&dye))),
    |id| id.ends_with("_planks"),
    |id| id.strip_prefix("waxed_").and_then(|rest| rest.strip_suffix("_copper")).is_some_and(|middle| !middle.is_empty()),
];

/// Rare, costly or slow to collect in survival.
fn expensive(id: &str) -> bool {
    const PARTS: [&str; 34] = [
        "diamond", "emerald", "gold", "iron_block", "raw_", "lapis", "netherite", "ancient", "coal_block", "redstone", "slime", "sponge",
        "copper", "obsidian", "anchor", "sea_lantern", "prismarine", "froglight", "amethyst", "lodestone", "honey", "resin", "sculk", "glazed",
        "blue_ice", "light_weighted", "bookshelf", "sniffer", "nylium", "mycelium", "podzol", "coral", "chiseled_packed", "grass_block",
    ];
    id.ends_with("_ore") || PARTS.iter().any(|p| id.contains(p))
}

/// The preferred block for each color among `blocks`.
fn preferred<'a>(blocks: &[&'a Block]) -> Vec<Option<&'a Block>> {
    let mut palette = vec![None; COLORS];
    let mut offer = |b: &'a Block| { palette[b.color as usize].get_or_insert(b); };
    for fits in FAVOURITES {
        blocks.iter().filter(|b| fits(&b.id)).for_each(|b| offer(b));
    }
    for costly in [false, true] {
        for kind in 0..3 {
            blocks.iter().filter(|b| b.kind == kind && expensive(&b.id) == costly).for_each(|b| offer(b));
        }
    }
    palette
}

/// Block chosen for each color: an ID, or None when the color is switched off. Missing means the usual block.
pub type Choices = BTreeMap<u8, Option<String>>;

/// Applies the never-use list: another block of the same color steps in, or the color drops out.
pub fn resolve_choices(v: &'static Version, choices: &Choices, banned: &[String]) -> Vec<Option<&'static Block>> {
    let allowed: Vec<&Block> = v.blocks.iter().filter(|b| !banned.contains(&b.id)).collect();
    let usual = preferred(&allowed);
    (0..COLORS).map(|c| match choices.get(&(c as u8)) {
        Some(None) => None,
        Some(Some(id)) => allowed.iter().copied().find(|b| b.color as usize == c && b.id == *id).or(usual[c]),
        None => usual[c],
    }).collect()
}

pub fn resolve_support(v: &'static Version, id: &str, banned: &[String]) -> Result<&'static Block, String> {
    let allowed: Vec<&Block> = v.blocks.iter().filter(|b| b.kind == 0 && !banned.contains(&b.id)).collect();
    let find = |id: &str| allowed.iter().copied().find(|b| b.id == id);
    find(id).or_else(|| find("cobblestone")).or(allowed.first().copied())
        .ok_or_else(|| "Every block that can be used as support is on the never-use list.".into())
}

pub const PRESETS: [&str; 8] = ["Everything", "None", "Carpet only", "Wool only", "Wool + carpet", "Cheap survival", "Survival friendly", "No gravity blocks"];

/// The block choices of a built-in preset, and its support block.
pub fn preset(v: &'static Version, name: &str) -> (Choices, &'static str) {
    let only = |keep: &dyn Fn(&str) -> bool| -> Choices {
        let palette = preferred(&v.blocks.iter().filter(|b| keep(&b.id)).collect::<Vec<_>>());
        palette.iter().enumerate().skip(1).map(|(c, b)| (c as u8, b.map(|b| b.id.clone()))).collect()
    };
    match name {
        "None" => (only(&|_| false), "cobblestone"),
        "Carpet only" => (only(&|id| id.ends_with("_carpet")), "cobblestone"),
        "Wool only" => (only(&|id| id.ends_with("_wool")), "cobblestone"),
        // Wool and carpet share the same 16 colors, so together means carpet on top of wool.
        "Wool + carpet" => (only(&|id| id.ends_with("_carpet")), "white_wool"),
        "Cheap survival" => (only(&|id| !expensive(id)), "cobblestone"),
        // The block list holds nothing that is creative only. Pale oak and pale moss were still an experiment before 1.21.4.
        "Survival friendly" => (only(&|id| v.id != "1.21.3" || !id.contains("pale_")), "cobblestone"),
        // Not by `kind`: 2 also covers blocks that only pop off, such as carpet.
        "No gravity blocks" => (only(&|id| !matches!(id, "sand" | "red_sand" | "gravel") && !id.ends_with("_concrete_powder")), "cobblestone"),
        _ => (Choices::new(), "cobblestone"),
    }
}

/// Every place of a block gets another one: block ID to block ID.
pub type Swaps = BTreeMap<String, String>;
/// Blocks the user painted: the pixel, counted row by row, and the block ID.
pub type Spots = BTreeMap<usize, String>;

/// Swaps what is on the map now, so blocks that were swapped before go along.
pub fn add_swap(swaps: &mut Swaps, from: &str, to: &str) {
    for b in swaps.values_mut().filter(|b| *b == from) { *b = to.into(); }
    swaps.entry(from.into()).or_insert_with(|| to.into());
    swaps.retain(|a, b| a != b);
}

/// Blocks to swap this one for, the closest map color first.
pub fn closest(v: &'static Version, id: &str, banned: &[String]) -> Vec<&'static Block> {
    let Some(from) = v.blocks.iter().find(|b| b.id == id) else { return vec![] };
    let want = rgb_of(from.color * 4 + 2);
    let far = |b: &&Block| rgb_of(b.color * 4 + 2).iter().zip(want).map(|(&a, w)| (a as i32 - w as i32).pow(2)).sum::<i32>();
    let mut all: Vec<&Block> = v.blocks.iter().filter(|b| b.id != id && !banned.contains(&b.id)).collect();
    all.sort_by_key(far);
    all
}

/// Swaps every rare block for the closest color among the blocks that are used at least `fewer` times. The ones in `keep` stay.
/// Also returns how many kinds and spots that changes.
pub fn swap_rare(v: &'static Version, swaps: &Swaps, counts: &BTreeMap<String, u32>, fewer: u32, keep: &[&str], banned: &[String]) -> (Swaps, usize, u32) {
    let (mut swaps, mut kinds, mut spots) = (swaps.clone(), 0, 0);
    for (id, n) in counts.iter().filter(|(id, n)| **n < fewer && !keep.contains(&id.as_str())) {
        let Some(to) = closest(v, id, banned).into_iter().find(|b| counts.get(&b.id).is_some_and(|n| *n >= fewer)) else { continue };
        add_swap(&mut swaps, id, &to.id);
        kinds += 1;
        spots += n;
    }
    (swaps, kinds, spots)
}

/// "oak_log" -> "Oak Log"
pub fn name_of(id: &str) -> String {
    let word = |w: &str| w[..1].to_uppercase() + &w[1..];
    id.split('_').map(word).collect::<Vec<_>>().join(" ")
}

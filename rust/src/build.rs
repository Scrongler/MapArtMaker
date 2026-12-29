//! Turns picked colors into blocks, and blocks back into a map. Same rules as ../../javascript/src/build.ts and guide.ts.
use crate::data::{Block, WORLD_HEIGHT};
use crate::quantize::{quantize, Dither, Match, Picked, Pixels, QuantizeOptions, Stair};
use std::collections::{BTreeMap, BTreeSet};

pub const MAP: usize = 128;

#[derive(Clone, Copy)]
pub struct Placed { pub x: u16, pub y: u16, pub z: u16, /** Index into the palette. */ pub block: u16 }

/// The one source of truth. Preview, parts list and every block file read only this.
pub struct Build {
    /// x (east), y (up), z (south). z = 0 is the extra north row; the map starts at z = 1.
    pub size: [usize; 3],
    pub palette: Vec<Block>,
    pub blocks: Vec<Placed>,
}

#[derive(Clone, Copy)]
pub struct BuildOptions {
    pub stair: Stair,
    pub matching: Match,
    pub dither: Dither,
    pub strength: f64,
    /// Tallest allowed build, support blocks included.
    pub max_height: i32,
    /// Put a support block under every block, not only under those that would fall or pop off.
    pub under_all: bool,
}
impl BuildOptions {
    pub fn quantize(&self, max_steps: i32) -> QuantizeOptions {
        QuantizeOptions { stair: self.stair, matching: self.matching, dither: self.dither, strength: self.strength, max_steps }
    }
}

/// Height of every block, from the shades. Row 0 is the north row. Empty pixels split a column into loose pieces.
fn heights(Picked { pick, shade }: &Picked, width: usize, rows: usize, stair: Stair) -> Vec<u16> {
    let mut y = vec![0u16; width * (rows + 1)];
    if stair == Stair::Off { return y; }
    let mut column = vec![0i32; rows + 1];
    for x in 0..width {
        let empty = |z: usize| z > 0 && pick[(z - 1) * width + x] < 0;
        let shade_at = |z: usize| shade[(z - 1) * width + x] as i32;
        let mut start = 0;
        while start <= rows {
            if empty(start) { start += 1; continue; }
            let mut end = start;
            while end < rows && !empty(end + 1) { end += 1; }
            column[start] = 0;
            if stair == Stair::Valley {
                // As low as possible: each block sits just above the longer of the two slopes leading down from it.
                for z in start + 1..=end {
                    column[z] = match shade_at(z) { 0 => 0, 2 => column[z - 1] + 1, _ => column[z - 1] };
                }
                let mut below = 0;
                for z in (start..end).rev() {
                    below = match shade_at(z + 1) { 2 => 0, 0 => below + 1, _ => below };
                    column[z] = column[z].max(below);
                }
            } else {
                let mut low = 0;
                for z in start + 1..=end {
                    column[z] = column[z - 1] + shade_at(z) - 1;
                    low = low.min(column[z]);
                }
                for level in &mut column[start..=end] { *level -= low; }
            }
            for z in start..=end { y[z * width + x] = column[z] as u16; }
            start = end + 1;
        }
    }
    y
}

/// What the user changed by hand: blocks to put in place of others (by ID), and painted spots, which come last.
#[derive(Default)]
pub struct Changes<'a> {
    pub swap: BTreeMap<&'a str, &'a Block>,
    pub paint: BTreeMap<usize, &'a Block>,
}

/// Pixels less than half opaque stay empty. `support` is also used for the north row.
pub fn make_build(img: &Pixels, choices: &[&Block], support: &Block, o: BuildOptions) -> Result<Build, String> {
    make_changed_build(img, choices, support, o, &Changes::default())
}

pub fn make_changed_build(img: &Pixels, choices: &[&Block], support: &Block, o: BuildOptions, changes: &Changes) -> Result<Build, String> {
    if choices.is_empty() { return Err("Turn on at least one block.".into()); }
    let (width, height) = (img.width, img.height);
    let may_need_support = o.under_all || choices.iter().chain(changes.swap.values()).chain(changes.paint.values()).any(|b| b.kind == 2);
    let max_steps = (o.max_height.min(WORLD_HEIGHT) - 1 - may_need_support as i32).max(0);
    let colors: Vec<u8> = choices.iter().map(|b| b.color).collect();
    let mut picked = quantize(img, &colors, o.quantize(max_steps));
    if picked.pick.iter().all(|p| *p < 0) {
        return Err("This picture is completely transparent. Choose a fill color or another picture.".into());
    }
    let support_index = choices.len();
    let mut palette: Vec<&Block> = choices.iter().copied().chain([support]).collect();
    fn index_of<'a>(palette: &mut Vec<&'a Block>, b: &'a Block) -> i16 {
        palette.iter().position(|p| p.id == b.id).unwrap_or_else(|| { palette.push(b); palette.len() - 1 }) as i16
    }
    // Only the block changes, never the shade, so the heights stay as they are. Empty spots stay empty.
    let swapped: Vec<i16> = choices.iter().enumerate().map(|(i, b)| match changes.swap.get(b.id.as_str()) { Some(&to) => index_of(&mut palette, to), None => i as i16 }).collect();
    if !changes.swap.is_empty() { for p in picked.pick.iter_mut().filter(|p| **p >= 0) { *p = swapped[*p as usize]; } }
    for (&i, &b) in &changes.paint {
        if picked.pick.get(i).is_some_and(|p| *p >= 0) { picked.pick[i] = index_of(&mut palette, b); }
    }

    let y = heights(&picked, width, height, o.stair);
    let needs_support = |p: usize| o.under_all || palette.get(p).is_some_and(|b| b.kind == 2);
    let raised = o.under_all || picked.pick.iter().any(|p| *p >= 0 && needs_support(*p as usize));
    let mut blocks = Vec::with_capacity(y.len() * if raised { 2 } else { 1 });
    let mut top = 0;
    for z in 0..=height {
        for x in 0..width {
            let p = if z == 0 { support_index } else {
                match picked.pick[(z - 1) * width + x] { p if p < 0 => continue, p => p as usize }
            };
            let level = y[z * width + x] + raised as u16;
            top = top.max(level);
            let (x, z) = (x as u16, z as u16);
            if needs_support(p) { blocks.push(Placed { x, y: level - 1, z, block: support_index as u16 }); }
            blocks.push(Placed { x, y: level, z, block: p as u16 });
        }
    }
    blocks.shrink_to_fit();
    let palette = palette.into_iter().cloned().collect();
    Ok(Build { size: [width, top as usize + 1, height + 1], palette, blocks })
}

#[derive(Clone, Copy)]
pub struct Top { /** -1 where the column is empty. */ pub y: i16, pub block: u16 }

/// Top block of every column.
pub fn top_blocks(build: &Build) -> Vec<Top> {
    let mut tops = vec![Top { y: -1, block: 0 }; build.size[0] * build.size[2]];
    for b in &build.blocks {
        let top = &mut tops[b.z as usize * build.size[0] + b.x as usize];
        if b.y as i16 > top.y { *top = Top { y: b.y as i16, block: b.block }; }
    }
    tops
}

/// How many spots of the map each block covers, without the extra north row and what is out of sight.
pub fn spot_counts(build: &Build, tops: &[Top]) -> std::collections::BTreeMap<String, u32> {
    let mut counts = vec![0; build.palette.len()];
    for t in tops[build.size[0]..].iter().filter(|t| t.y >= 0) { counts[t.block as usize] += 1; }
    let mut out = std::collections::BTreeMap::new();
    for (b, n) in build.palette.iter().zip(counts).filter(|(_, n)| *n > 0) { *out.entry(b.id.clone()).or_insert(0) += n; }
    out
}

/// Draws the map the way the game does: each block is shaded by its height against the block to its north.
pub fn map_colors(build: &Build, tops: &[Top]) -> Vec<u8> {
    let w = build.size[0];
    (w..tops.len()).map(|c| {
        let (here, north) = (tops[c], tops[c - w].y);
        if here.y < 0 { return 0; } // empty: transparent
        build.palette[here.block as usize].color * 4 + match here.y.cmp(&north) { std::cmp::Ordering::Greater => 2, std::cmp::Ordering::Less => 0, _ => 1 }
    }).collect()
}

/// The map with only the ticked blocks filled in; every other spot stays empty (0).
pub fn progress_colors(build: &Build, colors: &[u8], tops: &[Top], ticked: &BTreeSet<String>) -> Vec<u8> {
    let done: Vec<bool> = build.palette.iter().map(|b| ticked.contains(&b.id)).collect();
    colors.iter().zip(&tops[build.size[0]..]).map(|(color, top)| if top.y >= 0 && done[top.block as usize] { *color } else { 0 }).collect()
}

/// Colors for a map file only: all four shades of all colors, which blocks cannot make.
pub fn file_only_colors(img: &Pixels, colors: &[u8], o: BuildOptions) -> Vec<u8> {
    let Picked { pick, shade } = quantize(img, colors, o.quantize(0));
    pick.iter().zip(shade).map(|(p, s)| if *p < 0 { 0 } else { colors[*p as usize] * 4 + s }).collect()
}

/// Cuts one map out of a bigger build. Its north row is the last row of the map above it: the same blocks at the same
/// heights, so files placed next to each other overlap without changing anything.
pub fn map_part(build: &Build, column: usize, row: usize) -> Build {
    let (x0, z0) = (column * MAP, row * MAP);
    let first = |z: usize| build.blocks.partition_point(|b| (b.z as usize) < z); // the blocks are in order of z
    let blocks = build.blocks[first(z0)..first(z0 + MAP + 1)].iter().filter(|b| (x0..x0 + MAP).contains(&(b.x as usize))).map(|b| Placed { x: b.x - x0 as u16, z: b.z - z0 as u16, ..*b }).collect();
    Build { size: [MAP, build.size[1], MAP + 1], palette: build.palette.clone(), blocks }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part { pub id: String, pub color: u8, pub count: u32, pub stack: u32 }

#[derive(Default)]
pub struct Parts {
    pub whole: Vec<Part>,
    /// Each map's own file, north row included. Row by row.
    pub maps: Vec<Vec<Part>>,
}

/// Slots, chests and double chests for a list: a part stack takes a whole slot, and a chest has 27.
pub fn storage(parts: &[Part]) -> [u32; 3] {
    let slots = parts.iter().map(|p| p.count.div_ceil(p.stack)).sum::<u32>();
    [slots, slots.div_ceil(27), slots.div_ceil(54)]
}

/// Above this a build counts as tall: a lot of climbing and long falls.
const TALL: usize = 100;
/// What to say about the height, and whether it is a warning.
pub fn height_note(high: usize, stair: Stair) -> (String, bool) {
    let text = format!("This build is {high} block{} high.", if high == 1 { "" } else { "s" });
    if high <= TALL { return (text, false); }
    let valley = if stair == Stair::Classic { "\"On (valley)\", " } else { "" };
    (format!("{text} That is tall, so expect a lot of climbing. To make it lower, choose {valley}a lower \"Max height\" under More settings, or \"Off (flat)\"."), true)
}

fn to_parts(build: &Build, counts: &[u32]) -> Vec<Part> {
    let mut parts: Vec<Part> = vec![];
    for (b, &count) in build.palette.iter().zip(counts).filter(|(_, n)| **n > 0) {
        match parts.iter_mut().find(|p| p.id == b.id) {
            Some(p) => p.count += count,
            None => parts.push(Part { id: b.id.clone(), color: b.color, stack: b.stack, count }),
        }
    }
    parts.sort_by_key(|p| std::cmp::Reverse(p.count));
    parts
}

/// Width and length of a section, the same as a chunk.
pub const SECTION: usize = 16;
/// What one section needs. Sections go row by row; the extra north row belongs to the top ones.
pub fn section_parts(build: &Build, section: usize) -> Vec<Part> {
    let mut counts = vec![0u32; build.palette.len()];
    for b in &build.blocks {
        let row = (b.z as usize).saturating_sub(1) / SECTION;
        if row * (build.size[0] / SECTION) + b.x as usize / SECTION == section { counts[b.block as usize] += 1; }
    }
    to_parts(build, &counts)
}

/// For each section: is it the same in both builds?
pub fn same_sections(a: &Build, b: &Build) -> Vec<bool> {
    let across = a.size[0] / SECTION;
    let prints = |build: &Build| {
        let mut out = vec![0x811c_9dc5u32; across * ((build.size[2] - 1) / SECTION)];
        for p in &build.blocks {
            let s = (p.z as usize).saturating_sub(1) / SECTION * across + p.x as usize / SECTION;
            let id = build.palette[p.block as usize].id.bytes().map(u32::from);
            let Some(out) = out.get_mut(s) else { continue };
            *out = [p.x, p.y, p.z].map(u32::from).into_iter().chain(id).fold(*out, |hash, n| (hash ^ n).wrapping_mul(0x0100_0193));
        }
        out
    };
    let now = prints(b);
    prints(a).iter().enumerate().map(|(i, n)| a.size[0] == b.size[0] && now.get(i) == Some(n)).collect()
}

/// A number that tells builds apart (FNV-1a), the same in both apps.
pub fn fingerprint(build: &Build) -> u32 {
    let sizes = build.size.iter().map(|n| *n as u32);
    let names = build.palette.iter().flat_map(|b| b.id.bytes().map(u32::from));
    let blocks = build.blocks.iter().flat_map(|b| [b.x, b.y, b.z, b.block].map(u32::from));
    sizes.chain(names).chain(blocks).fold(0x811c_9dc5, |hash, n| (hash ^ n).wrapping_mul(0x0100_0193))
}

pub fn parts_lists(build: &Build) -> Parts {
    let [w, _, d] = build.size;
    let (columns, rows, kinds) = (w.div_ceil(MAP), (d - 1).div_ceil(MAP), build.palette.len());
    let mut whole = vec![0u32; kinds];
    let mut maps = vec![0u32; kinds * columns * rows];
    for b in &build.blocks {
        let (column, z, p) = (b.x as usize / MAP, b.z as usize, b.block as usize);
        whole[p] += 1;
        if z.is_multiple_of(MAP) && z / MAP < rows { maps[(z / MAP * columns + column) * kinds + p] += 1; } // north row of the map below
        if z > 0 { maps[((z - 1) / MAP * columns + column) * kinds + p] += 1; }
    }
    Parts { whole: to_parts(build, &whole), maps: maps.chunks(kinds).map(|c| to_parts(build, c)).collect() }
}

pub const WORLD_BOTTOM: i32 = -64;

pub struct Spot {
    pub row: usize,
    pub column: usize,
    /// First and last block of the map itself, without the north row.
    pub x: [i32; 2],
    pub z: [i32; 2],
    /// Where this map's own file goes: its lowest north-west corner, north row included.
    pub file: [i32; 3],
    /// Stand here with an empty map.
    pub middle: [i32; 2],
}
pub struct Guide { pub spots: Vec<Spot>, pub fits: bool, pub highest: i32 }

/// World coordinates for every map, starting from the map square that contains the given spot.
pub fn guide([near_x, near_z, y]: [i32; 3], columns: usize, rows: usize, height: i32) -> Guide {
    let map = MAP as i32;
    let corner = |v: i32| (v + 64).div_euclid(map) * map - 64; // map squares start at 128 x i - 64
    let spots = (0..rows * columns).map(|i| {
        let (row, column) = (i / columns, i % columns);
        let (x, z) = (corner(near_x) + column as i32 * map, corner(near_z) + row as i32 * map);
        Spot { row, column, x: [x, x + map - 1], z: [z, z + map - 1], file: [x, y, z - 1], middle: [x + map / 2, z + map / 2] }
    }).collect();
    let highest = WORLD_BOTTOM + WORLD_HEIGHT - height;
    Guide { spots, fits: (WORLD_BOTTOM..=highest).contains(&y), highest }
}

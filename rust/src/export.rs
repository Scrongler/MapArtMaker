//! Writes .nbt, .litematic, map .dat and .zip files. Same bytes as ../../javascript/src/export.ts and zip.ts.
use crate::build::Build;
use crate::data::Block;
use std::collections::HashMap;
use std::io::Write;

/// Writes NBT, Minecraft's file format. Each method writes one named value; list items have no name.
#[derive(Default)]
struct Nbt(Vec<u8>);
impl Nbt {
    fn raw_int(&mut self, v: i32) { self.0.extend(v.to_be_bytes()); }
    fn raw_string(&mut self, s: &str) {
        // Java's own kind of UTF-8: rare letters are written as two halves of 3 bytes each, not as 4 bytes.
        let mut bytes = vec![];
        for c in s.encode_utf16() {
            let last = 0x80 | (c & 63) as u8;
            match c {
                1..0x80 => bytes.push(c as u8),
                0..0x800 => bytes.extend([0xc0 | (c >> 6) as u8, last]),
                _ => bytes.extend([0xe0 | (c >> 12) as u8, 0x80 | (c >> 6 & 63) as u8, last]),
            }
        }
        self.0.extend((bytes.len() as u16).to_be_bytes());
        self.0.extend(bytes);
    }
    fn head(&mut self, kind: u8, name: &str) { self.0.push(kind); self.raw_string(name); }
    fn byte(&mut self, name: &str, v: u8) { self.head(1, name); self.0.push(v); }
    fn int(&mut self, name: &str, v: i32) { self.head(3, name); self.raw_int(v); }
    fn long(&mut self, name: &str, v: i64) { self.head(4, name); self.0.extend(v.to_be_bytes()); }
    fn string(&mut self, name: &str, v: &str) { self.head(8, name); self.raw_string(v); }
    fn compound(&mut self, name: &str, body: impl FnOnce(&mut Self)) { self.head(10, name); body(self); self.0.push(0); }
    fn list(&mut self, name: &str, kind: u8, length: usize) {
        self.head(9, name);
        self.0.push(if length > 0 { kind } else { 0 });
        self.raw_int(length as i32);
    }
    fn xyz(&mut self, name: &str, v: [i32; 3]) {
        self.compound(name, |w| { w.int("x", v[0]); w.int("y", v[1]); w.int("z", v[2]); });
    }
    fn palette(&mut self, name: &str, blocks: &[&Block], id_field: &str, props_field: &str) {
        self.list(name, 10, blocks.len());
        for b in blocks {
            self.string(id_field, &format!("minecraft:{}", b.id));
            if !b.props.is_empty() {
                self.compound(props_field, |w| b.props.iter().for_each(|(k, v)| w.string(k, v)));
            }
            self.0.push(0);
        }
    }
}

pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    z.write_all(bytes).and_then(|_| z.finish()).expect("writing to memory cannot fail")
}

/// Keeps only the blocks the build really uses, so a file never names an unused one.
fn used_palette(build: &Build) -> (Vec<&Block>, Vec<usize>) {
    let mut index = HashMap::new();
    let mut used: Vec<&Block> = vec![];
    let mut remap = vec![usize::MAX; build.palette.len()];
    for b in &build.blocks {
        let slot = &mut remap[b.block as usize];
        if *slot != usize::MAX { continue; }
        let block = &build.palette[b.block as usize];
        *slot = *index.entry((&block.id, &block.props)).or_insert_with(|| { used.push(block); used.len() - 1 });
    }
    (used, remap)
}

/// Vanilla structure file (.nbt), before compression.
pub fn structure_nbt(build: &Build, data_version: i32) -> Vec<u8> {
    let (used, remap) = used_palette(build);
    let mut w = Nbt(Vec::with_capacity(build.blocks.len() * 36 + 65536));
    w.compound("", |w| {
        w.int("DataVersion", data_version);
        w.list("size", 3, 3);
        build.size.iter().for_each(|v| w.raw_int(*v as i32));
        // 26.3 (data version 5023) renamed these fields. Older names would load as air. Litematica files keep the old names.
        if data_version >= 5023 { w.palette("palette", &used, "id", "properties") } else { w.palette("palette", &used, "Name", "Properties") }
        w.list("blocks", 10, build.blocks.len());
        for b in &build.blocks {
            w.list("pos", 3, 3);
            [b.x, b.y, b.z].iter().for_each(|v| w.raw_int(*v as i32));
            w.int("state", remap[b.block as usize] as i32);
            w.0.push(0);
        }
        w.list("entities", 10, 0);
    });
    w.0
}

/// Litematica schematic (.litematic), format version 7.1, before compression. `now` is in milliseconds.
pub fn litematic(build: &Build, data_version: i32, name: &str, now: i64) -> Result<Vec<u8>, String> {
    let (used, remap) = used_palette(build);
    let [sx, sy, sz] = build.size;
    let volume = sx * sy * sz;
    let air = Block { id: "air".into(), props: vec![], color: 0, stack: 0, kind: 0 };
    let palette: Vec<&Block> = std::iter::once(&air).chain(used).collect();
    let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(2) as usize;
    if volume * bits / 8 > 1 << 29 {
        return Err("This build is too big for one Litematica file. Turn on \"One file per map\" and save again.".into());
    }
    // Block numbers are packed end to end with no gaps, so one can cross from one word into the next.
    let mut words = vec![0u64; (volume * bits).div_ceil(64)];
    for b in &build.blocks {
        let bit = (b.y as usize * sx * sz + b.z as usize * sx + b.x as usize) * bits;
        let value = remap[b.block as usize] as u64 + 1;
        let (word, shift) = (bit / 64, bit % 64);
        words[word] |= value << shift;
        if shift + bits > 64 { words[word + 1] |= value >> (64 - shift); }
    }
    let size = build.size.map(|v| v as i32);
    let mut w = Nbt(Vec::with_capacity(words.len() * 8 + 65536));
    w.compound("", |w| {
        w.int("MinecraftDataVersion", data_version);
        w.int("Version", 7);
        w.int("SubVersion", 1);
        w.compound("Metadata", |w| {
            w.string("Name", name);
            w.string("Author", "Map Art Generator");
            w.string("Description", "");
            w.int("RegionCount", 1);
            w.int("TotalVolume", volume as i32);
            w.int("TotalBlocks", build.blocks.len() as i32);
            w.long("TimeCreated", now);
            w.long("TimeModified", now);
            w.xyz("EnclosingSize", size);
        });
        w.compound("Regions", |w| w.compound(name, |w| {
            w.xyz("Position", [0; 3]);
            w.xyz("Size", size);
            w.palette("BlockStatePalette", &palette, "Name", "Properties");
            w.head(12, "BlockStates");
            w.raw_int(words.len() as i32);
            words.iter().for_each(|v| w.0.extend(v.to_be_bytes()));
            for empty in ["TileEntities", "Entities", "PendingBlockTicks", "PendingFluidTicks"] { w.list(empty, 10, 0); }
        }));
    });
    Ok(w.0)
}

/// A finished, locked map item (.dat), before compression. `colors` holds 128 x 128 color IDs.
pub fn map_dat(colors: &[u8], data_version: i32) -> Vec<u8> {
    let mut w = Nbt::default();
    w.compound("", |w| {
        w.int("DataVersion", data_version);
        w.compound("data", |w| {
            w.string("dimension", "minecraft:overworld");
            w.int("xCenter", 0);
            w.int("zCenter", 0);
            w.byte("scale", 0);
            w.byte("trackingPosition", 0);
            w.byte("unlimitedTracking", 0);
            w.byte("locked", 1); // otherwise the game redraws it from the world
            w.head(7, "colors");
            w.raw_int(colors.len() as i32);
            w.0.extend(colors);
            w.list("banners", 10, 0);
            w.list("frames", 10, 0);
        });
    });
    w.0
}

/// 26.1 (data version 4786) renamed data/map_5.dat to data/minecraft/maps/5.dat.
pub fn map_dat_name(id: u32, data_version: i32) -> String {
    if data_version >= 4786 { format!("{id}.dat") } else { format!("map_{id}.dat") }
}

/// Packs files into a ZIP without compressing them again; everything put in here is gzipped already.
pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let (mut out, mut directory) = (vec![], vec![]);
    for (name, bytes) in files {
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        let offset = out.len() as u32;
        // version 2.0, UTF-8 names, stored, date 1980-01-01
        let mut shared: Vec<u8> = [20u16, 0x800, 0, 0, 0x21].iter().flat_map(|v| v.to_le_bytes()).collect();
        shared.extend([crc.sum(), bytes.len() as u32, bytes.len() as u32].iter().flat_map(|v| v.to_le_bytes()));
        shared.extend([name.len() as u16, 0].iter().flat_map(|v| v.to_le_bytes()));
        out.extend(0x04034b50u32.to_le_bytes());
        out.extend(&shared);
        out.extend(name.as_bytes());
        out.extend(bytes);
        directory.extend(0x02014b50u32.to_le_bytes());
        directory.extend(20u16.to_le_bytes());
        directory.extend(&shared);
        directory.extend([0u8; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    let count = (files.len() as u16).to_le_bytes();
    out.extend(&directory);
    out.extend(0x06054b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(count);
    out.extend(count);
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0u8; 2]);
    out
}

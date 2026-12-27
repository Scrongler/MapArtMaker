//! Gives the .exe its icon by writing a Windows resource file for the linker.
use std::{env, fs, path::Path};

fn resource(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for v in [0xffff, kind, 0xffff, id, 0, 0, 0x1010, 0x0409, 0, 0, 0, 0u16] { out.extend(v.to_le_bytes()); }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

fn main() {
    println!("cargo:rerun-if-changed=../javascript/build/icon.png");
    let png = fs::read("../javascript/build/icon.png").unwrap();
    // One 256 x 256 picture; Windows scales it for smaller places.
    let mut group: Vec<u8> = [0u16, 1, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    group.extend([0u8; 4]);
    group.extend([1u16, 32].iter().flat_map(|v| v.to_le_bytes()));
    group.extend((png.len() as u32).to_le_bytes());
    group.extend(1u16.to_le_bytes());

    let mut file = vec![0u8; 32];
    file[4] = 32;
    file[8..10].fill(0xff);
    file[12..14].fill(0xff);
    file.extend(resource(3, 1, &png));
    file.extend(resource(14, 1, &group));
    let path = Path::new(&env::var("OUT_DIR").unwrap()).join("icon.res");
    fs::write(&path, file).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

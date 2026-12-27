//! Compares everything this engine makes with the original app, using the fingerprints from make-golden.mjs.
use map_art_generator::{build::*, data::*, export::*, quantize::*};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn print(bytes: impl AsRef<[u8]>) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn picture(kind: &str, width: usize, height: usize) -> Pixels {
    let mut data = vec![];
    let mut seed = 12345u32;
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = seed >> 24;
            data.extend(match kind {
                "smooth" => [x * 2 % 256, y * 2 % 256, (x + y) % 256, 255],
                "noise" => [noise as i32, (seed >> 16 & 255) as i32, (seed >> 8 & 255) as i32, 255],
                _ => [x * 3 % 256, y * 2 % 256, 90, if (x - 64).pow(2) + (y - 120).pow(2) < 900 || y < 3 || noise < 12 { 0 } else { 255 }],
            }.map(|v| v as u8));
        }
    }
    Pixels { width, height, data }
}

fn golden() -> Value {
    serde_json::from_str(include_str!("golden.json")).unwrap()
}

#[test]
fn every_case_matches_the_original_app() {
    let golden = golden();
    let mut wrong = vec![];
    for (n, c) in golden["cases"].as_array().unwrap().iter().enumerate() {
        let text = |k: &str| c[k].as_str().unwrap();
        let number = |k: &str| c[k].as_u64().unwrap() as usize;
        let v = versions().iter().find(|v| v.id == text("version")).unwrap();
        let banned: Vec<String> = c["banned"].as_array().unwrap().iter().map(|b| b.as_str().unwrap().into()).collect();
        let (choices, support) = preset(v, text("preset"));
        let blocks = resolve_choices(v, &choices, &banned);
        let ids: Vec<Value> = blocks.iter().map(|b| b.map_or(Value::Null, |b| b.id.clone().into())).collect();
        let (columns, rows) = (number("columns"), number("rows"));
        let mut img = picture(text("image"), columns * MAP, rows * MAP);
        let slider = |i: usize| c["adjust"][i].as_f64().unwrap();
        adjust(&mut img, slider(0), slider(1), slider(2));
        let options = BuildOptions {
            stair: match text("stair") { "off" => Stair::Off, "classic" => Stair::Classic, "valley" => Stair::Valley, _ => Stair::Full },
            matching: match text("match") { "oklab" => Match::Oklab, "cielab" => Match::Cielab, _ => Match::Rgb },
            dither: match text("dither") { "none" => Dither::None, "floyd" => Dither::Floyd, "atkinson" => Dither::Atkinson, "burkes" => Dither::Burkes, "sierra" => Dither::Sierra, "bayer2" => Dither::Bayer2, _ => Dither::Bayer4 },
            strength: number("strength") as f64 / 100.0,
            max_height: number("maxHeight") as i32,
            under_all: text("under") == "all",
        };
        let mut check = |what: &str, got: Value, want: &Value| if got != *want { wrong.push(format!("case {n} {what}: {} {} {} {}", text("version"), text("stair"), text("dither"), text("match"))) };
        check("choices", ids.into(), &c["choices"]);
        let out = &c["out"];
        if options.stair == Stair::Full {
            let colors: Vec<u8> = (0..COLORS).filter(|c| *c == WATER || blocks[*c].is_some()).map(|c| c as u8).collect();
            let map = file_only_colors(&img, &colors, options);
            check("colors", print(&map).into(), &out["colors"]);
            check("dat", print(map_dat(&map[..16384], v.data_version)).into(), &out["dat"]);
            continue;
        }
        let support = resolve_support(v, support, &banned).unwrap();
        check("support", support.id.clone().into(), &out["support"]);
        let build = make_build(&img, &blocks.into_iter().flatten().collect::<Vec<_>>(), support, options).unwrap();
        let parts = parts_lists(&build);
        let list = |p: &Vec<Part>| p.iter().map(|x| format!("{} {} {} {}", x.id, x.color, x.count, x.stack)).collect::<Vec<_>>().join("\n");
        check("size", build.size.to_vec().into(), &out["size"]);
        check("colors", print(map_colors(&build, &top_blocks(&build))).into(), &out["colors"]);
        check("parts", print(list(&parts.whole)).into(), &out["parts"]);
        check("maps", print(parts.maps.iter().map(list).collect::<Vec<_>>().join("\n\n")).into(), &out["maps"]);
        check("nbt", print(structure_nbt(&build, v.data_version)).into(), &out["nbt"]);
        check("litematic", print(litematic(&build, v.data_version, "Tëst 1", 1234567890123).unwrap()).into(), &out["litematic"]);
        let last = map_part(&build, columns - 1, rows - 1);
        check("last map", print(litematic(&last, v.data_version, "last", 1234567890123).unwrap()).into(), &out["lastMap"]);
    }
    assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn zip_and_guide_match_the_original_app() {
    let golden = golden();
    assert_eq!(print(zip(&[("a.nbt".into(), vec![1, 2, 3]), ("é_row1.dat".into(), vec![7; 70000])])), golden["zip"]);
    for g in golden["guide"].as_array().unwrap() {
        let i: Vec<i32> = g["in"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
        let made = guide([i[0], i[1], i[2]], i[3] as usize, i[4] as usize, i[5]);
        assert_eq!((made.fits, made.highest), (g["fits"].as_bool().unwrap(), g["highest"].as_i64().unwrap() as i32));
        let spots: Vec<String> = made.spots.iter().map(|s| [s.row as i32, s.column as i32].iter().chain(&s.x).chain(&s.z).chain(&s.file).chain(&s.middle).map(|v| v.to_string()).collect::<Vec<_>>().join(" ")).collect();
        assert_eq!(serde_json::json!(spots), g["spots"]);
    }
}

#[test]
fn clear_messages_when_there_is_nothing_to_build() {
    let v = &versions()[0];
    let options = BuildOptions { stair: Stair::Off, matching: Match::Oklab, dither: Dither::Floyd, strength: 1.0, max_height: 384, under_all: false };
    let empty = Pixels { width: MAP, height: MAP, data: vec![0; MAP * MAP * 4] };
    let all: Vec<&Block> = resolve_choices(v, &Choices::new(), &[]).into_iter().flatten().collect();
    assert_eq!(all.len(), 60);
    assert!(make_build(&empty, &all, all[0], options).err().unwrap().contains("completely transparent"));
    assert!(make_build(&empty, &[], all[0], options).err().unwrap().contains("at least one block"));
}

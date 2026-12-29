//! The parts that have no fingerprint from the original app. Same checks as test/build.test.ts.
use map_art_generator::{build::*, data::*, export::litematic, quantize::*};
use std::collections::BTreeSet;

fn build(columns: usize, stair: Stair, under_all: bool) -> Build {
    let (width, height) = (columns * MAP, MAP);
    let data = (0..height as i32).flat_map(|y| (0..width as i32).flat_map(move |x| [x * 3 % 256, y * 2 % 256, 90, if (x - 64).pow(2) + (y - 120).pow(2) < 900 || y < 3 { 0 } else { 255 }].map(|v| v as u8))).collect();
    let v = &versions()[0];
    let (choices, support) = preset(v, "Everything");
    let blocks: Vec<&Block> = resolve_choices(v, &choices, &[]).into_iter().flatten().collect();
    let options = BuildOptions { stair, matching: Match::Oklab, dither: Dither::Floyd, strength: 1.0, max_height: 384, under_all };
    make_build(&Pixels { width, height, data }, &blocks, resolve_support(v, support, &[]).unwrap(), options).unwrap()
}

#[test]
fn progress_picture_fills_in_ticked_blocks_only() {
    let build = build(2, Stair::Classic, true);
    let tops = top_blocks(&build);
    let colors = map_colors(&build, &tops);
    let progress = |ids: &mut dyn Iterator<Item = &String>| progress_colors(&build, &colors, &tops, &ids.cloned().collect());
    let empty = vec![0; colors.len()];
    let all = || build.palette.iter().map(|b| &b.id);
    assert!(progress(&mut std::iter::empty()) == empty);
    assert!(progress(&mut all()) == colors);
    let one = &build.palette[tops[MAP * 2 * 5 + 7].block as usize];
    assert!(progress(&mut std::iter::once(&one.id)) == colors.iter().map(|c| if c >> 2 == one.color { *c } else { 0 }).collect::<Vec<_>>());
    // Blocks that only hold up others, or only sit in the north row, change nothing.
    let seen: BTreeSet<&String> = tops[MAP * 2..].iter().filter(|t| t.y >= 0).map(|t| &build.palette[t.block as usize].id).collect();
    assert!(progress(&mut all().filter(|id| !seen.contains(id))) == empty);
}

#[test]
fn sections_add_up_and_a_changed_build_is_noticed() {
    let mut build = build(2, Stair::Classic, true);
    let mut sum = std::collections::BTreeMap::new();
    for p in (0..MAP * 2 / SECTION * (MAP / SECTION)).flat_map(|s| section_parts(&build, s)) { *sum.entry(p.id).or_insert(0) += p.count; }
    assert_eq!(sum, parts_lists(&build).whole.into_iter().map(|p| (p.id, p.count)).collect());
    let north = |s| section_parts(&Build { blocks: build.blocks.iter().filter(|b| b.z == 0).copied().collect(), palette: build.palette.clone(), ..build }, s).len();
    assert!(north(15) > 0 && north(16) == 0); // the north row is with the top ones
    let number = fingerprint(&build);
    assert_eq!(number, 1_514_754_671); // the JavaScript test has the same number
    build.blocks[0].block ^= 1;
    assert_ne!(fingerprint(&build), number);
}

#[test]
fn new_presets_keep_their_promise() {
    for v in versions() {
        let chosen = |name| preset(v, name).0.into_values().flatten().collect::<Vec<String>>();
        let steady = chosen("No gravity blocks");
        // The JavaScript test checks these names against the game's own list of falling blocks.
        assert!(steady.len() > 55 && !steady.iter().any(|id| ["sand", "red_sand", "gravel"].contains(&id.as_str()) || id.ends_with("_concrete_powder")), "{}", v.id);
        assert!(v.id != "1.21.3" || !chosen("Survival friendly").iter().any(|id| id.contains("pale_")));
    }
}

#[test]
fn chests_count_whole_slots_and_only_tall_builds_get_a_warning() {
    let p = |count, stack| Part { id: "stone".into(), color: 11, count, stack };
    assert_eq!(storage(&[p(64 * 27, 64)]), [27, 1, 1]);
    assert_eq!(storage(&[p(64 * 27 + 1, 64)]), [28, 2, 1]);
    assert_eq!(storage(&(0..55).map(|_| p(1, 64)).collect::<Vec<_>>()), [55, 3, 2]); // 55 kinds, not one stack
    assert_eq!(storage(&[p(17, 16)]), [2, 1, 1]);
    assert_eq!(height_note(1, Stair::Off), ("This build is 1 block high.".into(), false));
    assert!(!height_note(100, Stair::Classic).1);
    assert!(height_note(101, Stair::Classic).0.contains("valley") && !height_note(101, Stair::Valley).0.contains("valley"));
}

#[test]
fn rare_blocks_go_to_the_closest_color_that_is_used_more_often() {
    let small = [("light_blue_wool", 2), ("blue_wool", 30), ("red_wool", 50)].map(|(id, n)| (id.to_owned(), n)).into();
    let v = &versions()[0];
    assert_eq!(swap_rare(v, &Swaps::new(), &small, 10, &[], &[]), ([("light_blue_wool".into(), "blue_wool".into())].into(), 1, 2));
    assert_eq!(swap_rare(v, &Swaps::new(), &small, 99, &[], &[]).1, 0); // nothing to go to
    assert_eq!(swap_rare(v, &Swaps::new(), &small, 10, &["light_blue_wool"], &[]).1, 0);
    let build = build(1, Stair::Classic, true);
    let tops = top_blocks(&build);
    assert_eq!(spot_counts(&build, &tops).values().sum::<u32>() as usize, map_colors(&build, &tops).iter().filter(|c| **c != 0).count());
}

#[test]
fn swaps_and_paint_change_blocks_not_heights() {
    let (width, height) = (MAP, MAP);
    let data = (0..width * height).flat_map(|i| [(i % 128 * 2) as u8, (i / 128) as u8, 90, if i == 0 { 0 } else { 255 }]).collect();
    let img = Pixels { width, height, data };
    let v = &versions()[0];
    let blocks: Vec<&Block> = resolve_choices(v, &Choices::new(), &[]).into_iter().flatten().collect();
    let support = resolve_support(v, "cobblestone", &[]).unwrap();
    let options = BuildOptions { stair: Stair::Classic, matching: Match::Oklab, dither: Dither::Floyd, strength: 1.0, max_height: 384, under_all: false };
    let plain = make_build(&img, &blocks, support, options).unwrap();
    let from = parts_lists(&plain).whole.iter().find(|p| p.id != support.id).unwrap().id.clone();
    let to = closest(v, &from, &[])[0];
    let changes = Changes { swap: [(from.as_str(), to)].into(), paint: Default::default() };
    let swapped = make_changed_build(&img, &blocks, support, options, &changes).unwrap();
    assert!(!parts_lists(&swapped).whole.iter().any(|p| p.id == from));
    let diamond = v.blocks.iter().find(|b| b.id == "diamond_block").unwrap();
    let changes = Changes { swap: Default::default(), paint: [(70 * 128 + 70, diamond), (0, diamond)].into() };
    let painted = make_changed_build(&img, &blocks, support, options, &changes).unwrap();
    assert_eq!(parts_lists(&painted).whole.iter().find(|p| p.id == "diamond_block").unwrap().count, 1);
    assert_eq!(painted.size[1], plain.size[1]);
    let changed: Vec<usize> = same_sections(&plain, &painted).iter().enumerate().filter(|(_, same)| !**same).map(|(s, _)| s).collect();
    assert_eq!(changed, [4 * 8 + 4]);
    let mut swaps = Swaps::from([("a".into(), "b".into())]);
    add_swap(&mut swaps, "b", "c");
    assert_eq!(swaps, Swaps::from([("a".into(), "c".into()), ("b".into(), "c".into())]));
}

#[test]
fn rare_letters_in_a_name_are_written_the_way_java_reads_them() {
    let file = litematic(&build(1, Stair::Off, false), 1, "aé𝒜", 0).unwrap();
    let want = [0, 9, 0x61, 0xc3, 0xa9, 0xed, 0xa0, 0xb5, 0xed, 0xb2, 0x9c]; // the JavaScript test has the same bytes
    assert!(file.windows(want.len()).any(|part| part == want));
}

//! Clicks through the whole window without a screen.
use super::*;

struct Robot { ctx: Context, app: App, time: f64, width: f32, height: f32 }

/// Every piece of text on screen and where it is.
fn texts(shape: &Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(t) => out.push((t.galley.text().to_owned(), t.galley.rect.translate(t.pos.to_vec2()))),
        Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
        _ => {}
    }
}

impl Robot {
    fn new() -> Self {
        let ctx = Context::default();
        let app = App::new(ctx.clone());
        let mut robot = Self { ctx, app, time: 0.0, width: 1700.0, height: 7000.0 };
        robot.frame(vec![]);
        robot
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
        self.time += 0.05;
        // Tall enough that nothing has to be scrolled to.
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, self.height))), time: Some(self.time), events, focused: true, ..Default::default() };
        let app = &mut self.app;
        let output = self.ctx.run_ui(input, |ui| app.show(ui));
        let mut all = vec![];
        output.shapes.iter().for_each(|s| texts(&s.shape, &mut all));
        all
    }
    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for e in [Event::PointerMoved(pos), button(true), button(false)] { self.frame(vec![e]); }
        self.frame(vec![]);
    }
    fn click(&mut self, text: &str) {
        let all = self.frame(vec![]);
        let at = all.iter().rfind(|(t, _)| t == text).unwrap_or_else(|| panic!("\"{text}\" is not on screen")).1.center();
        self.click_at(at);
    }
    fn ready(&mut self) {
        for _ in 0..600 {
            self.frame(vec![]);
            if self.app.build_at.is_none() && self.app.status != "Working…" { return; }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never finished");
    }
    fn parts(&self) -> Vec<String> { self.app.made.as_ref().unwrap().parts.whole.iter().map(|p| p.id.clone()).collect() }
}

#[test]
fn everything_in_the_window_works() {
    let folder = std::env::temp_dir().join(format!("map-art-window-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    // SAFETY: this is the only test in this program, so nothing else reads the environment now.
    unsafe { std::env::set_var("APPDATA", &folder) };
    let file = |name: &str| folder.join(name);
    image::RgbaImage::from_fn(300, 200, |x, y| image::Rgba([(x * 255 / 300) as u8, (y * 255 / 200) as u8, 120, 255])).save(file("cat.png")).unwrap();
    std::fs::write(file("notes.txt"), "hello").unwrap();
    std::fs::write(file("bad.json"), "{}").unwrap();
    std::fs::write(file("bad.jar"), "not a game file, but long enough").unwrap();

    let icons = |shade: u8| Icons::from([("stone".to_owned(), vec![shade; 1024])]);
    store_icons(&icons(1)); // something is saved, so no test needs the internet
    let mut r = Robot::new();
    let ctx = r.ctx.clone();

    // A slow download never replaces what the user chose meanwhile, and a failed one says so.
    let arrive = |r: &mut Robot, choice, result| r.app.finish(&ctx, Done::Textures(choice, result));
    arrive(&mut r, 0, Err("no internet".into()));
    assert!(r.frame(vec![]).iter().any(|(t, _)| t == "no internet"));
    arrive(&mut r, 0, Ok((icons(2), String::new())));
    assert!(stored_icons() == icons(2) && r.app.texture_note.is_empty());
    r.click("Block textures");
    for _ in 0..10 { r.frame(vec![]); }
    r.click("Show drawings until I restart");
    arrive(&mut r, 0, Ok((icons(3), String::new())));
    arrive(&mut r, 0, Err("no internet".into()));
    assert!(stored_icons().is_empty() && r.app.texture_note.is_empty());
    r.app.choices += 1;
    arrive(&mut r, 2, Ok((icons(4), "own.jar".into())));
    arrive(&mut r, 0, Ok((icons(5), String::new())));
    assert!(stored_icons() == icons(4) && r.app.status.contains("own.jar"));

    // The button that saved says so, and nothing else does.
    r.app.saving = "Save .nbt";
    r.app.finish(&ctx, Done::Saved(Ok("Saved cat.nbt.".into())));
    let words = r.frame(vec![]);
    assert!(words.iter().filter(|(t, _)| t == "✔ Saved").count() == 1 && !words.iter().any(|(t, _)| t == "Save .nbt"));
    assert!(ctx.fonts_mut(|f| f.has_glyphs(&FontId::proportional(14.0), "✔")));
    r.app.saved = None;

    // An example in one click, then the comparison.
    let title = r.frame(vec![]).iter().find(|(t, _)| t == "Or try an example picture:").unwrap().1;
    r.click_at(title.min + vec2(40.0, 60.0));
    r.ready();
    assert!(r.app.picture.as_ref().unwrap().name == "Hot air balloon" && r.app.made.is_some());
    assert!(!r.frame(vec![]).iter().any(|(t, _)| t == "Or try an example picture:"));
    // Pointing at a block says how many are needed; a button that is held down sinks, and comes back.
    let tip = (0..90).find_map(|i| { r.frame(vec![Event::PointerMoved(pos2(100.0, 250.0 + 9.0 * i as f32))]); r.frame(vec![]).into_iter().find(|(t, _)| t.contains(" needed (")) });
    assert!(tip.is_some());
    let place = |r: &mut Robot| r.frame(vec![]).iter().find(|(t, _)| t == "Compare settings").unwrap().1;
    let nbt = |r: &mut Robot| r.frame(vec![]).iter().find(|(t, _)| t == "Save .nbt").unwrap().1;
    let (still, other) = (nbt(&mut r), place(&mut r));
    let press = |pos, pressed| vec![Event::PointerMoved(pos), Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }];
    r.frame(press(still.center(), true));
    assert!((nbt(&mut r).min - still.min - vec2(0.0, 2.0)).length() < 0.1 && place(&mut r) == other);
    r.frame(vec![Event::PointerMoved(pos2(1.0, 1.0))]);
    r.frame(press(pos2(1.0, 1.0), false)); // let go elsewhere, or a file window would open
    assert!(nbt(&mut r) == still);

    r.click("Compare settings");
    for _ in 0..400 { if r.app.compared.len() == STYLES.len() { break; } r.frame(vec![]); std::thread::sleep(Duration::from_millis(5)); }
    let before = r.app.made.clone().unwrap();
    r.click("Ordered 4×4, Oklab");
    r.ready();
    assert!(r.app.state.settings.dither == Dither::Bayer4 && r.app.made.as_ref().unwrap().colors != before.colors);
    r.click("Floyd-Steinberg, Oklab");
    r.ready();
    assert!(r.app.made.as_ref().unwrap().colors == before.colors);
    r.click("Compare settings");
    for _ in 0..10 { r.frame(vec![]); }

    for (name, words) in [("notes.txt", "could not be opened as a picture"), ("bad.json", "not a project"), ("missing.png", "could not be read")] {
        r.app.open_path(&ctx, &file(name));
        assert!(r.app.error.contains(words), "{name}: {}", r.app.error);
    }
    r.app.open_path(&ctx, &file("bad.jar"));
    for _ in 0..200 { if r.app.error.contains("not a Minecraft game file") { break; } r.frame(vec![]); std::thread::sleep(Duration::from_millis(5)); }
    assert!(r.app.error.contains("not a Minecraft game file"));

    r.app.open_path(&ctx, &file("cat.png"));
    r.ready();
    assert!(r.app.status.starts_with("Ready. 128 wide, 1 high, 129 long"), "{}", r.app.status);

    // Lists, presets and the never-use list.
    r.click("Off (flat)");
    r.click("On (valley)");
    r.ready();
    assert!(r.app.made.as_ref().unwrap().build.as_ref().unwrap().size[1] > 1);
    r.click("Everything");
    r.click("Carpet only");
    r.ready();
    assert!(r.parts().iter().all(|id| id.ends_with("_carpet") || id == "cobblestone"));
    r.click("Name for a new preset");
    r.frame(vec![Event::Text("Mine".into())]);
    r.click("Save preset");
    assert_eq!((r.app.preset.as_str(), r.app.state.presets.len()), ("own:Mine", 1));
    let victim = r.parts().into_iter().find(|id| id.ends_with("_carpet")).unwrap();
    r.click("Type a block name");
    r.frame(vec![Event::Text(name_of(&victim))]);
    r.click(&format!("+ {}", name_of(&victim)));
    r.ready();
    assert!(r.app.state.banned == [victim.clone()] && !r.parts().contains(&victim));
    r.click(&format!("{} ×", name_of(&victim)));
    r.ready();
    assert!(r.app.state.banned.is_empty() && r.parts().contains(&victim));

    // The off switch of the first color, just right of its three shades.
    let first_row = r.frame(vec![]).iter().find(|(t, _)| t == "Search blocks").unwrap().1;
    r.click_at(pos2(52.0, first_row.max.y + 25.0));
    assert_eq!(r.app.state.choices[&1], None);

    // Its name shows while the mouse is on it.
    r.frame(vec![Event::PointerMoved(pos2(53.0, first_row.max.y + 25.0))]);
    r.frame(vec![]);
    assert!(r.frame(vec![]).iter().any(|(t, _)| t == "Off: do not use this color"));

    // Materials.
    let part = name_of(&victim);
    r.click(&part);
    assert_eq!(r.app.state.ticked.len(), 1);
    r.frame(vec![]);
    assert!(r.app.progress.as_ref().unwrap().1 == r.app.state.ticked);
    r.click("Block");
    assert!(r.app.sort == (Sort::Name, false));

    // Crop: scroll to zoom, drag to move.
    r.click("Original picture");
    for _ in 0..10 { r.frame(vec![]); }
    let original = r.frame(vec![]).iter().rfind(|(t, _)| t == "Original picture").unwrap().1.center() + vec2(150.0, 200.0);
    r.frame(vec![Event::PointerMoved(original)]);
    for _ in 0..4 { r.frame(vec![Event::MouseWheel { unit: MouseWheelUnit::Line, delta: vec2(0.0, 3.0), phase: TouchPhase::Move, modifiers: Modifiers::NONE }]); }
    for _ in 0..10 { r.frame(vec![]); }
    assert!(r.app.state.settings.zoom > 1.2, "{}", r.app.state.settings.zoom);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let before = r.app.center;
    r.frame(vec![button(original, true)]);
    for i in 1..=5 { r.frame(vec![Event::PointerMoved(original + vec2(i as f32 * 12.0, 0.0))]); }
    r.frame(vec![button(original + vec2(60.0, 0.0), false)]);
    assert!(r.app.center[0] < before[0] && r.app.center[1] == before[1], "{before:?} {:?}", r.app.center);
    let before = r.app.center;
    r.frame(vec![Event::Key { key: Key::ArrowRight, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
    assert!(r.app.center[0] > before[0]);
    r.ready();

    // The smallest zoom shows the whole map: wide window, narrow window, tall and wide builds.
    for (room, shape) in [(1036.0, 1.0), (300.0, 1.0), (600.0, 3.0), (1036.0, 0.5)] {
        let width = whole_map_width(room, 686.0, shape);
        assert!(width <= room && width * shape <= 686.5 && (width == room || width * shape > 685.0));
    }

    // The line over the map follows the mouse and the arrow keys, also on the wall, and never leaves the map.
    for wall in [false, true] {
        r.app.state.settings.wall = wall;
        r.app.split = 0.0;
        for _ in 0..3 { r.frame(vec![]); }
        let line = |r: &Robot| r.ctx.read_response(Id::new("split")).unwrap().rect;
        let from = line(&r).center();
        r.frame(vec![Event::PointerMoved(from + vec2(4.0, 0.0))]);
        r.frame(vec![button(from + vec2(4.0, 0.0), true)]);
        r.frame(vec![Event::PointerMoved(from + vec2(60.0, 0.0))]);
        r.frame(vec![Event::PointerMoved(from + vec2(120.0, 0.0))]);
        r.frame(vec![button(from + vec2(120.0, 0.0), false)]);
        r.frame(vec![]);
        assert!((line(&r).center().x - from.x - 120.0).abs() < 1.0, "{from:?} {:?}", line(&r));
        let before = r.app.split;
        r.frame(vec![Event::Key { key: Key::ArrowLeft, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        assert!((before - r.app.split - 0.02).abs() < 0.001);
        for _ in 0..60 { r.frame(vec![Event::Key { key: Key::ArrowLeft, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]); }
        assert!(r.app.split == 0.0);
    }

    // The other "before" picture: no dithering. It stays the same while the strength moves.
    let undithered = |r: &mut Robot| {
        let job = r.app.undithered_job;
        for _ in 0..400 { if !r.app.undithered.is_empty() { break; } r.frame(vec![]); std::thread::sleep(Duration::from_millis(5)); }
        assert!(!r.app.undithered.is_empty());
        job
    };
    r.click("Original");
    r.click("No dithering");
    assert!(r.app.split == 0.5);
    let job = undithered(&mut r);
    r.app.state.settings.strength = 40;
    r.app.changed(&ctx);
    r.ready();
    r.frame(vec![]);
    assert_eq!(r.app.undithered_job, job);
    r.app.state.settings.sliders[0] = 30;
    r.app.changed(&ctx);
    r.ready();
    r.frame(vec![]);
    assert_eq!(r.app.undithered_job, job + 1);
    undithered(&mut r);
    r.click("No dithering");
    r.click("Original");
    r.app.state.settings.sliders[0] = 0;
    r.app.state.settings.strength = 100;
    r.app.split = 0.0;
    r.app.changed(&ctx);
    r.ready();

    // The light changes the preview only: nothing is built again.
    let job = r.app.last_job;
    r.click("As now");
    r.click("Night");
    assert!(LIGHTS[r.app.light]["name"] == "Night" && r.app.last_job == job && r.app.build_at.is_none());
    r.app.light = 0;

    // Finished sections: ticked, passed over, kept apart from the collected blocks, and hidden while the build is another one.
    let collected = r.app.state.ticked.clone();
    r.click("Finished");
    r.click("Next unfinished");
    r.click("Finished");
    assert!(r.app.state.finished == [0, 1].into() && r.app.section == 1 && r.app.state.ticked == collected);
    assert_eq!(State::from_json(&r.app.state.to_json()).finished, [0, 1].into());
    r.app.changed(&ctx);
    r.ready();
    assert_eq!(r.app.state.finished.len(), 2); // the same build again
    r.app.state.settings.sliders[0] = 60;
    r.app.changed(&ctx);
    r.ready();
    let says = |r: &mut Robot, words: &str| r.frame(vec![]).iter().any(|(t, _)| t == words);
    assert!(r.app.status.contains(HIDDEN) && says(&mut r, HIDDEN) && says(&mut r, "0 of 64 sections finished."));
    r.app.state.settings.sliders[0] = 0;
    r.app.changed(&ctx);
    r.ready();
    assert!(!says(&mut r, HIDDEN) && says(&mut r, "2 of 64 sections finished."));
    r.app.state.settings.sliders[0] = 60;
    r.app.changed(&ctx);
    r.ready();
    r.click("Finished"); // a new list for this build
    assert!(r.app.state.finished == [1].into() && says(&mut r, "1 of 64 sections finished."));
    r.app.state.settings.sliders[0] = 0;
    r.app.changed(&ctx);
    r.ready();

    // The same picture keeps its crop, also after a restart. Another one starts fresh.
    (r.app.state.settings.zoom, r.app.center) = (2.0, [0.4, 0.6]);
    r.app.changed(&ctx);
    r.ready();
    let crop = (r.app.center, 2.0);
    let mut again = Robot::new();
    for (name, want) in [("cat.png", crop), ("cat2.png", ([0.5; 2], 1.0))] {
        if name == "cat2.png" { std::fs::copy(file("cat.png"), file(name)).unwrap(); }
        again.app.open_path(&ctx, &file(name));
        if name == "cat2.png" {
            assert!(!again.app.state.ticked.is_empty() && again.app.asking.is_some()); // the ticks go, so it asks
            for _ in 0..3 { again.frame(vec![]); }
            again.click("Open it");
            assert!(again.app.state.ticked.is_empty());
        }
        assert_eq!((again.app.center, again.app.state.settings.zoom), want);
    }

    // A preset saved in another window stays.
    again.app.state.presets.insert("Theirs".into(), Preset::default());
    drop(again);
    r.app.state.presets.insert("Ours".into(), Preset::default());
    r.frame(vec![]);
    assert!(["Mine", "Ours", "Theirs"].iter().all(|n| r.app.state.presets.contains_key(*n)));

    // While a map is being rebuilt the old one cannot be saved, whatever the status line says meanwhile.
    assert!(r.app.up_to_date().is_some());
    r.app.changed(&ctx);
    r.app.build_at = None; // as if the build had started and takes long
    r.click("Copy");
    assert!(r.app.status.starts_with("Copied") && r.app.up_to_date().is_none());
    r.app.changed(&ctx);
    r.ready();
    assert!(r.app.up_to_date().is_some());

    // Painting changes one spot, and only its section loses the tick. Undo brings the build back; redo paints it again.
    r.app.state.finished = [0, 36].into();
    r.app.state.finished_build = r.app.made.as_ref().unwrap().print;
    let count = |r: &Robot, id: &str| r.app.made.as_ref().unwrap().parts.whole.iter().find(|p| p.id == id).map_or(0, |p| p.count);
    r.click("Paint");
    r.app.paint_with = "diamond_block".into();
    for _ in 0..3 { r.frame(vec![]); }
    let line = r.ctx.read_response(Id::new("split")).unwrap().rect;
    let width = line.height() * r.app.made.as_ref().unwrap().width as f32 / r.app.made.as_ref().unwrap().height as f32;
    let left = line.center().x - width * r.app.split;
    let spot = pos2(left + width * (70.5 / 128.0), line.top() + line.height() * (70.5 / 128.0));
    // Press and release in one frame, as a quick tap can arrive.
    let tap = |pressed| Event::PointerButton { pos: spot, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    r.frame(vec![Event::PointerMoved(spot)]);
    r.frame(vec![]);
    r.frame(vec![tap(true), tap(false)]);
    r.frame(vec![]);
    r.ready();
    assert_eq!(count(&r, "diamond_block"), 1, "{:?}", r.app.state.paint);
    assert!(r.app.state.finished == [0].into() && r.app.status.contains("1 finished section has changed"), "{:?} {}", r.app.state.finished, r.app.status);
    let ctrl = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
    r.frame(vec![ctrl(Key::Z)]);
    r.ready();
    assert_eq!(count(&r, "diamond_block"), 0);
    assert_eq!(r.app.state.finished, [0, 36].into()); // Undo brings the tick back too
    r.frame(vec![ctrl(Key::Y)]);
    r.ready();
    assert_eq!(count(&r, "diamond_block"), 1);
    assert_eq!(r.app.state.finished, [0].into());
    r.click("Paint");

    // A swap takes the block off the map, and its button stops it.
    let from = r.app.made.as_ref().unwrap().parts.whole.iter().find(|p| p.id != r.app.state.settings.support).unwrap().id.clone();
    r.click("Swap a block");
    for _ in 0..10 { r.frame(vec![]); }
    r.app.swap_from = from.clone();
    r.app.swap_to.clear();
    for _ in 0..3 { r.frame(vec![]); }
    let to = r.app.swap_to.clone();
    r.click("Swap");
    r.ready();
    assert_eq!(count(&r, &from), 0);
    r.click(&format!("{} → {} ×", name_of(&from), name_of(&to)));
    r.ready();
    assert!(count(&r, &from) > 0 && r.app.state.swaps.is_empty());

    // A wider brush, up to the edge of the map. Another picture asks before the paint is lost, and not once it is saved.
    r.click("Paint");
    (r.app.brush, r.app.paint_with) = (3, "gold_block".into());
    for _ in 0..3 { r.frame(vec![]); }
    let at = r.app.state.paint.clone();
    for spot in [127.5, 70.5] {
        let line = r.ctx.read_response(Id::new("split")).unwrap().rect; // the map can have moved
        r.click_at(pos2(line.center().x, line.top()) + vec2(spot, if spot > 100.0 { 0.5 } else { spot }) / 128.0 * line.height());
        r.ready();
    }
    assert_eq!(count(&r, "gold_block"), 4 + 9);
    r.click("Paint");
    r.app.open_path(&ctx, &file("cat2.png"));
    for _ in 0..3 { r.frame(vec![]); }
    assert!(r.frame(vec![]).iter().any(|(t, _)| t == LOSE));
    r.click("Cancel");
    assert!(r.app.asking.is_none() && r.app.picture_file == "cat.png" && r.app.state.paint.spots.len() == 13);
    r.app.kept = Some(r.app.state.clone());
    assert!(r.app.may_lose(None));
    // Ticks count too, and for a project all progress, unless the project holds the same.
    let (before, empty) = (r.app.state.clone(), State::default());
    (r.app.state.swaps, r.app.state.paint, r.app.kept) = (Swaps::new(), Paint::default(), None);
    r.app.state.ticked = ["stone".to_owned()].into();
    assert!(!r.app.may_lose(None) && !r.app.may_lose(Some(&empty)));
    let same = r.app.state.clone();
    assert!(r.app.may_lose(Some(&same)));
    r.app.state.ticked.clear();
    r.app.state.have = [("stone".to_owned(), 5)].into();
    assert!(r.app.may_lose(None) && !r.app.may_lose(Some(&empty)));
    r.app.state = before;

    // The rare blocks go, the painted ones stay.
    r.click("Remove rare blocks");
    for _ in 0..10 { r.frame(vec![]); }
    r.app.fewer = 60;
    r.frame(vec![]);
    assert!(r.app.rare.as_ref().unwrap().1.1 > 0);
    r.click("Replace");
    r.ready();
    let made = r.app.made.clone().unwrap();
    for (id, n) in spot_counts(made.build.as_ref().unwrap(), &made.tops) { assert!(n >= 60 || id == "gold_block" || id == r.app.state.settings.support, "{id} {n}"); }
    r.frame(vec![ctrl(Key::Z)]);
    r.ready();
    assert!(r.app.state.swaps.is_empty());
    r.app.state.paint = at;
    r.app.changed(&ctx);
    r.ready();

    // Clicking a block's picture lights it up on the map; clicking again stops that.
    let id = r.parts().into_iter().find(|id| *id != r.app.state.settings.support).unwrap();
    let words = r.frame(vec![]);
    let top = words.iter().find(|(t, _)| t == "Missing").unwrap().1.bottom();
    let icon = words.iter().find(|(t, at)| *t == name_of(&id) && at.top() > top).unwrap().1.left_center() - vec2(15.0, 0.0);
    r.click_at(icon);
    assert!(r.app.find == id && r.app.find_layer.as_ref().is_some_and(|(_, _, seen)| *seen));
    r.click_at(icon);
    r.frame(vec![]);
    assert!(r.app.find.is_empty() && r.app.find_layer.is_none());

    // Pointing at a block in the section's list lights it up in the section.
    let words = r.frame(vec![]);
    let head = words.iter().position(|(t, _)| t == "Blocks for this section").unwrap();
    r.frame(vec![Event::PointerMoved(words[head + 1].1.center())]);
    r.frame(vec![]);
    assert!(words[head + 1].0.starts_with(&name_of(&r.app.section_find)) && !r.app.section_find.is_empty());

    // A small window shows one part at a time; a new picture brings its own part back.
    r.width = 500.0;
    let shows = |r: &mut Robot, words: &str| r.frame(vec![]).iter().any(|(t, _)| t == words);
    assert!(shows(&mut r, "In-game map") && !shows(&mut r, "Block selection"));
    for (tab, words) in [("Blocks", "Block selection"), ("Settings", "Save .litematic"), ("Materials", "Build guide")] {
        r.click(tab);
        assert!(shows(&mut r, words) && !shows(&mut r, "In-game map"), "{tab}");
        let right = r.frame(vec![]).iter().map(|(_, at)| at.right()).fold(0.0, f32::max);
        assert!(right <= 500.0 || tab == "Materials", "{tab} is {right} wide"); // the table of the guide scrolls
    }
    r.app.open_path(&ctx, &file("cat.png"));
    assert!(shows(&mut r, "In-game map"));
    r.ready();
    // A low window shows the map whole as well: the page scrolls, not the map.
    let wall = std::mem::replace(&mut r.app.state.settings.wall, false);
    (r.width, r.height) = (620.0, 850.0);
    for _ in 0..3 { r.frame(vec![]); }
    let top = r.frame(vec![]).iter().find(|(t, _)| t == "Choose a picture").unwrap().1.center();
    r.frame(vec![Event::PointerMoved(top)]);
    r.frame(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, -300.0), phase: TouchPhase::Move, modifiers: Modifiers::NONE }]);
    for _ in 0..30 { r.frame(vec![]); }
    let below = r.frame(vec![]).iter().find(|(t, _)| t == "Original picture").expect("the page does not scroll").1.top();
    let map = r.ctx.read_response(Id::new("split")).unwrap().rect;
    assert!(below >= map.bottom(), "{below} {map:?}");
    r.app.state.settings.wall = wall;
    (r.width, r.height) = (1700.0, 7000.0);
    for _ in 0..3 { r.frame(vec![]); }

    // What Undo cannot bring back is asked about first. The progress picture waits for the first tick.
    let head = |r: &mut Robot| { let all = r.frame(vec![]); let y = |s: &str| all.iter().find(|(t, _)| t.starts_with(s)).unwrap().1.top(); y("Shulkers") - y("Progress") };
    let ticks = std::mem::take(&mut r.app.state.ticked);
    r.frame(vec![]);
    let low = head(&mut r);
    r.click("Untick all");
    assert!(r.app.asking.is_none()); // nothing to lose
    let first = r.parts()[0].clone();
    r.app.state.ticked.insert(first);
    r.frame(vec![]);
    assert!(low < 60.0 && head(&mut r) > low + 100.0, "{low}");
    for (answer, left) in [("Cancel", 1), ("Untick all", 0)] {
        r.click("Untick all");
        assert_eq!(r.app.state.ticked.len(), 1);
        r.click(answer);
        assert_eq!((r.app.state.ticked.len(), r.app.asking.is_none()), (left, true));
    }
    r.app.state.ticked = ticks;
    let preset = std::mem::replace(&mut r.app.preset, "own:Ours".into());
    for (answer, left) in [("Cancel", true), ("Delete", false)] {
        r.click("Delete");
        assert!(r.app.state.presets.contains_key("Ours"));
        r.click(answer);
        assert_eq!(r.app.state.presets.contains_key("Ours"), left);
    }
    r.app.preset = preset;

    // Several maps, one map's list, then too many.
    r.app.state.settings.columns = 2;
    r.app.changed(&ctx);
    r.ready();
    // A message that wraps must not push the page down frame after frame.
    let top = |r: &mut Robot| r.frame(vec![]).iter().find(|(t, _)| t == "Compare settings").unwrap().1.top();
    let status = std::mem::replace(&mut r.app.status, "A long message. ".repeat(40));
    for _ in 0..10 { r.frame(vec![]); }
    let still = top(&mut r);
    for _ in 0..10 { r.frame(vec![]); }
    assert_eq!(top(&mut r), still);
    r.app.status = status;
    for _ in 0..10 { r.frame(vec![]); }
    r.click("Whole build");
    r.click("Map row 1, column 2");
    assert!(r.app.scope == Scope::Map(1));
    let screen = r.frame(vec![]);
    for words in ["Build guide", "Row 1, column 2", "64 to 191"] { assert!(screen.iter().any(|(t, _)| t == words), "{words}"); }

    // Saving, and a folder that cannot be written to.
    let made = r.app.made.clone().unwrap();
    for (path, words) in [(file("out.litematic"), "Saved out.litematic."), (file("no/such/folder.nbt"), "could not be saved")] {
        r.app.tasks.send(Task::Save { made: made.clone(), name: "cat".into(), format: Format::Litematic, split: false, first_map: 0, path }).unwrap();
        for _ in 0..200 { r.frame(vec![]); if r.app.status.contains(words) || r.app.error.contains(words) { break; } std::thread::sleep(Duration::from_millis(5)); }
        assert!(r.app.status.contains(words) || r.app.error.contains(words), "{words}");
    }
    assert_eq!(std::fs::read(file("out.litematic")).unwrap()[..2], [0x1f, 0x8b]);

    // A project comes back the same, even when its support block is on the never-use list now.
    r.app.state.paint = Paint::default(); // hidden paint from the one-map picture is not saved
    r.app.state.settings.support = "stone".into();
    r.app.changed(&ctx);
    r.ready();
    let (state, center, colors) = (r.app.state.clone(), r.app.center, r.app.made.as_ref().unwrap().colors.clone());
    let picture = r.app.picture.clone().unwrap();
    std::fs::write(file("cat.mapart.json"), state.to_project("cat.png", &picture.file, center, None)).unwrap();
    r.app.state.banned = vec!["stone".into()];
    r.app.state.settings.columns = 1;
    r.app.blocks_changed(&ctx);
    r.ready();
    assert_ne!(r.app.state.settings.support, "stone");
    r.app.open_path(&ctx, &file("cat.mapart.json"));
    if r.app.asking.is_some() {
        for _ in 0..3 { r.frame(vec![]); }
        assert!(says(&mut r, LOSE_PROJECT));
        r.click("Open it");
    }
    r.ready();
    assert_eq!(r.app.center, center);
    assert_eq!(r.app.state, state);
    assert!(r.app.made.as_ref().unwrap().colors == colors);

    // A project from before swaps and paint does not take over the ones on screen.
    let mut old: serde_json::Value = serde_json::from_str(&state.to_project("cat.png", &picture.file, center, None)).unwrap();
    for key in ["swaps", "paint"] { old.as_object_mut().unwrap().remove(key); }
    std::fs::write(file("old.mapart.json"), old.to_string()).unwrap();
    r.app.state.swaps = [("stone".to_owned(), "dirt".to_owned())].into();
    r.app.state.paint = Paint { place: r.app.place(), spots: [(5, "dirt".to_owned())].into() };
    r.app.open_path(&ctx, &file("old.mapart.json"));
    for _ in 0..3 { r.frame(vec![]); }
    r.click("Open it");
    assert!(r.app.asking.is_none());
    r.ready();
    assert!(r.app.state.swaps.is_empty() && r.app.state.paint.spots.is_empty());

    // The list to copy or save says what you have only when you have something. Same text as the website.
    let parts = [Part { id: "stone".into(), color: 11, count: 100, stack: 64 }];
    let mut owned = State::default();
    assert!(!parts_text(&parts, &owned).contains("have") && !parts_csv(&parts, &owned).contains("Have"));
    owned.have.insert("stone".into(), 30);
    assert_eq!(parts_text(&parts, &owned), "[ ] Stone: 100 (1 × 64 + 36), 2 slots = 1 chest or 1 double chest, have 30, missing 70\r\nTotal: 2 slots = 1 chest or 1 double chest\r\n");
    assert_eq!(parts_csv(&parts, &owned), "Block,ID,Amount,Stack size,Stacks,Shulker boxes,Collected,Slots,Chests,Double chests,Have,Missing\r\nStone,minecraft:stone,100,64,1.56,0.06,no,2,1,1,30,70\r\nTotal,,100,,,,,2,1,1,,70\r\n");

    (r.app.state.settings.columns, r.app.state.settings.rows) = (100, 100);
    r.app.changed(&ctx);
    std::thread::sleep(Duration::from_millis(200));
    r.frame(vec![]);
    assert!(r.app.error.contains("10000 maps") && r.app.made.is_none());

    // When a file cannot be written, the old one stays whole and the app says so.
    let blocked = |path: &std::path::Path| path.with_file_name(format!("{}.{}.tmp", file_name_of(path), std::process::id()));
    std::fs::write(file("mine.json"), "old").unwrap();
    std::fs::create_dir(blocked(&file("mine.json"))).unwrap();
    assert!(write_file(&file("mine.json"), b"new").is_err());
    assert_eq!(std::fs::read(file("mine.json")).unwrap(), b"old");
    std::fs::remove_dir(blocked(&file("mine.json"))).unwrap();
    write_file(&file("mine.json"), b"new").unwrap();
    assert_eq!(std::fs::read(file("mine.json")).unwrap(), b"new");
    let settings = blocked(&data_folder().unwrap().join("settings.json"));
    std::fs::create_dir(&settings).unwrap();
    r.app.state.place = [1, 2, 3];
    r.frame(vec![]);
    assert!(r.app.error.contains("settings are not remembered"));
    std::fs::remove_dir(&settings).unwrap();
    r.app.state.place = [4, 5, 6];

    // Remembered after closing.
    let last = r.app.state.clone();
    drop(r);
    assert_eq!(Robot::new().app.state, last);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The website has the same colors, and words in them or on them can be read.
#[test]
fn accents_match_the_website_and_are_readable() {
    let css = include_str!("../../javascript/src/style.css");
    let light = |c: u32| c.to_be_bytes()[1..].iter().zip([0.2126, 0.7152, 0.0722]).map(|(&b, part)| { let v = b as f64 / 255.0; part * if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }).sum::<f64>();
    let contrast = |a: u32, b: u32| { let (a, b) = (light(a), light(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) };
    for (&(key, _, _), (day, night)) in ACCENTS.iter().zip(ACCENT_COLORS) {
        assert!(css.contains(&format!("--accent: light-dark(#{day:06x}, #{night:06x})")), "{key}");
        for (a, b) in [(day, 0xffffff), (day, 0xf7f9f5), (night, 0x10201a), (night, 0x1b211e)] { assert!(contrast(a, b) >= 4.5, "{key}: {:.1}", contrast(a, b)); }
    }
}

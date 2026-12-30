//! The window. Everything slow happens on a second thread, so it never freezes.
#![windows_subsystem = "windows"]
use egui::*;
use map_art_generator::{build::*, data::*, jobs::*, picture::*, quantize::{Dither, Match, Pixels, Stair}, saved::*, textures};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(test)]
mod window_test;

const MAX_MAPS: u32 = 256;
const BIG_BUILD: u32 = 16;
const SAVED: Duration = Duration::from_millis(1500);
const READING: &str = "Reading textures…";
const HIDDEN: &str = "The build changed, so your finished sections are hidden. Undo the change to get them back. Ticking a section now starts a new list.";
const PAINT_HIDDEN: &str = "The picture sits differently on the map now, so your painted blocks are hidden. Undo the change to get them back.";
const ERASER: &str = "eraser";
const LOSE: &str = "Your painted blocks, swaps and collected ticks will be removed, and Undo cannot bring them back. To keep them, cancel and save the project first.\n\nOpen it anyway?";
const LOSE_PROJECT: &str = "The project replaces your painted blocks, swaps, collected ticks, finished sections and Have numbers, and Undo cannot bring them back. To keep them, cancel and save your own project first.\n\nOpen it anyway?";
const NOT_SAVED: &str = "Your hidden painted blocks are not in the project. To save them too, undo the change that hid them and save again.";
/// Steps that can be undone.
const STEPS: usize = 100;
/// Largest texture piece; the preview of a big build is cut into these.
const TILE: usize = 1024;
/// Icons next to each other in their sheet. Each has its own edge repeated around it, so no sliver of a neighbor shows.
const ACROSS: usize = 32;
const CELL: usize = textures::ICON + 2;
/// The parchment edge of a map, as in the app's icon.
const PARCHMENT: Color32 = Color32::from_rgb(0xd6, 0xbe, 0x96);
const PARCHMENT_EDGE: Color32 = Color32::from_rgb(0xa9, 0x8d, 0x62);

/// The website's colors: one for the light theme, one for the dark.
fn color(v: &Visuals, light: u32, dark: u32) -> Color32 {
    let [_, r, g, b] = if v.dark_mode { dark } else { light }.to_be_bytes();
    Color32::from_rgb(r, g, b)
}
/// In the order of `ACCENTS`, for the light theme and the dark.
const ACCENT_COLORS: [(u32, u32); 5] = [(0x1f6b4a, 0x6cc79b), (0x17657a, 0x5cc8de), (0xa62b20, 0xf08a7c), (0x7a5400, 0xe8b84a), (0x6b45a8, 0xb79aec)];
fn accent(v: &Visuals) -> Color32 { v.selection.bg_fill }
fn on_accent(v: &Visuals) -> Color32 { color(v, 0xffffff, 0x10201a) }
fn quiet(v: &Visuals) -> Color32 { color(v, 0x536058, 0x9daba3) }
fn line(v: &Visuals) -> Stroke { Stroke::new(1.0_f32, color(v, 0xcbd3ca, 0x323c37)) }
fn off(v: &Visuals) -> Color32 { color(v, 0xc2321d, 0xf0806c) }

fn style(s: &mut Style, accent: &str) {
    let v = &mut s.visuals;
    let (panel, raised, ink) = (color(v, 0xf7f9f5, 0x1b211e), color(v, 0xffffff, 0x262e2a), color(v, 0x1a231e, 0xe6ece7));
    (v.panel_fill, v.window_fill, v.extreme_bg_color) = (panel, panel, raised);
    v.faint_bg_color = color(v, 0xeef2ec, 0x212824);
    v.window_stroke = line(v);
    v.weak_text_color = Some(quiet(v));
    let (light, dark) = ACCENT_COLORS[ACCENTS.iter().position(|a| a.0 == accent).unwrap_or(0)];
    v.selection.bg_fill = color(v, light, dark);
    v.selection.stroke.color = on_accent(v);
    v.slider_trailing_fill = true;
    let (line, quiet) = (line(v), quiet(v));
    for (w, stroke) in [(&mut v.widgets.noninteractive, line), (&mut v.widgets.inactive, line), (&mut v.widgets.hovered, Stroke::new(1.0_f32, quiet)), (&mut v.widgets.active, Stroke::new(1.0_f32, quiet)), (&mut v.widgets.open, Stroke::new(1.0_f32, quiet))] {
        (w.weak_bg_fill, w.bg_fill, w.bg_stroke, w.corner_radius, w.expansion) = (raised, line.color, stroke, CornerRadius::same(2), 0.0);
        w.fg_stroke.color = ink;
    }
    s.spacing.item_spacing = vec2(7.0, 7.0);
    s.spacing.button_padding = vec2(9.0, 4.0);
    s.spacing.interact_size.y = 27.0;
    s.spacing.scroll = style::ScrollStyle::solid();
}
/// A panel of its own, like the cards on the website.
fn card(v: &Visuals) -> Frame { Frame::new().fill(v.panel_fill).stroke(line(v)).corner_radius(4).inner_margin(14) }
fn parchment() -> Frame { Frame::new().fill(PARCHMENT).stroke(Stroke::new(1.0_f32, PARCHMENT_EDGE)).corner_radius(3) }

/// The name of the app in our own pixel letters, the same as on the website.
const TITLE: [&str; 9] = [
    "#   #                  ###        #       ###                                #            ",
    "## ##                 #   #       #      #   #                               #            ",
    "# # #  ###  ####      #   # # ## ###     #      ###  ####   ###  # ##  ###  ###  ###  # ##",
    "# # #     # #   #     ##### ##    #      # ### #   # #   # #   # ##       #  #  #   # ##  ",
    "#   #  #### #   #     #   # #     #      #   # ##### #   # ##### #     ####  #  #   # #   ",
    "#   # #   # #   #     #   # #     #      #   # #     #   # #     #    #   #  #  #   # #   ",
    "#   #  #### ####      #   # #     ##      ###   ###  #   #  ###  #     ####  ##  ###  #   ",
    "            #                                                                             ",
    "            #                                                                             ",
];
/// Our own drawings, 16 by 16: a color and where it goes (x, y, width, height).
type Drawing = &'static [(u32, &'static [[usize; 4]])];
const WALL: Drawing = &[
    (0x4d5052, &[[0, 0, 16, 16]]),
    (0x7b7f81, &[[0, 0, 7, 3], [8, 0, 8, 3], [0, 4, 3, 3], [4, 4, 7, 3], [12, 4, 4, 3], [0, 8, 7, 3], [8, 8, 8, 3], [0, 12, 3, 3], [4, 12, 7, 3], [12, 12, 4, 3]]),
    (0x8e9294, &[[0, 0, 6, 1], [8, 0, 7, 1], [4, 4, 6, 1], [12, 4, 4, 1], [0, 8, 6, 1], [8, 8, 7, 1], [4, 12, 6, 1], [12, 12, 4, 1]]),
    (0x6d7173, &[[3, 2, 2, 1], [11, 1, 2, 1], [6, 6, 3, 1], [1, 5, 1, 1], [13, 6, 2, 1], [2, 9, 2, 1], [10, 10, 3, 1], [8, 13, 2, 1], [5, 14, 2, 1], [13, 14, 1, 1]]),
];
const STONE: Drawing = &[(0x808080, &[[0, 7, 16, 1], [0, 15, 16, 1], [7, 0, 1, 7], [15, 8, 1, 7]])];
const PLANKS: Drawing = &[(0xa98d62, &[[0, 3, 16, 1], [0, 7, 16, 1], [0, 11, 16, 1], [0, 15, 16, 1], [5, 0, 1, 3], [12, 4, 1, 3], [3, 8, 1, 3], [9, 12, 1, 3]])];
const PAPER: Drawing = &[
    (0xa98d62, &[[1, 1, 2, 1], [6, 3, 1, 2], [11, 0, 3, 1], [9, 6, 2, 1], [14, 5, 1, 2], [2, 8, 3, 1], [7, 10, 1, 1], [12, 10, 2, 2], [0, 13, 1, 2], [4, 13, 3, 1], [9, 14, 2, 1]]),
];

const LOGO: &[u8] = include_bytes!("../../javascript/build/icon.png");
/// Screenshots of our own game, to try the app with.
const EXAMPLES: [(&str, &[u8]); 3] = [
    ("Hot air balloon.jpg", include_bytes!("../../javascript/src/examples/balloon.jpg")),
    ("Street with a big tree.jpg", include_bytes!("../../javascript/src/examples/street.jpg")),
    ("Willow tree.jpg", include_bytes!("../../javascript/src/examples/willow.jpg")),
];
const BEFORES: [&str; 2] = ["Original", "No dithering"];
/// How the game would light the map: only painted over the preview, so nothing is built again and no file changes.
static LIGHTS: std::sync::LazyLock<Vec<std::collections::HashMap<String, String>>> = std::sync::LazyLock::new(|| serde_json::from_str(include_str!("../../javascript/src/lights.json")).unwrap());
const STYLES: [(Dither, Match); 6] = [
    (Dither::Floyd, Match::Oklab), (Dither::Atkinson, Match::Oklab), (Dither::Bayer4, Match::Oklab),
    (Dither::None, Match::Oklab), (Dither::Floyd, Match::Cielab), (Dither::Floyd, Match::Rgb),
];

type Icons = BTreeMap<String, textures::Icon>;

enum Task {
    Build(u64, Box<Job>),
    Save { made: Arc<Made>, name: String, format: Format, split: bool, first_map: u32, path: PathBuf },
    /// The number of the user's choice, and their game file.
    Textures(u64, PathBuf),
}
enum Done {
    Built(u64, Result<Arc<Made>, String>),
    Saved(Result<String, String>),
    /// The choice is 0 for the automatic download.
    Textures(u64, Result<(Icons, String), String>),
    Compared(u64, Vec<Made>),
    /// Map colors and width.
    Undithered(u64, Vec<u8>, usize),
}

fn work(tasks: Receiver<Task>, done: Sender<Done>, ctx: Context) {
    let mut waiting = vec![];
    while let Some(task) = waiting.pop().or_else(|| tasks.recv().ok()) {
        waiting.splice(0..0, tasks.try_iter().collect::<Vec<_>>().into_iter().rev());
        // Only the newest settings matter.
        if matches!(task, Task::Build(..)) && waiting.iter().any(|t| matches!(t, Task::Build(..))) { continue; }
        let result = match task {
            Task::Build(id, job) => Done::Built(id, run(&job).map(Arc::new)),
            Task::Save { made, name, format, split, first_map, path } => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                Done::Saved(save(&made, &name, format, split, first_map, now).and_then(|bytes| write_file(&path, &bytes)))
            }
            Task::Textures(choice, path) => Done::Textures(
                choice,
                std::fs::read(&path).ok().and_then(textures::from_game_file).map(|icons| (icons, file_name_of(&path)))
                    .ok_or_else(|| format!("\"{}\" is not a Minecraft game file with block textures. Pick the .jar from a version folder.", file_name_of(&path))),
            ),
        };
        if done.send(result).is_err() { return; }
        ctx.request_repaint();
    }
}

/// Tells pictures apart, to give the same one its crop back.
fn crop_key(name: &str, file: &[u8]) -> String { format!("{name} {}", file.len()) }
fn file_name_of(path: &Path) -> String { path.file_name().unwrap_or_default().to_string_lossy().into_owned() }
/// Writes a file next to it first and then swaps the two, so a full disk or a crash never damages the old file.
fn write_file(path: &Path, bytes: &[u8]) -> Result<String, String> {
    let new = path.with_file_name(format!("{}.{}.tmp", file_name_of(path), std::process::id()));
    let done = std::fs::File::create(&new).and_then(|mut f| { f.write_all(bytes)?; f.sync_all() }).and_then(|_| std::fs::rename(&new, path));
    if done.is_err() { let _ = std::fs::remove_file(&new); }
    done.map(|_| format!("Saved {}.", file_name_of(path))).map_err(|e| format!("\"{}\" could not be saved: {e}", file_name_of(path)))
}
fn data_folder() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("APPDATA")?).join("map-art-generator-rust")) }

#[derive(Clone, Copy, PartialEq)]
enum Sort { Name, Count, Stacks }
#[derive(Clone, Copy, PartialEq)]
enum Scope { Whole, Most, Map(usize) }

/// A picture (name and file) or a project to open, a preset to delete, or all ticks to remove.
enum Asking { Picture(String, Vec<u8>), Project(PathBuf), Preset(String), Untick }

/// Everything a build is made from, for undo and redo.
#[derive(Clone, PartialEq)]
struct Step { settings: Settings, choices: Choices, banned: Vec<String>, swaps: Swaps, paint: Paint, center: [f64; 2] }

/// The settings that change blocks; the others only change the view or the next save.
fn blocks_only(s: &Settings) -> Settings { Settings { map_grid: false, chunk_grid: false, wall: false, split: false, first_map: 0, ..s.clone() } }

struct App {
    state: State,
    past: Vec<Step>,
    future: Vec<Step>,
    /// What the newest build is made from.
    now: Option<Step>,
    /// The scaled picture out of a project, for as long as the picture stays put.
    fixed: Option<(String, Arc<Pixels>)>,
    /// The place of the build that was asked for last.
    building: String,
    /// What `made` came from, its picture, and its place.
    made_from: Option<(Step, Arc<Picture>, String)>,
    painting: bool,
    paint_with: String,
    /// The spots of the line being drawn, and where it is now.
    stroke: Option<(Spots, [usize; 2])>,
    /// How wide the brush is, in blocks.
    brush: usize,
    /// Blocks used in fewer spots than this count as rare.
    fewer: u32,
    /// The swaps that take the rare blocks away, how many kinds and spots that changes, and what it was worked out for.
    rare: Option<((u64, u32), (Swaps, usize, u32))>,
    /// The block that is lit up on the map, and the layer that does it.
    find: String,
    find_layer: Option<(String, MapTiles, bool)>,
    /// The block of the section's list that the mouse is on.
    section_find: String,
    /// What was last saved in a project, or came out of one.
    kept: Option<State>,
    /// The finished sections of builds that Undo can bring back, by fingerprint, oldest first.
    earlier: Vec<(u32, BTreeSet<usize>)>,
    /// What waits for an answer, because Undo cannot bring back what it takes away; and whether the answer was yes.
    asking: Option<Asking>,
    agreed: bool,
    swap_from: String,
    swap_to: String,
    /// The map as it looks after the swap, and which swap that is.
    swap_preview: Option<((String, String), MapTiles, usize)>,
    stored: State,
    /// The presets as they were last stored.
    stored_presets: BTreeMap<String, Preset>,
    picture: Option<Arc<Picture>>,
    picture_file: String,
    center: [f64; 2],
    made: Option<Arc<Made>>,
    /// The job that `made` came from.
    made_job: u64,
    original: Option<TextureHandle>,
    /// What the line over the map compares with: the map without dithering, or else the original.
    before_undithered: bool,
    light: usize,
    undithered: MapTiles,
    /// What `undithered` belongs to, or is being made for, and the number of that job.
    undithered_for: Option<(Settings, Choices, Vec<String>, Swaps, [f64; 2])>,
    undithered_job: u64,
    preview: MapTiles,
    /// The map with only the ticked blocks, and the ticks it was drawn for.
    progress: Option<(MapTiles, BTreeSet<String>)>,
    section: usize,
    /// The section that was counted last, and what it needs.
    section_parts: Option<(usize, Vec<Part>)>,
    preview_zoom: f32,
    logo: TextureHandle,
    title: TextureHandle,
    wall: TextureHandle,
    /// In the order of `BACKGROUNDS`; the last one, plain, has none.
    papers: [TextureHandle; 3],
    /// How much of the original covers the map, from the left: 0 to 1.
    split: f32,
    /// The part that shows in a small window.
    tab: &'static str,
    icons: TextureHandle,
    icon_at: HashMap<String, usize>,
    tasks: Sender<Task>,
    done: Receiver<Done>,
    /// For work on threads of its own.
    done_sender: Sender<Done>,
    /// The user's texture choices are numbered from 1, so a slow download (0) never replaces a newer choice.
    choices: u64,
    /// Number of the choice that is showing now.
    applied: u64,
    texture_note: String,
    /// Empty once a picture is open.
    examples: Vec<TextureHandle>,
    compared: Vec<TextureHandle>,
    /// The job that `compared` belongs to, or is being made for.
    compare_job: u64,
    last_job: u64,
    /// When the next build starts, once things settle.
    build_at: Option<Instant>,
    error: String,
    status: String,
    hover: String,
    preset: String,
    preset_name: String,
    search: String,
    ban: String,
    parts_search: String,
    sort: (Sort, bool),
    /// The button a file is being saved for, and the one that saved last: it says so for a moment.
    saving: &'static str,
    saved: Option<(&'static str, Instant)>,
    scope: Scope,
}

impl App {
    fn new(ctx: Context) -> Self {
        let (tasks, task_queue) = channel();
        let (done_sender, done) = channel();
        let (worker_ctx, worker_done) = (ctx.clone(), done_sender.clone());
        std::thread::spawn(move || work(task_queue, worker_done, worker_ctx));
        let state = data_folder().and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok()).map_or_else(State::default, |t| State::from_json(&t));
        let blank = ctx.load_texture("icons", ColorImage::filled([1, 1], Color32::TRANSPARENT), TextureOptions::NEAREST);
        let preset = if state.choices.is_empty() { "Everything".into() } else { String::new() };
        let mut app = Self {
            stored: state.clone(), stored_presets: state.presets.clone(), state, picture: None, picture_file: String::new(), center: [0.5; 2], made: None, made_job: 0, original: None, before_undithered: false, light: 0, undithered: vec![], undithered_for: None, undithered_job: 0, preview: vec![], progress: None, section: 0, section_parts: None, preview_zoom: 1.0,
            logo: ctx.load_texture("logo", logo(), TextureOptions::NEAREST), title: ctx.load_texture("title", title(), TextureOptions::NEAREST), wall: drawing(&ctx, WALL, 255), papers: [drawing(&ctx, PAPER, 26), drawing(&ctx, STONE, 41), drawing(&ctx, PLANKS, 41)], split: 0.0, tab: TABS[0], icons: blank, icon_at: HashMap::new(), tasks, done, done_sender, choices: 0, applied: 0, texture_note: String::new(), examples: vec![], compared: vec![], compare_job: 0, last_job: 0, build_at: None, error: String::new(), status: "Choose a picture to begin.".into(), hover: String::new(),
            preset, past: vec![], future: vec![], now: None, fixed: None, building: String::new(), made_from: None, painting: false, paint_with: String::new(), stroke: None, brush: 1, fewer: 10, rare: None, find: String::new(), find_layer: None, section_find: String::new(), kept: None, earlier: vec![], asking: None, agreed: false, swap_from: String::new(), swap_to: String::new(), swap_preview: None, preset_name: String::new(), search: String::new(), ban: String::new(), parts_search: String::new(), sort: (Sort::Count, true), saving: "", saved: None, scope: Scope::Whole,
        };
        let icons = stored_icons();
        if icons.is_empty() {
            let (done, ctx) = (app.done_sender.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = done.send(Done::Textures(0, textures::from_mojang().map(|icons| (icons, String::new()))));
                ctx.request_repaint();
            });
        }
        app.set_icons(&ctx, icons);
        app.examples = EXAMPLES.iter().map(|(name, file)| {
            let framing = Settings::default().framing([0.5; 2]);
            let small = Picture::open(name, file.to_vec()).unwrap().draw(256, 256, &framing, false);
            ctx.load_texture("example", ColorImage::from_rgba_unmultiplied([256, 256], &small.data), TextureOptions::LINEAR)
        }).collect();
        app.fix_support();
        // Windows' own font, read from this computer. Without it the built-in one is used.
        if let Some(font) = std::env::var_os("SystemRoot").and_then(|w| std::fs::read(Path::new(&w).join("Fonts\\segoeui.ttf")).ok()) {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert("Segoe UI".into(), Arc::new(FontData::from_owned(font)));
            fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "Segoe UI".into());
            ctx.set_fonts(fonts);
        }
        app.apply_theme(&ctx);
        if let Some(path) = std::env::args_os().nth(1) { app.open_path(&ctx, Path::new(&path)); }
        app
    }

    fn apply_theme(&self, ctx: &Context) {
        ctx.all_styles_mut(|s| style(s, self.state.accent));
        ctx.set_theme(match self.state.theme.as_str() { "light" => ThemePreference::Light, "dark" => ThemePreference::Dark, _ => ThemePreference::System });
    }

    /// Real textures where there are any, drawings for the rest.
    fn set_icons(&mut self, ctx: &Context, real: Icons) {
        let mut all = textures::drawings();
        all.extend(real);
        let size = [ACROSS * CELL, all.len().div_ceil(ACROSS) * CELL];
        let mut sheet = ColorImage::filled(size, Color32::TRANSPARENT);
        self.icon_at.clear();
        for (i, (id, icon)) in all.into_iter().enumerate() {
            let (left, top) = (i % ACROSS * CELL, i / ACROSS * CELL);
            for (y, x) in (0..CELL * CELL).map(|p| (p / CELL, p % CELL)) {
                let inside = |v: usize| v.saturating_sub(1).min(textures::ICON - 1);
                let px = &icon[(inside(y) * textures::ICON + inside(x)) * 4..][..4];
                sheet[(left + x, top + y)] = Color32::from_rgba_unmultiplied(px[0], px[1], px[2], px[3]);
            }
            self.icon_at.insert(id, i);
        }
        self.icons = ctx.load_texture("icons", sheet, TextureOptions::NEAREST);
    }

    fn paint_icon(&self, ui: &Ui, rect: Rect, id: &str) {
        // Behind the icon: neither near-black nor white blocks get lost on it.
        ui.painter().rect_filled(rect, 0.0, color(ui.visuals(), 0xd3dad1, 0x56625b));
        let Some(i) = self.icon_at.get(id) else { return };
        let sheet = self.icons.size_vec2();
        let min = vec2((i % ACROSS * CELL + 1) as f32, (i / ACROSS * CELL + 1) as f32);
        ui.painter().image(self.icons.id(), rect, Rect::from_min_size((min / sheet).to_pos2(), Vec2::splat(textures::ICON as f32) / sheet), Color32::WHITE);
    }

    // ---- Files ----

    fn open_path(&mut self, ctx: &Context, path: &Path) {
        let name = file_name_of(path);
        match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
            Some("jar") => {
                self.status = READING.into();
                self.error.clear();
                self.choices += 1;
                let _ = self.tasks.send(Task::Textures(self.choices, path.into()));
            }
            Some("json") => self.open_project(ctx, path),
            _ => match std::fs::read(path) {
                Ok(bytes) => self.open_picture(ctx, &name, bytes),
                Err(e) => self.error = format!("\"{name}\" could not be read: {e}"),
            },
        }
    }

    /// Whether nothing would be lost that is in no project, or the user agreed to it. A project also replaces the progress; another picture only takes the ticks.
    fn may_lose(&mut self, project: Option<&State>) -> bool {
        if std::mem::take(&mut self.agreed) { return true; }
        let s = &self.state;
        let same = |o: &State| o.have == s.have && o.ticked == s.ticked && o.finished == s.finished && (s.finished.is_empty() || o.finished_build == s.finished_build);
        let kept = self.kept.as_ref();
        let free = match project { Some(p) => same(&State::default()) || same(p), None => s.ticked.is_empty() };
        ((s.swaps.is_empty() && s.paint.spots.is_empty()) || kept.is_some_and(|k| k.swaps == s.swaps && k.paint.spots == s.paint.spots)) && (free || kept.is_some_and(same))
    }
    /// Asks before something gets lost for good. In the window itself: Windows' own message box never shows here while a file is opened at the start.
    fn ask_to_lose(&mut self, ctx: &Context) {
        let (words, go) = match &self.asking {
            None => return,
            Some(Asking::Preset(name)) => (format!("Delete the preset \"{name}\"? Undo cannot bring it back."), "Delete"),
            Some(Asking::Untick) => ("Untick all blocks? Undo cannot bring the ticks back.".into(), "Untick all"),
            Some(Asking::Picture(..)) => (LOSE.into(), "Open it"),
            Some(Asking::Project(_)) => (LOSE_PROJECT.into(), "Open it"),
        };
        let (mut yes, mut no) = (false, false);
        let r = Modal::new(Id::new("lose")).show(ctx, |ui| {
            ui.set_max_width(400.0);
            ui.label(words);
            ui.add_space(6.0);
            ui.horizontal(|ui| { yes = ui.button(go).blocky().clicked(); no = ui.button("Cancel").blocky().clicked(); });
        });
        if !yes { if no || r.should_close() { self.asking = None; } return; }
        self.agreed = true;
        match self.asking.take().unwrap() {
            Asking::Picture(name, file) => self.open_picture(ctx, &name, file),
            Asking::Project(path) => self.open_project(ctx, &path),
            Asking::Preset(name) => { self.state.presets.remove(&name); self.preset.clear(); }
            Asking::Untick => self.state.ticked.clear(),
        }
        self.agreed = false;
    }

    fn open_picture(&mut self, ctx: &Context, name: &str, bytes: Vec<u8>) {
        let opened = crop_key(name, &bytes);
        match Picture::open(name, bytes) {
            Ok(p) => {
                if self.state.crop.0 != opened && !self.may_lose(None) { self.asking = Some(Asking::Picture(name.into(), p.file)); return; }
                self.picture = Some(Arc::new(p));
                self.undithered_for = None;
                self.picture_file = name.into();
                // The same picture keeps its crop, paint, swaps and ticks.
                if self.state.crop.0 == opened { self.center = self.state.crop.1; }
                else {
                    (self.center, self.state.settings.zoom) = ([0.5; 2], 1.0);
                    (self.state.swaps, self.state.paint, self.fixed) = (Swaps::new(), Paint::default(), None);
                    self.state.ticked.clear();
                    self.forget_steps();
                }
                self.tab = TABS[0];
                self.changed(ctx);
            }
            Err(e) => self.error = e,
        }
    }

    fn open_project(&mut self, ctx: &Context, path: &Path) {
        let mut next = self.state.clone();
        // Projects from before these existed have none, and must not take over the ones on screen.
        (next.swaps, next.paint) = (Swaps::new(), Paint::default());
        let opened = std::fs::read_to_string(path).ok().and_then(|text| next.open_project(&text));
        let Some(p) = opened else {
            self.error = format!("\"{}\" is not a project saved by this app.", file_name_of(path));
            return;
        };
        match Picture::open(&p.picture_name, p.picture) {
            Ok(picture) => {
                if !self.may_lose(Some(&next)) { self.asking = Some(Asking::Project(path.into())); return; }
                self.state = next;
                self.kept = Some(self.state.clone());
                self.picture = Some(Arc::new(picture));
                self.undithered_for = None;
                self.picture_file = p.picture_name;
                self.center = p.center;
                self.preset.clear();
                self.tab = TABS[0];
                self.fixed = None;
                self.forget_steps();
                self.blocks_changed(ctx); // this also moves the crop inside the picture
                self.state.paint.place = if self.state.paint.spots.is_empty() { String::new() } else { self.place() };
                self.fixed = p.pixels.map(|pixels| (self.framing_key(), Arc::new(pixels)));
            }
            Err(e) => self.error = e,
        }
    }

    /// Asks where to save. Returns None when the user cancels.
    fn ask_save(&self, name: &str) -> Option<PathBuf> {
        let kind = name.rsplit_once('.').map_or("", |(_, k)| k).to_owned();
        rfd::FileDialog::new().set_file_name(name).add_filter(&kind, &[&kind]).save_file()
    }
    /// The words on a save button.
    fn save_label(&self, text: &'static str) -> &'static str { if self.saved.is_some_and(|(b, t)| b == text && t.elapsed() < SAVED) { "✔ Saved" } else { text } }
    /// Returns whether it was saved.
    fn save_text(&mut self, name: &str, text: &str) -> bool {
        if let Some(path) = self.ask_save(name) {
            self.saving = if name.ends_with(".mapart.json") { "Save project" } else { "" };
            match write_file(&path, text.as_bytes()) { Ok(s) => { self.status = s; self.saved = Some((self.saving, Instant::now())); return true; } Err(e) => self.error = e }
        }
        false
    }

    fn paste(&mut self, ctx: &Context) {
        let Ok(mut clipboard) = arboard::Clipboard::new() else { return };
        if let Ok(files) = clipboard.get().file_list() {
            if let Some(path) = files.first() { self.open_path(ctx, path); }
        } else if let Ok(img) = clipboard.get_image() {
            let mut png = std::io::Cursor::new(vec![]);
            let done = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()).is_some_and(|i| i.write_to(&mut png, image::ImageFormat::Png).is_ok());
            if done { self.open_picture(ctx, "pasted.png", png.into_inner()); }
        } else {
            self.error = "There is no picture on the clipboard.".into();
        }
    }

    // ---- Changes ----

    /// Which part of the picture is on the map. Painted spots belong to one place.
    fn place(&self) -> String {
        let s = &self.state.settings;
        let crop = if s.fit == Fit::Crop { format!("{} {:.6} {:.6}", s.zoom, self.center[0], self.center[1]) } else { String::new() };
        format!("{} {} {:?} {crop}", s.columns, s.rows, s.fit)
    }
    /// Everything that goes into scaling the picture.
    fn framing_key(&self) -> String {
        let s = &self.state.settings;
        format!("{} {:?} {} {:?}", self.place(), s.bars, s.fill, s.fill_color)
    }
    fn spots(&self) -> &Spots {
        static NONE: Spots = Spots::new();
        if self.state.paint.place == self.place() { &self.state.paint.spots } else { &NONE }
    }

    // ---- Undo and redo ----

    fn step(&self) -> Step {
        let s = &self.state;
        Step { settings: blocks_only(&s.settings), choices: s.choices.clone(), banned: s.banned.clone(), swaps: s.swaps.clone(), paint: s.paint.clone(), center: self.center }
    }
    /// Notes the newest settings as a step, unless nothing changed.
    fn record(&mut self) {
        let next = self.step();
        if self.now.as_ref() == Some(&next) { return; }
        if let Some(now) = self.now.replace(next) {
            self.past.push(now);
            if self.past.len() > STEPS { self.past.remove(0); }
            self.future.clear();
        }
    }
    fn forget_steps(&mut self) {
        self.past.clear();
        self.future.clear();
        self.earlier.clear();
        self.now = None;
    }
    fn travel(&mut self, ctx: &Context, back: bool) {
        if self.picture.is_none() || self.now.is_none() { return; }
        self.record(); // the last change may not have settled yet
        let Some(next) = (if back { self.past.pop() } else { self.future.pop() }) else { return };
        let now = self.now.replace(next.clone()).unwrap();
        if back { self.future.push(now) } else { self.past.push(now) }
        let view = self.state.settings.clone();
        self.state.settings = Settings { map_grid: view.map_grid, chunk_grid: view.chunk_grid, wall: view.wall, split: view.split, first_map: view.first_map, ..next.settings };
        (self.state.choices, self.state.banned, self.state.swaps, self.state.paint, self.center) = (next.choices, next.banned, next.swaps, next.paint, next.center);
        self.preset.clear();
        self.blocks_changed(ctx);
    }

    fn fix_support(&mut self) {
        if let Ok(b) = resolve_support(self.state.settings.version(), &self.state.settings.support, &self.state.banned) { self.state.settings.support = b.id.clone(); }
    }
    fn blocks_changed(&mut self, ctx: &Context) {
        self.fix_support();
        self.changed(ctx);
    }

    /// Call after any change: redraws the original now and rebuilds the map once things settle.
    fn changed(&mut self, ctx: &Context) {
        let s = &self.state.settings;
        let Some(p) = &self.picture else { return };
        self.examples.clear();
        let (w, h) = (s.columns as f64, s.rows as f64);
        if s.fit == Fit::Crop { self.center = p.crop(w / h, &s.framing(self.center)).1; }
        let long = w.max(h);
        let size = [w, h].map(|v| ((512.0 * v / long).round() as usize).max(1));
        let shown = p.draw(size[0], size[1], &s.framing(self.center), true);
        self.original = Some(ctx.load_texture("original", ColorImage::from_rgba_unmultiplied(size, &shown.data), TextureOptions::LINEAR));
        self.error.clear();
        self.status = "Working…".into();
        self.last_job += 1; // anything still running is out of date
        self.build_at = Some(Instant::now() + Duration::from_millis(150));
        ctx.request_repaint_after(Duration::from_millis(160));
    }

    fn start_build(&mut self) {
        let s = self.state.settings.clone();
        let maps = s.columns * s.rows;
        if maps > MAX_MAPS {
            self.clear_result();
            self.status.clear();
            self.error = format!("{} × {} is {maps} maps. This app can make up to {MAX_MAPS} at once, so split the picture into parts.", s.columns, s.rows);
            return;
        }
        let Some(mut job) = self.job(s.columns as usize * MAP, s.rows as usize * MAP) else { return };
        self.record();
        self.building = self.place();
        job.spots = self.spots().clone();
        let _ = self.tasks.send(Task::Build(self.last_job, Box::new(job)));
    }

    /// The picture at the given size, with all current settings.
    fn job(&self, width: usize, height: usize) -> Option<Job> {
        let s = &self.state.settings;
        Some(Job {
            picture: self.picture.clone()?, framing: s.framing(self.center), width, height, version: s.version(), choices: self.state.choices.clone(),
            banned: self.state.banned.clone(), support: s.support.clone(), swaps: self.state.swaps.clone(), spots: Spots::new(),
            fixed: self.fixed.as_ref().filter(|(key, _)| *key == self.framing_key()).map(|(_, p)| p.clone()), sliders: s.sliders.map(|v| v as f64), options: s.options(),
        })
    }

    /// Makes the picture in every style, never bigger than one map, so it stays quick for any map size.
    fn start_compare(&mut self, ctx: &Context) {
        let (w, h) = (self.state.settings.columns as f64, self.state.settings.rows as f64);
        let [w, h] = [w, h].map(|v| ((MAP as f64 * v / w.max(h)).round() as usize).max(1));
        let Some(job) = self.job(w, h) else { return };
        self.compare_job = self.last_job;
        let (id, done, ctx) = (self.last_job, self.done_sender.clone(), ctx.clone());
        // Its own thread, so it never waits for a big build. When it fails, the build shows the reason.
        std::thread::spawn(move || {
            let _ = done.send(Done::Compared(id, compare(&job, &STYLES).unwrap_or_default()));
            ctx.request_repaint();
        });
    }

    /// The map without dithering, in full size. Dithering and its strength don't change it, so it stays while their settings move.
    fn start_undithered(&mut self, ctx: &Context) {
        let s = &self.state.settings;
        let wanted = Some((Settings { dither: Dither::None, strength: 0, ..s.clone() }, self.state.choices.clone(), self.state.banned.clone(), self.state.swaps.clone(), self.center));
        if wanted == self.undithered_for { return; }
        let Some(job) = self.job(s.columns as usize * MAP, s.rows as usize * MAP) else { return };
        self.undithered_for = wanted;
        self.undithered_job += 1;
        let (id, done, ctx) = (self.undithered_job, self.done_sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (colors, width) = compare(&job, &[(Dither::None, job.options.matching)]).ok().and_then(|mut m| m.pop()).map_or((vec![], 1), |m| (m.colors, m.width));
            let _ = done.send(Done::Undithered(id, colors, width));
            ctx.request_repaint();
        });
    }

    fn clear_result(&mut self) {
        self.made = None;
        self.preview.clear();
        self.scope = Scope::Whole;
    }

    fn finish(&mut self, ctx: &Context, done: Done) {
        match done {
            Done::Built(id, _) if id != self.last_job => {} // older settings finished late
            Done::Built(_, Err(e)) => { self.clear_result(); self.status.clear(); self.error = e; }
            Done::Built(id, Ok(made)) => {
                self.preview = map_tiles(ctx, &made.colors, made.width);
                (self.progress, self.find_layer, self.section_parts) = (None, None, None);
                self.status = match &made.build {
                    Some(b) => format!("Ready. {} wide, {} high, {} long, with the extra north row.", b.size[0], b.size[1], b.size[2]),
                    None => "Ready. These colors can only be saved as a map file.".into(),
                };
                let changed = self.keep_finished(&made);
                if changed > 0 { self.status = format!("{} {} changed, so the tick is gone there.", self.status, if changed == 1 { "1 finished section has".into() } else { format!("{changed} finished sections have") }); }
                if self.sections_hidden(&made) { self.status = format!("{} {HIDDEN}", self.status); }
                if made.build.is_some() && !self.state.paint.spots.is_empty() && self.spots().is_empty() { self.status = format!("{} {PAINT_HIDDEN}", self.status); }
                self.made_from = self.picture.clone().map(|p| (self.step(), p, self.building.clone()));
                self.swap_preview = None;
                if let Scope::Map(i) = self.scope && i >= made.parts.maps.len() { self.scope = Scope::Whole; }
                (self.made, self.made_job) = (Some(made), id);
            }
            Done::Saved(Ok(s)) => { self.status = s; self.saved = Some((self.saving, Instant::now())); }
            Done::Compared(id, all) => if id == self.last_job { self.compared = all.iter().map(|m| map_texture(ctx, &m.colors, m.width, [0, 0, m.width, m.height], &map_table())).collect(); }
            Done::Undithered(id, colors, width) => if id == self.undithered_job { self.undithered = map_tiles(ctx, &colors, width); }
            Done::Textures(choice, _) if choice < self.applied => if self.status == READING { self.status.clear(); } // a newer choice is showing already
            Done::Textures(0, Err(e)) => self.texture_note = e,
            Done::Textures(choice, Ok((icons, name))) => {
                self.applied = choice;
                self.texture_note.clear();
                if choice > 0 { self.status = format!("Using {} real textures from {name}.", icons.len()); }
                store_icons(&icons);
                self.set_icons(ctx, icons);
            }
            Done::Saved(Err(e)) | Done::Textures(_, Err(e)) => { self.status.clear(); self.error = e; }
        }
    }

    /// After painting or swapping, the finished sections that did not change stay finished, and Undo brings the others back. Returns how many lost their tick.
    fn keep_finished(&mut self, made: &Made) -> usize {
        let step = self.step();
        let Some(b) = &made.build else { return 0 };
        if made.print == self.state.finished_build { return 0; }
        let rest = |s: &Step| (Settings { support: String::new(), ..s.settings.clone() }, s.choices.clone(), s.banned.clone(), s.center);
        let before = self.state.finished.clone();
        let same = self.made.as_ref().zip(self.made_from.as_ref()).and_then(|(old, (was, picture, _))| {
            let same_picture = self.picture.as_ref().is_some_and(|p| Arc::ptr_eq(p, picture));
            let touched = was.paint != step.paint || was.swaps != step.swaps;
            let follows = !before.is_empty() && same_picture && old.print == self.state.finished_build && touched && rest(was) == rest(&step);
            old.build.as_ref().filter(|_| follows).map(|a| same_sections(a, b))
        });
        let back = self.earlier.iter().find(|(print, _)| *print == made.print).map(|(_, s)| s.clone());
        if same.is_none() && back.is_none() { return 0; }
        if !before.is_empty() {
            self.earlier.retain(|(print, _)| *print != self.state.finished_build);
            self.earlier.push((self.state.finished_build, before.clone()));
            if self.earlier.len() > STEPS { self.earlier.remove(0); }
        }
        let same = same.unwrap_or_default();
        self.state.finished = before.iter().copied().filter(|&s| same.get(s) == Some(&true)).chain(back.unwrap_or_default()).collect();
        self.state.finished_build = made.print;
        before.difference(&self.state.finished).count()
    }

    // ---- Swap a block, and paint ----

    fn swap_box(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let version = self.state.settings.version();
        let Some(made) = self.made.clone() else { return };
        let mut stop = None;
        if made.build.is_some() {
            ui.collapsing("Swap a block", |ui| {
                let here: Vec<&str> = made.parts.whole.iter().map(|p| p.id.as_str()).collect();
                if !here.contains(&self.swap_from.as_str()) { self.swap_from = here.first().map_or(String::new(), |s| (*s).into()); }
                let targets = closest(version, &self.swap_from, &self.state.banned);
                if !targets.iter().any(|b| b.id == self.swap_to) { self.swap_to = targets.first().map_or(String::new(), |b| b.id.clone()); }
                ui.horizontal_wrapped(|ui| {
                    ui.label("Replace");
                    let was = self.swap_from.clone();
                    ComboBox::from_id_salt("swap from").selected_text(name_of(&self.swap_from)).width(170.0).show_ui(ui, |ui| for id in &here { ui.selectable_value(&mut self.swap_from, (*id).to_owned(), name_of(id)); });
                    if was != self.swap_from { self.swap_to.clear(); }
                    ui.label("with");
                    ComboBox::from_id_salt("swap to").selected_text(name_of(&self.swap_to)).width(170.0).show_ui(ui, |ui| for b in &targets { ui.selectable_value(&mut self.swap_to, b.id.clone(), name_of(&b.id)); });
                    if ui.button("Swap").blocky().clicked() && !self.swap_to.is_empty() {
                        let (from, to) = (self.swap_from.clone(), self.swap_to.clone());
                        add_swap(&mut self.state.swaps, &from, &to);
                        for id in self.state.paint.spots.values_mut().filter(|id| **id == from) { *id = to.clone(); }
                        if self.state.settings.support == from && version.blocks.iter().any(|b| b.id == to && b.kind == 0) { self.state.settings.support = to; }
                        self.changed(&ctx);
                    }
                });
                self.show_swap(ui, &made);
            });
        }
        if let Some(build) = &made.build { self.rare_box(ui, &made, build); }
        ui.horizontal_wrapped(|ui| for (from, to) in &self.state.swaps {
            if ui.button(format!("{} → {} ×", name_of(from), name_of(to))).blocky().on_hover_text("Stop this swap").clicked() { stop = Some(from.clone()); }
        });
        if let Some(from) = stop { self.state.swaps.remove(&from); self.changed(&ctx); }
    }

    fn rare_box(&mut self, ui: &mut Ui, made: &Made, build: &Build) {
        ui.collapsing("Remove rare blocks", |ui| {
            let mut go = false;
            ui.horizontal_wrapped(|ui| {
                ui.label("Used fewer than");
                ui.add(DragValue::new(&mut self.fewer).range(2..=999));
                ui.label("times");
                if self.rare.as_ref().is_none_or(|(key, _)| *key != (self.made_job, self.fewer)) {
                    // Painted ones were chosen by hand, and the support block is needed anyway.
                    let spots = self.spots();
                    let keep: Vec<&str> = spots.values().map(String::as_str).collect::<BTreeSet<_>>().into_iter().chain([self.state.settings.support.as_str()]).collect();
                    self.rare = Some(((self.made_job, self.fewer), swap_rare(self.state.settings.version(), &self.state.swaps, &spot_counts(build, &made.tops), self.fewer, &keep, &self.state.banned)));
                }
                go = ui.add_enabled(self.rare.as_ref().unwrap().1.1 > 0 && self.up_to_date().is_some(), Button::new("Replace")).blocky().clicked();
            });
            let (swaps, kinds, spots) = &self.rare.as_ref().unwrap().1;
            let s = |n: usize| if n == 1 { "" } else { "s" };
            ui.weak(if *kinds > 0 { format!("{kinds} kind{} of blocks, {} spot{} in all. Each gets the closest color that this map uses more often. Blocks you painted stay.", s(*kinds), thousands(*spots as u64), s(*spots as usize)) }
                else { format!("Nothing to replace: no block is used fewer than {} times. Blocks you painted stay.", self.fewer) });
            if go { self.state.swaps = swaps.clone(); self.changed(&ui.ctx().clone()); }
        });
    }

    /// Lights up every spot of one block on the map and darkens the rest.
    fn light_up(&mut self, ctx: &Context, made: &Made) {
        let Some(build) = made.build.as_ref().filter(|b| b.palette.iter().any(|b| b.id == self.find)) else { self.find.clear(); self.find_layer = None; return };
        if self.find_layer.as_ref().is_some_and(|(id, ..)| *id == self.find) { return; }
        let layer: Vec<u8> = made.colors.iter().zip(&made.tops[made.width..]).map(|(&c, top)| if c == 0 { 0 } else if build.palette[top.block as usize].id == self.find { 2 } else { 1 }).collect();
        // Yellow, so dark blocks show too.
        let table = [Color32::TRANSPARENT, Color32::from_black_alpha(0xb0), Color32::from_rgb(0xff, 0xe9, 0x4a)];
        self.find_layer = Some((self.find.clone(), color_tiles(ctx, &layer, made.width, &table), layer.contains(&2)));
    }

    /// Draws the map as it will look, before anything is swapped.
    fn show_swap(&mut self, ui: &mut Ui, made: &Made) {
        let Some(build) = &made.build else { return };
        let version = self.state.settings.version();
        let Some(to) = version.blocks.iter().find(|b| b.id == self.swap_to) else { return };
        let key = (self.swap_from.clone(), self.swap_to.clone());
        if self.swap_preview.as_ref().is_none_or(|(k, ..)| *k != key) {
            let mut count = 0;
            let colors: Vec<u8> = made.colors.iter().zip(&made.tops[made.width..]).map(|(&c, top)| if c != 0 && build.palette[top.block as usize].id == key.0 { count += 1; to.color * 4 + (c & 3) } else { c }).collect();
            self.swap_preview = Some((key, map_tiles(ui.ctx(), &colors, made.width), count));
        }
        let Some((_, tiles, count)) = &self.swap_preview else { return };
        let holds = if self.swap_from == self.state.settings.support && to.kind != 0 { format!(" {} cannot hold other blocks up, so {} stays where it does that.", name_of(&to.id), name_of(&self.swap_from)) } else { String::new() };
        let what = if *count > 0 { format!("{} spots change, and the map will look like this:", thousands(*count as u64)) } else { "The map will look the same:".into() };
        ui.weak(format!("The closest colors are at the top of the list. {what}{holds}"));
        let shape = made.height as f32 / made.width as f32;
        let width = whole_map_width(ui.available_width(), ui.ctx().content_rect().height() * 0.38, shape);
        let (rect, _) = ui.allocate_exact_size(vec2(width, width * shape), Sense::hover());
        empty_background(ui, rect);
        paint_map(ui, tiles, rect.min, width / made.width as f32, Color32::WHITE);
    }

    fn paint_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let version = self.state.settings.version();
        let here: Vec<String> = self.made.as_ref().map_or(vec![], |m| m.parts.whole.iter().map(|p| p.id.clone()).collect());
        if self.paint_with.is_empty() { self.paint_with = here.first().cloned().unwrap_or_else(|| "white_wool".into()); }
        ui.horizontal_wrapped(|ui| {
            ui.label("Paint with");
            let name = |id: &str| if id == ERASER { "Eraser".to_owned() } else { name_of(id) };
            ComboBox::from_id_salt("paint with").selected_text(name(&self.paint_with)).width(170.0).show_ui(ui, |ui| {
                ui.weak("Take paint away");
                ui.selectable_value(&mut self.paint_with, ERASER.into(), "Eraser");
                ui.weak("In this map");
                for id in &here { ui.selectable_value(&mut self.paint_with, id.clone(), name_of(id)); }
                ui.weak("All blocks");
                let mut rest: Vec<&str> = version.blocks.iter().map(|b| b.id.as_str()).filter(|id| !here.iter().any(|h| h == id) && !self.state.banned.iter().any(|b| b == id)).collect();
                rest.sort_unstable();
                for id in rest { ui.selectable_value(&mut self.paint_with, id.into(), name_of(id)); }
            });
            ui.label("Brush");
            ComboBox::from_id_salt("brush").selected_text(format!("{0} × {0}", self.brush)).width(60.0).show_ui(ui, |ui| for n in [1, 3, 5] { ui.selectable_value(&mut self.brush, n, format!("{n} × {n}")); });
            if ui.add_enabled(!self.spots().is_empty(), Button::new("Remove all paint")).blocky().clicked() {
                self.state.paint = Paint::default();
                self.changed(&ctx);
            }
        });
        ui.weak("Click or drag on the map. Hold Alt and click to take the block under the pointer.");
    }

    /// Paints where the pointer is. The preview shows it at once; the build follows when the button is let go.
    fn paint_on(&mut self, ui: &Ui, r: &Response, rect: Rect, scale: f32, made: &Made) {
        let Some(build) = &made.build else { return };
        // The map on screen must be the one that is being made.
        let current = self.made_from.as_ref().is_some_and(|(_, p, place)| *place == self.place() && self.picture.as_ref().is_some_and(|q| Arc::ptr_eq(p, q)));
        // A quick click can begin and end between two frames, so it has to count too.
        let held = r.is_pointer_button_down_on();
        let pixel = |p: Pos2| { let v = (p - rect.min) / scale; rect.contains(p).then(|| [(v.x as usize).min(made.width - 1), (v.y as usize).min(made.height - 1)]) };
        let spot = r.interact_pointer_pos().and_then(pixel);
        let fresh = r.clicked() || (held && ui.input(|i| i.pointer.primary_pressed()));
        if fresh && self.stroke.is_none() && current && let Some([x, z]) = spot {
            if ui.input(|i| i.modifiers.alt) {
                let top = made.tops[(z + 1) * made.width + x];
                if top.y >= 0 { self.paint_with = build.palette[top.block as usize].id.clone(); }
            } else { self.stroke = Some((Spots::new(), [x, z])); }
        }
        if let (Some((spots, last)), Some(to)) = (&mut self.stroke, spot) {
            let steps = last[0].abs_diff(to[0]).max(last[1].abs_diff(to[1])).max(1);
            for i in 0..=steps {
                let [x, z] = [0, 1].map(|k| (last[k] as f64 + (to[k] as f64 - last[k] as f64) * i as f64 / steps as f64).round() as usize);
                let reach = self.brush / 2;
                for (z, x) in (z.saturating_sub(reach)..=(z + reach).min(made.height - 1)).flat_map(|z| (x.saturating_sub(reach)..=(x + reach).min(made.width - 1)).map(move |x| (z, x))) {
                    if made.colors[z * made.width + x] != 0 { spots.entry(z * made.width + x).or_insert_with(|| self.paint_with.clone()); } // nothing is built where it is empty
                }
            }
            *last = to;
        }
        if let Some((spots, _)) = &self.stroke {
            let version = self.state.settings.version();
            for (&i, id) in spots {
                let Some(b) = version.blocks.iter().find(|b| b.id == *id) else { continue };
                let [red, green, blue] = rgb_of(b.color * 4 + (made.colors[i] & 3));
                ui.painter().rect_filled(Rect::from_min_size(rect.min + vec2((i % made.width) as f32, (i / made.width) as f32) * scale, Vec2::splat(scale)), 0.0, Color32::from_rgb(red, green, blue));
            }
        }
        if !held && let Some((done, _)) = self.stroke.take() && !done.is_empty() {
            let mut all = self.spots().clone();
            for (i, id) in done { if id == ERASER { all.remove(&i); } else { all.insert(i, id); } }
            self.state.paint = Paint { place: self.place(), spots: all };
            self.changed(&ui.ctx().clone());
        }
    }

    // ---- Block selection ----

    fn blocks_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.heading("Block selection");
        ui.horizontal_wrapped(|ui| {
            ui.label("Preset");
            let mut picked = None;
            let shown = if self.preset.is_empty() { "Custom" } else { self.preset.trim_start_matches("own:") };
            ComboBox::from_id_salt("preset").selected_text(shown).show_ui(ui, |ui| {
                for name in PRESETS { if ui.selectable_label(self.preset == name, name).clicked() { picked = Some(name.to_owned()); } }
                if !self.state.presets.is_empty() { ui.separator(); ui.weak("Saved by you"); }
                for name in self.state.presets.keys() {
                    let key = format!("own:{name}");
                    if ui.selectable_label(self.preset == key, name).clicked() { picked = Some(key); }
                }
            });
            if let Some(name) = picked { self.use_preset(&ctx, name); }
            let own = self.preset.strip_prefix("own:").map(str::to_owned);
            if ui.add_enabled(own.is_some(), Button::new("Delete")).blocky().clicked() { self.asking = own.map(Asking::Preset); }
            if ui.button("Export").blocky().clicked() {
                let name = if self.preset.is_empty() { "blocks" } else { self.preset.trim_start_matches("own:") }.to_owned();
                let text = self.current_preset().to_file(&name);
                let clean: String = name.chars().filter(|c| c.is_alphanumeric() || " _-".contains(*c)).collect();
                self.save_text(&format!("{clean}.json"), &text);
            }
            if ui.button("Import").blocky().clicked() && let Some(path) = rfd::FileDialog::new().add_filter("Preset", &["json"]).pick_file() {
                let file = file_name_of(&path);
                match std::fs::read_to_string(&path).ok().and_then(|t| Preset::from_file(&t, &file)) {
                    Some((name, p)) => { self.state.presets.insert(name.clone(), p); self.use_preset(&ctx, format!("own:{name}")); }
                    None => self.error = format!("\"{file}\" is not a preset saved by this app."),
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(text_field(&mut self.preset_name).hint_text("Name for a new preset").char_limit(40).desired_width(210.0));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let name = self.preset_name.trim().to_owned();
            if (ui.add_enabled(!name.is_empty(), Button::new("Save preset")).blocky().clicked() || enter) && !name.is_empty() {
                self.state.presets.insert(name.clone(), self.current_preset());
                self.preset = format!("own:{name}");
                self.preset_name.clear();
            }
        });
        ui.collapsing("Block textures", |ui| {
            ui.weak(format!("The app gets the real textures straight from Mojang when it first starts ({:.1} MB, once). Like any download, Mojang sees your internet address, but nothing about your picture.", textures::download_mb()));
            if ui.button("Show drawings until I restart").blocky().clicked() {
                self.choices += 1;
                self.applied = self.choices;
                self.texture_note.clear();
                store_icons(&Icons::new());
                self.set_icons(&ctx, Icons::new());
            }
            ui.weak("Without internet: choose the game file (.jar) from your own Minecraft. It is only read on this computer. Pick your launcher, open the folder of your newest version, and choose the .jar.");
            ui.horizontal_wrapped(|ui| {
                for (name, folder) in [("Minecraft Launcher", r".minecraft\versions"), ("Modrinth", r"ModrinthApp\meta\versions"), ("Prism", r"PrismLauncher\libraries\com\mojang\minecraft"), ("Somewhere else", "")] {
                    let start = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(folder)).filter(|p| p.is_dir());
                    if ui.add_enabled(folder.is_empty() || start.is_some(), Button::new(name)).blocky().on_disabled_hover_text("Not found on this computer").clicked() {
                        let mut dialog = rfd::FileDialog::new().add_filter("Minecraft game file", &["jar"]);
                        if let Some(start) = start.filter(|_| !folder.is_empty()) { dialog = dialog.set_directory(start); }
                        if let Some(path) = dialog.pick_file() { self.open_path(&ctx, &path); }
                    }
                }
            });
        });
        ui.add(text_field(&mut self.search).hint_text("Search blocks").desired_width(f32::INFINITY));
        if !self.texture_note.is_empty() { ui.weak(&self.texture_note); }
        self.palette(ui);

        ui.add_space(6.0);
        ui.label("Never use these blocks");
        let wanted = self.ban.trim().to_lowercase();
        ui.add(text_field(&mut self.ban).hint_text("Type a block name").desired_width(f32::INFINITY));
        if !wanted.is_empty() {
            let found: Vec<String> = self.state.settings.version().blocks.iter().filter(|b| name_of(&b.id).to_lowercase().contains(&wanted) && !self.state.banned.contains(&b.id)).map(|b| b.id.clone()).take(8).collect();
            if found.is_empty() { ui.weak("No block with that name in this version."); }
            ui.horizontal_wrapped(|ui| for id in found {
                if ui.button(format!("+ {}", name_of(&id))).blocky().clicked() {
                    self.state.banned.push(id);
                    self.ban.clear();
                    self.preset.clear();
                    self.blocks_changed(&ctx);
                }
            });
        }
        let mut allow = None;
        ui.horizontal_wrapped(|ui| for (i, id) in self.state.banned.iter().enumerate() {
            if ui.button(format!("{} ×", name_of(id))).blocky().on_hover_text("Allow this block again").clicked() { allow = Some(i); }
        });
        if let Some(i) = allow { self.state.banned.remove(i); self.blocks_changed(&ctx); }
    }

    fn current_preset(&self) -> Preset {
        Preset { choices: self.state.choices.clone(), banned: self.state.banned.clone(), support: self.state.settings.support.clone() }
    }
    fn use_preset(&mut self, ctx: &Context, name: String) {
        if let Some(p) = name.strip_prefix("own:").and_then(|n| self.state.presets.get(n)).cloned() {
            (self.state.choices, self.state.banned, self.state.settings.support) = (p.choices, p.banned, p.support);
        } else {
            let (choices, support) = preset(self.state.settings.version(), &name);
            (self.state.choices, self.state.settings.support) = (choices, support.into());
        }
        self.preset = name;
        self.blocks_changed(ctx);
    }

    fn palette(&mut self, ui: &mut Ui) {
        let version = self.state.settings.version();
        let chosen = resolve_choices(version, &self.state.choices, &self.state.banned);
        let words = self.search.trim().to_lowercase();
        let mut picked = None;
        for c in 1..COLORS {
            let blocks: Vec<&Block> = version.blocks.iter().filter(|b| b.color as usize == c && name_of(&b.id).to_lowercase().contains(&words)).collect();
            if blocks.is_empty() && !(c == WATER && words.is_empty()) { continue; }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 7.0);
                let (rect, _) = ui.allocate_exact_size(vec2(22.0, 26.0), Sense::hover());
                for s in 0..3u8 {
                    let [r, g, b] = rgb_of(c as u8 * 4 + s);
                    let part = Rect::from_min_size(rect.min + vec2(0.0, s as f32 * 26.0 / 3.0), vec2(22.0, 26.0 / 3.0));
                    ui.painter().rect_filled(part, 0.0, Color32::from_rgb(r, g, b));
                }
                if c == WATER { ui.weak("Water is left out: it flows away."); return; }
                // Its own area, so long rows wrap beside the shades and not under them.
                ui.horizontal_wrapped(|ui| {
                    if self.choice(ui, None, chosen[c].is_none(), false) { picked = Some((c, None)); }
                    for b in blocks {
                        let banned = self.state.banned.contains(&b.id);
                        if self.choice(ui, Some(&b.id), chosen[c] == Some(b), banned) { picked = Some((c, Some(b.id.clone()))); }
                    }
                });
            });
        }
        if let Some((c, id)) = picked {
            self.state.choices.insert(c as u8, id);
            self.preset.clear();
            self.changed(&ui.ctx().clone());
        }
    }

    /// One block to pick, or the off switch. Returns true when it was picked.
    fn choice(&self, ui: &mut Ui, id: Option<&str>, on: bool, banned: bool) -> bool {
        let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), if banned { Sense::hover() } else { Sense::click() });
        if ui.is_rect_visible(rect) {
            match id {
                Some(id) => self.paint_icon(ui, rect, id),
                None => { ui.painter().rect(rect, 3.0, ui.visuals().extreme_bg_color, line(ui.visuals()), StrokeKind::Inside); }
            }
            if id.is_none() || banned { ui.painter().line_segment([rect.left_bottom() + vec2(3.0, -3.0), rect.right_top() + vec2(-3.0, 3.0)], Stroke::new(2.5_f32, off(ui.visuals()))); }
            let ring = if on { Stroke::new(2.5_f32, accent(ui.visuals())) } else if r.hovered() || r.has_focus() { Stroke::new(1.5_f32, ui.visuals().strong_text_color()) } else { Stroke::NONE };
            ui.painter().rect_stroke(rect.expand(1.0), 3.0, ring, StrokeKind::Outside);
        }
        let name = id.map_or("Off: do not use this color".into(), name_of);
        if r.hovered() || r.has_focus() {
            let needed = self.made.as_ref().filter(|m| m.build.is_some()).zip(id).map(|(m, id)| match m.parts.whole.iter().find(|p| p.id == id) {
                Some(p) if p.count > p.stack => format!("{} needed ({})", p.count, amount(p)),
                Some(p) => format!("{} needed", p.count),
                None => "Not used in this map".into(),
            });
            item_tip(&r, &if banned { format!("{name} (never used)") } else { name }, needed.as_deref());
        }
        r.clicked()
    }

    // ---- Settings ----

    fn settings_panel(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let (before, look) = (self.state.settings.clone(), self.state.accent);
        ui.heading("Settings");
        let s = &mut self.state.settings;
        row(ui, "Version", |ui| {
            ComboBox::from_id_salt("version").selected_text(version_name(&s.version)).width(130.0).show_ui(ui, |ui| for v in versions() {
                ui.selectable_value(&mut s.version, v.id.clone(), version_name(&v.id));
            });
        });
        row(ui, "Map size", |ui| {
            ui.add(DragValue::new(&mut s.rows).range(1..=100)).on_hover_text("Maps high. Drag, or click to type.");
            ui.label("×");
            ui.add(DragValue::new(&mut s.columns).range(1..=100)).on_hover_text("Maps wide. Drag, or click to type.");
        });
        combo(ui, "Staircasing", &mut s.stair, &STAIRS);
        if let Some(build) = self.made.as_ref().and_then(|m| m.build.as_ref()) {
            let (text, tall) = height_note(build.size[1], s.stair);
            ui.label(if tall { RichText::new(text).color(ui.visuals().error_fg_color).strong() } else { RichText::new(text).weak() });
        }
        if s.stair == Stair::Full { ui.weak("Not buildable with blocks. Works only as a map file on a server or world you control."); }
        combo(ui, "Dithering", &mut s.dither, &DITHERS);
        if s.dither != Dither::None { row(ui, "Dither strength", |ui| { ui.add(Slider::new(&mut s.strength, 0..=100)); }); }
        row(ui, "Show on a wall", |ui| { toggle(ui, &mut s.wall); });
        CollapsingHeader::new("More settings").show_unindented(ui, |ui| {
            group(ui, "Map");
            combo(ui, "Fit", &mut s.fit, &FITS);
            match s.fit {
                Fit::Crop => row(ui, "Zoom", |ui| { ui.add(Slider::new(&mut s.zoom, 1.0..=8.0).step_by(0.05).fixed_decimals(2)); }),
                Fit::Pad => row(ui, "Bar color", |ui| { ui.color_edit_button_srgb(&mut s.bars); }),
                Fit::Stretch => {}
            }
            row(ui, "Map grid", |ui| { toggle(ui, &mut s.map_grid); });
            row(ui, "Chunk grid", |ui| { toggle(ui, &mut s.chunk_grid); });
            group(ui, "Building");
            if matches!(s.stair, Stair::Classic | Stair::Valley) { row(ui, "Max height", |ui| { ui.add(DragValue::new(&mut s.max_height).range(2..=384)); }); }
            combo(ui, "Add blocks under", &mut s.under_all, &UNDERS);
            row(ui, "Block to add", |ui| {
                ComboBox::from_id_salt("support").selected_text(name_of(&s.support)).width(130.0).show_ui(ui, |ui| {
                    for b in s.version().blocks.iter().filter(|b| b.kind == 0 && !self.state.banned.contains(&b.id)) { ui.selectable_value(&mut s.support, b.id.clone(), name_of(&b.id)); }
                });
            });
            group(ui, "Colors");
            combo(ui, "Color matching", &mut s.matching, &MATCHES);
            for (i, name) in ["Brightness", "Contrast", "Saturation"].into_iter().enumerate() { row(ui, name, |ui| { ui.add(Slider::new(&mut s.sliders[i], -100..=100)); }); }
            if ui.button("Reset").blocky().clicked() { s.sliders = [0; 3]; }
            combo(ui, "See-through parts", &mut s.fill, &[(false, "", "Leave empty"), (true, "", "Fill with a color")]);
            if s.fill { row(ui, "Fill color", |ui| { ui.color_edit_button_srgb(&mut s.fill_color); }); }
            group(ui, "Saving");
            row(ui, "One file per map (ZIP)", |ui| { toggle(ui, &mut s.split); });
            row(ui, "First map number", |ui| { ui.add(DragValue::new(&mut s.first_map).range(0..=2_000_000_000)); });
            group(ui, "Look");
            combo(ui, "Color", &mut self.state.accent, &ACCENTS);
            combo(ui, "Background", &mut self.state.background, &BACKGROUNDS);
        });
        let maps = s.columns * s.rows;
        if maps > BIG_BUILD { ui.weak(format!("{maps} maps is a very large build: at least {} blocks. It can also take a while to preview.", thousands(maps as u64 * 16384))); }

        if self.state.accent != look { self.apply_theme(&ctx); }
        // Some settings only change the view or the next save.
        if self.state.settings.version != before.version { self.blocks_changed(&ctx); }
        else if blocks_only(&self.state.settings) != blocks_only(&before) { self.changed(&ctx); }

    }

    fn settings_and_saves(&mut self, ui: &mut Ui) {
        Panel::bottom("saves").frame(Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO })).show_inside(ui, |ui| self.save_buttons(ui));
        side(ui, "settings", |ui| self.settings_panel(ui));
    }
    fn materials_and_guide(&mut self, ui: &mut Ui, card: Frame) {
        wide_card(ui, card, |ui| self.materials(ui));
        if self.made.as_ref().is_some_and(|m| m.build.is_some()) {
            wide_card(ui, card, |ui| self.sections(ui));
            wide_card(ui, card, |ui| self.guide(ui));
        }
    }

    /// The map, unless the settings have changed since it was made.
    fn up_to_date(&self) -> Option<Arc<Made>> { self.made.clone().filter(|_| self.made_job == self.last_job) }

    fn save_buttons(&mut self, ui: &mut Ui) {
        let made = self.up_to_date();
        let blocks = made.as_ref().is_some_and(|m| m.build.is_some());
        let button = |ui: &mut Ui, on: bool, text: &'static str| ui.add_enabled_ui(on, |ui| ui.add_sized([ui.available_width(), 32.0], Button::new(self.save_label(text)))).inner.blocky().clicked();
        let mut wanted = None;
        let main = Button::new(RichText::new(self.save_label("Save .litematic")).color(on_accent(ui.visuals()))).fill(accent(ui.visuals()));
        if ui.add_enabled_ui(blocks, |ui| ui.add_sized([ui.available_width(), 34.0], main)).inner.blocky().clicked() { wanted = Some(Format::Litematic); }
        if button(ui, blocks, "Save .nbt") { wanted = Some(Format::Nbt); }
        if button(ui, made.is_some(), "Save map file (.dat)") { wanted = Some(Format::Dat); }
        let png = button(ui, made.is_some(), "Save preview (.png)");
        let (Some(made), Some(picture)) = (made, self.picture.clone()) else { return };
        if png && let Some(path) = self.ask_save(&format!("{}_map.png", picture.name)) {
            match write_file(&path, &preview_png(&made)) { Ok(s) => { self.status = s; self.saved = Some(("Save preview (.png)", Instant::now())); } Err(e) => self.error = e }
        }
        if let Some(format) = wanted {
            let (split, first_map) = (self.state.settings.split, self.state.settings.first_map);
            if let Some(path) = self.ask_save(&file_name(&picture.name, &made, format, split, first_map)) {
                self.error.clear();
                self.saving = match format { Format::Litematic => "Save .litematic", Format::Nbt => "Save .nbt", Format::Dat => "Save map file (.dat)" };
                self.status = "Saving…".into();
                let _ = self.tasks.send(Task::Save { made, name: picture.name.clone(), format, split, first_map, path });
            }
        }
    }

    // ---- Pictures ----

    fn pictures(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if pick_area(ui, if self.picture.is_none() { 150.0 } else { 66.0 }).clicked() && let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif"]).pick_file() { self.open_path(&ctx, &path); }
        self.example_buttons(ui);
        if self.picture.is_none() { return; } // the start is all there is to see

        ui.horizontal(|ui| {
            ui.strong("In-game map");
            if ui.button("−").blocky().on_hover_text("Make preview smaller").clicked() { self.preview_zoom = (self.preview_zoom / 1.5).max(1.0); }
            if ui.button("+").blocky().on_hover_text("Make preview bigger").clicked() { self.preview_zoom = (self.preview_zoom * 1.5).min(16.0); }
            tick_box(ui, &mut self.painting, "Paint");
            if self.hover.is_empty() { ui.weak("Drag the white line to compare"); } else { ui.label(&self.hover); }
        });
        ui.horizontal_wrapped(|ui| {
            ui.weak("Before");
            let was = self.before_undithered;
            ComboBox::from_id_salt("before").selected_text(BEFORES[was as usize]).width(110.0).show_ui(ui, |ui| for v in [false, true] { ui.selectable_value(&mut self.before_undithered, v, BEFORES[v as usize]); });
            if was != self.before_undithered && self.split == 0.0 { self.split = 0.5; }
            ui.weak("Light");
            ComboBox::from_id_salt("light").selected_text(&LIGHTS[self.light]["name"]).width(130.0).show_ui(ui, |ui| for (i, l) in LIGHTS.iter().enumerate() { ui.selectable_value(&mut self.light, i, &l["name"]); });
        });
        if self.light > 0 { ui.weak(&LIGHTS[self.light]["note"]); }
        if self.painting { self.paint_bar(ui); }
        self.map_view(ui);
        ui.collapsing("Original picture", |ui| {
            if self.state.settings.fit == Fit::Crop { ui.weak("Drag to move, scroll to zoom."); }
            self.original_view(ui);
        });
        ui.collapsing("Compare settings", |ui| self.styles(ui));
    }

    fn example_buttons(&mut self, ui: &mut Ui) {
        if self.examples.is_empty() { return; }
        ui.label("Or try an example picture:");
        let mut picked = None;
        ui.columns(3, |columns| for (i, ui) in columns.iter_mut().enumerate() {
            let button = |ui: &mut Ui| { let side = ui.available_width(); picture_button(ui, &self.examples[i], vec2(side, side), "", false) };
            if parchment().inner_margin(5).show(ui, button).inner.on_hover_text(EXAMPLES[i].0.trim_end_matches(".jpg")).clicked() { picked = Some(EXAMPLES[i]); }
        });
        if let Some((name, file)) = picked { self.open_picture(&ui.ctx().clone(), name, file.to_vec()); }
    }

    fn styles(&mut self, ui: &mut Ui) {
        if self.compare_job != self.last_job && self.build_at.is_none() { self.start_compare(&ui.ctx().clone()); }
        ui.weak(if self.state.settings.columns * self.state.settings.rows == 1 { "Click the one you like best." } else { "Click the one you like best. These are small versions of the whole picture; the real map has more detail." });
        let across = ((ui.available_width() / 165.0) as usize).clamp(2, STYLES.len());
        let mut picked = None;
        for (row, textures) in self.compared.chunks(across).enumerate() {
            ui.columns(across, |columns| for (i, (texture, ui)) in textures.iter().zip(columns).enumerate() {
                let (dither, matching) = STYLES[row * across + i];
                let name = format!("{}, {}", DITHERS.iter().find(|d| d.0 == dither).unwrap().2, MATCHES.iter().find(|m| m.0 == matching).unwrap().2);
                let size = vec2(1.0, texture.aspect_ratio().recip()) * ui.available_width();
                let s = &self.state.settings;
                if picture_button(ui, texture, size, &name, (s.dither, s.matching) == (dither, matching)).clicked() { picked = Some((dither, matching)); }
            });
        }
        if let Some(style) = picked {
            (self.state.settings.dither, self.state.settings.matching) = style;
            self.changed(&ui.ctx().clone());
        }
    }

    fn map_view(&mut self, ui: &mut Ui) {
        self.hover.clear();
        if self.before_undithered && self.build_at.is_none() && self.made.is_some() { self.start_undithered(&ui.ctx().clone()); }
        let shape = self.made.as_ref().map_or(1.0, |m| m.height as f32 / m.width as f32);
        const EDGE: f32 = 10.0;
        let room = ui.available_width() - 14.0 - 2.0 * EDGE;
        let window = ui.ctx().content_rect().height();
        let tall = (window - 300.0).max(window * 0.6);
        let on_wall = self.state.settings.wall;
        let [light, wall_light] = [&LIGHTS[self.light]["map"], &LIGHTS[self.light]["wall"]].map(|c| Color32::from_hex(c).unwrap());
        let around = if on_wall { vec2(room * 0.14, tall * 0.11) } else { Vec2::ZERO };
        let width = whole_map_width(room - 2.0 * around.x, tall - 2.0 * around.y, shape);
        let size = vec2(width, width * shape) * self.preview_zoom;
        let mut outer = size + 2.0 * around;
        if on_wall { outer.x = outer.x.max(room); }
        let tall_enough = width * shape + 2.0 * around.y + 14.0; // the whole map, also when the window ends sooner: the page scrolls
        ui.horizontal_top(|ui| { ui.add_space(((room - outer.x) / 2.0).max(0.0)); parchment().inner_margin(EDGE).show(ui, |ui| ScrollArea::both().id_salt("map").max_height(tall_enough).min_scrolled_height(tall_enough).scroll_source(containers::scroll_area::ScrollSource { drag: !self.painting, ..containers::scroll_area::ScrollSource::ALL }).show(ui, |ui| {
            let (all, r) = ui.allocate_exact_size(outer, if self.painting { Sense::click_and_drag() } else { Sense::hover() });
            let rect = Rect::from_center_size(all.center(), size);
            if on_wall {
                // One map covers one block, as in the game. Very small ones are drawn bigger, or there would be thousands.
                let mut block = size.x * MAP as f32 / self.made.as_ref().map_or(MAP, |m| m.width) as f32;
                while block < 24.0 { block *= 2.0; }
                tiles(ui, &self.wall, all, rect.min, block, wall_light);
                ui.painter().add(Shadow { offset: [0, 6], blur: 16, spread: 6, color: Color32::from_black_alpha(130) }.as_shape(rect, 0));
                ui.painter().rect_filled(rect.expand(5.0), 0.0, Color32::from_rgb(0x5d, 0x40, 0x23));
                ui.painter().rect_filled(rect.expand(3.0), 0.0, Color32::from_rgb(0x8a, 0x62, 0x38));
            }
            empty_background(ui, rect);
            let Some(made) = self.made.clone() else { return };
            let scale = size.x / made.width as f32;
            paint_map(ui, &self.preview, rect.min, scale, light);
            self.light_up(ui.ctx(), &made);
            if let Some((_, layer, _)) = &self.find_layer { paint_map(ui, layer, rect.min, scale, light); }
            let lines = |every: usize, stroke: Stroke| {
                for x in (0..=made.width).step_by(every) { ui.painter().vline(rect.min.x + x as f32 * scale, rect.y_range(), stroke); }
                for y in (0..=made.height).step_by(every) { ui.painter().hline(rect.x_range(), rect.min.y + y as f32 * scale, stroke); }
            };
            if self.state.settings.chunk_grid { lines(16, Stroke::new(1.0_f32, Color32::from_black_alpha(150))); }
            if self.state.settings.map_grid { lines(MAP, Stroke::new(2.0_f32, Color32::from_rgb(0xff, 0x3b, 0x30))); }
            if let Some(p) = r.hover_pos().filter(|p| rect.contains(*p)) {
                let at = (p - rect.min) / scale;
                let (x, z) = ((at.x.max(0.0) as usize).min(made.width - 1), (at.y.max(0.0) as usize).min(made.height - 1));
                let what = match &made.build {
                    Some(b) => { let top = made.tops[(z + 1) * made.width + x]; if top.y < 0 { "empty".into() } else { format!("{}, height {}", name_of(&b.palette[top.block as usize].id), top.y) } }
                    None => format!("color {}", made.colors[z * made.width + x]),
                };
                self.hover = format!("Column {}, row {}: {what}", x + 1, z + 1);
            }
            if self.painting { self.paint_on(ui, &r, rect, scale, &made); }
            before_after(ui, rect, &mut self.split, |ui| {
                if self.before_undithered { paint_map(ui, &self.undithered, rect.min, scale, light); }
                else if let Some(original) = &self.original { ui.painter().image(original.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), light); }
            });
        })); });
    }

    fn original_view(&mut self, ui: &mut Ui) {
        let Some(texture) = &self.original else { return };
        let full = texture.size_vec2();
        let size = full * (ui.available_width() / full.x).min(ui.ctx().content_rect().height() * 0.45 / full.y);
        let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
        empty_background(ui, rect);
        ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        if r.has_focus() { ui.painter().rect_stroke(rect, 0.0, Stroke::new(2.0_f32, accent(ui.visuals())), StrokeKind::Outside); }
        let s = &self.state.settings;
        let (Some(picture), Fit::Crop) = (&self.picture, s.fit) else { return };
        if r.clicked() || r.dragged() { r.request_focus(); }
        let mut by = -r.drag_delta() / size;
        let mut zoom = 1.0;
        if r.hovered() {
            // Taken away from the page, which would scroll too.
            let turned = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y));
            if turned != 0.0 { zoom = (turned as f64 / 400.0).exp(); }
        }
        if r.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            ui.input(|i| for (key, step) in [(Key::ArrowLeft, vec2(-0.02, 0.0)), (Key::ArrowRight, vec2(0.02, 0.0)), (Key::ArrowUp, vec2(0.0, -0.02)), (Key::ArrowDown, vec2(0.0, 0.02))] { if i.key_pressed(key) { by += step; } });
            ui.input(|i| { if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) { zoom = 1.1; } if i.key_pressed(Key::Minus) { zoom = 1.0 / 1.1; } });
        }
        if by == Vec2::ZERO && zoom == 1.0 { return; }
        let ([_, _, w, h], _) = picture.crop(s.columns as f64 / s.rows as f64, &s.framing(self.center));
        self.center = [self.center[0] + by.x as f64 * w, self.center[1] + by.y as f64 * h];
        self.state.settings.zoom = (s.zoom * zoom).clamp(1.0, 8.0);
        self.changed(&ui.ctx().clone());
    }

    fn guide(&mut self, ui: &mut Ui) {
        ui.heading("Build guide");
        ui.label("The top edge of the picture is north. In the game, press F3 to see your coordinates and the direction you face.");
        ui.horizontal_wrapped(|ui| for (i, (name, low, high)) in [("Build near X", -30_000_000, 30_000_000), ("Z", -30_000_000, 30_000_000), ("Lowest block at Y", -64, 319)].into_iter().enumerate() {
            ui.label(name);
            ui.add(DragValue::new(&mut self.state.place[i]).range(low..=high));
        });
        let Some(size) = self.made.as_ref().and_then(|m| m.build.as_ref()).map(|b| b.size) else { return };
        let g = guide(self.state.place, size[0] / MAP, (size[2] - 1) / MAP, size[1] as i32);
        let at = |p: &[i32]| p.iter().map(i32::to_string).collect::<Vec<_>>().join(", ");
        ui.label(format!("Size: {} blocks west to east, {} north to south, {} high.", size[0], size[2], size[1]));
        if !g.fits { ui.label(RichText::new(format!("At this height the build does not fit in the world. The lowest block must be between Y = -64 and Y = {}.", g.highest)).color(ui.visuals().error_fg_color).strong()); }
        let first = format!("Load the .litematic in Litematica and set the placement origin to {}. That is the lowest north-west corner. Do not rotate or mirror it.", at(&g.spots[0].file));
        let mut steps = vec![
            first.as_str(),
            "The row along the north edge is only there for shading. It lies just outside the map, but build it too.",
            "Leave nothing above the build: the map shows the highest block in every spot.",
            "When it is done, stand in the middle of each map with an empty map in your hand and use it. Walk around until every part is filled in. Do not zoom the map out.",
            "Lock each map with a glass pane in a cartography table, so later changes do not alter it.",
        ];
        if g.spots.len() > 1 { steps.push("Using one file per map? Place each file at the spot in the table, all at the same height. Each one overlaps the last row of the map above with identical blocks, so nothing gets damaged."); }
        for (i, step) in steps.iter().enumerate() { ui.label(format!("{}. {step}", i + 1)); }
        ScrollArea::horizontal().id_salt("spots").show(ui, |ui| Grid::new("spots").striped(true).spacing(vec2(18.0, 4.0)).show(ui, |ui| {
            for head in ["Map", "Covers X", "Covers Z", "Its own file goes at", "Stand here with the empty map"] { ui.strong(head); }
            ui.end_row();
            for s in &g.spots {
                ui.label(format!("Row {}, column {}", s.row + 1, s.column + 1));
                ui.label(format!("{} to {}", s.x[0], s.x[1]));
                ui.label(format!("{} to {}", s.z[0], s.z[1]));
                ui.label(at(&s.file));
                ui.label(format!("X {}, Z {}", s.middle[0], s.middle[1]));
                ui.end_row();
            }
        }));
    }

    // ---- Sections ----

    /// The finished sections belong to another build. They are kept, in case it comes back.
    fn sections_hidden(&self, made: &Made) -> bool { made.build.is_some() && !self.state.finished.is_empty() && made.print != self.state.finished_build }

    /// The whole map with the finished sections covered, and the chosen section block by block.
    fn sections(&mut self, ui: &mut Ui) {
        let Some(made) = self.made.clone() else { return };
        let Some(build) = &made.build else { return };
        let (across, down) = (made.width / SECTION, made.height / SECTION);
        let count = across * down;
        if self.section >= count { self.section = 0; }
        let hidden = self.sections_hidden(&made);
        let mut done = if hidden { BTreeSet::new() } else { self.state.finished.clone() };
        ui.heading("Build one section at a time");
        ui.label("A section is 16 × 16 blocks, the size of a chunk, seen from above. Click the map to choose one. These ticks are separate from the ones in the materials list.");
        ui.horizontal_wrapped(|ui| {
            let (mut column, mut row) = (self.section % across + 1, self.section / across + 1);
            ui.label("Section column");
            ui.add(DragValue::new(&mut column).range(1..=across));
            ui.label("Row");
            ui.add(DragValue::new(&mut row).range(1..=down));
            self.section = (row - 1) * across + column - 1;
            let mut finished = done.contains(&self.section);
            if tick_box(ui, &mut finished, "Finished").changed() {
                if hidden { self.earlier.clear(); } // a new list
                if finished { done.insert(self.section); } else { done.remove(&self.section); self.earlier.iter_mut().for_each(|(_, s)| { s.remove(&self.section); }); }
                (self.state.finished, self.state.finished_build) = (done.clone(), made.print);
            }
            let next = (1..=count).map(|i| (self.section + i) % count).find(|s| !done.contains(s));
            if ui.add_enabled(next.is_some(), Button::new("Next unfinished")).blocky().clicked() { self.section = next.unwrap_or(0); }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} of {} sections finished.", thousands(done.len() as u64), thousands(count as u64)));
            if hidden { ui.label(RichText::new(HIDDEN).color(ui.visuals().error_fg_color).strong()); }
        });
        let (column, row) = (self.section % across, self.section / across);
        let [x0, y0, z0] = guide(self.state.place, made.width / MAP, made.height / MAP, build.size[1] as i32).spots[0].file;
        let (left, top) = (x0 + (column * SECTION) as i32, z0 + 1 + (row * SECTION) as i32);
        let north = if row == 0 { format!(" The first row here, at Z {z0}, is the extra north row.") } else { String::new() };
        ui.label(format!("This section covers X {left} to {}, Z {top} to {}.{north}", left + 15, top + 15));

        // Support blocks can all be out of sight; then nothing changes.
        let seen = |id: &str| (0..SECTION * SECTION).any(|i| { let top = &made.tops[(row * SECTION + 1 + i / SECTION) * made.width + column * SECTION + i % SECTION]; top.y >= 0 && build.palette[top.block as usize].id == id });
        let lit = std::mem::take(&mut self.section_find);
        let finding = !lit.is_empty() && seen(&lit);
        let mut spot = "Point at a block to see its name and place.".to_owned();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(16.0, 8.0);
            let side = ui.available_width().min(290.0);
            let shape = down as f32 / across as f32;
            let width = whole_map_width(side, side, shape);
            let (map, click) = ui.allocate_exact_size(vec2(width, width * shape), Sense::click());
            let cell = width / across as f32;
            if let Some(at) = click.interact_pointer_pos().filter(|_| click.clicked()) {
                let [x, z] = [(at.x - map.left(), across), (at.y - map.top(), down)].map(|(v, most)| ((v / cell).max(0.0) as usize).min(most - 1));
                self.section = z * across + x;
            }
            let area = |s: usize| Rect::from_min_size(map.min + vec2((s % across) as f32, (s / across) as f32) * cell, Vec2::splat(cell));
            empty_background(ui, map);
            paint_map(ui, &self.preview, map.min, width / made.width as f32, Color32::WHITE);
            for s in &done { ui.painter().rect_filled(area(*s), 0.0, Color32::from_rgba_unmultiplied(0x2f, 0x9e, 0x6b, 0xcc)); }
            ui.painter().rect_stroke(area(self.section), 0.0, Stroke::new(4.0_f32, Color32::BLACK), StrokeKind::Outside);
            ui.painter().rect_stroke(area(self.section), 0.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Outside);
            click.on_hover_cursor(CursorIcon::PointingHand);

            // The extra north row is on top of the first sections.
            let first = if row == 0 { 0 } else { row * SECTION + 1 };
            let rows = (row + 1) * SECTION + 1 - first;
            let cell = side / SECTION as f32;
            let (view, hover) = ui.allocate_exact_size(vec2(side, cell * rows as f32), Sense::hover());
            for (z, x) in (0..rows * SECTION).map(|i| (i / SECTION, i % SECTION)) {
                let place = Rect::from_min_size(view.min + vec2(x as f32, z as f32) * cell, Vec2::splat(cell - 1.0));
                let (x, z) = (column * SECTION + x, first + z);
                let block = &made.tops[z * made.width + x];
                if block.y < 0 { ui.painter().rect_filled(place, 0.0, ui.visuals().faint_bg_color); continue; }
                let id = &build.palette[block.block as usize].id;
                self.paint_icon(ui, place, id);
                if finding && *id != lit { ui.painter().rect_filled(place, 0.0, ui.visuals().panel_fill.gamma_multiply(0.8)); }
                if hover.hover_pos().is_some_and(|p| place.contains(p)) {
                    let at = format!("X {}, Y {}, Z {}", x0 + x as i32, y0 + block.y as i32, z0 + z as i32);
                    spot = format!("{}: {at}", name_of(id));
                    item_tip(&hover.clone().with_new_rect(place), &name_of(id), Some(&at));
                }
            }
        });
        ui.label(RichText::new(spot).color(quiet(ui.visuals())));

        ui.add_space(4.0);
        ui.strong("Blocks for this section");
        if self.section_parts.as_ref().is_none_or(|(s, _)| *s != self.section) { self.section_parts = Some((self.section, section_parts(build, self.section))); }
        ui.horizontal_wrapped(|ui| for p in &self.section_parts.as_ref().unwrap().1 {
            let (place, r) = ui.allocate_exact_size(vec2(ui.max_rect().width().min(330.0), 24.0), Sense::hover());
            if r.hovered() { self.section_find = p.id.clone(); ui.painter().rect_filled(place, 0.0, ui.visuals().extreme_bg_color); }
            self.paint_icon(ui, Rect::from_min_size(place.min + vec2(0.0, 1.0), Vec2::splat(22.0)), &p.id);
            ui.painter().text(place.left_center() + vec2(30.0, 0.0), Align2::LEFT_CENTER, format!("{}: {} ({})", name_of(&p.id), p.count, amount(p)), FontId::proportional(14.0), ui.visuals().text_color());
        });
        if self.section_find != lit { ui.ctx().request_repaint(); } // the section is drawn above this list
    }

    // ---- Materials ----

    fn materials(&mut self, ui: &mut Ui) {
        ui.heading("Materials");
        let made = self.made.clone();
        let empty = Parts::default();
        let lists = made.as_ref().map_or(&empty, |m| &m.parts);
        let columns = made.as_ref().map_or(1, |m| m.width / MAP);
        let name = |s: Scope| match s { Scope::Whole => "Whole build".into(), Scope::Most => "Most needed for any one map".into(), Scope::Map(i) => format!("Map row {}, column {}", i / columns + 1, i % columns + 1) };
        ui.horizontal(|ui| {
            ui.label("Show");
            ComboBox::from_id_salt("scope").selected_text(name(self.scope)).width(200.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.scope, Scope::Whole, name(Scope::Whole));
                if lists.maps.len() > 1 {
                    for s in std::iter::once(Scope::Most).chain((0..lists.maps.len()).map(Scope::Map)) { ui.selectable_value(&mut self.scope, s, name(s)); }
                }
            });
        });
        let mut parts: Vec<Part> = match self.scope {
            Scope::Whole => lists.whole.clone(),
            Scope::Map(i) => lists.maps.get(i).cloned().unwrap_or_default(),
            Scope::Most => {
                let mut most: BTreeMap<&str, &Part> = BTreeMap::new();
                for p in lists.maps.iter().flatten() { most.entry(&p.id).and_modify(|m| if p.count > m.count { *m = p }).or_insert(p); }
                most.into_values().cloned().collect()
            }
        };
        let (by, down) = self.sort;
        parts.sort_by(|a, b| {
            let order = match by { Sort::Name => a.id.cmp(&b.id), Sort::Count => a.count.cmp(&b.count), Sort::Stacks => (a.count as f64 / a.stack as f64).total_cmp(&(b.count as f64 / b.stack as f64)) };
            if down { order.reverse() } else { order }
        });

        let ticked = |s: &Self, p: &Part| s.state.ticked.contains(&p.id);
        let base = self.picture.as_ref().map_or(String::new(), |p| p.name.clone());
        ui.horizontal_wrapped(|ui| {
            ui.add(text_field(&mut self.parts_search).hint_text("Search materials").desired_width(130.0));
            let on = !parts.is_empty();
            if ui.add_enabled(on, Button::new("Copy")).blocky().clicked() { ui.ctx().copy_text(parts_text(&parts, &self.state)); self.status = "Copied the materials list.".into(); }
            if ui.add_enabled(on, Button::new("TXT")).blocky().clicked() { let t = parts_text(&parts, &self.state); self.save_text(&format!("{base}_materials.txt"), &t); }
            if ui.add_enabled(on, Button::new("CSV")).blocky().clicked() { let t = parts_csv(&parts, &self.state); self.save_text(&format!("{base}_materials.csv"), &t); }
            if ui.add_enabled(on, Button::new("Untick all")).blocky().clicked() && !self.state.ticked.is_empty() { self.asking = Some(Asking::Untick); }
        });
        let said = match self.scope {
            Scope::Most => "The most of each block that any single map needs".into(),
            scope => format!("{} blocks of {} kinds, {}", thousands(parts.iter().map(|p| p.count as u64).sum()), parts.len(), if scope == Scope::Whole { "with the north row and support blocks" } else { "with its own north row; next to a map above, that row is already built" }),
        };
        let any_have = any_have(&parts, &self.state);
        let mut total = if parts.is_empty() { "Nothing to build yet.".into() } else { format!("{said}. All together: {}.", chests(&parts)) };
        if any_have {
            let rest: Vec<Part> = parts.iter().map(|p| Part { count: missing(p, &self.state), ..p.clone() }).collect();
            let left: u64 = rest.iter().map(|p| p.count as u64).sum();
            total += &if left > 0 { format!(" Still missing: {} blocks, {}.", thousands(left), chests(&rest)) } else { " You have everything.".into() };
        }
        ui.weak(total);
        self.swap_box(ui);
        let shape = made.as_ref().filter(|m| m.build.is_some()).map(|m| m.height as f32 / m.width as f32);
        // Nothing to see before the first tick, so then there are only the words.
        let picture = !self.find.is_empty() || lists.whole.iter().any(|p| self.state.ticked.contains(&p.id));
        let progress = shape.map(|shape| {
            let width = if !picture { 0.0 } else { whole_map_width(ui.available_width(), ui.ctx().content_rect().height() * 0.38, shape) };
            ui.allocate_exact_size(vec2(ui.available_width(), width * shape + 34.0), Sense::hover()).0
        });
        let words = self.parts_search.trim().to_lowercase();
        let name_width = (ui.available_width() - if parts.iter().all(|p| p.count < 10_000) { 430.0 } else { 495.0 }).max(115.0); // the numbers need the rest
        ScrollArea::horizontal().id_salt("parts").auto_shrink([false, true]).show(ui, |ui| Grid::new("parts").striped(true).num_columns(7).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
            for (text, key) in [("Block", Some(Sort::Name)), ("Amount", Some(Sort::Count)), ("Stacks", Some(Sort::Stacks)), ("Shulkers", None), ("Chests (double)", None), ("Have", None), ("Missing", None)] {
                let Some(key) = key else { ui.strong(text); continue };
                let arrow = if by != key { "" } else if down { " ⏷" } else { " ⏶" };
                if ui.add(Button::new(RichText::new(format!("{text}{arrow}")).strong()).frame(false)).on_hover_text("Sort").clicked() { self.sort = (key, if by == key { !down } else { key != Sort::Name }); }
            }
            ui.end_row();
            for p in parts.iter().filter(|p| name_of(&p.id).to_lowercase().contains(&words)) {
                let mut on = ticked(self, p);
                ui.horizontal(|ui| {
                    ui.set_max_width(name_width);
                    let edge = quiet(ui.visuals());
                    let mut changed = tick_box(ui, &mut on, "").on_hover_text("Collected").changed();
                    let (rect, icon) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                    self.paint_icon(ui, rect, &p.id);
                    let found = self.find == p.id;
                    if found || icon.hovered() || icon.has_focus() { ui.painter().rect_stroke(rect, 0.0, if found { Stroke::new(3.0_f32, accent(ui.visuals())) } else { Stroke::new(2.0_f32, edge) }, StrokeKind::Outside); }
                    if icon.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Find on the map").clicked() { self.find = if found { String::new() } else { p.id.clone() }; }
                    let name = RichText::new(name_of(&p.id));
                    let name = ui.add(Label::new(if on { name.strikethrough().weak() } else { name }).truncate().sense(Sense::click()));
                    if name.clicked() { on = !on; changed = true; }
                    if changed { if on { self.state.ticked.insert(p.id.clone()); } else { self.state.ticked.remove(&p.id); } }
                });
                ui.label(thousands(p.count as u64));
                ui.label(amount(p));
                ui.label(format!("{:.2}", p.count as f64 / p.stack as f64 / 27.0));
                let [_, single, double] = storage(std::slice::from_ref(p));
                ui.label(format!("{single} ({double})")).on_hover_text("Chests, and double chests in brackets");
                let mut have = self.state.have.get(&p.id).copied().unwrap_or(0);
                if ui.add(DragValue::new(&mut have).range(0..=1_000_000_000u64)).on_hover_text("How many you already have. Drag, or click to type.").changed() {
                    if have > 0 { self.state.have.insert(p.id.clone(), have); } else { self.state.have.remove(&p.id); }
                }
                ui.label(thousands(missing(p, &self.state) as u64));
                ui.end_row();
            }
        }));
        if let (Some(place), Some(made)) = (progress, &made) { self.progress_picture(ui, place, made); }
    }

    /// The whole map with only the ticked blocks, whatever the list shows. It stays in sight while the list scrolls.
    fn progress_picture(&mut self, ui: &mut Ui, place: Rect, made: &Made) {
        let Some(build) = &made.build else { return };
        self.light_up(ui.ctx(), made);
        if self.progress.as_ref().is_none_or(|(_, ticks)| *ticks != self.state.ticked) {
            self.progress = Some((map_tiles(ui.ctx(), &progress_colors(build, &made.colors, &made.tops, &self.state.ticked), made.width), self.state.ticked.clone()));
        }
        let down = (ui.clip_rect().top() - place.top()).min(ui.min_rect().bottom() - place.bottom()).max(0.0);
        let place = place.translate(vec2(0.0, down));
        ui.interact(place, Id::new("progress"), Sense::click()); // the list under it must not get the clicks
        ui.painter().rect_filled(place.expand2(vec2(3.0, 0.0)), 0.0, ui.visuals().panel_fill);
        let text = ui.painter().text(place.min + vec2(0.0, 5.0), Align2::LEFT_TOP, if self.find_layer.is_some() { name_of(&self.find) } else { "Progress".into() }, FontId::proportional(15.0), ui.visuals().strong_text_color());
        ui.painter().text(text.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, match &self.find_layer { None => "Tick a block to fill it in, or click its picture to find it.", Some((.., true)) => "in yellow, also on the big map.", Some(_) => "is only in the north row or under other blocks." }, FontId::proportional(13.0), quiet(ui.visuals()));
        let height = place.height() - 34.0;
        if height < 1.0 { return; }
        let map = Rect::from_min_size(place.min + vec2(0.0, 28.0), vec2(height * made.width as f32 / made.height as f32, height));
        empty_background(ui, map);
        // While a block is lit up it shows here too, because this picture stays in sight.
        for layer in match &self.find_layer { Some((_, layer, _)) => vec![&self.preview, layer], None => vec![&self.progress.as_ref().unwrap().0] } { paint_map(ui, layer, map.min, map.width() / made.width as f32, Color32::WHITE); }
    }

    fn header(&mut self, ui: &mut Ui, wide: bool) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            ui.image((self.logo.id(), vec2(32.0, 32.0)));
            ui.add(Image::new((self.title.id(), self.title.size_vec2() * 3.0)).tint(ui.visuals().strong_text_color()));
            const PRIVATE: &str = "Your picture stays on this computer.";
            const NOTE: &str = "Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.";
            if wide { ui.weak(PRIVATE).on_hover_text(NOTE); }
            ui.weak(concat!("v", env!("CARGO_PKG_VERSION")));
            if !wide { ui.end_row(); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let before = self.state.theme.clone();
                let names = [("light dark", "Like the computer"), ("light", "Light"), ("dark", "Dark")];
                let shown = names.iter().find(|(k, _)| *k == before).map_or("", |(_, n)| n);
                ComboBox::from_id_salt("theme").selected_text(shown).show_ui(ui, |ui| for (key, name) in names { ui.selectable_value(&mut self.state.theme, key.into(), name); });
                if self.state.theme != before { self.apply_theme(&ctx); }
                ui.label("Theme");
                if ui.button("Open project").blocky().clicked() && let Some(path) = rfd::FileDialog::new().add_filter("Project", &["json"]).pick_file() { self.open_project(&ctx, &path); }
                if ui.add_enabled(self.picture.is_some(), Button::new(self.save_label("Save project"))).blocky().clicked() && let Some(p) = self.picture.clone() {
                    let s = &self.state.settings;
                    let pixels = (s.columns * s.rows <= MAX_MAPS).then(|| self.job(s.columns as usize * MAP, s.rows as usize * MAP)).flatten().map(|job| scaled(&job));
                    let mut state = self.state.clone();
                    state.paint.spots = self.spots().clone();
                    let text = state.to_project(&self.picture_file, &p.file, self.center, pixels.as_ref());
                    if self.save_text(&format!("{}.mapart.json", p.name), &text) {
                        if !self.state.paint.spots.is_empty() && state.paint.spots.is_empty() { self.status = format!("{} {NOT_SAVED}", self.status); }
                        self.kept = Some(state);
                    }
                }
                if ui.add_enabled(!self.future.is_empty(), Button::new("Redo")).blocky().on_hover_text("Ctrl+Y").clicked() { self.travel(&ctx, false); }
                if ui.add_enabled(!self.past.is_empty(), Button::new("Undo")).blocky().on_hover_text("Ctrl+Z").clicked() { self.travel(&ctx, true); }
            });
        });
    }

    fn remember(&mut self) {
        if let Some(p) = &self.picture { self.state.crop = (crop_key(&self.picture_file, &p.file), self.center); }
        if self.state == self.stored { return; }
        if let Some(d) = data_folder() {
            let file = d.join("settings.json");
            if let Ok(stored) = std::fs::read_to_string(&file) { self.state.presets = merge_presets(&self.stored_presets, &self.state.presets, &stored); }
            if self.preset.strip_prefix("own:").is_some_and(|n| !self.state.presets.contains_key(n)) { self.preset.clear(); } // deleted in another window
            let _ = std::fs::create_dir_all(&d); // when this fails, so does the next line
            if let Err(e) = write_file(&file, self.state.to_json().as_bytes()) { self.error = format!("Your settings are not remembered. {e}"); }
        }
        (self.stored, self.stored_presets) = (self.state.clone(), self.state.presets.clone());
    }
}

impl Drop for App {
    fn drop(&mut self) { self.remember(); }
}

impl egui_software_backend::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut egui_software_backend::SoftwareBackend) { self.show(ui); }
}

impl App {
    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        while let Ok(done) = self.done.try_recv() { self.finish(&ctx, done); }
        if self.build_at.is_some_and(|t| Instant::now() >= t) { self.build_at = None; self.start_build(); }
        else if self.build_at.is_some() { ctx.request_repaint_after(Duration::from_millis(30)); }

        if let Some((_, t)) = self.saved && t.elapsed() < SAVED { ctx.request_repaint_after(SAVED - t.elapsed()); }

        let dropped = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()));
        if let Some(path) = dropped { self.open_path(&ctx, &path); }
        // The toolkit swallows Ctrl+V when the clipboard holds a picture, but still reports the key going up.
        let typing = ctx.memory(|m| m.focused()).is_some_and(|id| TextEdit::load_state(&ctx, id).is_some());
        if !typing && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { key: Key::V, pressed: false, modifiers, .. } if modifiers.command))) { self.paste(&ctx); }

        if !typing {
            // Ctrl+Shift+Z first, or plain Ctrl+Z would take it.
            let key = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
            if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || key(Modifiers::COMMAND, Key::Y) { self.travel(&ctx, false); }
            else if key(Modifiers::COMMAND, Key::Z) { self.travel(&ctx, true); }
        }

        ui.painter().rect_filled(ctx.content_rect(), 0.0, color(ui.visuals(), 0xe3e8e1, 0x121614));
        let wide = ctx.content_rect().width() >= 1100.0;
        if let Some(paper) = BACKGROUNDS.iter().position(|b| b.0 == self.state.background).and_then(|i| self.papers.get(i)) { tiles(ui, paper, ctx.content_rect(), Pos2::ZERO, 64.0, Color32::WHITE); }
        let card = card(ui.visuals());
        let bar = Frame::new().fill(ui.visuals().panel_fill).inner_margin(Margin::symmetric(16, 9));
        Panel::top("header").frame(bar).show_inside(ui, |ui| self.header(ui, wide));
        Panel::top("messages").frame(Frame::new().inner_margin(Margin { left: 16, right: 16, top: 7, bottom: 0 })).show_separator_line(false).show_inside(ui, |ui| ui.horizontal_top(|ui| {
            // Only as tall as the words: a layout that fills the height would push the page down frame after frame.
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 80.0).max(0.0));
                let text = if self.error.is_empty() { RichText::new(&self.status) } else { RichText::new(&self.error).color(ui.visuals().error_fg_color).strong() };
                ui.add(Label::new(text).wrap());
            });
            if ui.button("Paste").blocky().on_hover_text("Use the picture on the clipboard").clicked() { self.paste(&ctx); }
        }));
        if wide {
            // The gaps between the cards.
            const SETTINGS: f32 = 310.0;
            const EDGES: f32 = 48.0; // a smallest size does not count the margins of the card
            let most = (ui.available_width() - SETTINGS - 480.0).clamp(270.0, 460.0); // the map always has room
            Panel::left("blocks").frame(card.outer_margin(Margin { left: 12, right: 6, top: 8, bottom: 12 })).show_separator_line(false).default_size(340.0).size_range(270.0 - EDGES..=most).show_inside(ui, |ui| side(ui, "blocks", |ui| self.blocks_panel(ui)));
            Panel::right("settings").frame(card.outer_margin(Margin { left: 6, right: 12, top: 8, bottom: 12 })).show_separator_line(false).default_size(SETTINGS).size_range(SETTINGS - EDGES..=SETTINGS).show_inside(ui, |ui| self.settings_and_saves(ui));
            CentralPanel::default().frame(Frame::new().outer_margin(Margin { left: 6, right: 6, top: 8, bottom: 12 })).show_inside(ui, |ui| side(ui, "middle", |ui| {
                wide_card(ui, card, |ui| self.pictures(ui));
                self.materials_and_guide(ui, card);
            }));
        } else {
            // A small window shows one part at a time.
            Panel::bottom("tabs").frame(bar).show_inside(ui, |ui| ui.columns(TABS.len(), |columns| for (ui, name) in columns.iter_mut().zip(TABS) {
                let on = self.tab == name;
                let text = RichText::new(name).color(if on { on_accent(ui.visuals()) } else { ui.visuals().text_color() });
                let button = if on { Button::new(text).fill(accent(ui.visuals())) } else { Button::new(text) };
                if ui.add_sized([ui.available_width(), 36.0], button).blocky().clicked() { self.tab = name; }
            }));
            let edges = Margin { left: 12, right: 12, top: 8, bottom: 12 };
            let frame = if self.tab == "Materials" { Frame::new() } else { card };
            CentralPanel::default().frame(frame.outer_margin(edges)).show_inside(ui, |ui| match self.tab {
                "Blocks" => side(ui, "blocks", |ui| self.blocks_panel(ui)),
                "Settings" => self.settings_and_saves(ui),
                "Materials" => side(ui, "materials", |ui| self.materials_and_guide(ui, card)),
                _ => side(ui, "pictures", |ui| self.pictures(ui)),
            });
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) { ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("drop"))).rect_stroke(ctx.content_rect().shrink(4.0), 0.0, Stroke::new(3.0_f32, accent(ui.visuals())), StrokeKind::Inside); }
        self.ask_to_lose(&ctx);
        if !ctx.input(|i| i.pointer.any_down()) { self.remember(); }
    }
}

/// The parts of the app in a small window.
const TABS: [&str; 4] = ["Picture", "Blocks", "Settings", "Materials"];
fn wide_card(ui: &mut Ui, card: Frame, add: impl FnOnce(&mut Ui)) {
    card.show(ui, |ui| { ui.set_width(ui.available_width()); add(ui); });
    ui.add_space(5.0);
}
/// A tooltip like an item in the game: the name in white, more about it below.
fn item_tip(r: &Response, name: &str, more: Option<&str>) {
    let frame = Frame::new().fill(Color32::from_rgb(0x16, 0x0b, 0x1e)).stroke(Stroke::new(2.0_f32, Color32::from_rgb(0x5a, 0x2e, 0xa6))).corner_radius(3).inner_margin(Margin::symmetric(8, 4));
    Popup::from_response(r).kind(PopupKind::Tooltip).frame(frame).show(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(RichText::new(name).color(Color32::WHITE));
        if let Some(more) = more { ui.label(RichText::new(more).color(Color32::from_rgb(0xb9, 0xad, 0xd0))); }
    });
}
/// The darker lower edge that makes a button look like a block. While it is held down, the edge is on top and the words sink.
trait Blocky { fn blocky(self) -> Self; }
impl Blocky for Response {
    fn blocky(self) -> Self {
        let down = self.is_pointer_button_down_on();
        let top = if down { self.rect.top() } else { self.rect.bottom() - 3.0 };
        let edge = Rect::from_min_size(pos2(self.rect.left() + 1.0, top), vec2(self.rect.width() - 2.0, 3.0));
        // The words are what the button drew last.
        if down { self.ctx.graphics_mut(|g| {
            let list = g.entry(self.layer_id);
            let last = egui::layers::ShapeIdx(list.next_idx().0.saturating_sub(1));
            list.mutate_shape(last, |s| if let Shape::Text(_) = s.shape { s.shape.translate(vec2(0.0, 2.0)); });
        }); }
        self.ctx.layer_painter(self.layer_id).with_clip_rect(self.interact_rect).rect_filled(edge, 0.0, Color32::from_black_alpha(if self.enabled() { 50 } else { 20 }));
        self
    }
}
fn title() -> ColorImage {
    ColorImage::new([TITLE[0].len(), TITLE.len()], TITLE.iter().flat_map(|row| row.bytes()).map(|b| if b == b'#' { Color32::WHITE } else { Color32::TRANSPARENT }).collect())
}
fn drawing(ctx: &Context, drawing: Drawing, alpha: u8) -> TextureHandle {
    let mut image = ColorImage::filled([16, 16], Color32::TRANSPARENT);
    for (color, parts) in drawing {
        let [_, r, g, b] = color.to_be_bytes();
        for [x, y, w, h] in *parts { for y in *y..y + h { for x in *x..x + w { image[(x, y)] = Color32::from_rgba_unmultiplied(r, g, b, alpha); } } }
    }
    ctx.load_texture("drawing", image, TextureOptions::NEAREST)
}
/// Covers the visible part of an area with copies of a drawing, one of them starting at `from`.
fn tiles(ui: &Ui, texture: &TextureHandle, area: Rect, from: Pos2, side: f32, tint: Color32) {
    let seen = area.intersect(ui.clip_rect());
    if !seen.is_positive() { return; }
    let nth = |v: f32| (v / side).floor() as i32;
    let mut mesh = Mesh::with_texture(texture.id());
    for y in nth(seen.top() - from.y)..=nth(seen.bottom() - from.y) {
        for x in nth(seen.left() - from.x)..=nth(seen.right() - from.x) {
            mesh.add_rect_with_uv(Rect::from_min_size(from + vec2(x as f32, y as f32) * side, Vec2::splat(side)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
        }
    }
    ui.painter().with_clip_rect(seen).add(mesh);
}
/// The original over the left part of the map, up to a line that can be dragged or moved with the arrow keys.
fn before_after(ui: &mut Ui, map: Rect, split: &mut f32, paint: impl FnOnce(&Ui)) {
    let line_at = |split: f32| map.left() + map.width() * split;
    let handle = ui.interact(Rect::from_center_size(pos2(line_at(*split), map.center().y), vec2(32.0, map.height())), Id::new("split"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::ResizeHorizontal);
    if handle.clicked() || handle.dragged() { handle.request_focus(); }
    if handle.dragged() && let Some(p) = handle.interact_pointer_pos() { *split = (p.x - map.left()) / map.width(); }
    if handle.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(handle.id, EventFilter { horizontal_arrows: true, ..Default::default() }));
        ui.input(|i| for (key, step) in [(Key::ArrowLeft, -0.02), (Key::ArrowRight, 0.02)] { if i.key_pressed(key) { *split += step; } });
    }
    *split = split.clamp(0.0, 1.0);
    let x = line_at(*split);
    if *split > 0.0 {
        let covered = Rect::from_min_max(map.min, pos2(x, map.bottom()));
        empty_background(ui, covered);
        ui.scope(|ui| { ui.shrink_clip_rect(covered); paint(ui); });
    }
    let seen = map.intersect(ui.clip_rect());
    let painter = ui.painter().with_clip_rect(seen);
    let grip = pos2(x, seen.center().y);
    let fill = if handle.has_focus() || handle.hovered() { accent(ui.visuals()) } else { Color32::WHITE };
    painter.vline(x, map.y_range(), Stroke::new(6.0_f32, Color32::from_black_alpha(150)));
    painter.rect_filled(Rect::from_center_size(grip, vec2(16.0, 48.0)), 0.0, Color32::from_black_alpha(150));
    painter.vline(x, map.y_range(), Stroke::new(4.0_f32, fill));
    painter.rect_filled(Rect::from_center_size(grip, vec2(12.0, 44.0)), 0.0, fill);
}

fn side(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| add(ui));
}
fn logo() -> ColorImage {
    let small = image::imageops::resize(&image::load_from_memory(LOGO).unwrap().into_rgba8(), 16, 16, image::imageops::FilterType::Nearest);
    ColorImage::from_rgba_unmultiplied([16, 16], &small)
}
/// The start of a new group of settings.
fn group(ui: &mut Ui, name: &str) {
    ui.add_space(3.0);
    ui.separator();
    ui.label(RichText::new(name).size(12.0).color(quiet(ui.visuals())));
}
/// A tick box with an edge that shows on the background.
fn tick_box(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    ui.scope(|ui| {
        let edge = quiet(ui.visuals());
        let v = &mut ui.visuals_mut().widgets.inactive;
        (v.bg_fill, v.bg_stroke.color, v.corner_radius) = (v.weak_bg_fill, edge, CornerRadius::same(3));
        ui.checkbox(on, text)
    }).inner
}
/// As tall as the buttons next to it.
fn text_field(text: &mut String) -> TextEdit<'_> { TextEdit::singleline(text).margin(Margin::symmetric(8, 5)) }
/// An on/off switch.
fn toggle(ui: &mut Ui, on: &mut bool) {
    let (rect, mut r) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if r.clicked() { *on = !*on; r.mark_changed(); }
    let v = ui.visuals();
    let (fill, edge, knob) = if *on { (accent(v), accent(v), on_accent(v)) } else { (v.extreme_bg_color, quiet(v), quiet(v)) };
    ui.painter().rect(rect, 10.0, fill, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(if *on { rect.right() - 10.0 } else { rect.left() + 10.0 }, rect.center().y), 6.5, knob);
    if r.hovered() || r.has_focus() { ui.painter().rect_stroke(rect.expand(2.0), 12.0, Stroke::new(1.5_f32, accent(v)), StrokeKind::Outside); }
}
/// The big area to click for a picture.
fn pick_area(ui: &mut Ui, height: f32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let v = ui.visuals();
    ui.painter().rect_filled(rect, 4.0, accent(v).gamma_multiply(if r.hovered() || r.has_focus() { 0.18 } else { 0.09 }));
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
    ui.painter().extend(Shape::dashed_line(&corners, Stroke::new(if r.has_focus() { 3.0_f32 } else { 1.5 }, accent(v)), 6.0, 4.0));
    ui.painter().text(rect.center() - vec2(0.0, 1.0), Align2::CENTER_BOTTOM, "Choose a picture", FontId::proportional(17.0), v.strong_text_color());
    ui.painter().text(rect.center() + vec2(0.0, 3.0), Align2::CENTER_TOP, "or drop it here, or press Ctrl+V", FontId::proportional(13.0), quiet(v));
    r.on_hover_cursor(CursorIcon::PointingHand)
}
/// A setting: its name on the left, its control on the right.
fn row(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().slider_width = 90.0;
            add(ui);
        });
    });
}
fn combo<T: PartialEq + Copy>(ui: &mut Ui, name: &str, value: &mut T, list: &[(T, &str, &str)]) {
    row(ui, name, |ui| {
        let shown = list.iter().find(|(v, ..)| v == value).map_or("", |(_, _, n)| n);
        ComboBox::from_id_salt(name).selected_text(shown).width(130.0).show_ui(ui, |ui| for (v, _, n) in list { ui.selectable_value(value, *v, *n); });
    });
}
/// Width of the map at the smallest zoom, where all of it shows. `shape` is its height divided by its width.
fn whole_map_width(room: f32, tall: f32, shape: f32) -> f32 { room.min(tall / shape) }
/// A picture to click, with its name below it.
fn picture_button(ui: &mut Ui, texture: &TextureHandle, size: Vec2, name: &str, on: bool) -> Response {
    let text = if name.is_empty() { 0.0 } else { 20.0 };
    let (rect, r) = ui.allocate_exact_size(size + vec2(0.0, text), Sense::click());
    ui.painter().image(texture.id(), Rect::from_min_size(rect.min, size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    ui.painter().text(rect.center_bottom() - vec2(0.0, 2.0), Align2::CENTER_BOTTOM, name, FontId::proportional(12.0), ui.visuals().text_color());
    let edge = if on || r.hovered() || r.has_focus() { Stroke::new(if on { 3.0_f32 } else { 2.0 }, accent(ui.visuals())) } else { line(ui.visuals()) };
    ui.painter().rect_stroke(rect, 3.0, edge, StrokeKind::Inside);
    r
}
/// Part of a finished map as the game shows it: x, y, width, height.
/// A map as textures, each with its place on the map: x, y, width, height.
type MapTiles = Vec<(TextureHandle, [usize; 4])>;
fn map_tiles(ctx: &Context, colors: &[u8], width: usize) -> MapTiles { color_tiles(ctx, colors, width, &map_table()) }
/// `table` holds the color of every number in `colors`.
fn color_tiles(ctx: &Context, colors: &[u8], width: usize, table: &[Color32]) -> MapTiles {
    let height = colors.len() / width;
    (0..height).step_by(TILE).flat_map(|y| (0..width).step_by(TILE).map(move |x| [x, y, TILE.min(width - x), TILE.min(height - y)])).map(|at| (map_texture(ctx, colors, width, at, table), at)).collect()
}
fn paint_map(ui: &Ui, map: &MapTiles, corner: Pos2, scale: f32, light: Color32) {
    for (texture, [x, y, w, h]) in map {
        let part = Rect::from_min_size(corner + vec2(*x as f32, *y as f32) * scale, vec2(*w as f32, *h as f32) * scale);
        if ui.is_rect_visible(part) { ui.painter().image(texture.id(), part, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), light); }
    }
}
fn map_table() -> Vec<Color32> { (0..COLORS as u8 * 4).map(|c| { let [r, g, b] = rgb_of(c); if c < 4 { Color32::TRANSPARENT } else { Color32::from_rgb(r, g, b) } }).collect() }
fn map_texture(ctx: &Context, colors: &[u8], width: usize, [x, y, w, h]: [usize; 4], table: &[Color32]) -> TextureHandle {
    let pixels = (y..y + h).flat_map(|row| colors[row * width + x..][..w].iter().map(|c| table[*c as usize])).collect();
    ctx.load_texture("map", ColorImage::new([w, h], pixels), TextureOptions { minification: TextureFilter::Linear, ..TextureOptions::NEAREST })
}
fn empty_background(ui: &Ui, rect: Rect) {
    ui.painter().rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    ui.painter().rect_stroke(rect, 0.0, ui.visuals().widgets.noninteractive.bg_stroke, StrokeKind::Inside);
}
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    digits.char_indices().flat_map(|(i, c)| (i > 0 && (digits.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c])).collect()
}
fn amount(p: &Part) -> String {
    match (p.count / p.stack, p.count % p.stack) { (0, rest) => rest.to_string(), (stacks, 0) => format!("{stacks} × {}", p.stack), (stacks, rest) => format!("{stacks} × {} + {rest}", p.stack) }
}

fn chests(parts: &[Part]) -> String {
    let some = |n: u32, name: &str| format!("{} {name}{}", thousands(n as u64), if n == 1 { "" } else { "s" });
    let [slots, single, double] = storage(parts);
    format!("{} = {} or {}", some(slots, "slot"), some(single, "chest"), some(double, "double chest"))
}

/// What is still to be collected. Ticked means that all of it is there.
fn missing(p: &Part, s: &State) -> u32 {
    if s.ticked.contains(&p.id) { 0 } else { (p.count as u64).saturating_sub(s.have.get(&p.id).copied().unwrap_or(0)) as u32 }
}
fn any_have(parts: &[Part], s: &State) -> bool { parts.iter().any(|p| s.have.contains_key(&p.id)) }
/// The materials list for Copy and TXT, the same words as on the website.
fn parts_text(parts: &[Part], s: &State) -> String {
    let more = any_have(parts, s); // what you have, only when it is used
    let line = |p: &Part| {
        let owned = if more { format!(", have {}, missing {}", s.have.get(&p.id).copied().unwrap_or(0), missing(p, s)) } else { String::new() };
        format!("[{}] {}: {} ({}), {}{owned}\r\n", if s.ticked.contains(&p.id) { "x" } else { " " }, name_of(&p.id), p.count, amount(p), chests(std::slice::from_ref(p)))
    };
    parts.iter().map(line).collect::<String>() + &format!("Total: {}\r\n", chests(parts))
}
fn parts_csv(parts: &[Part], s: &State) -> String {
    let more = any_have(parts, s); // two more columns, only when they are used
    let stored = |parts: &[Part]| storage(parts).map(|n| n.to_string()).join(",");
    let mut t = format!("Block,ID,Amount,Stack size,Stacks,Shulker boxes,Collected,Slots,Chests,Double chests{}\r\n", if more { ",Have,Missing" } else { "" });
    for p in parts {
        let stacks = p.count as f64 / p.stack as f64;
        let owned = if more { format!(",{},{}", s.have.get(&p.id).copied().unwrap_or(0), missing(p, s)) } else { String::new() };
        t += &format!("{},minecraft:{},{},{},{stacks:.2},{:.2},{},{}{owned}\r\n", name_of(&p.id), p.id, p.count, p.stack, stacks / 27.0, if s.ticked.contains(&p.id) { "yes" } else { "no" }, stored(std::slice::from_ref(p)));
    }
    let owned = if more { format!(",,{}", parts.iter().map(|p| missing(p, s) as u64).sum::<u64>()) } else { String::new() };
    t + &format!("Total,,{},,,,,{}{owned}\r\n", parts.iter().map(|p| p.count as u64).sum::<u64>(), stored(parts))
}

/// Real textures from last time: 1024 bytes per icon after its name.
fn stored_icons() -> Icons {
    let bytes = data_folder().and_then(|d| std::fs::read(d.join("textures.bin")).ok()).unwrap_or_default();
    let mut rest = &bytes[..];
    let mut icons = Icons::new();
    while let Some((&length, tail)) = rest.split_first() {
        let Some((entry, tail)) = tail.split_at_checked(length as usize + 1024) else { break };
        let (name, icon) = entry.split_at(length as usize);
        icons.insert(String::from_utf8_lossy(name).into_owned(), icon.to_vec());
        rest = tail;
    }
    icons
}
fn store_icons(icons: &Icons) {
    let Some(folder) = data_folder() else { return };
    let mut bytes = vec![];
    for (id, icon) in icons { bytes.push(id.len() as u8); bytes.extend(id.as_bytes()); bytes.extend(icon); }
    let _ = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(folder.join("textures.bin"), bytes));
}

fn main() {
    let logo = image::load_from_memory(LOGO).unwrap().into_rgba8();
    let settings = egui_software_backend::SoftwareBackendAppConfiguration::new()
        .title(Some("Map Art Generator (Rust)".into()))
        .inner_size(Some(vec2(1500.0, 900.0)))
        .min_inner_size(Some(vec2(480.0, 500.0)))
        .icon(Some(Arc::new(IconData { width: logo.width(), height: logo.height(), rgba: logo.into_raw() })));
    if let Err(e) = egui_software_backend::run_app_with_software_backend(settings, App::new) {
        rfd::MessageDialog::new().set_title("Map Art Generator").set_description(format!("The window could not be opened: {e}")).show();
    }
}

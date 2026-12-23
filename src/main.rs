//! Memory palace: point it at a media folder and walk through it.
//!
//! It opens the folder chosen last (`settings.rs`), or an empty entrance
//! hall whose console (`console.rs`) chooses one; there is no dialog.
//!
//! The first visit to a folder shows a slow walk down an endless gallery
//! while the folder is read; later visits open at once from the index
//! (`index.rs`) and look for changes in the background.

// The installed program (feature `windowed`, built by CI for the installer)
// opens no console window beside its own; `cargo run` keeps the console.
#![cfg_attr(all(windows, feature = "windowed"), windows_subsystem = "windows")]

use crate::library::Kind;
mod browse;
mod build;
mod console;
mod corridor;
mod edit;
mod editor;
mod engrave;
mod furnish;
mod geo;
mod guard;
mod hud;
mod images;
mod index;
mod layout;
mod lettering;
mod library;
mod loader;
mod machine;
mod maproom;
mod mov;
mod palace;
mod places;
mod plan;
mod poster;
mod settings;
mod version;
mod video;
mod videotest;
mod walker;
mod wallmap;
mod worldmap;

use corridor::Corridor;
use engine::egui;
use engine::prelude::*;
use index::Index;
use layout::Tree;
use library::{Library, Media};
use loader::Loader;
use palace::Palace;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use walker::Walker;

const FOV: f32 = 60.0;
const WALK: f32 = 3.0;
const BRISK: f32 = 6.4;
const FADE: f32 = 0.9;

/// A scan running on a background thread.
struct Scan {
    progress: Arc<AtomicUsize>,
    found: Arc<Mutex<Vec<Media>>>,
    result: Arc<Mutex<Option<Result<Library, String>>>>,
    /// A rescan: a new index, every file read again.
    fresh: bool,
    started: std::time::Instant,
}

impl Scan {
    /// `fresh`: a rescan: a new index from scratch (room shapes kept), every
    /// file read again.
    fn start(root: PathBuf, db: PathBuf, fresh: bool) -> EngineResult<Scan> {
        let progress = Arc::new(AtomicUsize::new(0));
        let found = Arc::new(Mutex::new(Vec::new()));
        let result = Arc::new(Mutex::new(None));
        let (p, f, r) = (progress.clone(), found.clone(), result.clone());
        engine::parallel::spawn_background("library-scan", move || {
            let index = if fresh { Index::rebuild(&db) } else { Index::open(&db) };
            let out = index.and_then(|index| Library::scan(&root, &index, fresh, &p, &f));
            *r.lock().expect("scan result lock") = Some(out);
        })
        .map_err(|e| EngineError::InvalidValue(format!("cannot start the library scan: {e}")))?;
        Ok(Scan { progress, found, result, fresh, started: std::time::Instant::now() })
    }

    fn take(&self) -> Option<Result<Library, String>> {
        self.result.lock().expect("scan result lock").take()
    }
}

enum Stage {
    /// First visit: the endless corridor while the folder is read.
    Loading { corridor: Corridor, loader: Loader, scan: Scan, started: f32 },
    /// Walking the palace. `rescan` looks for changes since last time;
    /// `pending` holds a changed library until it can be swapped in.
    Walking { palace: Box<Palace>, walker: Walker, rescan: Option<Scan>, pending: Option<Library>, demo: Option<Demo> },
}

/// A fade to black and back, for changing the whole scene.
struct Fade {
    t: f32,
    /// Called (once) at full black.
    swapped: bool,
}

struct App {
    /// The library open now (`None`: none chosen yet, an empty hall).
    root: Option<PathBuf>,
    cache: PathBuf,
    /// The console in the entrance hall, and its meshes.
    console: Option<console::Console>,
    /// The settings machine beside it.
    machine: Option<machine::Machine>,
    kit: console::Kit,
    /// Where the entrance hall stood when the console was raised: the hall
    /// is taken down when the visitor walks far off and built again,
    /// maybe in another place, and the console must follow it.
    /// The entrance hall the console and machine stand in: where it was
    /// built and its floor (a reshape moves them too).
    console_hall: Option<(Vec3, Vec<Vec2>, f32)>,
    /// The Places wing's map hall (floor map, zoom, obelisk doors).
    map: maproom::MapRoom,
    /// A folder the console asked to open, waiting for the fade to black.
    opening: Option<PathBuf>,
    settings: settings::Settings,
    stage: Option<Stage>,
    fade: Option<Fade>,
    /// Shown on screen when something went wrong that the visitor should know.
    notice: Option<String>,
    /// The folder being opened is to be rescanned (new index, corridor).
    opening_fresh: bool,
    /// What the last rescan did, and seconds left to show it.
    rescan_report: Option<(String, f32)>,
    demo: bool,
    /// The first scan's library, held during the fade into the palace.
    pending_first: Option<Library>,
    props: std::rc::Rc<palace::Props>,
    editor: editor::Editor,
    /// Most doorways in one frame that showed nothing beyond them for want
    /// of engine views (verify report).
    most_over_budget: u32,
    /// Most lamps in the world in one frame (verify report).
    most_lamps: usize,
    /// A fixed view for screenshots (PALACE_VIEW), and whether it is set up.
    view: Option<View>,
    view_set: bool,
    /// The fading key hints.
    hints: hud::Hints,
    /// The home medallion was pressed: back to the entrance hall at full black.
    going_home: bool,
    /// The "What's new" window is open.
    whats_new: bool,
    /// Seconds since the visitor's place was last looked at for saving.
    spot_clock: f32,
    /// PALACE_TOUR=1: step into a new room every 2 s (rooms in tree order,
    /// 16 of them), then quit; with PALACE_TIMING=1, for measuring the stall
    /// on entering a room on a real machine. Saves nothing.
    tour: Option<(f32, usize)>,
    /// PALACE_ZFIGHT=1: scan the built rooms for z-fighting once, print it and fail the verify run on any.
    zfight: Option<bool>,
}

/// Fixed views for screenshots (`PALACE_VIEW=hall|gallery|closeup|edit`):
/// the palace opens, the visitor stands at one pose and nothing moves, so
/// before and after shots of a look change line up.
#[derive(Clone, Copy, PartialEq, Debug)]
enum View {
    Hall,
    /// The hall with the "What's new" window open.
    News,
    /// In front of the settings machine (PALACE_MACHINE_BACK metres, default 3.4).
    Machine,
    /// The entrance hall from one corner across to the other, the ceiling in view.
    HallWide,
    Gallery,
    /// A close look at the first video (PALACE_VIDEO_PLAY=1 plays it).
    Video,
    /// The fullest gallery's way back (green marble), from across the room.
    Back,
    Closeup,
    Edit,
    Title,
    /// Half a metre in front of the hall's first open door, facing it.
    /// With PALACE_SWEEP=walk the visitor walks slowly through it, with
    /// PALACE_SWEEP=turn they stand on its plane and turn: a black frame
    /// in the shots is a doorway bug.
    Door,
    /// In the Places map hall, a few metres south of its middle, looking
    /// north and down over the map (PALACE_MAP_ZOOM sets the zoom).
    Map,
}

fn view_from_env() -> EngineResult<Option<View>> {
    match std::env::var("PALACE_VIEW").ok().as_deref() {
        None | Some("") => Ok(None),
        Some("hall") => Ok(Some(View::Hall)),
        Some("hallwide") => Ok(Some(View::HallWide)),
        Some("gallery") => Ok(Some(View::Gallery)),
        Some("video") => Ok(Some(View::Video)),
        Some("closeup") => Ok(Some(View::Closeup)),
        Some("edit") => Ok(Some(View::Edit)),
        Some("title") => Ok(Some(View::Title)),
        Some("door") => Ok(Some(View::Door)),
        Some("map") => Ok(Some(View::Map)),
        Some("back") => Ok(Some(View::Back)),
        Some("machine") => Ok(Some(View::Machine)),
        Some("news") => Ok(Some(View::News)),
        Some(other) => Err(EngineError::InvalidValue(format!(
            "PALACE_VIEW={other:?}: use hall, news, machine, hallwide, gallery, video, back, closeup, edit, title, door or map"
        ))),
    }
}

/// The installer puts Microsoft's DXC shader compiler (`dxcompiler.dll`,
/// `dxil.dll`) beside the exe: on a PC where DirectX 12 is the only way to
/// draw (no Vulkan driver), the Engine needs it. Point the Engine at it unless
/// the visitor chose a folder of their own.
fn use_bundled_dxc() {
    if std::env::var_os("ENGINE_DXC_DIR").is_some() {
        return;
    }
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) else { return };
    if dir.join("dxcompiler.dll").is_file() && dir.join("dxil.dll").is_file() {
        // Before any thread starts: nothing else reads the environment yet.
        std::env::set_var("ENGINE_DXC_DIR", dir);
    }
}

fn main() -> EngineResult<()> {
    use_bundled_dxc();
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--video-test") {
        return videotest::run(&args[2..]).map_err(EngineError::InvalidValue);
    }
    let (settings, settings_problem) = match settings::Settings::load_from(&settings::Settings::path()) {
        Ok(s) => (s, None),
        Err(e) => (settings::Settings::default(), Some(e)),
    };
    let (root, root_problem) = media_root(&settings)?;
    let cache = cache_for(root.as_deref())?;
    engine::texgen::prepare_in_background(&build::layers());
    let demo = std::env::var("PALACE_DEMO").is_ok_and(|v| v == "1");
    let mut app = App {
        root,
        cache,
        console: None,
        machine: None,
        kit: console::Kit::load()?,
        map: maproom::MapRoom::new()?,
        console_hall: None,
        opening: None,
        settings,
        stage: None,
        fade: None,
        notice: settings_problem.or(root_problem),
        opening_fresh: false,
        rescan_report: None,
        demo,
        pending_first: None,
        props: std::rc::Rc::new(palace::Props::load()?),
        editor: editor::Editor::default(),
        most_over_budget: 0,
        most_lamps: 0,
        view: view_from_env()?,
        view_set: false,
        hints: hud::Hints::default(),
        zfight: engine::env::flag("PALACE_ZFIGHT", false).then_some(false),
        going_home: false,
        whats_new: false,
        spot_clock: 0.0,
        tour: engine::env::flag("PALACE_TOUR", false).then_some((0.0, 0)),
    };
    let settings = Settings::default().window(1600, 900).vsync(app.settings.vsync).quality(quality_of(app.settings.quality));
    Engine::run_with_settings("Memory palace", settings, move |world, frame| app.frame(world, frame))
}

/// The folder to open: the first argument, `PALACE_MEDIA`, or the one
/// opened last. None is fine: the console in the hall chooses one. A
/// remembered folder that is gone opens nothing and says so; a folder named
/// on the command line that is not there is an error.
fn media_root(settings: &settings::Settings) -> EngineResult<(Option<PathBuf>, Option<String>)> {
    let named = std::env::args_os().nth(1).map(PathBuf::from).or_else(|| std::env::var_os("PALACE_MEDIA").map(PathBuf::from));
    if let Some(root) = named {
        if !root.is_dir() {
            return Err(EngineError::InvalidValue(format!("{} is not a folder", root.display())));
        }
        return Ok((Some(root), None));
    }
    match &settings.folder {
        Some(f) if f.is_dir() => Ok((Some(f.clone()), None)),
        Some(f) => Ok((None, Some(format!("The folder opened last, {}, is not there any more: choose one at the console", f.display())))),
        None => Ok((None, None)),
    }
}

/// The app's cache folder for a library (or for the empty hall).
fn cache_for(root: Option<&std::path::Path>) -> EngineResult<PathBuf> {
    let cache = match root {
        Some(r) => index::cache_dir(r),
        None => index::cache_base().join("no-library"),
    };
    std::fs::create_dir_all(&cache).map_err(|e| EngineError::InvalidValue(format!("cannot make the cache folder {}: {e}", cache.display())))?;
    Ok(cache)
}

impl App {
    fn db(&self) -> PathBuf {
        self.cache.join("index.sqlite")
    }

    fn frame(&mut self, world: &mut World, frame: &Frame) -> EngineResult<()> {
        if frame.first {
            guard::install();
            hud::install_fonts(frame.ui.ctx());
            setup_scene(world);
            // The close button saves where the visitor stands first.
            world.set_handle_close(true);
            world.set_vsync(self.settings.vsync);
            world.set_quality(quality_of(self.settings.quality));
            self.stage = Some(self.open(world)?);
        }
        let cpu = std::time::Instant::now();
        let mut stage = self.stage.take().expect("stage");
        if world.take_close_requested() {
            if let Stage::Walking { palace, walker, .. } = &stage {
                self.remember_spot(palace, walker);
            }
            world.request_exit();
        }
        let next = match &mut stage {
            Stage::Loading { corridor, loader, scan, started } => self.loading(world, frame, corridor, loader, scan, *started)?,
            Stage::Walking { palace, walker, rescan, pending, demo } => self.walking(world, frame, palace, walker, rescan, pending, demo)?,
        };
        self.stage = Some(match next {
            Some(n) => n,
            None => stage,
        });
        // PALACE_TIMING=1: every frame that took long, and what the app's
        // own work in it cost (the rest is the engine: drawing, uploads).
        if frame.dt > 0.04 && engine::env::flag("PALACE_TIMING", false) {
            let room = match self.stage.as_ref().expect("stage") {
                Stage::Walking { palace, .. } => palace.node(palace.current).name.clone(),
                Stage::Loading { .. } => "loading".into(),
            };
            eprintln!("TIMING frame {:.0} ms at {:.1} s (app work {:.1} ms), in {room:?}", frame.dt * 1e3, frame.time, cpu.elapsed().as_secs_f64() * 1e3);
        }
        self.draw_fade(frame);
        if let Some(n) = &self.notice {
            frame.ui.text_styled(Anchor::Top, n, 16.0, rgb(255, 190, 170));
        }
        Ok(())
    }

    /// Open from the index when this folder is known, else start the
    /// first-visit scan behind the corridor. A rescan (`opening_fresh`)
    /// always takes the corridor, with a new index.
    fn open(&mut self, world: &mut World) -> EngineResult<Stage> {
        let fresh = std::mem::take(&mut self.opening_fresh);
        let Some(root) = self.root.clone() else {
            let empty = Library { root: PathBuf::new(), media: Vec::new(), unreadable: Vec::new() };
            return self.enter_palace(world, empty, None);
        };
        let known = if fresh {
            None
        } else {
            let index = Index::open(&self.db()).map_err(EngineError::InvalidValue)?;
            Library::from_index(&root, &index).map_err(EngineError::InvalidValue)?
        };
        match known {
            Some(lib) => {
                let rescan = Some(Scan::start(root, self.db(), false)?);
                self.enter_palace(world, lib, rescan)
            }
            None => Ok(Stage::Loading {
                corridor: Corridor::new(),
                loader: Loader::new(self.cache.clone()),
                scan: Scan::start(root, self.db(), fresh)?,
                started: 0.0,
            }),
        }
    }

    /// Open another folder (from the console), at full black: take down
    /// the palace and console, remember the folder, and open it.
    fn switch_to(&mut self, world: &mut World, palace: &mut Palace, folder: PathBuf) -> EngineResult<Stage> {
        palace.clear(world);
        self.map.clear(world);
        if let Some(mut c) = self.console.take() {
            c.clear(world);
        }
        if let Some(mut m) = self.machine.take() {
            m.clear(world);
        }
        self.cache = cache_for(Some(&folder))?;
        self.root = Some(folder.clone());
        self.notice = None;
        self.settings.folder = Some(folder);
        if let Err(e) = self.settings.save_to(&settings::Settings::path()) {
            self.notice = Some(format!("The folder could not be remembered for next time: {e}"));
        }
        self.open(world)
    }

    /// Build (or rebuild) the console in a palace's entrance hall.
    fn raise_console(&mut self, world: &mut World, palace: &Palace) -> EngineResult<()> {
        if let Some(mut c) = self.console.take() {
            c.clear(world);
        }
        self.console_hall = hall_key(palace);
        self.console = Some(console::Console::raise(world, &self.kit, palace, self.root.as_deref())?);
        if let Some(mut m) = self.machine.take() {
            m.clear(world);
        }
        if let Some((at, normal)) = palace.rooms.get(&Tree::ROOT).and_then(|r| r.machine) {
            self.machine = Some(machine::Machine::raise(world, at, normal, &self.settings)?);
        }
        Ok(())
    }

    fn start_pose(&self, palace: &Palace) -> Walker {
        match &self.console {
            Some(c) => {
                let (feet, yaw) = c.stand();
                Walker::new(feet, yaw)
            }
            None => start_pose(palace),
        }
    }

    /// Save where the visitor stands (room, feet, view) when it changed, at
    /// most once a second and on closing. Fixed views and the
    /// demo leave the saved place alone.
    fn remember_spot(&mut self, palace: &Palace, walker: &Walker) {
        if self.view.is_some() || self.demo || self.tour.is_some() {
            return;
        }
        let (Some(folder), Some(room)) = (self.root.clone(), palace.rooms.get(&palace.current)) else { return };
        if palace.is_passing(palace.current) {
            return;
        }
        let at = walker.feet - room.origin;
        let spot = settings::Spot { folder, room: palace.room_key(palace.current), at: at.to_array(), yaw: walker.yaw, pitch: walker.pitch };
        let same = self.settings.last.as_ref().is_some_and(|o| {
            o.folder == spot.folder
                && o.room == spot.room
                && Vec3::from(o.at).distance(at) < 0.25
                && (o.yaw - spot.yaw).abs() < 5.0
                && (o.pitch - spot.pitch).abs() < 5.0
        });
        if same {
            return;
        }
        self.settings.last = Some(spot);
        if let Err(e) = self.settings.save_to(&settings::Settings::path()) {
            self.notice = Some(format!("Your place could not be remembered for next time: {e}"));
        }
    }

    /// Back where the visitor stood when the app closed, if that room is in
    /// this library still (rooms are found by key, so a rescan keeps them).
    fn restore_spot(&mut self, world: &mut World, palace: &mut Palace) -> EngineResult<Option<Walker>> {
        if self.view.is_some() || self.demo || self.tour.is_some() {
            return Ok(None);
        }
        let Some(spot) = self.settings.last.clone() else { return Ok(None) };
        if self.root.as_deref() != Some(spot.folder.as_path()) {
            return Ok(None);
        }
        let Some(node) = palace.node_by_key(&spot.room) else { return Ok(None) };
        if node != Tree::ROOT {
            palace.ensure_around(world, node)?;
        }
        let room = &palace.rooms[&node];
        let feet = room.origin + Vec3::from(spot.at);
        // A room reshaped since: its middle, never outside the walls.
        if !room.contains(feet) {
            return Ok(Some(start_pose_in(palace, node)));
        }
        let mut w = Walker::new(feet, spot.yaw);
        w.pitch = spot.pitch.clamp(-80.0, 80.0);
        Ok(Some(w))
    }

    fn enter_palace(&mut self, world: &mut World, lib: Library, rescan: Option<Scan>) -> EngineResult<Stage> {
        if let (true, Some(root)) = (lib.media.is_empty(), &self.root) {
            self.notice = Some(match lib.unreadable.first() {
                None => format!("No photos or videos found in {}", root.display()),
                Some((_, why)) => format!("No photo or video could be read in {}: {why}", root.display()),
            });
        }
        let mut palace = Box::new(Palace::new(lib, self.cache.clone(), self.props.clone()));
        palace.ensure_around(world, Tree::ROOT)?;
        self.raise_console(world, &palace)?;
        self.map.clear(world);
        self.map.set_points(&palace);
        let walker = match self.restore_spot(world, &mut palace)? {
            Some(w) => w,
            None => self.start_pose(&palace),
        };
        let demo = self.demo.then(Demo::default);
        Ok(Stage::Walking { palace, walker, rescan, pending: None, demo })
    }

    fn loading(
        &mut self,
        world: &mut World,
        frame: &Frame,
        corridor: &mut Corridor,
        loader: &mut Loader,
        scan: &mut Scan,
        started: f32,
    ) -> EngineResult<Option<Stage>> {
        let found: Vec<Media> = scan.found.lock().expect("found lock").clone();
        // PALACE_BLANK=1: plain panels only (see Palace::update_pictures).
        let hang: &[Media] = if engine::env::flag("PALACE_BLANK", false) { &[] } else { &found };
        corridor.update(world, frame.dt, hang, self.root.as_deref().unwrap_or(std::path::Path::new("")), loader)?;
        if self.demo {
            loader.wait_idle();
        }
        let (eye, yaw, pitch) = corridor.eye(frame.time);
        world.set_taa(true);
        world.look_first_person(eye, yaw, pitch);
        let read = scan.progress.load(Ordering::Relaxed);
        let what = if scan.fresh { "Rescan, reading every file again" } else { "Reading your library" };
        frame.ui.text_styled(Anchor::Bottom, format!("{what}: {read} files, {} pictures so far", found.len()), 18.0, rgb(240, 226, 200));
        if let Some(root) = &self.root {
            frame.ui.text_styled(Anchor::Bottom, root.display().to_string(), 14.0, rgb(170, 160, 150));
        }
        world.report("loading_files_read", read);
        // The demo stays in the corridor long enough to be seen.
        let min_time = if self.demo { 6.0 } else { 0.0 };
        if self.fade.is_none() && frame.time - started >= min_time {
            if let Some(result) = scan.take() {
                // A folder that cannot be read at all opens an empty hall
                // that says why; the console chooses another.
                let lib = result.unwrap_or_else(|e| {
                    let root = self.root.clone().unwrap_or_default();
                    Library { unreadable: vec![(root.clone(), e)], root, media: Vec::new() }
                });
                if scan.fresh {
                    // Say what the rescan did, on screen and in the cache folder's scan.log.
                    let line = format!(
                        "Rescan: new index, {} files looked at, {} pictures read anew, {} unreadable, in {:.1} s",
                        scan.progress.load(Ordering::Relaxed),
                        found.len(),
                        lib.unreadable.len(),
                        scan.started.elapsed().as_secs_f32()
                    );
                    let log = self.cache.join("scan.log");
                    let old = std::fs::read_to_string(&log).unwrap_or_default();
                    let _ = std::fs::write(&log, format!("{old}{line}\n"));
                    self.rescan_report = Some((line, 12.0));
                }
                self.fade = Some(Fade { t: 0.0, swapped: false });
                self.pending_first = Some(lib);
            }
        }
        if let Some(f) = &mut self.fade {
            f.t += frame.dt;
            if !f.swapped && f.t >= FADE {
                f.swapped = true;
                corridor.clear(world, loader);
                let lib = self.pending_first.take().expect("library to enter");
                return self.enter_palace(world, lib, None).map(Some);
            }
        }
        Ok(None)
    }

    #[allow(clippy::too_many_arguments)]
    fn walking(
        &mut self,
        world: &mut World,
        frame: &Frame,
        palace: &mut Palace,
        walker: &mut Walker,
        rescan: &mut Option<Scan>,
        pending: &mut Option<Library>,
        demo: &mut Option<Demo>,
    ) -> EngineResult<Option<Stage>> {
        if let Some(f) = &mut self.fade {
            f.t += frame.dt;
            if !f.swapped && f.t >= FADE {
                f.swapped = true;
                if let Some(folder) = self.opening.take() {
                    return self.switch_to(world, palace, folder).map(Some);
                }
                if std::mem::take(&mut self.going_home) {
                    palace.stop_video(world);
                    self.editor.set_on(world, false);
                    palace.ensure_around(world, Tree::ROOT)?;
                    let hall_at = hall_key(palace);
                    if hall_at != self.console_hall {
                        self.raise_console(world, palace)?;
                    }
                    *walker = self.start_pose(palace);
                }
                if let Some(lib) = pending.take() {
                    // A changed library: rebuild from the entrance hall.
                    palace.clear(world);
                    *palace = Palace::new(lib, self.cache.clone(), self.props.clone());
                    palace.ensure_around(world, Tree::ROOT)?;
                    self.raise_console(world, palace)?;
                    self.map.clear(world);
                    self.map.set_points(palace);
                    *walker = self.start_pose(palace);
                }
            }
        }
        // The background rescan of a known folder.
        if let Some(scan) = rescan {
            if let Some(result) = scan.take() {
                *rescan = None;
                match result {
                    Ok(lib) if !lib.same_as(&palace.lib) => *pending = Some(lib),
                    Ok(_) => {}
                    Err(e) => self.notice = Some(format!("Could not look for changes: {e}")),
                }
            }
        }
        // Swap a changed library in while standing in the hall.
        if pending.is_some() && self.fade.is_none() && palace.current == Tree::ROOT && !walker.focused() {
            self.fade = Some(Fade { t: 0.0, swapped: false });
        }

        if let Some(v) = self.view {
            if !self.view_set {
                self.view_set = true;
                stage_view(world, frame, palace, walker, &mut self.editor, v)?;
                if v == View::Hall {
                    *walker = self.start_pose(palace);
                    walker.turn(0.0, -18.0);
                }
            }
            // PALACE_HALL_EDIT=1 (verify runs, view hall): at 3 s the wall
            // ahead is pushed out twice, then pulled in three times.
            if v == View::Hall && engine::env::flag("PALACE_HALL_EDIT", false) {
                let steps = [3.0f32, 3.5, 4.5, 5.0, 5.5];
                if let Some(k) = steps.iter().position(|&t| frame.time > t && frame.time - frame.dt <= t) {
                    let (eye, (yaw, pitch)) = (walker.eye(), walker.view());
                    let look = Vec3::new(
                        yaw.to_radians().sin() * pitch.to_radians().cos(),
                        pitch.to_radians().sin(),
                        yaw.to_radians().cos() * pitch.to_radians().cos(),
                    );
                    if k == 0 {
                        self.editor.set_on(world, true);
                        let shape = palace.shape_of(palace.current);
                        let flat = Vec3::new(look.x, 0.0, look.z).normalize();
                        self.editor.selected = edit::pick(&shape, eye - palace.rooms[&palace.current].origin, flat).map(|h| h.0).into_iter().collect();
                        world.report("hall_edit_picked", format!("{:?}", self.editor.selected));
                    }
                    let flat = Vec3::new(look.x, 0.0, look.z).normalize();
                    let r = self.editor.nudge(world, palace, walker.feet, eye, flat, k < 2, edit::STEP, frame.time)?;
                    world.report(format!("hall_edit_{k}"), r.err().unwrap_or_else(|| "ok".into()));
                }
            }
            match (v, std::env::var("PALACE_SWEEP").as_deref()) {
                (View::Door, Ok("walk")) if frame.time > 1.0 => {
                    let (yaw, _) = walker.view();
                    walker.walk(Camera::facing_xz(yaw), 0.25, frame.dt, &[]);
                }
                (View::Door, Ok("turn")) if frame.time > 1.0 => {
                    walker.turn(-30.0 * frame.dt, 0.0);
                    walker.walk(Vec3::ZERO, 0.0, frame.dt, &[]);
                }
                _ => walker.walk(Vec3::ZERO, 0.0, frame.dt, &[]),
            }
        } else {
            let desk = if palace.current == Tree::ROOT {
                let mut d = self.console.as_ref().map(|c| c.walls()).unwrap_or_default();
                d.extend(self.machine.as_ref().map(|m| m.walls()).unwrap_or_default());
                d
            } else if palace.is_map_hall(palace.current) {
                self.map.solids()
            } else {
                Vec::new()
            };
            match demo {
                Some(d) => d.drive(world, frame, palace, walker, &mut self.editor, self.console.as_mut())?,
                None => {
                    let pace = (self.settings.walk_speed, self.settings.look_speed);
                    if let Some(i) = drive(world, frame, palace, walker, self.editor.on, &desk, pace) {
                        palace.toggle_video(world, i)?;
                    }
                }
            }
        }
        // Through a door: the portal moves the eye to the room beyond.
        let mut eye = walker.eye();
        let mut yaw = walker.yaw;
        if world.travel(&mut eye, &mut yaw).is_some() {
            walker.teleported(eye, yaw);
        }
        if let Some(room) = palace.room_at(walker.feet) {
            if room != palace.current {
                palace.ensure_around(world, room)?;
            }
        }
        // The entrance hall built again (after a walk far off): the console follows.
        // Taken down with it (else the console, its door emblems and the
        // settings machine stood on in whatever room was built in the hall's
        // place: Arnd found the console in a December gallery).
        let hall_at = hall_key(palace);
        if hall_at != self.console_hall {
            if hall_at.is_some() {
                self.raise_console(world, palace)?;
            } else {
                if let Some(mut c) = self.console.take() {
                    c.clear(world);
                }
                if let Some(mut m) = self.machine.take() {
                    m.clear(world);
                }
                self.console_hall = None;
            }
        }
        if let Some((t, k)) = self.tour.as_mut() {
            *t += frame.dt;
            if *t >= 2.0 {
                *t = 0.0;
                *k += 1;
                let order: Vec<usize> = (0..palace.tree.nodes.len()).filter(|&n| !palace.is_map_hall(n)).take(16).collect();
                match order.get(*k) {
                    Some(&next) => {
                        let t0 = std::time::Instant::now();
                        palace.ensure_around(world, next)?;
                        *walker = start_pose_in(palace, next);
                        eprintln!(
                            "TIMING tour: into {:?} ({} pictures), {:.1} ms",
                            palace.node(next).name,
                            palace.node(next).items.len(),
                            t0.elapsed().as_secs_f64() * 1e3
                        );
                    }
                    None => world.request_exit(),
                }
            }
        }
        // Home: the brass medallion (or the Home key) away from the hall.
        // (Shown in the Back view too, for its screenshot.)
        if matches!(self.view, None | Some(View::Back)) && demo.is_none() && palace.current != Tree::ROOT && self.fade.is_none() {
            let home = hud::home_button(frame.ui.ctx()) || frame.ui.ctx().input(|i| i.key_pressed(egui::Key::Home));
            if home {
                self.going_home = true;
                self.fade = Some(Fade { t: 0.0, swapped: false });
            }
        }
        // The version under the medallion; a click shows what's new.
        if matches!(self.view, None | Some(View::Back) | Some(View::News)) && demo.is_none() {
            if hud::whats_new_button(frame.ui.ctx()) {
                self.whats_new = !self.whats_new;
            }
            if self.view == Some(View::News) {
                self.whats_new = true;
            }
            hud::whats_new(frame.ui.ctx(), &mut self.whats_new);
        }
        self.spot_clock += frame.dt;
        if self.spot_clock >= 1.0 && self.fade.is_none() {
            self.spot_clock = 0.0;
            self.remember_spot(palace, walker);
        }
        palace.tick_lights(world, frame.dt)?;
        let (yaw, pitch) = walker.view();
        let eye = walker.eye();
        // Standing before a picture (the glide done) the view is still and
        // every edge in it runs level or plumb, so TAA has nothing to smooth;
        // its jitter only made hard edges (mat against the frame's lip,
        // a video against its mat) flip between rows every frame (Arnd:
        // "when closed in on a video, the painted video borders flicker").
        world.set_taa(!walker.resting());
        world.look_first_person(eye, yaw, pitch);

        let focal_px = frame.height as f32 * 0.5 / (FOV.to_radians() * 0.5).tan();
        palace.update_pictures(world, eye, focal_px, demo.is_some() || self.view.is_some())?;
        palace.tick_video(world, frame.dt)?;
        self.editor.frame(world, frame, palace, walker.feet, eye)?;
        // The map hall: zoom, obelisks, their doors.
        let map_free = !self.editor.on && !walker.focused() && self.fade.is_none();
        self.map.frame(world, frame, palace, walker.feet, map_free)?;
        // The console works only in the entrance hall, and not while shaping it.
        if let Some(c) = self.console.as_mut() {
            let free = palace.current == Tree::ROOT && !self.editor.on && !walker.focused() && self.fade.is_none();
            let readings = console::Readings { pictures: palace.lib.media.len(), working: rescan.is_some() || pending.is_some() };
            match c.frame(world, frame, &self.kit, &readings, free)? {
                Some(console::Action::Open(folder)) if self.fade.is_none() => {
                    self.opening = Some(folder);
                    self.fade = Some(Fade { t: 0.0, swapped: false });
                }
                Some(console::Action::Rescan) if self.fade.is_none() => {
                    // Like the first visit: fade, a new index, the corridor while every file is read.
                    self.opening = self.root.clone();
                    self.opening_fresh = true;
                    self.fade = Some(Fade { t: 0.0, swapped: false });
                }
                _ => {}
            }
        }
        // The settings machine, beside the console.
        if let Some(m) = self.machine.as_mut() {
            let free = palace.current == Tree::ROOT && !self.editor.on && !walker.focused() && self.fade.is_none();
            let changed = m.frame(world, frame, &self.kit, &mut self.settings, free)?;
            if changed.any {
                world.set_vsync(self.settings.vsync);
                world.set_quality(quality_of(self.settings.quality));
            }
            if changed.save {
                if let Err(e) = self.settings.save_to(&settings::Settings::path()) {
                    self.notice = Some(format!("The settings could not be saved: {e}"));
                }
            }
        }
        settings::set_video_volume(self.settings.video_volume);
        let levels = (self.settings.picture_lights, self.settings.room_lights);
        if palace.light_levels != levels {
            palace.set_light_levels(world, levels.0, levels.1)?;
        }
        if let Some(n) = &palace.notice {
            frame.ui.text_styled(Anchor::Top, n, 15.0, rgb(255, 190, 170));
        }

        // HUD.
        let node = palace.node(palace.current);
        frame.ui.text_styled(Anchor::TopLeft, &node.name, 22.0, rgb(250, 238, 210));
        frame.ui.text_styled(Anchor::TopLeft, format!("{} pictures here", node.items.len()), 14.0, rgb(200, 190, 175));
        if let Some((first, why)) = palace.lib.unreadable.first() {
            let line = format!("{} files or folders could not be read: {} ({why})", palace.lib.unreadable.len(), first.display());
            frame.ui.text_styled(Anchor::TopLeft, line, 14.0, rgb(255, 170, 150));
        }
        if palace.stats.no_poster > 0 {
            let why = palace.stats.no_poster_why.as_deref().unwrap_or("");
            frame.ui.text_styled(Anchor::TopLeft, format!("{} videos show no picture: {why}", palace.stats.no_poster), 14.0, rgb(255, 170, 150));
        }
        let loading = palace.loader.pending();
        if loading > 0 {
            frame.ui.text_styled(Anchor::TopRight, format!("Loading {loading} pictures"), 14.0, rgb(190, 180, 165));
        }
        if rescan.is_some() {
            frame.ui.text_styled(Anchor::TopRight, "Looking for changes...", 14.0, rgb(190, 180, 165));
        }
        if let Some((line, left)) = &mut self.rescan_report {
            frame.ui.text_styled(Anchor::TopRight, line.as_str(), 14.0, rgb(240, 220, 170));
            *left -= frame.dt;
            if *left <= 0.0 {
                self.rescan_report = None;
            }
        }
        if pending.is_some() {
            frame.ui.text_styled(Anchor::TopRight, "Your library changed: it updates when you are back in the entrance hall", 14.0, rgb(240, 220, 170));
        }
        if !self.editor.on {
            if walker.focused() {
                frame.ui.text_styled(Anchor::Bottom, "Click or move to step back", 16.0, rgb(232, 222, 205));
            } else if self.root.is_none() {
                frame.ui.text_styled(
                    Anchor::Bottom,
                    "Choose your pictures at the console: the cranks (or the mouse wheel) turn the drum both ways, click the front plate to look inside a folder, pull the lever to open it",
                    16.0,
                    rgb(240, 222, 180),
                );
            } else {
                self.hints.draw(frame, "WASD walk, Shift faster, right mouse look, click a picture to look closely, Tab to shape this room");
            }
        }

        let s = &palace.stats;
        world.report("room", node.name.clone());
        world.report("rooms_built", palace.rooms.len());
        world.report("media", palace.lib.media.len());
        world.report("shown_small", s.small);
        world.report("shown_large", s.large);
        world.report("shown_full", s.full);
        world.report("failed", s.failed);
        let over = world.occlusion_stats().doorways_over_budget;
        self.most_over_budget = self.most_over_budget.max(over);
        world.report("doorways_over_budget_most", self.most_over_budget);
        if self.zfight == Some(false) && frame.time >= 1.0 {
            self.zfight = Some(true);
            zfight_scan(world, &self.cache);
        }
        let lamps = world.lamps().count();
        self.most_lamps = self.most_lamps.max(lamps);
        world.report("lamps_most", self.most_lamps);
        world.check("lamps stay within the 256 the Engine lights", lamps <= 256);
        world.check("eye is finite", eye.is_finite());
        world.check("visitor is inside a room", palace.room_at(walker.feet).is_some());
        Ok(None)
    }

    fn draw_fade(&mut self, frame: &Frame) {
        let Some(f) = &self.fade else { return };
        // Down to black, then back up.
        let a = if f.t < FADE { f.t / FADE } else { 1.0 - (f.t - FADE) / FADE };
        if f.t >= 2.0 * FADE {
            self.fade = None;
            return;
        }
        let a = (a.clamp(0.0, 1.0) * 255.0) as u8;
        let ctx = frame.ui.ctx();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("fade"))).rect_filled(
            ctx.screen_rect(),
            0.0,
            egui::Color32::from_black_alpha(a),
        );
    }
}

/// Every place where two surfaces lie within 1 cm of each other in the built
/// rooms (they flicker as the camera moves): printed, written to
/// `zfight.txt` in the cache folder, and a failed check in a verify run.
fn zfight_scan(world: &mut World, cache: &std::path::Path) {
    let scan = WorldScan { options: engine::zfight::Options { gap: 0.01, ..engine::zfight::Options::ground_at(0.0) }, ..Default::default() };
    let report = world.find_z_fighting_with(&scan);
    let text = report.summary(80);
    println!("{text}");
    let _ = std::fs::write(cache.join("zfight.txt"), &text);
    world.report("zfight_pairs", report.fighting().count());
    world.report("zfight_doubled", report.doubled().count());
    world.check("no z-fighting in the rooms", report.is_clean());
}

/// The engine's quality for the settings machine's dial (0 low .. 2 high).
fn quality_of(stop: u8) -> Quality {
    match stop {
        0 => Quality::Low,
        1 => Quality::Medium,
        _ => Quality::High,
    }
}

fn setup_scene(world: &mut World) {
    world.set_physical_sky(None);
    world.set_clear_color(rgb(0, 0, 0));
    world.set_sun(Vec3::new(0.2, -1.0, 0.1), 0.04);
    world.set_sun_color(Vec3::ZERO);
    world.set_camera_lens(FOV, 0.05);
    // One room deep through a doorway: the rooms beyond it are not built,
    // and deeper views only see this room again through the door back,
    // which costs the engine three views per doorway per level.
    world.set_portal_recursion(1);
    // The look of a gallery at night: lamplight on deep walls, a cool fill in
    // the shadows, grime in the corners and wear on the edges, and an eye
    // that settles as one walks from a bright hall into a darker room.
    if let Ok(w) = Weathering::new(0.25, 0.55) {
        world.set_weathering(w);
    }
    world.set_eye_adaptation(EyeAdaptation::default().compensation(-0.2).ok());
    let _ = world.set_color_grade(ColorGrade {
        contrast: 1.08,
        saturation: 1.06,
        temperature: 0.04,
        shadows: Vec3::new(0.9, 0.95, 1.06),
        highlights: Vec3::new(1.03, 1.0, 0.96),
        vignette: 0.28,
        ..ColorGrade::default()
    });
}

/// Stand in the middle of the entrance hall facing its first door.
fn start_pose(palace: &Palace) -> Walker {
    start_pose_in(palace, Tree::ROOT)
}

/// The entrance hall as built now: origin, floor and height.
fn hall_key(palace: &Palace) -> Option<(Vec3, Vec<Vec2>, f32)> {
    palace.rooms.get(&Tree::ROOT).map(|r| (r.origin, r.plan.floor.clone(), r.plan.height))
}

/// Stand in the middle of a built room facing its first door.
fn start_pose_in(palace: &Palace, node: usize) -> Walker {
    let room = &palace.rooms[&node];
    let (lo, hi) = room.plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let c = (lo + hi) * 0.5;
    let feet = room.origin + Vec3::new(c.x, 0.0, c.y);
    let yaw = room.doors.first().map_or(0.0, |d| palace::yaw_of(d.at - feet));
    Walker::new(feet, yaw)
}

/// Put the visitor at the pose of a fixed view (see [`View`]).
fn stage_view(world: &mut World, frame: &Frame, palace: &mut Palace, walker: &mut Walker, editor: &mut editor::Editor, view: View) -> EngineResult<()> {
    if view == View::Hall || view == View::News {
        *walker = start_pose(palace);
        walker.turn(32.0, 5.0);
        return Ok(());
    }
    if view == View::Door {
        let room = &palace.rooms[&Tree::ROOT];
        if let Some(d) = room.doors.iter().find(|d| d.portal.is_some()) {
            let back = if std::env::var("PALACE_SWEEP").as_deref() == Ok("turn") { 0.03 } else { 0.5 };
            *walker = Walker::new(d.at + d.normal * back, palace::yaw_of(-d.normal));
        }
        return Ok(());
    }
    if view == View::Machine {
        let Some((at, normal)) = palace.rooms.get(&Tree::ROOT).and_then(|r| r.machine) else {
            return Err(EngineError::InvalidValue("PALACE_VIEW=machine: the entrance hall has no settings machine".into()));
        };
        let back: f32 = std::env::var("PALACE_MACHINE_BACK").ok().and_then(|v| v.parse().ok()).unwrap_or(4.4);
        *walker = Walker::new(at + normal * back, palace::yaw_of(-normal));
        walker.turn(0.0, 2.0);
        return Ok(());
    }
    if view == View::Map {
        let Some(node) = (0..palace.tree.nodes.len()).find(|&n| palace.is_map_hall(n)) else {
            return Err(EngineError::InvalidValue("PALACE_VIEW=map: the library has no Places wing".into()));
        };
        palace.ensure_around(world, node)?;
        let room = &palace.rooms[&node];
        let (lo, hi) = room.plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let c = (lo + hi) * 0.5;
        // PALACE_MAP_BACK: how far south of the middle (default 11.5 m).
        let back: f32 = std::env::var("PALACE_MAP_BACK").ok().and_then(|v| v.parse().ok()).unwrap_or(11.5);
        // PALACE_MAP_YAW: which way to look (default 0, north on the map).
        let yaw: f32 = std::env::var("PALACE_MAP_YAW").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let ahead = Vec3::new(yaw.to_radians().sin(), 0.0, yaw.to_radians().cos());
        let feet = room.origin + Vec3::new(c.x, 0.0, c.y) - ahead * back;
        *walker = Walker::new(feet, yaw);
        walker.turn(0.0, std::env::var("PALACE_MAP_PITCH").ok().and_then(|v| v.parse().ok()).unwrap_or(-22.0));
        return Ok(());
    }
    if view == View::HallWide {
        let room = &palace.rooms[&Tree::ROOT];
        let (lo, hi) = room.plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let size = hi - lo;
        let feet = room.origin + Vec3::new(lo.x + size.x * 0.12, 0.0, lo.y + size.y * 0.12);
        let aim = room.origin + Vec3::new(hi.x - size.x * 0.25, 0.0, hi.y);
        *walker = Walker::new(feet, palace::yaw_of(aim - feet));
        walker.turn(0.0, 12.0);
        return Ok(());
    }
    if view == View::Video {
        let videos: std::collections::HashSet<usize> = (0..palace.lib.media.len()).filter(|&m| palace.lib.media[m].kind == Kind::Video).collect();
        let is_video = |m: usize| videos.contains(&m);
        let Some(node) = (0..palace.tree.nodes.len()).find(|&n| palace.node(n).items.iter().any(|&m| is_video(m))) else {
            return Err(EngineError::InvalidValue("PALACE_VIEW=video: the library has no videos".into()));
        };
        palace.ensure_around(world, node)?;
        let room = &palace.rooms[&node];
        let Some(i) = room.pictures.iter().position(|p| is_video(p.media)) else { return Ok(()) };
        let p = &room.pictures[i];
        let feet = Vec3::new(p.center.x, 0.0, p.center.z) + p.normal * 2.5;
        *walker = Walker::new(feet, palace::yaw_of(-p.normal));
        walker.look_at(p.center, p.normal, p.h, p.w, FOV, frame.aspect);
        if engine::env::flag("PALACE_VIDEO_PLAY", false) {
            palace.toggle_video(world, i)?;
        }
        return Ok(());
    }
    // The fullest gallery, seen along its long wall from near one end.
    let node = (0..palace.tree.nodes.len()).max_by_key(|&n| palace.node(n).items.len()).unwrap_or(Tree::ROOT);
    palace.ensure_around(world, node)?;
    let room = &palace.rooms[&node];
    let (lo, hi) = room.plan.floor.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let size = hi - lo;
    let feet = room.origin + Vec3::new(lo.x + size.x * 0.2, 0.0, lo.y + size.y * 0.62);
    let aim = room.origin + Vec3::new(hi.x - size.x * 0.1, 0.0, lo.y);
    *walker = Walker::new(feet, palace::yaw_of(aim - feet));
    walker.turn(0.0, 6.0);
    match view {
        View::Back => {
            let room = &palace.rooms[&node];
            if let Some(d) = room.doors.first() {
                let mut back = 7.0;
                while back > 2.0 && !room.contains(d.at + d.normal * back) {
                    back -= 0.5;
                }
                *walker = Walker::new(d.at + d.normal * back, palace::yaw_of(-d.normal));
                walker.turn(0.0, 8.0);
            }
        }
        View::Closeup => {
            if let Some(p) = palace.rooms[&node].pictures.get(3).or(palace.rooms[&node].pictures.first()) {
                walker.look_at(p.center, p.normal, p.h, p.w, FOV, frame.aspect);
            }
        }
        View::Title => {
            // The room's name, seen from across the room.
            if let Some((mid, n)) = palace.rooms[&node].title {
                let room = &palace.rooms[&node];
                let mut back = 8.0;
                while back > 2.0 && !room.contains(mid + n * back) {
                    back -= 0.5;
                }
                let feet = Vec3::new(mid.x, 0.0, mid.z) + n * (back - 0.6);
                *walker = Walker::new(feet, palace::yaw_of(-n));
                let up = (mid.y - walker.eye().y).atan2(back).to_degrees();
                walker.turn(0.0, up * 0.8);
            }
        }
        View::Edit => {
            editor.set_on(world, true);
            let shape = palace.shape_of(node);
            let (yaw, pitch) = walker.view();
            let dir = Vec3::new(yaw.to_radians().sin() * pitch.to_radians().cos(), pitch.to_radians().sin(), yaw.to_radians().cos() * pitch.to_radians().cos());
            if let Some((part, _, _)) = edit::pick(&shape, walker.eye() - palace.rooms[&node].origin, dir) {
                editor.selected = vec![part];
            }
        }
        _ => {}
    }
    Ok(())
}

/// The visitor's own input. Returns a video in the current room to play,
/// pause or go on with (`Palace::toggle_video`).
/// `pace`: walk and turn speed from the settings machine (times the usual).
fn drive(world: &World, frame: &Frame, palace: &Palace, walker: &mut Walker, editing: bool, desk: &[(Vec2, Vec2)], pace: (f32, f32)) -> Option<usize> {
    let input = &frame.input;
    let wish = input.move_dir_xz(walker.yaw);
    let video = |i: usize| palace.current_picture(Some(i)).is_some_and(|p| palace.lib.media[p.media].kind == Kind::Video);
    if walker.focused() {
        // Looking closely at a video, a click on it plays or pauses it.
        if input.mouse_clicked(MouseButton::Left) && wish.length_squared() == 0.0 {
            let (origin, dir) = world.cursor_ray(frame);
            if let Some(i) = palace.pick(origin, dir).filter(|&i| video(i)) {
                walker.walk(Vec3::ZERO, 0.0, frame.dt, &[]);
                return Some(i);
            }
        }
        if wish.length_squared() > 0.0 || input.mouse_clicked(MouseButton::Left) || input.mouse_clicked(MouseButton::Right) {
            walker.leave_focus();
        }
        walker.walk(Vec3::ZERO, 0.0, frame.dt, &[]);
        return None;
    }
    if input.mouse_down(MouseButton::Right) {
        let d = input.mouse_delta();
        walker.turn_eased(-d.x * 0.15 * pace.1, -d.y * 0.15 * pace.1);
    }
    walker.turn_eased(-input.yaw_sign() * 70.0 * pace.1 * frame.dt, 0.0);
    walker.ease_turn(frame.dt);
    let speed = if input.down(Key::Shift) { BRISK } else { WALK } * pace.0;
    let mut walls = palace.walls();
    walls.extend_from_slice(desk);
    walker.walk(wish, speed, frame.dt, &walls);
    // While shaping the room a click selects (editor.rs) instead.
    if input.mouse_clicked(MouseButton::Left) && !editing {
        let (origin, dir) = world.cursor_ray(frame);
        let i = palace.pick(origin, dir);
        if let Some(p) = palace.current_picture(i) {
            walker.look_at(p.center, p.normal, p.h, p.w, FOV, frame.aspect);
            // A video starts as one goes up to it (one playing goes on).
            if palace.playing() != Some(p.media) {
                return i.filter(|&i| video(i));
            }
        }
    }
    None
}

/// A scripted visit for verify runs: stand in the hall, walk through the
/// first door, go up to a picture and look at it closely, then shape the
/// room: push the picture's wall out, give it new finishes, make a nook,
/// raise the ceiling and undo that.
#[derive(Default)]
struct Demo {
    phase: u32,
    t: f32,
    /// The room the walk through the door started in.
    from: usize,
    /// Edit steps done so far, and what they need to remember.
    step: u32,
    /// The name drum's facing entry before the demo turned it.
    sel0: usize,
    wall: Option<edit::Part>,
    area0: f32,
    corners0: usize,
    height0: f32,
}

fn floor_area(s: &edit::Shape) -> f32 {
    s.area()
}

impl Demo {
    fn drive(
        &mut self,
        world: &mut World,
        frame: &Frame,
        palace: &mut Palace,
        walker: &mut Walker,
        editor: &mut editor::Editor,
        mut console: Option<&mut console::Console>,
    ) -> EngineResult<()> {
        self.t += frame.dt;
        world.report("demo_phase", self.phase);
        let room = &palace.rooms[&palace.current];
        let desk = match (&console, palace.current == Tree::ROOT) {
            (Some(c), true) => Some(c.walls()),
            _ => None,
        };
        match self.phase {
            0 => {
                walker.walk(Vec3::ZERO, 0.0, frame.dt, &palace.walls());
                // Turn the name drum a plate on; the lever is left alone (it
                // would open another folder).
                if let Some(c) = console.as_mut() {
                    if self.t > 0.5 && self.step == 0 {
                        self.step = 1;
                        self.sel0 = c.browser.sel;
                        let n = c.browser.entries.len();
                        c.face_entry(if self.sel0 + 1 < n { self.sel0 + 1 } else { self.sel0.saturating_sub(1) });
                    }
                    if self.t > 1.9 && self.step == 1 {
                        self.step = 0;
                        world.check("the name drum turns", c.browser.entries.len() < 2 || c.browser.sel != self.sel0);
                    }
                }
                if self.t > 2.0 {
                    self.phase = 1;
                    self.from = palace.current;
                }
            }
            1 => {
                // Through the first door that leads on.
                let Some(d) = room.doors.iter().find(|d| d.portal.is_some() && Some(d.target) != palace.node(palace.current).parent) else {
                    self.phase = 2;
                    return Ok(());
                };
                let mut goal = d.at - d.normal * 1.5;
                if let Some(w) = &desk {
                    goal = detour(walker.feet, goal, w);
                }
                steer(walker, goal, frame.dt, palace, desk.as_deref().unwrap_or(&[]));
                if palace.current != self.from {
                    // On through the next door until a room has pictures
                    // (the entrance hall opens into the wings' halls).
                    self.from = palace.current;
                    if !palace.node(palace.current).items.is_empty() {
                        self.phase = 2;
                    }
                    self.t = 0.0;
                }
            }
            2 => {
                let Some(p) = room.pictures.first() else {
                    self.phase = 9;
                    return Ok(());
                };
                let goal = p.center + p.normal * 3.0;
                steer(walker, Vec3::new(goal.x, 0.0, goal.z), frame.dt, palace, &[]);
                let flat = Vec2::new(walker.feet.x - goal.x, walker.feet.z - goal.z);
                if flat.length() < 0.3 || self.t > 25.0 {
                    walker.look_at(p.center, p.normal, p.h, p.w, FOV, frame.aspect);
                    self.phase = 3;
                    self.t = 0.0;
                }
            }
            3 => {
                walker.walk(Vec3::ZERO, 0.0, frame.dt, &[]);
                // With PALACE_BLANK no picture loads at all, so there is no tier to check.
                if self.t > 1.5 && !engine::env::flag("PALACE_BLANK", false) {
                    world.check("a picture seen up close shows at full resolution", palace.stats.full > 0);
                }
                if self.t > 3.0 {
                    walker.leave_focus();
                    self.phase = 4;
                    self.t = 0.0;
                    world.report("demo_edit_frame", (frame.time * 60.0).round() as i64);
                }
            }
            4 => self.edit(world, frame, palace, walker, editor)?,
            _ => walker.walk(Vec3::ZERO, 0.0, frame.dt, &palace.walls()),
        }
        Ok(())
    }

    /// The editing part of the demo, one step at a time.
    fn edit(&mut self, world: &mut World, frame: &Frame, palace: &mut Palace, walker: &mut Walker, editor: &mut editor::Editor) -> EngineResult<()> {
        walker.walk(Vec3::ZERO, 0.0, frame.dt, &palace.walls());
        let Some(p) = palace.rooms[&palace.current].pictures.first() else { return Ok(()) };
        let center = p.center;
        // Face the picture's wall, a little up, from a few steps back.
        if !walker.focused() {
            let want = palace::yaw_of(center - walker.feet);
            let diff = (want - walker.yaw + 540.0).rem_euclid(360.0) - 180.0;
            walker.turn(diff.clamp(-60.0 * frame.dt, 60.0 * frame.dt), (8.0 - walker.pitch).clamp(-20.0 * frame.dt, 20.0 * frame.dt));
        }
        let (feet, eye, now) = (walker.feet, walker.eye(), frame.time);
        let schedule = [2.0f32, 2.5, 2.9, 3.3, 4.0, 4.5, 5.5, 6.0, 6.4, 7.0, 7.3, 8.5, 9.5];
        if self.step as usize >= schedule.len() || self.t < schedule[self.step as usize] {
            return Ok(());
        }
        let step = self.step;
        self.step += 1;
        let shape = palace.shape_of(palace.current);
        let origin = palace.rooms[&palace.current].origin;
        match step {
            0 => {
                editor.set_on(world, true);
                self.area0 = floor_area(&shape);
                self.corners0 = shape.floor.len();
                self.height0 = shape.height;
                self.wall = edit::pick(&shape, eye - origin, (center - eye).normalize()).map(|h| h.0);
                world.report("demo_edit_picked", format!("{:?}", self.wall));
                editor.selected = self.wall.into_iter().collect();
            }
            1..=3 => {
                let r = editor.nudge(world, palace, feet, eye, (center - eye).normalize(), true, edit::STEP, now)?;
                refused(world, "wall", r);
            }
            4 => {
                world.check("pushing a wall away grows the room", floor_area(&shape) > self.area0 + 1.0);
                let r = editor.set_finish(world, palace, feet, build::Surface::Walls, "Oxblood plaster", now)?;
                refused(world, "walls_finish", r);
            }
            5 => {
                let r = editor.set_finish(world, palace, feet, build::Surface::Floor, "Oak boards", now)?;
                refused(world, "floor_finish", r);
            }
            6 => {
                // A nook beside the picture, wherever the wall has room.
                let Some(edit::Part::Wall(e)) = editor.selected.first().copied().or(self.wall) else { return Ok(()) };
                let len = shape.edge_len(e);
                let mut made = Err("no stretch tried".to_string());
                let mut from = 0.5;
                while from + 2.4 < len && made.is_err() {
                    editor.selected = vec![edit::Part::Stretch { edge: e, from, to: from + 2.4 }];
                    made = editor.nudge(world, palace, feet, eye, (center - eye).normalize(), true, edit::STEP, now)?;
                    from += 1.0;
                }
                refused(world, "nook", made);
            }
            7 | 8 => {
                let r = editor.nudge(world, palace, feet, eye, (center - eye).normalize(), true, edit::STEP, now)?;
                refused(world, "nook_deeper", r);
            }
            9 => {
                world.check("a nook adds corners", shape.floor.len() >= self.corners0 + 4);
                editor.selected = vec![edit::Part::Ceiling];
                let r = editor.nudge(world, palace, feet, eye, Vec3::Y, true, edit::STEP, now)?;
                refused(world, "ceiling", r);
            }
            10 => {
                let r = editor.nudge(world, palace, feet, eye, Vec3::Y, true, edit::STEP, now)?;
                refused(world, "ceiling", r);
            }
            11 => {
                world.check("the ceiling went up", shape.height > self.height0 + 0.9);
                editor.undo_step(world, palace, feet, now)?;
            }
            _ => {
                world.check("undo puts the ceiling back", (shape.height - self.height0).abs() < 1e-3);
                world.check("undo keeps the earlier changes", shape.look.walls == "Oxblood plaster" && shape.floor.len() >= self.corners0 + 4);
                let room = &palace.rooms[&palace.current];
                world.check("every picture still hangs after shaping", room.pictures.len() == palace.node(palace.current).items.len());
                editor.selected = vec![edit::Part::Wall(0)];
                self.phase = 5;
            }
        }
        Ok(())
    }
}

/// A demo edit the palace refused shows in the verify report.
fn refused(world: &mut World, what: &str, r: Result<(), String>) {
    if let Err(e) = r {
        world.report(format!("demo_edit_refused_{what}"), e);
    }
}

/// Turn towards a point on the floor and walk to it, slowly.
fn steer(walker: &mut Walker, goal: Vec3, dt: f32, palace: &Palace, extra: &[(Vec2, Vec2)]) {
    let to = Vec3::new(goal.x - walker.feet.x, 0.0, goal.z - walker.feet.z);
    let want = palace::yaw_of(to);
    let diff = (want - walker.yaw + 540.0).rem_euclid(360.0) - 180.0;
    walker.turn(diff.clamp(-60.0 * dt, 60.0 * dt), -walker.pitch * dt);
    let wish = if diff.abs() < 30.0 { to.normalize_or_zero() * (to.length() / 1.0).min(1.0) } else { Vec3::ZERO };
    let mut walls = palace.walls();
    walls.extend_from_slice(extra);
    walker.walk(wish, WALK, dt, &walls);
}

/// The next point to walk to on the way to `goal` round a box given by its
/// four walls: the nearer of its corners on the way, pushed out a little,
/// while the straight line crosses it.
fn detour(feet: Vec3, goal: Vec3, walls: &[(Vec2, Vec2)]) -> Vec3 {
    let (a, b) = (Vec2::new(feet.x, feet.z), Vec2::new(goal.x, goal.z));
    let crosses = walls.iter().any(|&(p, q)| segments_cross(a, b, p, q));
    if !crosses {
        return goal;
    }
    let centre = walls.iter().map(|w| w.0).sum::<Vec2>() / walls.len() as f32;
    let corner = walls
        .iter()
        .map(|w| w.0 + (w.0 - centre).normalize_or_zero() * 0.8)
        .filter(|c| !walls.iter().any(|&(p, q)| segments_cross(a, *c, p, q)))
        .min_by(|x, y| (x.distance(a) + x.distance(b)).total_cmp(&(y.distance(a) + y.distance(b))));
    corner.map_or(goal, |c| Vec3::new(c.x, 0.0, c.y))
}

fn segments_cross(a: Vec2, b: Vec2, p: Vec2, q: Vec2) -> bool {
    let d = |u: Vec2, v: Vec2, w: Vec2| (v - u).perp_dot(w - u);
    let (d1, d2, d3, d4) = (d(p, q, a), d(p, q, b), d(a, b, p), d(a, b, q));
    d1 * d2 < 0.0 && d3 * d4 < 0.0
}

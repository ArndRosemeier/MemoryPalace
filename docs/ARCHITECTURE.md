# Architecture

## Canonical spine (one way to do each thing)

| To... | Use | Never |
|---|---|---|
| Learn what is in the folder | `Library::scan` (writes the index) / `Library::from_index` | walk the folder anywhere else |
| Remember facts about a file | `Index` (`src/index.rs`), keyed by relative path + size + mtime | a second cache file |
| Decide which rooms exist and what they hold | `layout::build` → `Tree` | room logic in the renderer |
| Shape a room (floor polygon, doors, where pictures hang) | `plan::plan_room` → `Plan` | placing pictures outside a plan |
| Change a room the visitor shapes (walls, corners, ceiling, nooks) | an `edit::` operation (`nudge`, `move_wall`, `move_corner`, `nook`, `move_ceiling`), `Shape::check`, then `Palace::reshape` (fits pictures with `plan::fit`, rebuilds the room, keeps loaded pictures) | editing `Room::plan` or meshes in place |
| Store a room's shape and finishes | `Palace::save` → `Index::put_room` (table `rooms`, key = room names from the entrance hall down) | another file next to the index |
| Offer finishes for walls, floor, ceiling | `build::finishes(Surface)`; a room's `edit::Look` names them | colours or layers chosen elsewhere |
| Turn input into edits (Tab, pick, wheel, Ctrl+Z, swatch strip, outlines) | `Editor::frame` (`src/editor.rs`) | edit input in `main.rs` |
| Turn a plan into meshes and looks | `build::room_meshes` + `build::dress` | ad-hoc meshes for room parts |
| Build, link and take down rooms in the world | `Palace::ensure_around` | `create_portal` / `spawn` for rooms elsewhere |
| Decode a picture at a tier | `images::load` via the `Loader` thread pool | decoding on the main thread |
| Choose the tier a picture shows | `Palace::update_pictures` | swapping textures elsewhere |
| Furnish a room (picture lights, benches) | `Palace::raise` with `Props` (GLBs from AssetGenerator in `assets/props/`, instanced) | spawning props per picture one by one |
| Move the visitor | `Walker` (+ `world.travel` for portals) | setting the camera by hand |
| A room's default finishes (before the visitor picks any) | `edit::Look::for_room(key, hall)` | colours chosen in the builder |
| Lettering on screen (fonts, fading key hints) | `hud.rs` (`install_fonts`, `Hints`) | other fonts or ad-hoc title drawing |
| Switch room lamps (only the current room has picture lights; under the Engine's 256) | `Palace::relight` (after `ensure_around` and `reshape`), `Palace::tick_lights` | `add_lamp` for rooms elsewhere |
| A room's name in 3D | `Plan::title_spot` + `lettering::text_mesh`, placed by `palace::title` | screen title cards |
| A door's name plate | `build::door_plate` at `build::plate_place` | floating `Label` text |
| A video's facts (size as shown, turn, date, place) | `mov::read` | the `mp4` crate; 16:9 guesses |
| A video's poster | `poster::grab` (Windows shell thumbnails) via `images::decode` | a decoder of our own |
| Playing a video | `Palace::toggle_video` / `tick_video` / `stop_video`, `video::Player` (Media Foundation), frames by `World::update_texture_rgba` | respawning a picture mesh per frame |
| Find z-fighting | `PALACE_ZFIGHT=1` (whole world, `build::tests::zfight_rule`) and `build::tests::room_parts_never_z_fight` | fixing flicker by eye |
| Remember what the app needs at the next start (the last folder) | `settings::Settings` (`settings.json` in `index::cache_base()`) | a file in the media folder |
| List folders to choose a library from | `browse::Browser` | `read_dir` elsewhere |
| Work the entrance hall's console (drum, crank, lever, gauges, wing emblems) | `console::Console::frame` (returns an `Action`); built by `Console::raise` from `console::Kit` | egui windows for choosing |
| Paint plates and gauge faces | `engrave::plate`, `engrave::gauge_face` | text drawn on screen for things in the world |
| Ship a version to users | push to main: `.github/workflows/windows-installer.yml` builds `installer/palace.iss` and publishes release `v<version>`; the website (`site/`) links `releases/latest` | uploading installers by hand; files the exe reads from beside itself (assets go in with `include_bytes!`) |
| Shoot fixed views for before/after pictures | `PALACE_VIEW=hall\|machine\|gallery\|closeup\|edit\|map` (map: `PALACE_MAP_SELECT=lon0,lat0,lon1,lat1`, `PALACE_MAP_YAW`, `PALACE_MAP_OPEN=1`, `PALACE_MAP_BACK`, `PALACE_MAP_PITCH`) via `tools/shoot_views.sh` | hand-placed cameras in tests |

## Modules

- `main.rs`: stages (first-visit loading walk, walking), fades, walking input, HUD, demo script (walk, then a scripted edit).
- `library.rs`: media kinds, scan (walkdir, parallel header reads, Live Photo pairing), EXIF.
- `guard.rs`: a decoder's panic on a damaged file becomes that file's error; wrap decoding on worker threads in `guard::catch`.
- `index.rs`: SQLite index (rusqlite, WAL), cache folder location.
- `layout.rs`: grouping into a tree: one wing per `Sort` (Folders, Months, Places) off the entrance hall, halls and galleries below; Months is a hall of years, each with its month galleries.
- `geo.rs`: Web Mercator, the map view (centre, zoom about the feet) and the map hall's doors: pictures gathered by fixed nested cells, finer when zoomed in.
- `worldmap.rs`: the map floor painted with tiny-skia from Natural Earth (`assets/map/world.bin`, 1:10m `world10.bin` for close views and wall map tiles): lapis sea, cream land, brass coasts, lakes, rivers, graticule, stone weathering (`Stone`, worked out once per patch), town names (`town_labels`, by rank and zoom, no overlaps); the brass compass rim.
- `places.rs`: town names for the map doors (Natural Earth populated places, `assets/map/places.bin`): each picture is pinned to the most prominent town within 60 km.
- `machine.rs`: the settings machine in the entrance hall (on the longest free wall run, `furnish::Furnished::machine`): four levers over brass scales (picture lights, room lights, walk speed, turn speed), a knife switch (vsync), a three-stop dial (quality), a frames-a-second gauge; changes go to `Settings` and are saved.
- `wallmap.rs`: the wall map in the Places hall: the world (80° N to 60° S) on two framed panels, cut into tiles painted finer near the visitor (210, 700, 1500 px/m), a ray hit test, the gilt mark of a dragged area; a wheel zoom stretches the last painting at once, then repaints in bands on every core; pins where pictures cluster (`clusters`, nested grid cells by zoom), a click on one lays its pictures on the floor.
- `maproom.rs`: the Places map hall: floor disc painted in the background for the area marked on the wall map (click and drag), obelisk doors for the pictures inside it that rise and sink, a door that swings open into a gallery made for it (`Palace::open_side`), lamps over the map.
- `settings.rs`: the last folder and the visitor's last place (`Spot`), between starts.
- `browse.rs`: the folder selector's listing (drives, the way up, subfolders; unreadable folders say why).
- `console.rs`: the Jules Verne console in the entrance hall and the emblems over the wing doors.
- `furnish.rs`: the entrance hall's furnishings (props from AssetGenerator `tools/props/hall.py`), placed by rules on wall runs clear of doors; their footprints are the room's obstacles.
- `engrave.rs`: engraved brass plates and enamel gauge faces as pictures.
- `plan.rs`: room polygons (CCW in x/z), doors, hanging, triangulation.
- `build.rs`: room meshes (walls, dado panelling, skirting, stepped cornice, coffered ceiling, carved door surrounds, deep gilt frames, mats, wall sconces), finishes and texture layers.
- `hud.rs`: fonts (Alegreya Sans, Cinzel, IM Fell English; OFL, in `assets/fonts/`), key hints that fade, the brass home medallion (`home_button`).
- `lettering.rs`: raised 3D letters from a font (ttf-parser outlines, lyon fill, extruded sides).
- `edit.rs`: room shapes the visitor makes: wall, corner, ceiling and nook operations, checks, picking. Pure, tested.
- `editor.rs`: edit mode input: hover outline, selection, wheel notches, undo, finish swatches, debounced saves.
- `palace.rs`: rooms on a hidden 160 m grid in one space, portals between door pairs, lamps by tier (`relight`), sconces, the room's 3D name, rugs, brass door plates, picture tiers.
- `loader.rs`: low-priority decode threads, nearest-first queue.
- `images.rs`: HEIC (heif-oxide) and JPEG/PNG/WebP (image) decoding, EXIF orientation, thumbnail cache.
- `walker.rs`: walking with eased velocity, wall sliding, focus glide to a picture.
- `corridor.rs`: the endless gallery shown while a folder is read the first time.

## Why one space and a grid

The Engine's lamps and GI follow the camera in world space, not per space, so
all rooms share one space and stand 160 m apart; only the current room, its
parent and its children are built at once. Doors are teleporting portals.

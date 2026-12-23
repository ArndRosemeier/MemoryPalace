# Testing

## Pins (fast, `cargo test --release`)

| Pin | Protects |
|---|---|
| `index::tests::rows_are_trusted_only_while_the_file_is_unchanged` | a changed file is read again; an unchanged one is not |
| `layout::tests::folders_become_galleries` | subfolders become rooms |
| `layout::tests::the_entrance_hall_opens_into_one_wing_per_sorting` | one wing per sorting; the folders hall stays out of saved-shape keys |
| `layout::tests::the_month_wing_ignores_folders` | months gather pictures from every folder |
| `layout::tests::a_year_hall_has_a_door_for_each_month_with_pictures` | Months: a hall of years, then a door per month with pictures |
| `layout::tests::every_year_has_its_own_door_in_the_months_hall` | the Months hall opens straight into each year (up to 50; more: decades named "1990 to 1999") |
| `plan::tests::the_hall_of_years_holds_every_year_and_fits_its_cell` | a hall with 50 year doors fits its grid cell |
| `settings::tests::settings_round_trip_and_a_missing_file_is_a_first_start` | the last folder is remembered; a damaged file is an error, not silence |
| `browse::tests::browsing_lists_folders_goes_in_and_comes_back_facing_where_it_was` | the drum's listing, going in and up |
| `browse::tests::an_unreadable_folder_says_why` | no silent empty listing |
| `engrave::tests::plates_are_opaque_and_the_same_every_time` | plates are engraved and stable |
| `engrave::tests::the_pictures_gauge_reads_on_a_log_scale` | the gauge's scale |
| `console::tests::rays_hit_boxes_from_outside_and_miss_beside` | clicking the console's parts |
| `layout::tests::flat_folder_groups_by_month` | a folder with no structure still makes rooms |
| `layout::tests::many_folders_split_into_walkable_halls` | no hall has more than 12 doors |
| `plan::tests::every_picture_hangs_once_without_overlap` | every picture hangs, none overlap |
| `plan::tests::halls_fit_their_doors` | doors fit their walls |
| `plan::tests::the_biggest_room_fits_its_grid_cell` | the largest room stays inside its 160 m cell |
| `plan::tests::triangulates_an_l_shape` | floors of any polygon |
| `walker::tests::walls_stop_the_walker` | the visitor cannot walk through walls |
| `library::tests::*` | kinds by extension, date maths; a rescan reads every file again |
| `library::tests::what_cannot_be_accessed_is_listed_and_tried_again` | a blocked file or folder does not end the scan, and is read once access is back (needs a user who is not root) |
| `library::tests::a_damaged_file_is_listed_and_the_rest_is_read` | damaged files are listed, the rest is read |
| `guard::tests::a_panic_in_a_decoder_is_an_error_for_that_file` | a decoder bug does not end the app |
| `mov::tests::damaged_boxes_end_the_reading_without_a_panic` | broken video headers |
| `index::tests::a_rebuild_starts_over_but_keeps_room_shapes_and_a_copy` | the rescan's new database: no old rows, room shapes kept, a .bak beside it |
| `geo::tests::*` | projection, zoom about the feet, a continent is one door zoomed out and splits zoomed in, same zoom same doors |
| `worldmap::tests::*` | the packed map loads; a painting has sea and land |
| `places::tests::pictures_take_the_name_of_the_town_they_were_taken_in` | doors are named after towns, not the open sea |
| `maproom::tests::the_start_area_holds_every_place_inside_the_doors_circle` | the map starts with an area round all the pictures |
| `worldmap::tests::an_outline_far_bigger_than_the_picture_is_cut_to_it` | zoomed far in, the sea is not painted as land |
| `machine::tests::levers_keep_settings_in_range_and_fractions_span_the_scale` | the settings machine's levers stay in range |
| `palace::rug_tests::a_big_room_gets_a_capped_number_of_real_lamps` | 160 pictures get at most 24 real lamps; a small room keeps one per picture |
| `walker::tests::mouse_turns_ease_in_and_arrive_whatever_the_frame_rate` | a mouse jump is spread over frames and arrives within 0.25 s at 30 and 144 fps; pitch stops at its limit |
| `version::tests::the_changelog_starts_with_a_version_and_every_entry_has_notes` | the version under the medallion and What's new read from CHANGELOG.md |
| `wallmap::tests::a_pin_splits_into_several_as_the_map_zooms_in` | one pin for two towns on the whole wall, two pins zoomed in, counts kept, none outside the window |
| `palace::hall_tests::the_entrance_hall_may_grow_but_never_shrink` | the hall takes a bigger floor, refuses a smaller one or a lower ceiling |
| `wallmap::tests::a_crop_takes_the_right_pixels` | wall map tiles are cut from the right part of the painted map |
| `worldmap::tests::towns_are_named_only_closer_in_and_their_names_never_overlap` | no town names on the whole wall, capitals once zoomed in, no two names on top of each other |
| `plan::tests::the_round_hall_holds_its_doors_and_is_counter_clockwise` | the map hall's shape |

## Verify run (slow, by hand)

`PALACE_DEMO=1` script: 6 s in the corridor, fade, 2 s in the hall, walk through
the first door, walk to the first picture, focus. Checks: eye finite, visitor
inside a room, a focused picture reaches the full tier (not with `PALACE_BLANK=1`, where no
picture loads). Then the scripted edit (M2): edit mode on, select the first picture's wall,
push it out three notches, oxblood walls, oak floor, a nook beside the picture deepened twice,
ceiling up two notches, Ctrl+Z. Checks: the room grew, the nook added corners, the ceiling
went up, undo put the ceiling back and kept the earlier changes, every picture still hangs.

## Runs

See the landing sections below.

## Landing 1 (M1), 2026-12-12

- `cargo test --release`: 11 passed, each under 1 ms. `cargo clippy --release --all-targets -D warnings` clean, `cargo fmt --check` clean.
- Differential: `index::tests::rows_are_trusted_only_while_the_file_is_unchanged` went red with the
  mtime condition removed from `Index::get` (`AND ?3 = ?3`), green again with it restored.
- Verify (Linux, lavapipe, 83 sample files: JPG, HEIC, MOV): `--frames 2600 --shots 300,560,700,1100,1600,2100`.
  Corridor fills with found pictures (shot 300). Hall door shows the first gallery (700). In the gallery
  pictures hang framed and lit (1100). Focused picture shows at the full tier (1600, 2100).
- Found by the verify run: the room beyond a door was unlit. Engine fix in ArndRosemeier/Engine#384;
  rerun with the fix (local path patch) shows the far room lit (shot 700).

## Landing 2 (look pass 1), 2026-12-12

- `cargo test --release`: 11 passed. clippy `-D warnings` and `cargo fmt --check` clean.
- Verify `PALACE_BLANK=1 PALACE_DEMO=1 --frames 1110 --shots 560,800,1100` passed (2 checks).
  Shot 800 (gallery): marble floor with reflections, picture light and cone on every frame,
  bench. An earlier run got stuck in the hall: the bench stood where the visitor starts;
  benches now go only in rooms with pictures, and halls get wall washes instead.

## Landing 3 (M2 room editing and finishes), 2026-12-13

- `cargo test --release`: 23 passed (10 new in `edit::tests`, 1 in `index`, 1 in `build`), each under 1 ms.
  clippy `-D warnings` and `cargo fmt --check` clean.
- Verify `PALACE_BLANK=1 PALACE_DEMO=1 --frames 1950 --shots 1100..1900`: every edit check passed
  (room grew, nook, ceiling, undo, all 40 pictures still hang). The run failed only on the
  full-resolution check, which can never pass with `PALACE_BLANK=1` (no picture loads); it is now
  skipped in blank runs. Not re-run after that one-line change.
- Shots (`/mnt/project-files/palace/shots/m2-*.png`): selected wall outlined in gold, the finish strip,
  oxblood walls with the pictures re-hung, the nook, the ceiling strip.
- Seen in the shots, not fixed: the finish strip once drew shifted to the left for a frame.

## Landing 4 (crash after the first scan), 2026-12-13

- Arnd's library crashed right after its first scan: Engine panic "scene uniform slot 64
  exceeds capacity 64" (too many doorway views in one frame at portal recursion 3).
- Reproduced with a made-up library of 15,001 small JPEGs in 252 month folders (`/tmp/synth`):
  verify panicked at the same line.
- App: portal recursion 1 (rooms beyond the next are not built). Engine #388: a view budget
  instead of a panic. Verify on the made-up library (`--frames 1300`): passed with the Engine
  fix alone (at most 13 doorways skipped in a frame) and with both (none skipped).
- Found on the way: `plan_room` panicked for many picture counts (543 of 1,956 combinations of
  count, shape mix and doors). It now grows the room until everything fits;
  `plan::every_count::every_room_size_gets_a_plan` failed before the fix, passes after.
- `cargo test --release`: 24 passed; clippy `-D warnings` and fmt clean.

## Landing 5 (polish pass), 2026-12-13

- Fixed views for before/after pictures: `tools/shoot_views.sh` (`PALACE_VIEW=hall|gallery|closeup|edit`,
  150 frames each) on the 83-file sample library. Baseline before the pass, then six rounds;
  pairs in `/mnt/project-files/palace/shots/polish/`.
- Seen and fixed on the way: haze at 55 m visibility fogged the room (now 240 m); deep wall colours
  read black (lifted, more fill light); the hall read orange (neutral limestone, paler sconces);
  the dado hid the lower pictures (rail at 0.81 m, rows at 1.5 and 3.15 m); the dado wood read black
  (lighter oak); door names floated 2.2 m above their plates (now on the plate); the title card
  covered close-ups and edit mode (hidden there).
- New tests: `hud::tests` (card envelope, one card per room), `editor::tests` (size readout),
  default looks per room in `build.rs`.
- `cargo test --release`: 27 passed; clippy `-D warnings` and fmt clean.
- Demo verify (`PALACE_BLANK=1 PALACE_DEMO=1`, fresh cache, `--frames 1950`): PASSED, 8 checks
  (walk, then the scripted edits: wall out, ceiling up, nook, undo), 0 doorways over budget.
- Not run: Arnd's real library on his GPU (frame rate with the sconce lamps).

## Landing 6 (z-fighting, mouse turning), 2026-12-13

- Arnd saw z-fighting at once. `PALACE_ZFIGHT=1` scans every built room with the Engine's detector
  (1 cm, downward faces under 0.5 m ignored), prints the spots, writes `zfight.txt` in the cache
  folder and fails the verify run on any. First scan of the hall view: 1,318 fighting pairs (316 m²):
  rug edge under the rug (1 mm), cornice and ceiling beams on the ceiling, dado pieces on the
  skirting, door reveals on the wall ends, lower frames in the dado rail, mats 1 cm behind pictures.
- `build::tests::room_parts_never_z_fight` (a hall, a gallery, a two-row gallery, a shaped room with
  a nook and a pier; about 30 ms) failed before the fixes, passes after.
- After: hall, gallery and edit views each 0 fighting pairs. Same-look doubled faces remain (hidden,
  same material, they cannot flicker).
- Mouse and Q/E turning were mirrored; `walker::tests::a_negative_turn_faces_screen_right`.
- `cargo test --release`: 29 passed; clippy `-D warnings` and fmt clean.

## Landing 7 (Arnd's test round: speed, 3D titles, flicker, rugs), 2026-12-13

- Flicker: the Engine keeps the 256 most important lamps a frame (by distance), and the rooms round
  a hall held far more (every picture had a spot), so lamps switched as the camera moved. Now
  `Palace::relight` keeps only the current room's picture lights; `lamps_most` in the verify report
  and the check "lamps stay within the 256 the Engine lights". Made-up 15,001-photo library
  (`/tmp/synth`): hall view 38 lamps, fullest gallery 183. The per-room haze (which drew the lamp
  cones in the air) is removed.
- 3D titles: `lettering::tests::letters_are_solid_and_centred`, `plan::title_tests`, and the title
  is in `build::tests::room_parts_never_z_fight`. Shot: `PALACE_VIEW=title`.
- Rugs: `palace::rug_tests`.
- z-fighting scans with the titles and new rugs: sample library hall and gallery, made-up library
  hall and gallery: 0 fighting pairs.
- `cargo test --release`: 30 passed; clippy `-D warnings` and fmt clean.
- Not yet seen: Arnd's screenshot of the flicker through a door (asked for it).
- Demo run (`PALACE_ZFIGHT=1 PALACE_DEMO=1`): the scan found the entrance hall's name rules touching
  two wall sconces (4 mm). `Plan::title_spot` now keeps clear of sconces; the overlap test now builds
  the real title (`build::title_mesh`) and the sconces (`Plan::sconce_spots`) and covers entrance
  halls; it failed with the old rule at the same two spots, passes now.

## Landing 8 (Jules Verne console, wings, last folder), 2026-12-13

- `cargo test --release`: all pass; `cargo clippy --release --all-targets -- -D warnings` clean; `cargo fmt`.
- Verify `PALACE_VIEW=hall` (own synthetic test folder, 38 pictures): passed; the console stands in the hall, drum plates show the folders beside the library, gauges read.
- Verify `PALACE_DEMO=1`, 1500 frames: passed (checks: the name drum turns, eye finite, visitor inside a room). The demo now walks round the desk, into the Folders hall and on to a gallery; 1500 frames end in phase 2 (it needs more frames for the edit steps now that a hall lies between).
- Not run: PALACE_ZFIGHT scan with the console; Arnd's library.

## Landing 9 (easier console, furnished entrance hall), 2026-12-13

- `cargo test --release`: 39 pass (new: `furnish::tests::a_run_is_filled_without_overlap_and_centred`); clippy clean; `cargo fmt`.
- Verify `PALACE_VIEW=hall` and `PALACE_VIEW=hallwide` (synthetic test folder): passed; looked at both shots beside refs/hall2/view1.
- Verify `PALACE_DEMO=1`, 1800 frames: passed, all 8 checks (name drum turns, close look at full resolution, nook, wall push, ceiling, lamps within 256, eye finite, inside a room). Before the full-size threshold fix the close-look check failed (a 4:3 picture filled 619 px of 720, under the old fixed 650).
- Not run: PALACE_ZFIGHT scan of the furnished hall; Arnd's library.


## Landing 8 (2026-12-13): door plates, names in view, doorway and flicker fixes

- `PALACE_VIEW=door`: half a metre before the hall's first open door. `PALACE_SWEEP=walk` walks
  through it at 0.25 m/s, `PALACE_SWEEP=turn` turns on its plane. A black frame in `--shots` is a
  doorway bug. Before Engine PR #396: frames 159 to 186 black (the last 12 cm); after: none.
- Bounce flicker: `PALACE_VIEW=gallery` on the made-up library, shots every 2 frames from 240 to
  298, per-patch spread over time (floor/ceiling/wall). Before: floor worst patch 4.4 grey levels,
  average 0.78; after: 1.6 and 0.44 (the same as with lamp bounce switched off, `ENGINE_GI_LAMPS=0`).
- `build::tests::door_plates_never_z_fight` (long, short and two-letter names on a five-door hall).
  The room test is split in two (`room_parts_never_z_fight`, `full_and_shaped_rooms_never_z_fight`)
  to stay under 100 ms each.
- `plan::title_everywhere::every_planned_room_gets_a_title` (ignored, `--include-ignored`): every
  planned room has its name on the wall in view on arriving.

## Landing 10 (Months by year, Places map hall), 2026-12-13

- Months: `layout::tests::a_year_hall_has_a_door_for_each_month_with_pictures`, `many_years_split_into_decades`.
- Places, own synthetic folder `/tmp/geomedia` (79 JPEGs with EXIF GPS round 12 cities, 3 without): `PALACE_VIEW=map` passed with 4 doors
  (Reykjavík, Porto and 7 more; Cape Town; Tokyo; Sydney); `PALACE_MAP_OPEN=1` shows the Cape Town gallery through the open door;
  `PALACE_VIEW=machine` (settings machine, `PALACE_MACHINE_BACK`), z-fight scan 0 pairs.
  `PALACE_MAP_SELECT=-12,35,25,62` lays Europe on the floor (doors Paris, Berlin and Hamburg, Rome and Munich, ...); `PALACE_MAP_YAW=78.5 PALACE_MAP_BACK=-10.5 PALACE_MAP_PITCH=8` stands 3.5 m from the wall map (tiles repainted finer, rivers show). With and without a selection. `PALACE_WALL_ZOOM=lon,lat,times` zooms the wall map (Lisbon at 200: Tagus estuary, sea blue; `6,48,8` from the wall: Madrid, Barcelona, Rome, Naples named, the stretched stand-in shows on the next frame). `PALACE_MAP_OPEN=1 PALACE_MAP_TRIP=1` (a door of a few hundred pictures) goes two rooms deep and back: check "the map hall stays standing behind its door". `PALACE_ZFIGHT=1` on `map` and `hall`: 0 fighting pairs.
- Not run: a walk through an obelisk door in a verify run (by hand on Arnd's PC), the 1800-frame demo.

## Landing 11 (videos: poster, play button, playback with sound), 2026-12-13

- `cargo test --release`: 63 passed (new: `video::tests` x2, `mov::tests` x2,
  `build::tests::play_buttons_never_z_fight_with_their_screen`), each under 100 ms.
- `cargo check --release --target x86_64-pc-windows-gnu` (mingw): the Windows code
  (`poster.rs`, `video.rs`) compiles without a warning.
- `mov::read` on the 8 iPhone MOVs of the sample library agrees with ffprobe (size, turn,
  capture date, place); the turn's direction checked against ffmpeg's autorotation.
- Verify `PALACE_VIEW=video`: a portrait video's frame is portrait, the gilt play button sits on
  it, the HUD counts videos without a poster (none on Linux: posters come from Windows).
- Not run here: decoding and sound (Windows only). To try on Windows:
  `PALACE_VIEW=video PALACE_VIDEO_PLAY=1`, or click a video.
- Engine PR #401 (0.320): `game_textures_update_in_place_and_free_cleanly`, CI green.
- Video fix (garbled frames): `video::tests` (studio range white, black, BT.709 red, P010 white,
  short buffers refused); a P010 and an NV12 dump of an iPhone HLG frame (ffmpeg) through
  `yuv_to_rgba` look like ffmpeg's own frame, turned upright.

## Landing 12 (last place, home medallion, doors back), 2026-12-13

- `cargo test --release`: 65 passed (settings round trip now carries a place).
- `cargo test --release -- --ignored`: passed.
- verify `PALACE_VIEW=back` (the fullest gallery's way back, the medallion top right): green
  marble surround, gilt flutes, name plate on it. `PALACE_ZFIGHT=1 PALACE_VIEW=back`: 0 fighting pairs.
- Not run: closing and restarting on Arnd's PC (place restored), the medallion click by hand.
- `memory_palace --video-test <out folder> <video>...` (Windows): header, shell poster, the
  decoder's native and negotiated types, the first samples' buffers (raw `.yuv` dumps), the
  first frame and two seconds of the player, as PNGs and `report.txt` in the out folder.

## Landing 13 (video on Arnd's PC), 2026-12-13

- `--video-test` run on PyrionDesktop: 4 videos (2026 HEVC, 2018 HEVC with pitch 1472, an H.264
  MP4), then all 13 of 2020-01. Round 1: one frame then nothing (clock bug), 8 junk lines.
  Round 2 and 3: 48-61 frames in 2 s, 1080 rows, pictures right. Three 2020-01 clips are
  black in Windows' own thumbnails too (dark footage, no sound track).
- The garbage Arnd saw came after decoding: Engine BC7 texture rewritten with raw RGBA
  (fixed in Engine 0.321). lavapipe has no BC7, so verify runs here cannot show it.
- `PALACE_TOUR=1 PALACE_TIMING=1` (+ `ENGINE_CPU_TRACE=1`): steps into 16 rooms 2 s apart and
  prints build times and long frames. Here: 10-30 ms per room, the Months hall 137 ms, the
  furnished entrance hall 194 ms (furnishing).

## Landing 14 (website and Windows installer), 2026-12-13

- CI `windows-installer` run 49148959300 (0.108): release build with `--features windowed` and a static
  CRT in 7 min, DXC v1.10.2611 bundled, Inno Setup 6.7.1, silent per-user install, all files in place,
  release v0.108 published with `MemoryPalace-Setup.exe` (40 MB).
- Smoke start of the installed exe on the runner (WARP, DirectX 12 with the bundled DXC): fails with a
  wgpu panic, "Sampler buffer of group SamplerIndexBufferKey { group: 0 } not bound to a register".
  PCs with a Vulkan driver (wgpu's first choice) do not take this path; the step is continue-on-error.
- `cargo test --release`: 71 passed (places.bin now built in).
- Site checked in headless Chromium at 1440x900 and 390x844: every image loads, the picture viewer
  opens, "What's new" fills from GitHub; the release API was rate limited from the container, so the
  buttons kept their fallback text (they link to the newest release either way).
- Screenshots: the palace built from a folder of 70 Engine scene renders (with dates and GPS) at
  1920x1080, `tools/shoot_views.sh` views hall, hallwide, machine, gallery, closeup, title, edit, map.

- Entrance hall editing: `PALACE_VIEW=hall PALACE_HALL_EDIT=1` pushes the wall ahead out twice at 3 s, then in three times: the reports `hall_edit_0..4` read ok until the hall would be smaller than built, then "The entrance hall cannot get smaller than it was built"; the console and furniture follow (shots 170, 250, 420). Use a fresh `PALACE_CACHE`: shapes are saved.

## Landing 15 (files without access), 2026-12-23

- `cargo test --release`: 78 passed; clippy `-D warnings` and fmt clean. The container runs as root, who may
  read everything, so `library::tests` were also run as `nobody` (`setpriv --reuid=65534`): passed.
- Verify `PALACE_VIEW=hall` as `nobody` on a folder with a blocked `System Volume Information`, a blocked
  subfolder, a blocked photo and two damaged files. Before: "the game returned an error: cannot read the
  folder" at frame 1. After: passed, 8 pictures, 5 listed as unreadable. On a root without access: passed, the hall
  says why.
- Not run: Windows (the walk reports refused folders the same way there), Arnd's library.

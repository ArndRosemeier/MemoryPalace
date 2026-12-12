# Architecture

## Canonical spine (one way to do each thing)

| To... | Use | Never |
|---|---|---|
| Learn what is in the folder | `Library::scan` (writes the index) / `Library::from_index` | walk the folder anywhere else |
| Remember facts about a file | `Index` (`src/index.rs`), keyed by relative path + size + mtime | a second cache file |
| Decide which rooms exist and what they hold | `layout::build` → `Tree` | room logic in the renderer |
| Shape a room (floor polygon, doors, where pictures hang) | `plan::plan_room` → `Plan` | placing pictures outside a plan |
| Turn a plan into meshes and looks | `build::room_meshes` + `build::dress` | ad-hoc meshes for room parts |
| Build, link and take down rooms in the world | `Palace::ensure_around` | `create_portal` / `spawn` for rooms elsewhere |
| Decode a picture at a tier | `images::load` via the `Loader` thread pool | decoding on the main thread |
| Choose the tier a picture shows | `Palace::update_pictures` | swapping textures elsewhere |
| Furnish a room (picture lights, benches) | `Palace::raise` with `Props` (GLBs from AssetGenerator in `assets/props/`, instanced) | spawning props per picture one by one |
| Move the visitor | `Walker` (+ `world.travel` for portals) | setting the camera by hand |

## Modules

- `main.rs`: stages (first-visit loading walk, walking), fades, input, HUD, demo script.
- `library.rs`: media kinds, scan (walkdir, parallel header reads, Live Photo pairing), EXIF.
- `index.rs`: SQLite index (rusqlite, WAL), cache folder location.
- `layout.rs`: grouping into a tree of halls and galleries.
- `plan.rs`: room polygons (CCW in x/z), doors, hanging, triangulation.
- `build.rs`: room meshes (walls, skirting, cornice, stone door surrounds, frames, mats), texture layers.
- `palace.rs`: rooms on a hidden 160 m grid in one space, portals between door pairs, lamps, picture tiers.
- `loader.rs`: low-priority decode threads, nearest-first queue.
- `images.rs`: HEIC (heif-oxide) and JPEG/PNG/WebP (image) decoding, EXIF orientation, thumbnail cache.
- `walker.rs`: walking with eased velocity, wall sliding, focus glide to a picture.
- `corridor.rs`: the endless gallery shown while a folder is read the first time.

## Why one space and a grid

The Engine's lamps and GI follow the camera in world space, not per space, so
all rooms share one space and stand 160 m apart; only the current room, its
parent and its children are built at once. Doors are teleporting portals.

# Testing

## Pins (fast, `cargo test --release`)

| Pin | Protects |
|---|---|
| `index::tests::rows_are_trusted_only_while_the_file_is_unchanged` | a changed file is read again; an unchanged one is not |
| `layout::tests::folders_become_galleries` | subfolders become rooms |
| `layout::tests::flat_folder_groups_by_month` | a folder with no structure still makes rooms |
| `layout::tests::many_folders_split_into_walkable_halls` | no hall has more than 10 doors |
| `plan::tests::every_picture_hangs_once_without_overlap` | every picture hangs, none overlap |
| `plan::tests::halls_fit_their_doors` | doors fit their walls |
| `plan::tests::the_biggest_room_fits_its_grid_cell` | the largest room stays inside its 160 m cell |
| `plan::tests::triangulates_an_l_shape` | floors of any polygon |
| `walker::tests::walls_stop_the_walker` | the visitor cannot walk through walls |
| `library::tests::*` | kinds by extension, date maths |

## Verify run (slow, by hand)

`PALACE_DEMO=1` script: 6 s in the corridor, fade, 2 s in the hall, walk through
the first door, walk to the first picture, focus. Checks: eye finite, visitor
inside a room, a focused picture reaches the full tier.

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

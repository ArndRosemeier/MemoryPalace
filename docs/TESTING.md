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

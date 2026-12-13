# Board

One screen, overwritten in place.

## Now

- 2026-12-13: Arnd's library crashed after its first scan (too many doorway views). Fixed: portal
  recursion 1 in the app, Engine #388 (view budget instead of a panic), and `plan_room` no longer
  panics. Waiting for Arnd to try start.bat again.
- M1 and look pass 1 are on `main` (Arnd: "please always push to main, i do not do git").
- M2 room editing landed: Tab, click to select (outline on hover), wheel moves walls,
  corners, ceiling and nooks away or towards you, Ctrl+Z, finishes strip for walls, floor
  and ceiling; shapes and finishes saved per room in the library database.
- Open questions for Arnd: per-wall finishes or per room (now per room); a denser hang when
  a room shrinks below its pictures (now: two rows, then refuse with a reason).

## Next

- Looks against `/mnt/project-files/palace/refs/repaint/m1-*.webp` (repaints of blank
  verify shots). Still open: cracked, stained plaster (walls read too clean), carved stone
  skirting and cornice, deeper ornate frames, rugs, plants, dust motes in rooms, finer
  marble veins, halls lit by sconces. Props come from AssetGenerator specs.
- CI: the Engine is a private git dependency, so a CI job needs a token with read
  access to it before fmt/clippy/tests can run on GitHub.
- M3 rooms from queries (and creating rooms in the world), M4 video (FFmpeg + engine
  texture update in place), M5 polish.
- Editing follow-ups: snap corners to right angles, move doors along walls, finishes
  from AssetGenerator (panelling, damask).

## Traps

- Engine Linux build needs `libasound2-dev`, `libudev-dev`, `libxkbcommon-x11-0` (verify).
- A verify run of the demo is ~2 min per 300 frames on lavapipe.

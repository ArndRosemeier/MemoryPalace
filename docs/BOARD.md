# Board

One screen, overwritten in place.

## Now

- 2026-12-13: polish pass landed (Arnd: "This is meant to be a showpiece app."): panelled,
  corniced, coffered rooms with carved doors, deep gilt frames, sconces, haze, grade, rugs,
  brass door plates, a colour per gallery, a title card on entering a room, fading key hints,
  a breathing selection outline, sizes and sounds in edit mode. Shots in
  `/mnt/project-files/palace/shots/polish/`.
- The crash after the first scan is fixed (portal recursion 1, Engine #388). Waiting for Arnd
  to try start.bat on his library.
- Open questions for Arnd: per-wall finishes or per room (now per room); a denser hang when
  a room shrinks below its pictures (now: two rows, then refuse with a reason).

## Next

- Looks against `/mnt/project-files/palace/refs/repaint/m1-*.webp` (repaints of blank
  verify shots). Still open: cracked, stained plaster (walls read too clean), plants and urns
  (AssetGenerator), dust motes in rooms, finer marble veins, a fade or glow as you pass a door.
- CI: the Engine is a private git dependency, so a CI job needs a token with read
  access to it before fmt/clippy/tests can run on GitHub.
- M3 rooms from queries (and creating rooms in the world), M4 video (FFmpeg + engine
  texture update in place), M5 polish.
- Editing follow-ups: snap corners to right angles, move doors along walls, finishes
  from AssetGenerator (panelling, damask).

## Traps

- Engine Linux build needs `libasound2-dev`, `libudev-dev`, `libxkbcommon-x11-0` (verify).
- A verify run of the demo is ~2 min per 300 frames on lavapipe.

# Board

One screen, overwritten in place.

## Now

- Milestone 1 is on `main` (Arnd: "please always push to main, i do not do git").
- Engine fix ArndRosemeier/Engine#384 (lamps behind doorways) merged; Cargo.lock follows Engine main.
- Look pass 1 landed: brass picture light + warm cone over every picture, velvet benches
  (AssetGenerator #271), gilded frames, stucco walls, marble floor (Engine #387).
- Next: M2 room editing (Arnd agreed: click to select, mouse wheel moves it toward/away;
  walls, ceiling, corners, nooks; Ctrl+Z; shapes saved in the index) and a texture picker
  for walls, floor and ceiling (Arnd: "We should provide a selection.").

## Next

- Looks against `/mnt/project-files/palace/refs/repaint/m1-*.webp` (repaints of blank
  verify shots). Still open: cracked, stained plaster (walls read too clean), carved stone
  skirting and cornice, deeper ornate frames, rugs, plants, dust motes in rooms, finer
  marble veins, halls lit by sconces. Props come from AssetGenerator specs.
- CI: the Engine is a private git dependency, so a CI job needs a token with read
  access to it before fmt/clippy/tests can run on GitHub.
- M2 editing walls and nooks, M3 rooms from queries, M4 video (FFmpeg + engine
  texture update in place), M5 polish.

## Traps

- Engine Linux build needs `libasound2-dev`, `libudev-dev`, `libxkbcommon-x11-0` (verify).
- A verify run of the demo is ~2 min per 300 frames on lavapipe.

# Board

One screen, overwritten in place.

## Now

- Branch `claude/project-thread-gcalw9` holds milestone 1 (first landing). No `main` yet:
  the pull request base needs Arnd's choice.
- Engine PR ArndRosemeier/Engine#384 (lamps behind doorways). After it merges:
  `cargo update -p engine` here so rooms behind doors are lit.

## Next

- M1 looks against `/mnt/project-files/palace/refs/gallery.webp`. Gap list: pilasters and
  bays, vaulted or coffered ceiling, arched stone doorways, gilded frames, brass picture
  lights over each frame, veined marble floor, benches, rugs, plants, small clutter, light
  shafts and dust. Props come from AssetGenerator specs (Arnd: use assetgenerator).
- CI: the Engine is a private git dependency, so a CI job needs a token with read
  access to it before fmt/clippy/tests can run on GitHub.
- M2 editing walls and nooks, M3 rooms from queries, M4 video (FFmpeg + engine
  texture update in place), M5 polish.

## Traps

- Engine Linux build needs `libasound2-dev`, `libudev-dev`, `libxkbcommon-x11-0` (verify).
- A verify run of the demo is ~2 min per 300 frames on lavapipe.

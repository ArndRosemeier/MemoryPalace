# Board

One screen, overwritten in place.

## Now

- Milestone 1 is on `main` (Arnd: "please always push to main, i do not do git").
- Engine fix ArndRosemeier/Engine#384 (lamps behind doorways) merged; Cargo.lock follows Engine main.
- Look pass under way: props from AssetGenerator (picture light, gallery bench).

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

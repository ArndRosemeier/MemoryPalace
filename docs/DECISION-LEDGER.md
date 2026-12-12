# Decision ledger

Append-only. One row per decision: the owner's words, the evidence, what was
rejected, what is unproven.

| # | Date | Decision | Owner's words | Evidence | Rejected | Unproven |
|---|---|---|---|---|---|---|
| 1 | 2026-12-12 | Build M1 (walk the palace, photos only) in its own repo on the Engine | "Yes." (to starting M1 in a new repo) | Design doc: https://claude.ai/artifact/4cAZ189w8p4bsLEjWgkiHg | Building inside the Engine repo | |
| 2 | 2026-12-12 | Prefer tested crates to own code | "I bet most of the missing parts are available as tested rust crates." | Crate review in the design doc | Own HEIC/EXIF/SQLite code | |
| 3 | 2026-12-12 | Read Apple formats: HEIC via heif-oxide (pure Rust); MOV listed now, played in M4 | "The app needs to be able to read the apple image and video formats." | 26 of 26 sample iPhone HEICs decoded at 12 MP, ~0.5 s each | libheif-rs (needs C libheif); ffmpeg for stills | HEIC variants beyond iPhone 12 MP (burst, 48 MP, HDR gain maps) |
| 4 | 2026-12-12 | Up close: near original resolution; tiers 256 / 1024 / full (max 8192) | "When getting close to an image, it needs to show as close as possible to original resolution. Farther away LODs can happen" | `Palace::update_pictures` tier rule | One fixed texture size | GPU memory with many full tiers on low-end cards |
| 5 | 2026-12-12 | Layout independent of any folder scheme | "My media folder is not the only target for this app ... Other users will have different orders or none at all." | `layout.rs` tests (folders, flat by month, many folders) | Assuming YYYY-MM folders | Libraries with deep trees (>4 levels) |
| 6 | 2026-12-12 | SQLite index of file facts, keyed by path + size + mtime | "I think this app needs a cache for image informations from a folder it already knows. In a lightweight DB maybe." | `index::tests::rows_are_trusted_only_while_the_file_is_unchanged` | JSON cache file | Network drives with unreliable mtimes |
| 7 | 2026-12-12 | Known folders open from the index at once; a background pass finds changes | "scanning everything at every start is not good." | `main.rs` `open` | Blocking rescan at start; file watcher (notify) in M1 | Time of a no-change rescan of 58k files on Arnd's PC |
| 8 | 2026-12-12 | First-visit loading screen is a slow walk down an endless gallery of what was found so far, with effects | "The loading screen can be a walk through a seemingly endless galery starting with the already scanned media." / "Make movement slow and smooth, no need to show all images." | `corridor.rs`, verify shot | Progress bar | |
| 9 | 2026-12-12 | All rooms in one space on a 160 m grid, joined by teleporting portals | (design) | Engine lamps/GI are world-space round the camera (render/lights.rs, render/gi.rs at 04c1b53) | One space per room | Light bleeding between neighbouring cells at the grid spacing |
| 10 | 2026-12-12 | Push to `main` directly; merge Engine/AssetGenerator PRs ourselves once CI is green | "please always push to main, i do not do git" | Engine #384 merged after green CI | Leaving PRs for Arnd to merge | |
| 11 | 2026-12-12 | Props (picture lights, benches, rugs, frames) come from AssetGenerator specs | "You are aware that you can use assetgenerator, right?" | `prop_gallery_picture_light`, `prop_gallery_bench` specs | Hand-built meshes in the app | |

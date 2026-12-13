# Memory palace

Point it at a folder of photos and videos and walk through it: a building of
gallery rooms joined by doors that are portals, so rooms can be any size and
lie anywhere. Built on [the Engine](https://github.com/ArndRosemeier/Engine).

Milestone 1 (this state): walk the palace, photos only. Videos hang as dark
panels with their name; playback comes in milestone 4.

## Download

Windows installer (free, MIT): [MemoryPalace-Setup.exe](https://github.com/ArndRosemeier/MemoryPalace/releases/latest/download/MemoryPalace-Setup.exe),
built by CI from every push to main (`.github/workflows/windows-installer.yml`,
`installer/palace.iss`). The website is in `site/` (static files; how to put
it on a server: `site/UPLOAD.md`).

## Run it from source

On Windows, double-click `start.bat`: it fetches the newest version, builds and
starts (pass a folder to it, or pick one in the dialog). Otherwise:

```bash
cargo run --release -- <media folder>      # or set PALACE_MEDIA, or pick in the dialog
```

- **WASD / arrows** walk, **Shift** walks faster, **Q/E** turn, **right mouse** looks around.
- **Click a picture** to step up to it: it loads at (near) original resolution.
  Click or move to step back. **Escape** quits.

The folder is only read, never written. What the app learns about it (sizes,
capture dates, orientation, Live Photo pairs) goes in a SQLite index, and
thumbnails go in a disk cache, both in the user's cache folder
(`%LOCALAPPDATA%\MemoryPalace\<hash>` on Windows, `~/.cache/memory-palace/<hash>`
on Linux; `PALACE_CACHE` overrides it).

- **First visit to a folder:** a slow walk down an endless gallery whose walls
  fill with what the scan has found so far; it opens into the palace when done.
- **Later visits:** the palace opens at once from the index. A background pass
  reads only new or changed files; if anything changed, the palace updates the
  next time you are in the entrance hall.

## How rooms are chosen

The layout must work for any library, not one folder scheme:

- Subfolders become galleries (a folder's own pictures are its room; its
  subfolders are doors from it).
- Pictures loose in a folder with no structure are grouped by capture month.
- A room holds at most 160 pictures (bigger groups chain into parts) and a
  hall at most 10 doors (more are split by decade, then year).

## Formats

JPEG, PNG, WebP via `image`; HEIC/HEIF via `heif-oxide` (pure Rust, no C
libraries); EXIF orientation and capture date via `kamadak-exif`. MOV/MP4 are
listed (Live Photo videos are paired with their photo and not shown twice).

## Checks

```bash
cargo test --release                      # fast tests, each well under 100 ms
PALACE_MEDIA=<folder> PALACE_CACHE=/tmp/pc PALACE_DEMO=1 \
  python <Engine>/tools/verify.py memory_palace --manifest-path Cargo.toml --frames 2600 --shots 300,1100,2100
```

`PALACE_DEMO=1` plays a scripted visit (corridor, hall, through a door, up to
a picture) and decodes synchronously so frames repeat.

Process docs: [AGENTS.md](AGENTS.md), [docs/](docs/).

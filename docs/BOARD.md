# Board

One screen, overwritten in place.

## Now

- 2026-12-13: a download website (`site/`, static files for Arnd's server, `site/UPLOAD.md`) and a Windows installer (Inno Setup, `installer/palace.iss`) built by CI on every push to main and published as a GitHub release; the site's buttons point at the newest release (ledger 68). Next: Arnd uploads the site; code signing later.
- 2026-12-13: real picture lamps capped at 24 per room, shared by neighbouring pictures on a
  wall (ledger 62), and Engine 0.323 steadies the bounce light: against the floor/ceiling
  flicker in big rooms. Next: re-measure flicker and the room-entry stall on Arnd's PC.
- 2026-12-13: the app remembers where you stood and starts there; a brass medallion (or Home)
  goes straight back to the entrance hall; doors back are green marble with gilt flutes; the
  console no longer stays behind in a room (ledger 54). Next: the short stall entering a room, the
  floor/ceiling flicker in big rooms, sideways photos in one December room (asked Arnd).
- 2026-12-13: videos play on their wall with sound (click one; click again to pause), as
  their poster with a gilt play button until then. Windows only (Media Foundation). Waiting
  for Arnd to try it on his PC.
- 2026-12-13: rescan from the console (lever on the open folder asks first).
- 2026-12-13: a settings machine in the entrance hall (picture and room lights, walk and turn speed, vsync, quality, frames gauge); wall map wheel zoom; Places hall no longer dark after a trip behind an obelisk door. Waiting for Arnd to try it.
- 2026-12-13: the Places hall's wall map: click and drag an area, it is laid on the floor (finer 1:10m outlines), doors for the pictures inside it; tiles painted finer up close. The wheel zoom is gone (ledger 47). Waiting for Arnd to try it.
- 2026-12-13: the Places wing: a round map hall, wheel zoom round the feet, obelisk doors named after towns that open into their galleries. Waiting for Arnd to try it.
- 2026-12-13: the Months wing is a hall of years, each opening into its months (up to 12 doors, empty months left out). Places wing next (ledger 28).
- 2026-12-13: second test round: door plates in raised gilt letters, room names always on the
  wall in view, mats as rings (light cones through doors), and two Engine fixes (PR #396): no
  black doorway, steadier bounce light; the app now really gets its 60° lens. Waiting for Arnd
  to try it.
- 2026-12-13: the console made easier (tooltips, a crank each way, the facing plate lit) and the entrance hall furnished as a scientist's hall after new references (refs/hall2): shelves, cabinet, orrery, globe, telescope, palms, reading chair, maps, wheels, pipes, chandelier. Next: the Places wing (ledger 28).
- 2026-12-13: the entrance hall's Jules Verne console (name drum, crank, lever, gauges), wings for Folders and Months with emblems over their doors, no folder dialog (last folder remembered). Next: the Places wing (map hall, wheel zoom, obelisk doors), see ledger 28.
- Open questions for Arnd: per-wall finishes or per room (now per room); a denser hang when
  a room shrinks below its pictures (now: two rows, then refuse with a reason).

## Next

- Looks against `/mnt/project-files/palace/refs/repaint/m1-*.webp` (repaints of blank
  verify shots). Still open: cracked, stained plaster (walls read too clean), plants and urns
  (AssetGenerator), dust motes in rooms, finer marble veins, a fade or glow as you pass a door.
- CI runs only the Windows installer build (`.github/workflows/windows-installer.yml`);
  fmt/clippy/tests on GitHub are still to come (the Engine is public now, no token needed).
- M3 rooms from queries (and creating rooms in the world), video seeking and a progress bar, M5 polish.
- Editing follow-ups: snap corners to right angles, move doors along walls, finishes
  from AssetGenerator (panelling, damask).

## Traps

- Engine Linux build needs `libasound2-dev`, `libudev-dev`, `libxkbcommon-x11-0` (verify).
- A verify run of the demo is ~2 min per 300 frames on lavapipe.

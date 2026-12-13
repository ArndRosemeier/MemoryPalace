# Working on the memory palace (for coding agents)

A desktop app on the Engine (Rust, wgpu). Read the Engine's `AGENTS.md`
for the engine model and its rules, especially rule 12 (a reference picture
before any scene work, repaint verify shots) and rule 13 (almost nothing is
smooth). Arnd's process (Toolbox `docs/WAY-OF-WORKING.md`) applies: the
durable docs below are amended in the same commit as the change they record.

| Doc | Answers |
|---|---|
| [docs/DECISION-LEDGER.md](docs/DECISION-LEDGER.md) | Why is it like this? (append-only, owner quoted) |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Where is the one way to do X? (canonical spine, modules) |
| [docs/BOARD.md](docs/BOARD.md) | What is happening now? (one screen, overwritten) |
| [docs/TESTING.md](docs/TESTING.md) | What proves it, and what was run? |

## Rules

- The media folder is **read only**. Nothing may write, move or rename in it.
- Never commit user media, thumbnails, or API keys. Test with your own folder.
- The layout must not depend on one folder scheme (Arnd: "Other users will
  have different orders or none at all.").
- Up close a picture shows at (near) original resolution; lower tiers only
  farther away.
- No silent fallbacks: a file that cannot be read shows as a red panel with
  the reason, and counts on the HUD.
- Prefer tested crates to own code (Arnd).
- Fast tests finish in 100 ms or less each; CI tests within 2 minutes. Slow
  suites (verify runs) only when Arnd starts or approves them.
- Release builds for anything that renders.
- Every push to main raises the version by 0.001 with a note for "What's new"
  (Arnd, 2026-12-13: "starting with 0.100 and increasing by 0.001 each merge"):
  `python tools/bump_version.py "what it brings"`, which edits `CHANGELOG.md`
  and `Cargo.toml` (the app reads the changelog at build time, `src/version.rs`).
  After merging another push, `python tools/bump_version.py --renumber`.

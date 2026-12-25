# winorbit

The zoomable map of the session: windows, apps, games, pins and settings on one surface. It opens with the Win key or Alt+Tab.
A Cargo project of its own (`target\` and `Cargo.lock` here), built for speed instead of size. No translations: English only.

| Path | What |
|---|---|
| `core/` | camera, springs, layouts, search, config. No Windows calls, all of it tested |
| `src/host/` | the window: messages, input, modes (hidden, shown, leaving, docked), commands |
| `src/ui/` | what is on the map and how it is drawn |
| `src/sys/` | Win32: Direct2D and DirectComposition, windows, hooks, shell |
| `src/data/` | everything loaded on worker threads |
| `src/dev.rs` | `--shots <dir>` draws every view offscreen into images |

- It uses the `windows` crate, not `windows-sys`: Direct2D, DirectComposition and DirectWrite are COM.
- Everything else follows the repository: files up to 300 lines (ADR-0001), comments that say why, pure logic in `core/`.
- Window thumbnails are drawn by DWM above our own pixels, so menus and text over them live in a second window (the HUD).
- Blocks are described in `src/ui/world/blocks.rs` and nowhere else: name, seat, filling, cards. The views in
  `core/src/layout/` only know seats, not names. A new block is one function there.
- Nothing slow on the window's thread: while it is busy, Alt+Tab waits for it.
- `sys/{swap,shellkeys,bars,snip}.rs` and `bin/watchdog.rs` run Windows without Explorer. WinRust's bar replaces them; they go
  once it has proved itself (stage 4 of the plan in the old WinOrbit folder), so do not build on them.
- Do not start `winorbit.exe` or `orbital-watchdog.exe` to try a change unless asked. Check with
  `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`, and look at `--shots`.

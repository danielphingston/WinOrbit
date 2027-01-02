# orbit-wm

An i3-style tiling window manager that goes along with WinOrbit. English only. Works without WinRust's bar and without WinOrbit.

| Path | What |
|---|---|
| `orbitwm.conf` | the config file a first start writes; a test checks that it has no mistakes |
| `src/core/` | no Windows calls, all of it tested: `tree/` (one workspace), `arrange.rs` (tree to rectangles), `model/` (workspaces, screens, commands, scratchpad, marks), `plan.rs` (what the screen should look like), `config.rs`, `look.rs`, `command.rs`, `parse.rs`, `rules.rs`, `keys.rs` |
| `src/app/` | the program: `follow.rs` what windows do, `commands.rs` shortcuts, `apply.rs` carries out the plan, `settle.rs` checks that windows went and stayed where they belong |
| `src/sys/` | Win32: hook, window events, moving, cloaking, borders, the titles of tabs (`strips.rs`), tiles with icons (`icons.rs`), the animated zoom (`flight.rs`: tiles cut out of a picture of the screen, `picture.rs`, move over the windows, on a thread of its own; the paths are in `core/flight.rs`), the workspaces on PowerToys' dock (`dock.rs`), what WinOrbit's map reads from our windows (`notes.rs`), giving windows back |

- One thread owns all state. The hook thread only compares keys and posts messages.
- Every change goes through the model, then `plan()`, then `apply`. Nothing else moves or hides windows.
- **A cloaked window cannot be reached by the user.** So: `restore::write` before anything is hidden, the guard process has to
  run, and whatever forgets a window shows it first.
- Cloaking uses an undocumented interface of Explorer (`sys/cloak.rs`) and falls back to minimising.
- The bar (`plugins/topbar/src/orbit_wm.rs`) and WinOrbit (`sys/windows/mod.rs`, `sys/tiling.rs`) coordinate through window properties:
  - on `OrbitWm`: `OrbitWm.<mods>.<key>` (value `bind_id + 1`, also used by elevated `winorbit-keys` to forward shortcuts over admin windows), `OrbitWmOn1` (`1` = Workspace 1 active, `2` = another workspace, removed = paused/off; changes post registered message `OrbitWmOn1Changed` to `WinOrbitMap`), and `OrbitWmAdmin.<hwnd>` (`1` for elevated windows tracked on Desktop Workspace 1 so WinOrbit still lists them while cloaked).
  - on `WinOrbitMap`: `WinOrbitTaskbarWs1` (`1` when WinOrbit hides Explorer's taskbar on Workspaces 2+ so `screens.rs` reclaims that edge in `work_no_bar`).
  - on managed windows: `OrbitWmSpace`, `OrbitWmTab` (on tabs and windows shown as icons).
- After each change of the model `keep_in_sight` (`model/view.rs`) sees to it that the window with the focus is no icon.
- `tests/pipeline.rs` goes from the config file and a key to where every window is, without a desktop: also thousands of shortcuts
  in any order. It runs with `cargo test` and in CI.
- `cargo test -p orbit-wm live_ -- --ignored` tries hiding, moving and focus on two windows it opens itself.
- `python -X utf8 plugins/orbit-wm/tests/live.py [parts]` presses real keys and moves windows of its own, on workspace 8 and with
  its own settings. It takes the keyboard for some minutes and replaces the running orbit-wm meanwhile: only when the user agrees.
- WinOrbit starts and ends it (`plugins/winorbit/src/sys/tiling.rs`) and installs it into its own folder (`src/install/tools/apps.rs`).
  End it with `--stop` or WM_CLOSE. Killing every orbit-wm.exe kills the guard too, and windows stay hidden until the next start.
- Do not start `orbit-wm.exe` to try a change unless asked: it moves every window of the user. Check with
  `scripts\check.ps1 -p orbit-wm`.

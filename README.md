# WinOrbit

One continuous, zoomable map of your PC: live windows, pinned places, apps, games, recent files and the state of the machine. There are no pages. You zoom from the whole desktop into a folder, into a file, into its text, and every step in between is drawn.

[![WinOrbit gliding between windows with Alt+Tab, zooming into folders and scrolling a text file](docs/winorbit-demo.webp)](docs/winorbit-demo.mp4)

[Watch the whole tour](https://github.com/user-attachments/assets/f91cf8ff-3cfa-427b-a4ac-fbf8b0d70de0) (46 seconds). WinOrbit drew every frame; the windows, files and games in it are made up.

## Tiling

A tiling window manager like i3 comes with WinOrbit. It is off until you turn it on: Options > Tiling > **Tile windows**. New windows then find their own place side by side, on up to ten workspaces, and the map shows each workspace as it looks on the screen.

[![Tiling: new windows take their places, the focus and windows move, a group is zoomed into, workspaces switch, and tiles become tabs](docs/tiling-demo.webp)](docs/tiling-demo.mp4)

Recorded on a real desktop (30 seconds, click for the video). The programs in it are made up. [All shortcuts](#tiling-shortcuts)

## About

Built on **[WinRust](https://github.com/HuhDept/WinRust)**, native Windows tools in Rust by its authors and [contributors](CONTRIBUTORS.md). WinRust is the core: its installer sets WinOrbit up, and its taskbar, File Explorer, search and Task Manager are here to install next to the map if you want them. This is a separate fork. The WinRust project does not maintain it, so please report problems with it here and not there. WinRust's own README is [README.winrust.md](README.winrust.md).

For Windows 11, x64. Written in Rust, drawn with Direct2D and DirectComposition.

## What it does

- **Home** shows the clock, CPU, memory, graphics card and a power button, with your windows, pins, apps, Steam shelves, recent files and Windows settings around it. Every block can be moved and resized.
- **Zoom** into anything with the wheel. Zooming far enough into a window enters it. Text files scroll in place, at any size.
- **Alt+Tab** and the **Windows key** open the map. Both can be given back to Windows.
- **[Tiling](#tiling)** puts windows side by side on workspaces, if you turn it on.
- **Type** anywhere to search windows, apps, games, files and commands.
- **Game controllers** move through everything too.
- **Your own**: three layouts, themes, wallpapers, motion presets, sticky notes & to-do lists in the wings beside home, and apps that always live beside home.
- **Light at rest**: frames are drawn only while something changes. Hidden for five minutes, or while a game has the screen, it frees its pictures.

## Build and install

Download `WinOrbit-setup.exe` from [Releases](../../releases), run it as administrator and press **Install**. Only **WinOrbit** is picked on a new system; click the others to add them. `SHA256SUMS.txt` next to it has its checksum. See our [Code signing policy](CODE_SIGNING.md) for signing status and verification details (releases are not yet signed, so Windows SmartScreen may warn; once approved, free code signing will be provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/)). The releases on WinRust's own page do not contain WinOrbit.

To build it yourself you need [Rust](https://rustup.rs) with the MSVC build tools. In this folder:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```

That makes `target\release\plugin-launcher.exe`, the installer with every program inside. Run it as administrator and install **WinOrbit**. The other programs are optional: WinOrbit works with plain Windows Explorer. What each of them changes in Windows is listed in [WinRust's README](README.winrust.md#what-gets-installed).

To update, install the newer version over the old one. This fork does not take WinRust's releases by itself, as they would replace its programs with ones that do not know WinOrbit.

To remove it, uninstall **WinOrbit** in the same installer. Your settings stay in `%APPDATA%\WinOrbit`.

### What installing WinOrbit changes

- The program in `Program Files\WinOrbit` and a Start menu shortcut. Next to it lies `orbit-wm.exe`, which tiles windows and does nothing until you turn it on under Options > Tiling.
- A scheduled task that starts it as soon as you sign in, ahead of other programs and with your normal rights. Options > Behaviour > Start with Windows turns that off.
- A small helper with administrator rights, also a scheduled task. Windows hides keys typed into administrator windows from normal programs, so it passes on Alt+Tab and the like from there. Options > Alt+Tab > Work over administrator windows removes it.

## Controls

| Input | Does |
|---|---|
| `Win` | Home |
| `Alt+Tab` | All windows. Release Alt to switch. `Win` leads back to the block with the windows, or to the preview beside home if you came from there |
| Wheel | Zoom at the cursor |
| Drag | Move the map. A block's title moves the block, its edge resizes it |
| Click, double-click | Go to it, open it |
| Right-click | Menu. On the background one level out |
| Arrows, `Enter` | Move the highlight, go to it, open it |
| Just type | Search |
| View + Menu on a controller | Open the map from anywhere |

All of them, the options, the commands and the limits: **[plugins/winorbit/README.md](plugins/winorbit/README.md)**.

## Tiling shortcuts

These are there once tiling is on (Options > Tiling > **Tile windows**):

| Input | Does |
|---|---|
| `Win+1` … `Win+9`, `Win+0` | Go to a workspace |
| `Win+Shift+1` … `Win+Shift+0` | Send the window to a workspace |
| `Win+PgUp`, `Win+PgDn` | Previous, next workspace |
| `Win`+arrows | Move the focus |
| `Win+Shift`+arrows | Move the window |
| `Win`+wheel, `Win+Ctrl+Up` and `Down` | Zoom into a group of windows and out again |
| `Win+W`, `Win+Shift+W`, `Win+T` | Tabs, stacked, back to tiles. `Win+T` again turns them |
| `Win+H`, `Win+B` | Open the next window beside, below |
| `Win+F` | Full screen |
| `Win+Shift+Space` | Let the window float, or tile it again |
| `Win+Shift+\`, `Win+\` | Put the window aside on the scratchpad, show it again |
| `Win+Z` | Resize with the arrows, `Esc` ends it |
| `Win+Y` | Title bars on or off |
| `Win+Enter`, `Win+Shift+Q` | Terminal, close the window |
| `Win`+right-click a window | [Its menu](#the-menu-of-a-window) |
| Drag a tile, drag its edge | Swap it with another one, resize it |
| `Win+Shift+P` | Pause tiling: all windows go back where they were |

They take the place of what Windows does with the same keys. All of them, the gaps, borders, colours and rules are in `%APPDATA%\WinOrbit\orbitwm.conf`, and `Win+F5` reads it again. More in **[plugins/orbit-wm/README.md](plugins/orbit-wm/README.md)**.

Programs can open on a workspace of their own. These lines in the same file pin Discord to workspace 9, let every other program open where it was last, and go along to wherever it opens:

```
assign [exe="^discord"] 9
remember_workspace yes
follow_new_windows yes
```

### The menu of a window

`Win`+right-click on a window does the same without a file. It can:

- move the window to another workspace, or put it aside
- let its program always open on a certain workspace, or where it was last
- let it float, fill the screen, or show its group side by side, as tabs or stacked
- leave its program out of tiling, and take it back in

What you choose for a program is kept in `orbitwm-menu.conf`, next to your own file. `window_menu no` turns the menu off.

### Games and Desktop Workspace 1

By default, a game that fills the screen gets a workspace to itself. You go there when it starts, nothing else opens there, and when it ends you are back where you were. `Alt+Tab` and the map lead to it. It has no number, but you can give it a shortcut in `orbitwm.conf`:

```
bindsym $mod+Shift+g games show
```

`game_workspace no` puts games on the workspaces like everything else. In a game `Win`+right-click belongs to the game, unless you set `menu_in_games yes`.

Optional **Workspace 1 as non-tiled desktop** (**Options > Tiling**, or `desktop_workspace_1 yes` in `orbitwm.conf`) turns Workspace 1 into a normal non-tiled Windows desktop (`Workspace 1 · Desktop`) that takes full-screen games, orphaned dialogs (such as file copy windows), and administrator windows as a fallback. You can pair it with **Show taskbar only on Workspace 1** (**Options > Tiling** or **Options > Taskbar**) to keep the Windows taskbar on Workspace 1 while hiding it on Workspaces 2+.

## Development

| Path | What |
|---|---|
| `plugins/winorbit/` | WinOrbit, a Cargo project of its own |
| `plugins/orbit-wm/` | A tiling window manager like i3 that is installed with it. Options > Tiling turns it on |
| `src/`, `common/` | WinRust's installer and shared code |
| `plugins/` | WinRust's programs |

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1
```

runs clippy and the tests of everything. `scripts\release.ps1 0.3.0` sets the version, runs the same checks and pushes the tag `winorbit-v0.3.0`; GitHub then builds, tests and publishes the installer. With `-DryRun` nothing is committed or pushed. [AGENTS.md](AGENTS.md) and [plugins/winorbit/AGENTS.md](plugins/winorbit/AGENTS.md) have the rules of the code.

## Credit and licence

WinRust is made by [HuhDept](https://github.com/HuhDept/WinRust) and its [contributors](CONTRIBUTORS.md). Its copyright notices and licences apply here unchanged: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. WinOrbit is under the same licences.

WinRust's authors also publish a [notice on AI training](ANTHROPIC-AI-TRAINING-REFUSAL.md) about their work. It is kept here as they wrote it.

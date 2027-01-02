# orbit-wm

Tiles the windows of the desktop as [i3](https://i3wm.org) does, next to WinOrbit. Written in Rust, with i3's own config format.

It is installed with WinOrbit: **Options > Tiling > Tile windows** on the map turns it on and off. Once on, it starts with WinOrbit.
On its own, built with `cargo build --release -p orbit-wm`, it is `target\release\orbit-wm.exe`.

| Keys | Does |
|---|---|
| `Win+1` .. `Win+0` | Workspace 1 to 10 |
| `Win+Shift+1` .. `0` | Sends the window there |
| `Win+Page Up` / `Page Down` | Previous, next workspace |
| `Win`+arrows, `Win+Shift`+arrows | Focus, move |
| `Win+H`, `Win+B` | The next window opens beside this one, or below it. Otherwise it takes half of this tile along its longer side (`auto_split no` turns that off) |
| `Win+T` | Turns the split around, or makes one of tabs again |
| `Win+W`, `Win+Shift+W` | Tabbed, stacked: one window at a time under the titles of all. A click or the wheel on the titles changes it, as do the arrows |
| `Win+F` | Full screen |
| `Win`+right-click | The menu of the window under the pointer |
| `Win`+wheel, `Win+Ctrl+Up` / `Down` | Zooms into the group of tiles under the pointer, then a smaller one, then one window; and out again |
| `Win+Y` | Title bars of the tiles off and on |
| `Win+Shift+Space`, `Win+Ctrl+Space` | Floating on or off, focus between floating windows and tiles |
| `Win+Shift+\`, `Win+\` | Puts the window aside on the scratchpad; shows it on any workspace, or hides it again |
| `Win+Shift+M`, `Win+'` | Then `A`, `S`, `D` or `F`: marks the window with that letter, goes back to the one with it |
| `Win+Shift+A`, `Win+Shift+Z` | Selects the split around the window, or back into it |
| `Win+Z` | Resizing with the arrows, Esc ends it |
| `Win+Ctrl+=`, `Win+Ctrl+-` | Wider and narrower gaps |
| `Win+Enter`, `Win+Shift+Q` | Terminal, close the window |
| `Win+F5` | Reads the config file again |
| `Win+Shift+P` | Pauses: all windows go back where they were. Again: tiles them, each on its workspace |
| `Win+Shift+E` | Ends it, windows go back too. It is there again after the next sign-in, unless turned off on the map |

Tiles can be dragged with the mouse: onto another one to trade places, by an edge to resize.

A group whose windows do not fit into its tile, as programs get only so small, becomes one tile with their icons. The programs keep
running. `Win`+wheel over it, `Win+Ctrl+Up` with it selected or a click on an icon gives the group the whole screen; zooming out
folds it up again. The zoom is animated; `zoom_animation` sets how many milliseconds it takes, or `no`. A new window that lands there is zoomed into, so that it is seen.

## Configuration

`%APPDATA%\WinOrbit\orbitwm.conf`, written on the first start. Keys, gaps, borders, colours and rules are in it. `set $mod Mod1` makes
Alt the key to hold instead of Win. `orbit-wm --check` lists lines it does not understand; they are skipped.

Not in i3: `remember_workspace yes|no|[exe="..."] yes|no`, `assign [exe="..."] current`, `ignore [exe="..."]`, `menu`, `window_menu yes|no`, `menu_in_games yes|no`, `game_workspace yes|no`, `desktop_workspace_1 yes|no`, `games show`, `default_workspace 5|current`, `follow_new_windows yes|no`, `auto_split yes|golden|no`, `zoom in|out|off`, `zoom_animation 200|no`, `title_bars show|hide|toggle`, `corners round|square|default`, `tiling toggle`, `exe=` in rules, and rules know `^`, `$`, `.*` and `|` instead of full
regular expressions. Marks are on windows, not on splits. Not supported yet: `bar { }`, moving the mouse to focus.

Where programs open:

```
# pinned to workspace 9. The name is in the Task Manager, under Details
assign [exe="^discord"] 9
# opens where it was last, also after a restart of the PC. A line for each program, or yes for all
remember_workspace [exe="^zen"]
# all others that have no window yet. "current" is the workspace in use
default_workspace 5
# goes to the workspace on which a window opens
follow_new_windows yes
```

A pin counts for more than the last workspace, and that for more than the default one. A second window of a program opens on the
workspace in use, unless it is pinned. When tiling starts, windows that are pinned or remembered go to their workspaces, and the others
stay. `%APPDATA%\WinOrbit\wm-last.txt` has the names of the programs that are remembered, and their workspaces.

## The menu of a window

`Win`+right-click opens it for the window under the pointer: where the window goes, where its program opens from now on, floating, full
screen, the layout of its group, leaving its program alone, closing. On the desktop it only has what is for tiling as a whole.
`bindsym $mod+Shift+x menu` puts it on a key as well, `window_menu no` takes it away.

What is chosen there for a program is kept in `%APPDATA%\WinOrbit\orbitwm-menu.conf`. It is read after `orbitwm.conf`, and so counts for
more. Delete it to forget all of that.

## Games

A window that fills the screen by itself, as a game does, has a workspace to itself, without a number: nothing else opens there or can
be sent there. Starting the game leads there, and so do Alt+Tab, the map and `games show`, which goes on to the next game if there are
several, and then back. When a game ends, what was there before is back. A game that opens as a window and fills the screen within a minute
counts as well. It is never moved or resized.

- A program that is pinned with `assign` opens on that workspace, also if it fills the screen.
- `Win`+right-click is left to the game, unless `menu_in_games yes`.
- `game_workspace no`: games are on the workspaces like all others, over or behind the tiles.
- `desktop_workspace_1 yes`: Workspace 1 stays a normal non-tiled desktop (`Workspace 1 · Desktop`) with native window placement and Z-order, taking full-screen games, orphaned floating dialogs, and administrator windows as a fallback. Can also be toggled in WinOrbit under **Options > Tiling > Workspace 1 as non-tiled desktop** (stored in `orbitwm-menu.conf`, which overrides `orbitwm.conf`).
- One that stays above all other windows is left alone, and is seen on every workspace.

## Limits

- Administrator windows are never tiled or moved. With `desktop_workspace_1 yes`, they stay pinned to Workspace 1 and are cloaked on other workspaces via Explorer's shell view; when WinOrbit's elevated key helper (`winorbit-keys`) is installed, `orbit-wm` shortcuts also work while an administrator window is in front. Otherwise administrator windows are left alone and shortcuts do not work over them.
- `Win+L` always locks the PC.
- With the dock of PowerToys' Command Palette, the workspaces are on it (without that dock nothing is shown, and all else works): a click or the wheel switches. `dock_workspaces` in the
  settings file moves them or turns them off.
- The drop-down terminal (``Win+` ``) is left alone. Other terminal windows are tiled.
- Title bars can only be taken off if Windows draws them. Browsers, terminals and many new programs draw their own.
  Without them, tiles cannot be dragged with the mouse, only with the arrows.
- Programs with a minimum size get that room from their neighbours. If there is not enough, they overlap.
- Windows' own virtual desktops: only the one it was started on is tiled.
- WinRust's bar and WinOrbit have to be from the same build. An older bar takes `Win+1` to `Win+9` for itself.

If it ends in any way, also by a crash, a second copy of it puts all windows back. Should one stay hidden: `orbit-wm --restore`.

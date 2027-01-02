# WinOrbit

One continuous, zoomable map of your PC: live windows, pinned places, apps, games, recent files and the state of the machine. There are no pages. You zoom from the whole desktop into a folder, into a file, into its text, and every step in between is drawn.

## Run

```powershell
cargo build --release
.\target\release\winorbit.exe
```

It lives in the tray and runs next to Explorer. Nothing is replaced, and WinRust's other programs are not needed.

| Input | Does |
|---|---|
| `Alt+Tab` | Shows all windows. Tab, Shift+Tab or arrows pick, releasing Alt switches, Esc cancels. The next `Win` flies back out to the block with the windows. Only a window that was entered through its preview beside home goes back there. Hold Alt without picking until the map settles and it stays open |
| `Win` | Opens the map at home. On the map it goes back home first, then closes it. Options > Behaviour > Windows key opens home gives the key back to Start |
| `` Alt+` `` or tray icon | Open or close the map |
| Wheel | Zoom at the cursor. Zooming far enough into a window enters it |
| Wheel over a text file that fills the view | Scrolls it, at any size: only the part you look at is read. The bar on the right jumps anywhere, `Page Up` / `Page Down`, arrows, `End` and `Ctrl+Home` work too. `Ctrl`+wheel zooms |
| Wheel once more on something that fills the view | Opens it: an app, a game, a place, a settings page or a file. Options > Behaviour > One more scroll opens things turns this off |
| `Shift`+wheel, `Page Up` / `Page Down` | Step to the neighbour at this depth, e.g. from one game shelf or game to the next |
| Drag | Pan, with momentum |
| Drag a block's title, or the top of the clock | Move it |
| Click the figures in the zoomed-in clock | Task Manager |
| Power button at the foot of the clock | Lock, Sleep, Restart, Shut down. The last two take a second click, and a program with unsaved work can still stop them |
| Drag a block's edge or corner | Resize it. The clock resizes by its rim. While moving or resizing, hold `Shift` to snap to other blocks and a grid, Esc puts it back |
| Right-click a block | Larger, Smaller, reset its size and position |
| Click / double-click | Go to it / open it. Photos, videos and PDFs open with one click |
| Right-click a card | Pin, group, show on the left or right, close, use a picture as wallpaper |
| Right-click the background, Backspace, Esc | One level out (Esc at the top closes the map) |
| Middle-click | Close a window |
| Arrows, Enter | Move the highlight, go to it, open it. Arrows stay in the folder or block until nothing follows that way; from a file or folder that fills the view they go to the next one |
| Just type, or `Ctrl+K` | Search windows, apps, games, files and commands |
| `1` `2` `3` | Stellar, Matrix, Spectra layouts |
| `Tab` | Next theme |
| `Ctrl+E`, `Ctrl+I` | File Explorer, Windows Settings |
| Drop files on the map, `Ctrl+D`, `Ctrl+P` | Pin. `Del` unpins, `Ctrl+Z` / `Ctrl+Y` undo and redo |
| `F12` | Frame timings |

Installed, it opens by itself as soon as you sign in. A scheduled task starts it, because Windows holds back what is in its own startup list. It starts with high priority, ahead of the other programs, and goes back to normal after a minute. Under Options > Behaviour, Open at sign-in makes it wait hidden instead and Start with Windows turns the start off.

**Split screen:** right-click a window > Split screen puts it on one half of the screen, and the window that was in front before the map on the other.

**Upright:** a computer with a touch screen that is held upright gets a layout of its own. Blocks that are moved there stay where they are when it is turned back.

**Photos and files:** opening a photo, a video or a PDF shows it in home, together with everything else in its folder: photos, videos, PDF, text and other documents. Right-click a folder > Browse photos and files shows it as a grid by month, with filters and favourites. Options > Behaviour > View photos, videos and PDFs in home turns this off. Nothing here changes a file: favourites and quarter turns are kept in `photos.toml` beside the settings.

| In the viewer | Does |
|---|---|
| Wheel, pinch, double-click | Zoom where the pointer is; further out leads back |
| Wheel over the film strip, swipe, ← → | Other files |
| Pull down, Esc | Close |
| Tap | Hide or show the controls |
| G, F, I | Grid, favourite, about the file |
| R, Shift+R | Turn by a quarter |
| Ctrl+C | Copy the file, to paste it elsewhere |
| A number, or a tap on the page count | Goes to that page of a PDF |
| Space | Slideshow. A video plays or rests |
| Shift+← →, M | Ten seconds back or on, sound on or off |
| Enter | Open in its own program |

**Touch:** fingers and the mouse work side by side. Buttons and menus grow when a finger touches the map and shrink back when the mouse moves (Options > Touch and mouse).

| Finger | Does |
|---|---|
| Tap | Goes to a group or folder, and opens an app, photo, video or PDF |
| Double-tap | Opens anything else |
| Tap the title of the block one is in | One level out |
| Swipe | Moves the map, or scrolls the text that fills it |
| Pinch | Zooms, and comes to rest at the nearest view |
| Hold | Menu, as with a right-click |
| Hold, then move | Carries the block or card. A window goes to one half of the screen at either side |
| Tap the bar at the bottom of a program, or pull it up | Home. Rest before letting go for the windows |
| Push that bar aside | The app used before it |

A screen shows these gestures once, after the first touch. Options > Touch and mouse > Show the gestures brings it back.

The swipes from the edges of the screen stay with Windows.

The bar only shows on touch screens after a touch, gets out of the way of the mouse and stays out of full-screen programs. The keyboard on the screen comes for the search, notes and to-do lists, unless a real one is attached. The back button on the side of a mouse goes one level out.

**Bottom edge:** without a taskbar, holding the pointer at the bottom centre of the screen for 0.4 seconds opens home. Options > Behaviour > Bottom edge opens home sets another time, turns it off, or turns it on with a taskbar as well. `bottom 300` in the search sets any time in milliseconds.

**Game controller** (Xbox and compatible, Options > Behaviour > Game controller):

| Button | Does |
|---|---|
| View + Menu, held half a second | Opens the map from anywhere |
| Left stick, D-pad | Move the highlight |
| A | Go to it, again to open it |
| X | Open it at once |
| B | One level out, closes a menu, at the top closes the map |
| Y | Its menu |
| Triggers | Zoom out and in at the highlight. Far enough into a window enters it |
| Right stick | Move the map, or scroll the text file that fills the view |
| Bumpers | The neighbour at this depth |
| Menu | Options, on the home screen only |
| View | Home, there again closes the map |

**At the bottom right** the map shows what a taskbar would, as long as none is on the screen (or while **Show taskbar only on Workspace 1** is active): network, sound, battery (on laptops) and notifications, and **^** for background system-tray icons. When hiding Windows' taskbar without WinRust's bar, WinOrbit hosts its own tray popup behind **^** (mirroring icon updates to Explorer so Workspace 1's taskbar keeps its icons too). On the sound icon the wheel changes the volume, the middle button mutes, and a click opens a menu with a slider and the outputs to choose from. The other buttons fold away behind **…**, which remembers whether they were open. **Options > Layout** turns either off.

**Options** (one of those buttons) has the motion presets (Calm, Smooth, Snappy, Off) with fine tuning (nothing moves while Animation effects are off in Windows), how scrolling behaves (Free, Settle on the nearest view, One view per notch), the Alt+Tab animation (Fade, Fly, Instant; Small windows switch instantly does that for windows smaller than 40% of the screen), layouts, themes and the wallpaper.

**Blocks:** right-click one and choose **Remove from home** to take it away; what was in it is still found by the search. **Options > Blocks** lists them all and brings them back. The clock and the windows always stay. The menu of the Games block also picks which of its sets are shown (Installed, Favorites and your other Steam collections), and a right-click on a set hides just that one.

**Options > Visualiser** lets home move to what the computer plays; it is off at first. **Ring around the clock** draws bars around it, low tones at the bottom and high ones at the top, in the colours of the wallpaper, the theme or the album cover. **Living wallpaper** makes the bright parts of the wallpaper glow, each colour with other tones, and the picture swell a little on the bass. There are three strengths, 30 or 60 frames per second (30 costs about half as much, and is always used on battery) and a calm mode without flashes, and it can wait for a program that Windows knows as a player. It hears only the sound output, never the microphone, and only while the map is open and something plays.

**Sticky notes and to-do lists:** add notes or checklists from **Options > Widgets** or the search palette (`Add sticky note`, `Add to-do list`). They sit in the wings beside home; click inside to type or check items off. Delete one via its `×` header button, its right-click / long-press menu, **Options > Widgets > Delete widget**, the search palette, or `Delete` while hovered (`Ctrl+Z` undoes deletion).

**Options > Taskbar > Hide the Windows taskbar** keeps it off the screen while WinOrbit runs, and windows get its space. The map then shows the network, sound, notifications and **^** tray popup. **Options > Taskbar > Show taskbar only on Workspace 1** (also under **Options > Tiling**) keeps the Windows taskbar visible on Workspace 1 while hiding it immediately on Workspaces 2+, letting `orbit-wm` reclaim the taskbar height on tiled workspaces without changing Windows' own auto-hide setting. The taskbar comes back in its old mode when WinOrbit ends, also after a crash. If it ever does not, run `winorbit.exe --show-taskbar`. While WinRust's bar runs, that one is hidden instead.

**Options > Tiling > Tile windows** turns [orbit-wm](../orbit-wm/README.md) on and off, a tiling window manager like i3. It is off at first. Once on, it starts together with WinOrbit. Its workspaces are on `Win+1`..`0`, and the map shows the windows of all of them, each workspace as a small picture of the screen, with every window at its place, or its icon where orbit-wm shows only that. Zooming into it opens the workspace as a whole. **Options > Tiling > Workspace 1 as non-tiled desktop** turns Workspace 1 into a normal non-tiled desktop (`Workspace 1 · Desktop`) that acts as a fallback for orphaned dialogs (like Explorer's copy dialog), full-screen games, and administrator windows. `Tiling` in the search box toggles tiling.

**Take a screenshot**, `Win+Shift+S` and `Win+Shift+R` use Windows' own Snipping Tool as long as Explorer runs.

Steam games are grouped into shelves by your Steam collections and favourites. Collections that Steam fills by a rule keep no list on disk, so they are not shown.

Commands in the search box include `pin <app, path or link>`, `left <app>` and `right <app>` to keep an app's live window beside home, `group <name>`, `#rrggbb` for an accent colour, and themes, power plans, lock, sleep and restart.

## Shell mode

Replaces Explorer, including the taskbar and Start menu. Try it for a limited time first; Explorer returns by itself. Open File Explorer windows are closed:

```powershell
.\target\release\orbital-watchdog.exe --trial 300
```

`winorbit.exe --install-shell` makes it permanent for your user and `winorbit.exe --uninstall-shell` undoes that. In shell mode the Win key alone toggles the map and `Win+Tab` opens it on your windows. The watchdog also starts `ShellAppRuntime.exe`, the part of Windows that lets Store apps and Settings run without Explorer. 

While Explorer is away WinOrbit also stands in for it here:

- **Shortcuts**: `Win+E` File Explorer, `Win+R` Run, `Win+I` Settings, `Win+S` / `Win+Q` search, `Win+D` the map, `Win+M` minimise all, `Win+X` options, `Win+P` displays, `Win+G` Game Bar, `Win+U` accessibility, `Win+1`..`9` pins, `Win`+arrows halves, maximise and minimise, volume and media keys. A key that another program has already registered stays with that program, and the log lists those.
- **Screenshots**: Snipping Tool's own capture has been unreliable without Explorer (it depends on `ShellAppRuntime.exe`), so `Win+Shift+S`, `Print Screen` and opening Snipping Tool start WinOrbit's own. Drag a region or press Enter for everything. The picture goes to the clipboard and `Pictures\Screenshots`. `Win+Print Screen` saves the whole screen at once.
- **Docked bars** such as the PowerToys Dock keep their space: maximised windows stop at their edge.

Clipboard history (`Win+V`), notifications and quick settings belong to Explorer and are missing.

If the map gets stuck, `winorbit.log` records where and the watchdog restarts it. After three crashes in a row it starts Explorer instead. If you are ever stuck: `Ctrl+Shift+Esc`, Run new task, `explorer.exe`.

## Configuration

`%APPDATA%\WinOrbit\config.toml`, written by the app. Pins from the first prototype's `workspace.toml` are imported once and that file is left alone. Extra themes go in `%APPDATA%\WinOrbit\themes\*.toml`, in the format of the files in `themes/`. Errors go to `winorbit.log` in the same folder.

Optional AI commands use any OpenAI-compatible endpoint: `ORBITAL_AI_ENDPOINT`, `ORBITAL_AI_MODEL`, `ORBITAL_AI_API_KEY`. AI can change themes, layout, pins and settings. It cannot lock, restart, shut down or quit.

## Limits

- Windows does not let a normal program see keys typed into an elevated (administrator) window, such as Task Manager. So a small listener in Program Files runs with administrator rights and passes on only those gestures. It also brings the window you pick to the front and closes administrator windows from the map, which Windows refuses to normal programs. The installer sets it up by default. Without the installer, turn on Options > Alt+Tab > Work over administrator windows and approve it once. The map itself, and everything it launches, keeps your normal rights.
- The map covers one monitor: the one you are working on.
- Minimised windows show their last picture, or an icon if the program gives that up (Steam does). Covered windows stay live (Options > Behaviour > Live window previews), except those behind the window of an administrator program. That makes apps draw that would otherwise rest, but only while the map is open.

## How it works

- `core`: camera, springs, layouts, search, config. No Windows code, fully tested.
- `src`: `sys/` wraps Win32, `data/` loads everything on worker threads, `ui/` draws, `host/` runs the window.
- **Camera**: wheel zoom is a spring in log space that keeps the point under the cursor fixed on every frame. Flights follow the van Wijk zoom/pan curve and can be interrupted at any time.
- **No detail levels**: each element's size, position and opacity is a continuous function of its size on screen, so nothing swaps or pops.
- **Previews** are DWM thumbnails, composited by Windows with no copying. They always sit above our own pixels, so the HUD has its own window.
- **Alt+Tab** comes from a low-level keyboard hook on its own thread, which only posts messages.
- **Idle costs next to nothing**: frames are drawn only while something changes. If the bottom edge opens home, the hidden map looks at the pointer 12 times a second, 3 times while the mouse rests. Pictures are freed after five minutes hidden. While something else has the whole screen that happens at once, and nothing is measured either.
- **New apps and games** are looked for when the map opens, at most every ten minutes. Options > Rescan apps and games does it right away.

```powershell
cargo test
```

`winorbit.exe --shots <folder>` renders the main views to PNG without opening a window and prints CPU time per frame. `cargo build --profile fast` is a quicker optimised build for development.

# Code signing policy

**Status:** WinOrbit releases are **not code-signed yet**, so Windows SmartScreen may warn about them. We are applying to the SignPath Foundation for open-source code signing. Once accepted, this policy applies to all signed releases of **WinOrbit** (`danielphingston/WinOrbit`):

> Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/)

## Team

| Role | Who |
|---|---|
| Committers (write access) | [danielphingston](https://github.com/danielphingston) |
| Reviewers (changes from non-committers) | [danielphingston](https://github.com/danielphingston) |
| Approvers (each signing request) | [danielphingston](https://github.com/danielphingston) |

All signed releases are built from tagged commits on GitHub-hosted runners via [.github/workflows/release.yml](.github/workflows/release.yml) and submitted to SignPath directly from GitHub Actions. No signing keys or certificates are stored in this repository or on developer machines.

## Privacy

WinOrbit has no telemetry, analytics, crash reporting, or accounts. It works offline by default and connects to the network only in the cases below:

### WinOrbit and `orbit-wm`

| When | Where | What for |
|---|---|---|
| You explicitly configure `ORBITAL_AI_ENDPOINT` and invoke an AI command in the search palette | The OpenAI-compatible endpoint URL you set in `ORBITAL_AI_ENDPOINT` | Sends your typed prompt to translate it into WinOrbit configuration commands. Disabled unless you set that environment variable |
| You open a web link pin or a Steam game (`steam://`) | The target URL or Steam client | Only when you click or launch it |

WinOrbit does **not** run automatic background update checks against upstream WinRust releases.

### Optional bundled WinRust components

The `WinOrbit-setup.exe` installer also embeds optional WinRust components (not selected by default on a new system). If you choose to install and use them, they make only the following connections:

| When | Where | What for |
|---|---|---|
| You open the installer window or manually check for updates | GitHub releases | To check whether a newer release exists |
| Windows reports no internet while WinRust's `topbar` runs | TCP connect to `1.1.1.1` or `8.8.8.8`, port 443 (no data sent) | To verify connectivity for the network icon |
| You open the `rust-search` mod store or install a mod | GitHub (`raw.githubusercontent.com`) | To fetch the reviewed mod list and mod files |
| You use the app store in `rust-search` | GitHub (app list and block list) and the download URL in the app's manifest | To list and install community apps |
| You enable `rusty-lyrics` and Spotify plays a song | [LRCLIB](https://lrclib.net) (`lrclib.net`) | Song artist, title, and length to fetch lyrics (off by default) |
| A user-installed mod requests network data | Only hosts listed in that mod's `net:` permission | Whatever the installed mod does |
| You configure a screenshot upload URL in `topbar` | That configured URL only | To upload a screenshot (nothing is sent unless configured) |
| You enable weekly `winget upgrade` | The sources configured in `winget` | To upgrade installed apps |

As with any web request, the servers above see your IP address and their own privacy policies apply (for example [GitHub's](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)).

Community `.txt` mods for `rust-search` run arbitrary commands and can use the network in any way. Review any mod before installing it.

## System changes and removal

What installing WinOrbit changes on Windows (Program Files binaries, Start menu shortcut, sign-in scheduled task, and optional elevated key listener) is documented in [README.md](README.md#what-installing-winorbit-changes). What each optional WinRust component changes is listed in [README.winrust.md](README.winrust.md#what-gets-installed).

Every component can be removed from the same installer or with `WinOrbit-setup.exe uninstall <name>`, except the optional WinRust **purge** tool (not selected by default), which removes bundled Windows inbox apps and cannot be undone.

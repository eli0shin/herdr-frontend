# Horde

A native desktop client for [herdr-core](https://github.com/herdrdev/herdr-core), written in Rust on
[Rune](https://github.com/anomalyco/rune), with terminals built on Ghostty's `libghostty-vt`.

It is a second front end on the same herdr-core as Herdr app: the same machines, agents, terminals,
spaces and tabs, so you can switch between the two at any time. `docs/interop.md` covers how the two
share a terminal's size, and has a checklist for trying both at once.

Status: under construction. See `docs/` for research and the plan.

## Install

On an Apple silicon Mac (there's no Intel build), or on Linux on x86_64:

```sh
curl -fsSL https://raw.githubusercontent.com/eli0shin/horde/main/install.sh | bash
```

On a Mac it downloads the latest
[GitHub Release](https://github.com/eli0shin/horde/releases)'s
`horde-<version>-macos.dmg` (notarized by Apple) and checks its SHA-256, installs
`Horde.app` into `~/Applications` (made if it's missing; no sudo, so it works without
admin rights), and links the `horde` command (and `herdr-frontend`, its old name) into
`~/.local/bin`. A Horde.app copied into `/Applications` by hand is removed where that needs no
sudo; otherwise it's left in place and one line says so. On Linux it downloads
`horde-<version>-linux-x86_64.tar.gz` and checks its SHA-256, puts its `horde` folder in `~/.local/share`, adds its desktop entry and icon
there so launchers list it, and links the commands the same way. It's safe to run again. Anywhere
else (an Intel Mac, another architecture, a musl Linux) it prints
`horde: macOS on Apple silicon and Linux on x86_64 only; skipping install on <os>/<arch>.`
and exits 0, installing nothing, so a dotfiles run that installs it everywhere doesn't fail. Horde needs
[herdr-core](https://github.com/herdrdev/herdr-core): if there's no `hc`, the script says how to
install it, and installs nothing else.

### From herdr-frontend

Horde was called herdr-frontend up to 0.3.6. An app from then can't update itself to Horde
(`docs/release.md` "From herdr-frontend to Horde"), so install Horde once with the line above, quit
herdr-frontend, and run:

```sh
horde migrate
```

It moves `~/.config/herdr-frontend` to `~/.config/horde` (unless it's a dotfiles link, which it
leaves for the dotfiles), `~/.local/state/herdr-frontend` to `~/.local/state/horde`, and removes
the old `herdr-frontend.app` (`docs/cli.md` "migrate"). The `herdr-frontend` command keeps working:
it's the same binary as `horde`.

### Updates

The app keeps itself up to date. It checks for a newer release when it starts, every hour (`update_check_minutes` in
`settings.json`), and right after the machine wakes or the network comes back, downloads and checks it in the background, then says "Horde <version> is ready" at the
bottom of the sidebar. **Restart to update** there (or in the palette) checks once more, so it gets a release that came out since, swaps it in and restarts;
your terminals keep running in herdr-core. From a shell, `horde update` does the same
(`docs/cli.md`). `docs/release.md` "Installing and updating" has the details.

Or by hand: open the `.dmg`, copy Horde into the Applications folder in your home
(`~/Applications`, the app's one place on a Mac; make it if it's missing), and link the commands:

```sh
ln -sfn ~/Applications/Horde.app/Contents/MacOS/horde ~/.local/bin/horde
ln -sfn ~/Applications/Horde.app/Contents/MacOS/horde ~/.local/bin/herdr-frontend
```

A copy dragged onto the `.dmg`'s Applications link lands in `/Applications` instead; its first
update moves it to `~/Applications` and links the commands there.

From a checkout:

```sh
just install
```

This builds the release profile, bundles `Horde.app` (the binary, its icon, an
`Info.plist` and the license files, signed ad hoc) and installs it to `~/Applications`. It also links the
`horde` command (the window, and its `ls | do | status` CLI, `docs/cli.md`), and `herdr-frontend`
beside it, into `~/.local/bin`, which must be on your `PATH`. `HORDE_APP_DIR` and `HORDE_BIN_DIR`
move either place. Run it again to update: it swaps the bundle, so a running window keeps going
until you quit and reopen it. A build installed this way updates itself from releases too, once
one is newer than the version it was built at.

The app has its own name and bundle identifier (`com.eli0shin.horde`), so it installs beside
Herdr.app and never replaces it. Opened from the Dock or Finder, it finds `hc` as Herdr app does: on
`PATH`, in the usual install places, then on your login shell's `PATH`.

`just bundle` builds `target/release/Horde.app` without installing it. The release
profile links the whole program as one (fat LTO): a cold build takes about 6 minutes, and a rebuild
after an edit about 2. The ad hoc signature runs a local build, but Gatekeeper would stop a copy
downloaded from elsewhere.

### With AeroSpace

The window is borderless like Ghostty's with `window-decoration = false`: no title bar, no traffic
lights, square corners. Unlike Ghostty's, it has no shadow, which would cost the GPU on every frame
the working spinners draw (`docs/latency.md` "At rest"), and no rim, the light line macOS draws
along a shadowed window's edge, so under a bar of the same color the terminal background runs right
up to it. [AeroSpace](https://github.com/nikitabobko/AeroSpace) floats a window that
has no full-screen button, as it does dialogs, unless it knows the app by its ID (Ghostty, kitty,
Alacritty and a few more). Horde isn't one of them, so to have AeroSpace tile it like any
other window, add this to `aerospace.toml`:

```toml
[[on-window-detected]]
if.app-id = "com.eli0shin.horde"
run = "layout tiling"
```

(or the same table inside an existing `on-window-detected = [...]` list). AeroSpace then sets the
window's frame. Horde saves its size and position only when it closes or quits, never
reopens zoomed or full screen, and a double click on its tab strip or the sidebar's top row does
nothing (unless System Settings › Desktop & Dock says what that double click does), so it doesn't
fight the layout (`crates/app/src/window.rs`).

### With Hyprland

On Linux the window's app id is `com.eli0shin.horde` (Wayland's `app_id`, X11's `WM_CLASS`), for
Hyprland's window rules. Hyprland tiles it as it tiles any window, with no rule, and places and
sizes it: on Linux Horde saves no place of its own.

On Omarchy, tag it a terminal in `~/.config/hypr/hyprland.lua`, after Omarchy's defaults:

```lua
-- Super+C sends a terminal's copy chord, not Ctrl+C.
o.window("com\\.eli0shin\\.horde", { tag = "+terminal" })
```

Untagged, Omarchy's universal copy (Super+C) sends Ctrl+C, which interrupts the terminal's
program. Tagged, it sends a terminal's copy chord (Ctrl+Insert on Omarchy 4.0, Ctrl+Shift+C on
4.5), and both copy. On Linux, `cmd` in `keys.json` is Super, and the default keys add Ghostty's
Linux keys for what Omarchy's Super chords keep from the window (`docs/keys.md` "On Linux").
Omarchy also suppresses every window's maximize request, so a double click on the tab
strip does nothing there, as on macOS. `docs/research/linux.md` has the rest of the Linux plan.

## Develop

macOS on Apple silicon only. Needs [rustup](https://rustup.rs) (the toolchain comes from
`rust-toolchain.toml`) and [just](https://just.systems).

```sh
just run          # open the window on your herdr-core
just test         # pin check, fmt, clippy, tests and bindings check, as CI runs them
just snap [scene] # render a scene headless to target/snap/<scene>.png
just bundle       # build target/release/Horde.app (`just install` installs it)
just package      # build the release download in target/dist/: the .dmg on a Mac, the tarball on Linux (docs/release.md)
just icon         # regenerate the app icon from assets/icon/herdr-frontend.icon (needs Xcode)
just e2e          # the full app through every scenario, checked and screenshot (beside Herdr app if installed)
just ghostty-diff # compare the terminal renderer with Ghostty (macOS: Ghostty windows; Linux: a headless Hyprland output)
just pane-budget  # time many terminal panes changing at once against the 120 Hz frame
just check-pins   # check the Rune pin against Rune's patch list at that rev
just bindings     # regenerate the libghostty-vt bindings (`--check` fails on a diff)
just tagged-build # build ghostty-vt-sys at a release tag, as a release does (`--target aarch64-unknown-linux-gnu` for the Linux build on a Mac)
```

`just run` connects with `hc connect`, as Herdr app does: the core `HC_SESSION` names, or your
default one. It reads the shared layout and never writes it except for edits it makes itself
(adopting a labeled terminal, say). Its config (`settings.json`, `keys.json`, themes and
programs) lives in `~/.config/horde` and is never written by the app, so it can live in
dotfiles. The same folder holds `frontend`, the file Eli's tools read to choose between
Horde and Herdr app (`docs/cli.md` "Frontend selection"). What the app writes (this window's view, place and zoom, the Agents list's shared state,
the control socket) lives in `~/.local/state/horde` (`docs/settings.md` "Config and
state"; `$XDG_CONFIG_HOME` and `$XDG_STATE_HOME` move them, and `$HORDE_HOME` is one
folder for both). With no settings it looks like Eli's
Herdr app: arctic, Operator Mono Book 17 pt (the installed family, else JetBrains Mono;
`docs/settings.md` "Fonts"), zoom 1.1; edits apply while it runs. `docs/settings.md` lists every
key. The Agents list's sort, space colors, machine filter and the sidebar's width start from
defaults and live only in its state folder (`docs/sidebar.md`). `--snap`, `--tree` and `--script` never connect
to a core and read no settings. Release builds keep those three flags too (Rune's `tooling`
feature).

The first build downloads the pinned libghostty-vt xcframework (16 MB), checks its SHA-256 and
caches it in `~/Library/Caches/ghostty-vt-sys` (set `GHOSTTY_VT_CACHE_DIR` to move it). It needs
`curl`, `unzip` and `lipo` from the Xcode Command Line Tools, but no Zig. The bindings in
`crates/ghostty-vt-sys/src/bindings.rs` are committed, so only `just bindings` needs libclang.
On Linux, which CI builds and tests on, the first build instead downloads the release's source
and the pinned Zig, checks them and builds the library once into `~/.cache/ghostty-vt-sys`
(`crates/ghostty-vt-sys/build.rs`).

herdr-client's tests start their own isolated herdr-core (a `test-*` session with scratch dirs under
`/tmp`), never yours. They use the `hc` on your machine, or `HERDR_TEST_HC=/path/to/herdr-core`, and
skip without one. CI installs the pinned hc release.

`just e2e` opens real windows on your display, each app on its own isolated core and home, and
writes `target/e2e/<run>/index.html`. `docs/e2e.md` describes what it runs and what it never
touches.

`just latency` times keys from input to the screen in the release app on an isolated core, stage
by stage, with the frame pacing. `HORDE_LATENCY=<file>` traces the same for keys and
clicks you make by hand (`docs/latency.md`).

Rune is pinned to one `dev` rev in `Cargo.toml`; bump it as `docs/research/rune.md` §1 describes.

Releases are versioned with Changesets, which needs [Bun](https://bun.sh): each user-visible PR
adds a changeset (`bun install` once, then `bunx changeset`), and merging the "chore: version
packages" PR tags the version and creates its GitHub Release, and a macOS runner builds, signs,
notarizes and uploads its .dmg. `horde --version` prints it. `docs/release.md` has the
whole flow.

## License

MIT ([LICENSE](LICENSE)), copyright Eli Oshinsky. Horde ports code from Ghostty (MIT),
Herdr app (Apache-2.0) and z2d (MPL-2.0), and bundles libghostty-vt, fonts and icons under their
own licenses. [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) lists each with its license. One
source file keeps a license other than MIT: `crates/app/src/view/terminal/sprite/raster.rs`, the
z2d port, is MPL-2.0.

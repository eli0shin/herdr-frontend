# Research: herdr-frontend on Linux, Omarchy first

Ticket 074. herdr-frontend targets Apple-silicon macOS, Linux and iOS/iPadOS (`AGENTS.md`
"Scope"). On Linux, Eli's desktop is Omarchy: Arch Linux with Hyprland, on Wayland. CI already
builds and tests the workspace on `ubuntu-latest`, but nothing ships or runs there yet. This
document covers what Rune gives us on Linux at the pin, what in our code is macOS-only and what
replaces it, how Eli's tools find the app, and a phased plan.

Sources, read at these revisions:

- Rune at the pin, `15041b21d7f9728c9c9284be4871d6c0924f11b9` (2026-11-28), and its
  vendored winit 0.30.13 (`vendor/winit`, with `vendor/winit.patch`).
- Ghostty `v1.4.0` (`83fb9562`), the revision our ports already cite: `src/font/discovery.zig`,
  `src/font/backend.zig`, `src/font/face/freetype.zig`, `src/config/Config.zig`.
- Omarchy `v4.5.0` (2026-11-05, branch `quattro`): `default/hypr/*.lua`,
  `config/hypr/*.lua`, `config/ghostty/config`, `install/omarchy-base.packages`; and its manual
  ([Hotkeys](https://omarchy.org/manual/hotkeys/),
  [Unified clipboard](https://omarchy.org/manual/unified-clipboard-history/)).
- Eli's dotfiles (`~/.dotfiles`): the Ghostty config, the Omarchy keyboard backend, the `omarchy`
  fish function (Eli reaches the machine over mosh as `omarchy`).
- herdr-core's installer (`https://releases.herdr.dev/core/install.sh`), and the tools that drive
  the window: `repos` (`src/workspace-manager/`), `spawn-worker`
  (`~/.agents/skills/orchestrator/scripts/spawn-worker`) and `agent-status`
  (`~/.agents/skills/agent-status/scripts/agent-status`).

Nothing here has run on a Linux desktop yet. What needs one is marked, and [Testing](#testing)
says what Eli would run. The facts about Eli's own machine (its hardware, Hyprland binds, Ghostty
and fonts) were read from it, read-only, in
[Answers from Eli's Omarchy machine](#answers-from-elis-omarchy-machine). It runs Omarchy 4.0.4,
and where that differs from the v4.5.0 sources above, the answers say so.

## Summary

- **Rune runs on Wayland and on Hyprland in particular.** Windows, keyboard (xkbcommon), IME
  (`zwp_text_input_v3`), clipboard and primary selection, fractional scale, frame-callback pacing,
  `wp_presentation` timestamps, file drops and activation tokens are all in the pinned tree, and
  Rune's changelog carries Hyprland-specific fixes. Nothing blocks a first run.
- **Ctrl chords were broken on every Linux build:** Rune reports Ctrl as `cmd` off macOS, so the
  keymap read every Ctrl chord (`ctrl-g`, `ctrl-h`) as `cmd-ctrl-…`, and the terminal dropped
  Ctrl+C. That's fixed (`chord::command`), and off macOS `cmd` is Super, Rune's `logo`. The
  Linux default keys add Ghostty's Linux keys (`docs/keys.md` "On Linux",
  [answer 2](#2-keys-super-ctrl-and-what-cmd-maps-to)).
- **Fonts are the main macOS-only piece.** Off macOS, `config::fonts::discover` finds nothing, so
  the terminals always fall back to JetBrains Mono, and the glyph atlas rasterizes nothing (Rune
  shapes those cells). Ghostty on Linux discovers with fontconfig and rasterizes with FreeType.
  Discovery has to come first, so Operator Mono shows at all. The atlas is a parity step.
- **Omarchy owns Super.** Every Super chord it binds (workspaces, `Super+W`, `Super+T`,
  `Super+1..0`, the universal clipboard) never reaches a window: 37 of the default keymap's 51
  `cmd` chords on Eli's machine. The `ctrl-g` sequences and Ctrl chords still reach most
  actions. The picker, palette, help, zoom, search, copy, pane zoom and pane swap have no other
  key; Ghostty's Linux keys can give them one. Eli's `Super+V` sends Ctrl+V, which pastes
  already. `Super+C` copies only if Hyprland tags the window `terminal`.
- **Ship a tarball** for `x86_64` and `aarch64` (Omarchy also runs on Asahi), installed by
  `install.sh` into `~/.local/share/herdr-frontend` with a link in `~/.local/bin`, as Eli's other
  tools install on Linux. Not an AppImage, and not an Arch package.
- **Eli's tools need no change.** They read `~/.config/herdr-frontend/frontend` and call `herdr-frontend`
  and `hc` from `PATH`, and the socket rule is the same on Linux.

## 1. Rune on Linux, as pinned

Rune's Linux backend is its vendored winit (Wayland and X11 both compiled in, Wayland libraries
`dlopen`ed: `winit` features `x11`, `wayland`, `wayland-dlopen`, `wayland-csd-adwaita-notitle` in
`crates/rune/Cargo.toml`), plus Rune's own Wayland code in `crates/rune/src/platform/wayland/` and
`window/`. winit picks Wayland when `WAYLAND_DISPLAY` is set, which Omarchy always sets: it forces
Wayland for every toolkit in `default/hypr/envs.lua`.

| Area | What the pinned Rune does on Wayland | Notes for us |
| --- | --- | --- |
| Windowing | xdg-toplevel through winit. `WindowOptions::borderless` maps to `with_decorations(false)`. Hyprland draws no title bars on a tiled window, so it looks the same either way. | Hyprland draws its own border (Omarchy: 2 px gradient) and gaps (5/10 px), as it does for Ghostty. Omarchy's title bar plugin draws bars only on its floating workspaces (`default/hypr/workspace-modes.lua`). |
| App id | `rune::set_app_id(id)` sets the Wayland `app_id` and X11 `WM_CLASS` (`tooling.rs`, `window/host/create.rs`). Unset, the window has no class, so no Hyprland rule can match it. | We don't call it yet. Use `dev.herdr.frontend`, the macOS bundle id, and match it in the `.desktop` file's name and `StartupWMClass`. |
| Tiling | Hyprland tiles any normal toplevel. Rune can float a window on open (`App::float_on_open`, with a fix for Hyprland's explicit-sync race, `window/chrome/float_on_open.rs`), and that's opt-in. | No rule is needed to tile, unlike AeroSpace. |
| Placement | Wayland gives a client no position, and sets none. `WindowOptions::position` and `WindowHandle::center` do nothing there. | Window placement is the tiler's. `window.json`'s position means nothing on Wayland. |
| Maximize | Off macOS, a double click on a `.window_drag()` region calls `set_maximized` (`window/chrome.rs` `titlebar_double_click`). | Omarchy suppresses every client's maximize request (`o.window(".*", { suppress_event = "maximize" })`, `default/hypr/windows.lua`), so on Omarchy it does nothing, as `no_zoom` makes it on macOS. On another compositor, it would maximize. |
| Keyboard | xkbcommon keymaps from `wl_keyboard`. `Mods.cmd` is the primary shortcut key: ⌘ on macOS, **Ctrl elsewhere**. `Mods.logo` is Super (`rune-edit/src/keys.rs`). | How the keymap reads them, [§2 Keys](#keys). |
| IME | `zwp_text_input_v3` through winit, with Rune's patch keeping it alive across seat capability changes. | Omarchy runs fcitx5 (`omarchy-base.packages`). Its `Ctrl+Space` bind returns fcitx5 to direct input in a terminal-tagged window, for tmux's prefix (`bindings/input-method.lua`). Eli's prefix is `ctrl-g`, so that bind doesn't matter here. Needs a run on the machine. |
| Clipboard | arboard with `wayland-data-control`, on a worker thread. Primary selection over `zwp_primary_selection_v1` where the compositor has it, Hyprland included (`clipboard/primary.rs`). | Eli's Ghostty never pastes the primary selection (`shift+insert=ignore`). Our terminal panes handle their own mouse, so check that a middle click pastes nothing. |
| Scale | `wp_fractional_scale_v1` with `wp_viewporter` in winit. Omarchy's monitor scale is `auto` (`config/hypr/monitors.lua`), so 1.6 or 1.75 is likely. | Cell metrics are whole device pixels at any scale already. Text size, see [Fonts](#fonts). |
| Presenting | wgpu on Vulkan. Frames are paced on `wl_surface.frame` callbacks, with `Mailbox` where offered so Mesa's WSI doesn't stack a FIFO barrier on top (`window/surface.rs` `present_mode_with`). `wp_presentation` feedback gives presented timestamps (`platform/wayland/presentation.rs`). Rune picks the GPU the compositor uses (`zwp_linux_dmabuf_v1` feedback), which fixed black windows under Hyprland on NVIDIA (CHANGELOG). | `presentsWithTransaction` has no counterpart, and needs none ([§2](#presentswithtransaction)). |
| Activation | `WindowHandle::activate(token)` focuses a mapped window with a forwarded `XDG_ACTIVATION_TOKEN` (`platform/activation.rs`). `focus()` alone only asks for attention on Wayland. | Omarchy sets `misc.focus_on_activate = true`, but Eli's config sets it false, so a bare `herdr-frontend` launch keeps asking for attention and forwards no token ([§2](#the-control-socket-and-cli), [Also found](#also-found)). |
| File drops | `wl_data_device` drops (`platform/wayland/drop.rs`). | `docs/research/rune.md` §7 says Linux has no drag and drop. That's stale at this pin. |
| Menus | No native pop-up menus on Linux. | Our menus are our own views (`view/menu.rs`). Nothing to do. |
| Theme | The desktop's dark or light setting through the Settings portal, with Rune's default `dbus` feature. | We build Rune with its defaults, so it's there. |
| Text | Fonts through fontconfig, opened at run time (fontique `fontconfig-dlopen`, `rune-text/src/fonts/system_fonts/fontconfig.rs`). Rasterizing is Rune's own (swash/skrifa outlines) on every OS: `FontSmoothing::Off` runs the CoreGraphics-like pipeline arithmetically, and `FontSmoothing::Hinted` is FreeType's light autohint (`hintslight`) on whole-pixel pens, as Chromium draws on Linux (`rune-text/src/raster/coretext_match.rs`). | `lib.rs` `SMOOTHING` is `Hinted` on Linux and `Off` elsewhere. `Hinted` matches Ghostty for TrueType fonts, not CFF ones ([The text on Linux](#the-text-on-linux)). |
| Run-time libraries | Wayland, X11, Vulkan and fontconfig are all `dlopen`ed. `libxkbcommon` is linked (CI installs `libxkbcommon-dev`). | A release binary needs glibc, `libxkbcommon.so.0`, `libvulkan.so.1` with a Vulkan driver, `libwayland-client` and `libfontconfig`. Omarchy has all of them. |

Rune is tested on Hyprland upstream: its changelog and unreleased notes fix Hyprland's
explicit-sync map race, `wl_keyboard.keymap` read offsets on Hyprland and niri, Hyprland's
drag-and-drop `action` omission (≤ v0.57.2), and keyboard focus with `follow_mouse`.

## 2. What's macOS-only in our code, and its Linux counterpart

`rg target_os` finds every split. All of them already build on Linux (CI is green). What they do
there:

### Keys

Off macOS Rune sets `cmd` together with Ctrl. `crates/app/src/chord.rs` used to copy `m.cmd`
into the keymap's `cmd`, so Ctrl+G arrived as `cmd-ctrl-g` and matched nothing. The terminal's
key encoder (`keys.rs`) dropped every Ctrl chord as the app's, and mouse reports held Super
with Ctrl. Now all three ask `chord::command`: ⌘ on macOS; off macOS, Super (`m.logo`), and
never Rune's `cmd` with Ctrl. So on Linux Ctrl is Ctrl and Super is `cmd`.

**Counterpart, built ([answer 2](#2-keys-super-ctrl-and-what-cmd-maps-to)):** on Linux, the
keymap's `cmd` is `m.logo` (Super, the key where ⌘ sits on a Mac keyboard and what Omarchy's manual
calls "the Windows or Command key"), and `ctrl` is `m.ctrl`. Then one `keys.json` means the same
physical keys on both machines.

What reaches the window on Omarchy:

- Hyprland takes every chord it binds before the window sees it, and Omarchy binds most of the
  Super plane ([Hotkeys](https://omarchy.org/manual/hotkeys/); workspaces 1 to 10 on
  `Super+1..0`, `default/hypr/bindings/tiling.lua`). Matching the 51 distinct `cmd` chords in the default
  `keys.json` against the chords in Omarchy's binding files, 38 are taken, so they never reach
  the window:
  - `cmd-q`, `cmd-t`, `cmd-w`, `cmd-p`, `cmd-,`, `cmd-f`, `cmd-c`, `cmd-v`, `cmd-/` and
    `cmd-0..9`;
  - `cmd-=`, `cmd-+` and `cmd--` (Omarchy resizes windows with them);
  - `cmd-shift-p`, `cmd-shift-d`, `cmd-shift-w`, `cmd-shift-enter` and `cmd-shift-/`;
  - every `cmd-alt-<arrow>` and `cmd-alt-shift-<arrow>`;
  - `cmd-left`, `cmd-right` and `cmd-backspace`.

  These 13 still reach it: `cmd-d`, `cmd-n`, `cmd-r`, `cmd-b`, `cmd-[`, `cmd-]`,
  `cmd-shift-[`, `cmd-shift-]`, `cmd-alt-[`, `cmd-alt-]`, `cmd-shift-l`, `cmd-h` and
  `cmd-alt-h`.
- Every `ctrl-g` sequence, `ctrl-h/j/k/l`, `ctrl-1..9`, `ctrl-tab` and the `alt-*` keys reach the
  window as on macOS. Between them they reach new and closed tabs and panes, splits, pane
  focus, tab and space select, the sidebar, settings, copy mode and the space picker. Only
  taken `cmd` chords reach the picker (`cmd-p`), palette, help, zoom, search, copy
  (`cmd-c`), pane zoom, pane swap, and the line-start, line-end and line-kill sends. On
  Omarchy those need other keys ([answer 2](#2-keys-super-ctrl-and-what-cmd-maps-to)). On Eli's
  Omarchy 4.0.4, `Super+Q` is unbound, so 37 are taken and 14 reach the window.
- **Copy and paste.** In v4.5.0, Omarchy's universal clipboard turns `Super+C`/`Super+V` into
  `Ctrl+Shift+C`/`Ctrl+Shift+V` for a window tagged `terminal`, and into `Ctrl+C`/`Ctrl+V` for any
  other (`default/hypr/bindings/clipboard.lua`). On Eli's machine, it's Ctrl+Insert for
  `Super+C` on a terminal, and his own `Super+V` sends Ctrl+V to every window
  ([answer 2](#2-keys-super-ctrl-and-what-cmd-maps-to)). Hyprland tags a window `terminal` only by class
  (`default/hypr/apps/terminals.lua`: Alacritty, kitty, Ghostty, foot, WezTerm, Omarchy's own).
  Untagged, `Super+C` would send `Ctrl+C` to the program, which interrupts it. So herdr-frontend
  needs a user rule tagging `dev.herdr.frontend` as a terminal (README "With Hyprland", the
  counterpart of "With AeroSpace"), and the keymap needs `ctrl-shift-c` for copy. Eli's default
  `ctrl-shift-v` is `terminal.paste_image`, so on v4.5.0 `Super+V` would paste an image. On
  Eli's machine, it's `ctrl-insert` for copy, and `Super+V` reaches the existing `ctrl-v` paste.

`app.hide` and `app.hide_others` (`cmd-h`, `cmd-alt-h`) have no Wayland counterpart. They should
do nothing on Linux.

### The CoreText glyph atlas

`view/terminal/glyph/coretext.rs` rasterizes the cells the row's line can't draw the way Ghostty
does: wide characters, characters the font lacks, emoji, Nerd Font icons and the font's own
constrained glyphs. Off macOS `rasterize` returns `None`, and every such cell stays a pinned cell
that Rune shapes from its own fallback. That works (CI's `terminal_view` tests run it), but icon
sizes and placement are Rune's, not Ghostty's constraint table.

**Counterpart:** Ghostty's Linux face is FreeType (`backend.zig`: `fontconfig_freetype` is the
default off Darwin). Its `renderGlyph` loads with FreeType's light target, hinting on and the
autohinter allowed (`freetype-load-flags` defaults: `hinting`, `autohint`, `light`), and skips
hinting for a constrained glyph (`freetype.zig:361`). A port, `glyph/freetype.rs`, would:

- keep `constraint.rs` and `tables.rs`, which are platform-free already;
- take fallback faces from fontconfig ([below](#font-discovery-and-the-centered-font-builder)),
  emoji from fontconfig's `emoji` match (Noto Color Emoji on Arch), and the Symbols Nerd Font we
  embed, in Ghostty's order;
- rasterize with FreeType: the `freetype` crate over the system `libfreetype` (Arch's `freetype2`,
  which fontconfig already pulls in), or skrifa's autohinter, which is what Rune's `Hinted` uses.

Which rasterizer depends on how close skrifa's light autohint comes to FreeType's on a pixel diff
against Ghostty on Linux. It's a parity step, not part of the first run.

### Font discovery and the centered-font builder

`config/fonts.rs` `discover` is CoreText (`glyph/discovery.rs`, a port of Ghostty's CoreText
discovery and `Score`). Off macOS it returns `None`, so the configured family is never found:
`status` says `font "Operator Mono" isn't installed` and the terminals draw JetBrains Mono.

**Counterpart:** Ghostty's `Fontconfig.discover` (`discovery.zig:264`): the descriptor as an
`FcPattern` (family, style, weight and slant, size), `FcConfigSubstitute` and
`FcDefaultSubstitute`, then `FcFontSort` and `FcFontRenderPrepare` on each result, taken in
fontconfig's order. There's no `Score` on Linux: fontconfig's sort is the order. Two ways to get
there:

- fontique's system collection, which Rune already opens over the `dlopen`ed fontconfig. It lists
  families by name with each face's file, index, weight, style and width. That's enough to find a
  family's faces by style name, but it isn't fontconfig's sort.
- `fontconfig` itself, `dlopen`ed as fontique does, calling the same four functions Ghostty does.
  This is the faithful port, and the one this plan takes.

Style names matter more than on macOS: Operator Mono's Bold carries weight class 400 and no bold
flag (`docs/settings.md` "Fonts"), and fontconfig reads weight from the same `OS/2` field. So,
as on macOS, the default family is matched by style name (`Book`, `Bold`, `Book Italic`,
`Bold Italic`), which fontconfig's `style` property matches exactly.

The centered-font builder (`view/terminal/centered.rs`, `crates/font-shift`) and the private
family registration (`config/fonts/sfnt.rs`) are platform-free: they read the faces' bytes and
write shifted copies into the state folder. Once discovery returns faces they work unchanged.

**Operator Mono on Linux.** It's a licensed font. Eli has the `.otf` files in `~/Library/Fonts`
(`OperatorMono-Book.otf`, `-Bold.otf`, `-BookItalic.otf`, `-BoldItalic.otf`, and Medium for the
panels). On Linux they go in `~/.local/share/fonts/` followed by `fc-cache -f`, and nothing of
Herdr app's is involved. herdr-frontend still reads no font folder of its own.

**Size.** Ghostty sizes text at 72 DPI on macOS and 96 DPI elsewhere (`terminal/src/face.rs`
`DEFAULT_DPI` already follows it). At the same point size, Linux text is 4/3 as large relative to
the UI's logical points. The defaults (17 pt × zoom 1.1) would draw a 25 px em at scale 1 on
Linux, against an 18.7 pt one on macOS. Ghostty does the same. Eli decided (2026-11-30): Linux uses the same
`settings.json` `font_size` as the Mac, with no per-machine or per-OS size or override; he adjusts
it himself if he wants ([answer 3](#3-text-size)).

**Rendering.** `lib.rs` sets `FontSmoothing::Off` on every OS, because on macOS that's Ghostty's
look. On Linux, Ghostty's text is FreeType's light hinting. Rune's `Hinted` mode is that pipeline for
TrueType fonts, not for CFF ones like Operator Mono ([The text on Linux](#the-text-on-linux)).
The choice comes from a pixel diff against Ghostty on the same Linux machine
([Phase 4](#phase-4-parity)).

### Window placement, shadow, AeroSpace rules and Hyprland

- `window::options` restores `position` and `physical_size` from `window.json`. On Wayland the
  position does nothing and the size is the tiler's. On Linux, skip both, and save nothing.
- `window::mac()` (no shadow) and `no_zoom()` (`NSUserDefaults`) are macOS-only and stay so.
  Hyprland draws no client shadow (Omarchy: `decoration.shadow.enabled = false`). Omarchy
  suppresses maximize, which stands in for `no_zoom` there.
- **AeroSpace → Hyprland.** AeroSpace needs a rule to tile us. Hyprland tiles us unasked. The
  rule worth having is the one above, in Omarchy's Lua config (`~/.config/hypr/hyprland.lua`,
  after Omarchy's defaults):

  ```lua
  -- herdr-frontend is a terminal: Super+C sends it a terminal's copy chord.
  o.window("dev\\.herdr\\.frontend", { tag = "+terminal" })
  ```

- `.window_drag()` on the tab strip and the sidebar's top row asks the compositor to move the
  window (`xdg_toplevel.move`). On Hyprland that drags the tile, as `Super`+drag does. That's
  harmless. Leave it.

### Spinner CALayers (#77)

`spinners.rs` turns the working rings in Core Animation layers on macOS (`native_spinners`). Off
macOS `native_spinners` is false, and Rune draws them with its `Cycle`s, which is what ran
everywhere before ticket 064.

On macOS the cost was WindowServer re-rendering a shadowed window for every frame the spinners
presented (`docs/latency.md` "At rest"). On Hyprland there's no shadow, but each spinner frame
still means a Rune frame (a partial redraw into Rune's kept texture plus a whole-drawable copy,
`render/damaged.rs`), a Vulkan present, and Hyprland compositing the window again. Mesa's
Wayland WSI damages the whole surface unless the app passes `VK_KHR_incremental_present`
regions, and wgpu doesn't.

**Measured** (`docs/latency.md` "On Linux"). `just latency --idle` reads Metal's
`accumulatedGPUTime` from `ioreg` on macOS, and on Linux the kernel's DRM client usage stats in
`/proc/<pid>/fdinfo/<fd>`: each client's time on the engine that draws, in ns
(`drm-engine-render` on i915, `drm-engine-gfx` on amdgpu). Intel's newer xe driver publishes
GPU cycles instead (`drm-cycles-*`), which the harness doesn't read yet: it stops and says so.
The compositor is the process serving `$WAYLAND_DISPLAY` (`SO_PEERCRED`), and the busy share is
every client's time over the phase. On Eli's machine (i915), with two agents working and the
window full screen on the 4K monitor at 1.333, Rune-drawn rings cost 15% of the GPU: 21 ms/s
ours and 130 ms/s Hyprland's, 9.4 ms of Hyprland's GPU a step. Exact damage doesn't lower
Hyprland's cost there (foot posts it and costs the same), but a small surface committing does:

- **Rune-drawn rings** were the expected outcome, since Hyprland has no shadow pass. They aren't
  cheap.
- **So** the rings are `wl_subsurface`s, the Wayland counterpart of a layer: a small surface
  each, placed with `set_position`, cycling through its pre-drawn steps as `wl_shm` buffers, on
  the window's `wl_surface` (`WindowHandle::with_raw_handle`). Two working agents take 6% of the
  GPU instead of 15%. A ring's place lands with the window's next commit, which the app can only
  send after Rune's frame, so on a zoom or a live resize a ring can land a frame after its row:
  known and accepted (`docs/latency.md` "Rings in subsurfaces").

### presentsWithTransaction

`spinners::stage` makes the Metal layer present inside Core Animation's transaction, so the
frame and the ring layers land in one refresh. It's macOS-only and stays so. The Linux rings'
subsurfaces have nothing like it the app can reach: their places land with the window's next
commit, which the app sends after Rune's frame, and the compositor may apply it a refresh later
(`docs/latency.md` "Rings in subsurfaces").

### The control socket and CLI

`control.rs` is a Unix socket at `<state folder>/herdr-frontend.sock` (`$XDG_STATE_HOME`, else
`~/.local/state`). Everything in it is portable:

- The path stays well under Linux's 108-byte `sun_path` (macOS's is 104).
- `$XDG_RUNTIME_DIR` is the usual Linux place for a socket. Keep the state folder anyway, so the
  window, the CLI and the tools agree on one rule on every OS (`docs/cli.md` "Transport").
- **`raise`.** A bare `herdr-frontend` brings the window forward with `handle.focus()`, which on
  Wayland only asks for attention. Forwarding the launch's `XDG_ACTIVATION_TOKEN` would let a
  compositor move the focus, but Eli sets `focus_on_activate = false` so that apps don't take the
  focus ([Also found](#also-found)), so it doesn't.
- `lib.rs` `reveal` runs `open <dir>` for Finder on macOS and `xdg-open <dir>` elsewhere.
- `process.rs`'s spawn lock exists for macOS's non-atomic close-on-exec. Rust on Linux makes
  pipes with `pipe2(O_CLOEXEC)`, so the lock is unneeded there but harmless. Keep it.
- `/bin/sh`, `/bin/bash` and `/bin/kill` exist on Arch (`/bin` links to `/usr/bin`).

### herdr-core: install and connection

herdr-core ships Linux builds (`linux-x86_64`, `linux-aarch64`, CI's `herdr-core` step), and its
installer runs on Linux: it installs `~/.local/bin/herdr-core`, plus an `hc` link unless an `hc`
exists. `find_hc` (`herdr-client/src/transport.rs`) already looks in `PATH`, `~/.local/bin`,
`/usr/local/bin`, mise, Nix and cargo, then the login shell's `PATH`. Only the two macOS
`Herdr Core.app` folders are gated. A window started from Omarchy's launcher (through `uwsm-app`)
gets the session's environment, which may lack `~/.local/bin`. The login shell fallback (fish,
for Eli) covers that. Nothing to change.

Omarchy installs `herdr` (the TUI, with its own server, `omarchy-launch-terminal-herdr`), which
isn't herdr-core. herdr-core still comes from its own installer.

### Auto-update and `install.sh`

Built (Phase 3, `docs/release.md` "On Linux"). Before it, `install.sh` skipped Linux with exit 0
(#87), and the update path knew only the bundle: `update::installed_app` looked for
`herdr-frontend.app/Contents/MacOS/herdr-frontend`, and `install.sh` used `hdiutil`, `ditto`,
`codesign`, `plutil` and `shasum` (which Arch's coreutils lacks; `sha256sum` is there). Now
`update::Layout` names the installed app, the staged one and the download per platform.

**The counterpart, as built:** a tarball install with the same shape as the bundle's:

- `herdr-frontend-<version>-linux-x86_64.tar.gz` holds one folder, `herdr-frontend/`:
  `bin/herdr-frontend`, `share/applications/dev.herdr.frontend.desktop`,
  `share/icons/hicolor/scalable/apps/dev.herdr.frontend.svg` and the license files.
- `install.sh` checks the SHA-256 with `sha256sum`, checks that `bin/herdr-frontend --version`
  is the release's, and swaps the folder in at `~/.local/share/herdr-frontend/` with the same
  two renames as the bundle (`HERDR_FRONTEND_APP_DIR` moves it). A running binary keeps its open
  file across the rename, as on macOS.
- It links `~/.local/bin/herdr-frontend`, writes the `.desktop` file into
  `~/.local/share/applications` with `Exec` set to the installed binary, copies the icon into
  `~/.local/share/icons/hicolor`, and runs `update-desktop-database` when it exists, so Omarchy's
  launcher lists the app. A run on the version already installed writes the entry again.
- It reads `tag_name` with `sed`, as herdr-core's installer reads its manifest, since `jq`
  isn't guaranteed.
- It skips glibc-less (musl) systems in one line, as `code-review-tui`'s installer does.
- `stage` and `swap` work as on macOS, and `installed_app` is a per-OS seam: on Linux, the
  `herdr-frontend/` folder holding `bin/herdr-frontend`. The restart runs that binary by its path
  in the app, since the running process's own path names the swapped-out folder.
- There's no signature on Linux. The SHA-256 comes from the same GitHub release, which is the
  trust Eli's other Linux installs (`review`, `repos`) have. GitHub's artifact attestations could
  add provenance later, but checking them needs `gh`.

### Release artifacts

Built: `release-artifacts.yml`'s `linux` job, on `ubuntu-24.04` for `x86_64` only (Eli's
machine, [answer 5](#5-the-download)), runs `scripts/release-linux`, uploads the tarball and its
`.sha256`, and writes an Install on Linux section of its own into the notes (`docs/release.md`
"Linux"). An `aarch64` build would be one more job on the free `ubuntu-24.04-arm` runner
([GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)).
The build links glibc 2.39 (Ubuntu 24.04), which every current Arch has.

**Recommendation: a tarball.**

- It's what Eli's other tools ship on Linux: `review-linux-<arch>` and `repos-linux-<arch>`
  are plain downloads into `~/.local/bin` (their `install.sh`).
- It's what `install.sh` and the in-app update can swap the way they swap the bundle.
- It needs nothing on the machine beyond what Omarchy has.

**Why not an AppImage:** it bundles libraries that we `dlopen` from the system anyway (Vulkan
and Wayland have to be the system's), and it needs FUSE 2, which Arch doesn't install by default.

**Why not an Arch package:** a `PKGBUILD` in the AUR means publishing to an outside service, and
pacman-owned files can't be swapped by the in-app update. If Eli wants one later, it can wrap the
same tarball.

### Fonts on Linux: the fallbacks

Ghostty embeds JetBrains Mono and the Symbols Nerd Font, as we do (`assets/fonts/`). Emoji on
Arch come from `noto-fonts-emoji` and CJK from `noto-fonts-cjk`, which Omarchy installs
(`omarchy-base.packages`), through fontconfig's matches.

## 3. How Eli's tools find the frontend on Linux

Every tool follows the contract in `docs/cli.md` "Frontend selection", and none of them is
platform-specific:

| Tool | What it does | On Linux |
| --- | --- | --- |
| `repos` | `readHerdrFrontend` reads `${XDG_CONFIG_HOME:-~/.config}/herdr-frontend/frontend`. `Bun.which` finds the binary on `PATH`. A terminal is a Herdr-app terminal when `HC_TERMINAL_ID` is set and `<frontend> ls` lists it. | Unchanged. |
| `spawn-worker` | Reads the same file in bash, and runs `$frontend ls` and `do` plus `hc run`. | Unchanged. |
| `agent-status` | `herdr_frontend()` reads the same file. It runs `<frontend> ls` and `hc get`. | Unchanged. |
| Pi `auto-session-name.ts` | The same file and `ls` / `do tab.rename`. | Unchanged. |

What each Linux machine needs:

- `herdr-frontend` on `PATH`, which `install.sh` links into `~/.local/bin` and Eli's fish config
  already adds;
- `hc` on `PATH`;
- `~/.config/herdr-frontend/frontend` containing `herdr-frontend`. Eli's dotfiles track
  `~/.config/herdr-frontend`, the file included, so a machine with the dotfiles has it.

One interplay is specific to Omarchy: Eli runs the herdr TUI there, and its panes set
`HERDR_ENV=1`. `repos` resolves a terminal that `herdr-frontend ls` lists as `herdr-app` before
it looks at `HERDR_ENV` (`resolveWorkspaceManagerProvider`), so a terminal in herdr-frontend
picks the right manager even when herdr-core was started from inside a TUI pane.

## 4. The plan

Each step is one PR into `main`, sized as a ticket. macOS behavior doesn't change in any of them:
every split goes behind a function or module with a macOS and a Linux side, as `glyph::rasterize`
and `fonts::discover` are today.

### Phase 1: it runs on Omarchy

1. **Keys on Linux.** Done. Off macOS, Ctrl reads as Ctrl in the keymap, the terminal and
   mouse reports, and `cmd` is Super (`m.logo`, `chord::command`). The Linux default key file
   (`keys-linux.json`) adds Ghostty's Linux keys for the actions only taken Super chords reach,
   and `ctrl-insert` and `ctrl-shift-c` copy (`docs/keys.md` "On Linux"). This was also step 14.
2. **The window on Linux.** Done: the app id `dev.herdr.frontend` (`lib.rs` `APP_ID`), no
   `window.json` place off macOS (`window::KEEPS_PLACE`), `reveal` through `xdg-open`, and
   README "With Hyprland". Dropped: forwarding the activation token on a raise, since Eli turns
   `focus_on_activate` off. `app.hide` stays as on macOS, where it isn't built yet either.
3. **Font discovery with fontconfig.** Done: a port of Ghostty's `Fontconfig.discover` behind
   the same seam as CoreText's, with `libfontconfig` opened at run time
   (`config/fonts/fontconfig.rs`, `docs/settings.md` "Fonts"). It takes the first sorted face of
   the asked family, with the style name when one is set, so Operator Mono is Book and Bold by
   style name. The centered faces and the private family work unchanged. Its tests run on a
   fontconfig of their own over the repository's fonts, not the machine's.
4. **A Wayland smoke test in CI.** It starts the real app on an isolated core under a headless
   compositor (`weston --backend=headless`, or `sway` with `WLR_BACKENDS=headless`, on lavapipe).
   It checks that a window maps with app id `dev.herdr.frontend`, answers `status` on its socket
   and draws its first frame, and stops everything. That's the first test that runs the window
   on Linux. Done as CI's Linux e2e job: the harness waits for exactly that before each scenario
   (`docs/e2e.md` "On CI").

Then Eli runs it on Omarchy from a checkout ([Testing](#testing)).

### Phase 2: releases ship a Linux build

5. **`scripts/release-linux` and the `linux` release job.** Done, for x86_64 only (Eli's
   machine; [answer 5](#5-the-download)): the tarball layout above with the desktop entry and
   icon, a check of the libraries the binary links and of its `--version`, the `linux` job in
   `release-artifacts.yml` with its own notes section, `package-linux.yml` building the tarball on
   PRs that change it, and `just package` on both platforms (`docs/release.md` "Linux").

### Phase 3: `install.sh` and `herdr-frontend update` on Linux

6. **`install.sh` on Linux.** Done: x86_64 with glibc (a musl Linux skips), `sha256sum`, a
   `sed` read of the tag, the folder swap into `~/.local/share/herdr-frontend`, the
   `~/.local/bin` link, and the desktop entry (its `Exec` the installed binary) and icon in
   `~/.local/share` (`docs/release.md` "On Linux"). `tests/install_script_linux.rs` fakes the
   machine, so it runs on macOS and Linux both.
7. **Updates on Linux.** Done: `update::Layout` (a bundle on macOS, the tarball's folder on
   Linux) finds the installed app, the staged one and the platform's download, and the restart
   runs the installed app's binary by its path, since on Linux the running process's own path
   names the swapped-out folder.

### Phase 4: parity

Each of these is its own ticket, and the order follows what Eli sees most:

8. **Ghostty diff on Linux.** Done: `just ghostty-diff` runs on Linux under Hyprland
   ([Ghostty diff on Linux](#ghostty-diff-on-linux)). That's the measuring tool for the next two.
9. **The terminal text on Linux.** Done ([The text on Linux](#the-text-on-linux)): Rune's
   `Hinted` mode, Ghostty's FreeType centering and FreeType's whole-pixel ppem for the cell put
   JetBrains Mono on Ghostty's pixels. Operator Mono, a CFF font, stays off by a known and
   accepted amount (step 10).
10. **CFF fonts on Linux.** Closed, known and accepted ([CFF fonts](#cff-fonts)). FreeType hints
    CFF fonts like Operator Mono with its CFF driver's hinter in light mode, and Rune's `Hinted`
    autohints them. A one-line change in Rune would put Operator Mono on Ghostty's pixels at 1x
    and 2x; Eli decided to leave it, with no fork or patch of Rune.
11. **Spinners and the GPU at rest.** Done: `just latency --idle` runs on Linux (DRM fdinfo
    GPU time, the compositor found by `SO_PEERCRED`). Rune-drawn rings cost 15% of the GPU with
    two agents working, most of it Hyprland's; in subsurfaces of their own they cost 6%
    ([Spinner CALayers](#spinner-calayers-77)).
12. **Latency on Linux.** Done: `just latency` runs on Linux with the same report, on screen
    being Hyprland's `wp_presentation` time. A key reaches the screen in a median of 25 to 27 ms
    (31 to 34 on the Mac), and every flood shows 99 to 100% of its refreshes
    (`docs/latency.md` "Keys and floods on Linux").
13. **The end-to-end harness on Linux**, herdr-frontend's side first. `grim` screenshots replace
    `screencapture -l`. Herdr app runs on Eli's Omarchy machine too (class `herdr-app`), so a
    side-by-side with an isolated Herdr app config could follow.
14. **Omarchy keys.** Done with step 1.
15. **The glyph atlas on Linux.** Done ([The glyph atlas on Linux](#the-glyph-atlas-on-linux)):
    Nerd Font icons, emoji, wide and fallback characters are drawn as Ghostty's FreeType face
    draws them. Before, Rune shaped them: with no Nerd Font on Linux the prompt's icons were
    empty boxes.

## Ghostty diff on Linux

`just ghostty-diff` (`scripts/ghostty-diff`, `scripts/ghostty-capture`) runs on Linux under
Hyprland as it runs on macOS (`docs/research/renderer-gates.md` "The pixel diff"), with Ghostty
for Linux as the reference:

- **Where Ghostty draws.** The capture adds a headless output to the running Hyprland
  (`hyprctl output create headless`), gives it its mode and scale once it exists (`hl.monitor`
  through `hyprctl eval`; a rule made before the output is ignored), and places it at
  30000,30000, away from every real monitor. Ghostty opens there without taking the focus
  (`hl.exec_cmd` with `workspace = '<id> silent'`, since `dispatch exec` fails under the Lua
  config). It runs as its own instance (`gtk-single-instance = false`, class
  `dev.herdr.GhosttyDiff`, no user config). The session must be unlocked: the lock screen covers
  every output, headless ones too.
- **Bars stay out of it.** The session's layers open on the new output too: Omarchy's bar takes
  the top 26 points (`reserved` 0, 26, 0, 0), and it opens again whenever the output's mode
  changes. The capture waits until the reserved band holds still, grows the output by it, and lets
  Ghostty tile in the rest. `grim -g` captures Ghostty's window alone. Before the command starts
  and again after the capture, it checks that no top or overlay layer covers the window and that
  the window hasn't moved, and it fails if either happened. The command starts once the window has
  settled, so its grid is the tile's. A trap removes the output and the window.
- **The scale is a whole number**, 2 by default (`GHOSTTY_DIFF_SCALE=1` for 1x), and Ghostty draws
  at it (`GDK_SCALE`), so neither side is resampled. The cells are Ghostty's at 96 DPI: JetBrains
  Mono 14 pt is 22 × 49 px at 2x and 11 × 25 at 1x.
- **Ours** draws the recorded bytes at the capture's scale over the same pixels, and `pixel-diff
  --scale` measures the cells at that scale. A headless snap draws one frame, and Rune's text
  takes only faces registered before it, so the app makes the face at the snap's scale, with its
  centered faces, in `State::setup` (`state::headless_scale`). Before that, a snap at any scale but
  the default 2 drew an installed font's line from the JetBrains Mono behind it.

**What Eli sees in Ghostty on his monitors.** His main monitor is DP-2 at scale 1.5, beside
HDMI-A-1 at 1.333. His `~/.config/hypr/monitors.lua` sets `GDK_SCALE=1` (Omarchy's
`omarchy_gdk_scale`) for the apps Hyprland starts. So Ghostty 1.3.1 draws at 1x (11 × 25 px cells
for JetBrains Mono 14 pt), and Hyprland stretches the picture to the monitor's scale. GTK 4.22
itself draws at fractional scales (since 4.14), but Ghostty's support for them is shaky
(ghostty#1938). On a capture at 1.333, 48 cells span 704 device pixels: 14.67 px a cell, 11
logical pixels stretched. herdr-frontend draws natively at the monitor's scale (15 × 33 px cells
at 1.333), so its text is sharper than Ghostty's there. That was decided for the port: Ghostty's
1x picture is a limit of its GTK setup, not something to copy. A pixel diff at a fractional scale
would compare against a resampled picture, so the diff runs at whole scales, where both draw
natively.

**Results** (2026-11-29, Eli's machine: Ghostty 1.3.1 against this branch, whose renderer is
`main`'s, drawing with `FontSmoothing::Off`, the macOS look). Every screen at 2x, and all but `long-20.4` and
`images` at 1x:

| Screen | Scale | Cell (px) | Pixels differing (all cells) | Text cells identical | Text: ink dx, dy (px) | Text: ink, ours ÷ Ghostty's |
| --- | --- | --- | --- | --- | --- | --- |
| colors | 2 | 22 × 49 | 1.52% | 12 of 440 | 0.00, +0.07 | 1.01 |
| boxes | 2 | 22 × 49 | 0.49% | 0 of 191 | 0.00, +0.12 | 1.02 |
| nvim | 2 | 22 × 49 | 4.17% | 0 of 1706 | 0.00, +0.08 | 1.02 |
| nvim-checklist | 2 | 22 × 49 | 1.37% | 0 of 416 | 0.00, +0.04 | 1.01 |
| styles | 2 | 27 × 60 | 2.86% | 0 of 806 | −0.18, −0.23 | 1.00 |
| long | 2 | 27 × 60 | 1.94% | 0 of 484 | −0.18, −0.25 | 1.00 |
| long-20.4 | 2 | 30 × 65 | 1.82% | 0 of 438 | +0.05, −0.19 | 1.01 |
| images | 2 | 22 × 49 | 0.83% | 0 of 213 | 0.00, +0.07 | 1.01 |
| colors | 1 | 11 × 25 | 3.10% | 12 of 440 | −0.01, +0.26 | 0.98 |
| boxes | 1 | 11 × 25 | 1.01% | 0 of 191 | +0.01, +0.27 | 0.99 |
| nvim | 1 | 11 × 25 | 8.21% | 0 of 1636 | +0.01, +0.25 | 1.00 |
| nvim-checklist | 1 | 11 × 25 | 2.62% | 0 of 414 | 0.00, +0.27 | 0.96 |
| styles | 1 | 14 × 30 | 5.32% | 0 of 806 | +0.16, +0.08 | 1.04 |
| long | 1 | 14 × 30 | 3.41% | 0 of 470 | +0.17, +0.01 | 1.06 |

What it says, for steps 9 and 10:

- **Almost no text cell matches** (12 of 440 on `colors` at both scales, none elsewhere), but
  the ink weight is close: ours is within 6% of Ghostty's on every screen (0.96 to 1.06 times).
  JetBrains Mono sits 0.04 to 0.12 px lower than Ghostty's at 2x and 0.22 to 0.27 px lower at
  1x. Operator Mono sits 0.2 px higher and 0.18 px left at 2x. The pixels differ
  in shape, not weight: Ghostty draws with FreeType's light hinting, ours with CoreGraphics'
  outlines (`FontSmoothing::Off`).
- **The cell is Ghostty's but in one case.** At 1x, Ghostty fits 32 rows of Operator Mono 20.4
  pt in its 1048 px window, a cell at most 32 px tall, and ours is 33, so the 1x run stops at
  `long-20.4`. Ghostty's Linux cell height is the font's own hhea or OS/2 metrics, as ours, but
  scaled by FreeType's whole-pixel `y_ppem` (`freetype.zig` `getMetrics`, `size_metrics.y_ppem`)
  where ours scales by the exact pixel size, as CoreText does. FreeType's ppem is the 26.6 size
  rounded to a whole pixel: 27 for 20.4 pt at 96 DPI against 27.2, so the line height is 32.40 px
  (32) against 32.64 (33).
- **Withdrawn.** The first results, measured before the capture kept Omarchy's bar out of the
  window and before the snap's fix, had the bar drawn over row 0 of every capture, and the 1x
  Operator Mono screens drawn in JetBrains Mono. Their ink-weight ratios (up to 4.6) and Operator
  Mono offsets were those faults, not rendering. And until the capture ran util-linux's `script`
  with `-f`, it lost the last bytes of a command still running at the capture (Neovim's screens),
  so `nvim-checklist`'s first row was replayed from an unfinished screen.

## The text on Linux

Step 9 makes the terminal text follow Ghostty's FreeType face on Linux, where it followed its
CoreText face everywhere. Three changes, each measured with the Ghostty diff on Eli's machine:

- **Rasterizing.** `lib::SMOOTHING` is `FontSmoothing::Hinted` on Linux: Rune's light autohint
  on whole-pixel pens, Ghostty's default `freetype-load-flags` (hinting, autohint, light). macOS
  keeps `Off`, CoreText with font smoothing off.
- **Centering.** Ghostty's FreeType face moves a glyph by `round((cell − face width) / 2)`, whole
  pixels so the hinted outline stays on the grid, and only when the face is narrower than its cell
  (`renderGlyph` in `freetype.zig`). CoreText's moves it by the exact fraction. The centered faces
  take the FreeType shift on Linux (`font_shift::freetype_dx`), which a monospace face's own
  rounded cell never leaves room for, so they're made only for a cell widened by
  `terminal_cell_width`.
- **Cell metrics.** The font's tables are scaled by FreeType's whole-pixel ppem
  (`DesiredSize::freetype_ppem`, `terminal::Engine::FreeType`), as Ghostty's FreeType face scales
  them; the advances keep the exact size. Operator Mono 20.4 pt at 1x is now Ghostty's 15 × 32
  cell, not 15 × 33 (`tests/golden.rs` `freetype_cells_are_ghosttys_on_linux`).

Text cells against Ghostty 1.3.1, before (`main`, the macOS look) and after:

| Screen | Scale | Mean difference, before → after (0-255) | Pixels off by > 64, before → after | Ink dx, dy (px), after |
| --- | --- | --- | --- | --- |
| colors | 2 | 2.08 → 0.64 | 0.59% → 0.00% | 0.00, −0.01 |
| nvim | 2 | 2.47 → 0.71 | 1.01% → 0.00% | 0.00, −0.01 |
| nvim-checklist | 2 | 2.01 → 0.58 | 0.83% → 0.00% | 0.00, 0.00 |
| boxes | 2 | 2.30 → 0.62 | 0.88% → 0.00% | 0.00, −0.01 |
| images | 2 | 2.30 → 0.79 | 0.91% → 0.00% | 0.00, −0.03 |
| styles | 2 | 4.18 → 3.71 | 1.73% → 2.02% | +0.01, −0.21 |
| long | 2 | 3.98 → 3.86 | 1.57% → 2.27% | +0.02, −0.20 |
| long-20.4 | 2 | 2.77 → 3.31 | 1.08% → 1.78% | −0.01, +0.09 |
| colors | 1 | 5.47 → 1.26 | 2.81% → 0.03% | 0.00, 0.00 |
| nvim | 1 | 6.71 → 1.59 | 4.01% → 0.09% | 0.00, 0.00 |
| nvim-checklist | 1 | 5.68 → 1.30 | 3.31% → 0.05% | 0.00, +0.02 |
| boxes | 1 | 6.37 → 1.49 | 3.36% → 0.11% | 0.00, 0.00 |
| styles | 1 | 5.30 → 5.23 | 1.45% → 2.49% | +0.01, −0.13 |
| long | 1 | 5.70 → 6.25 | 1.62% → 3.10% | +0.02, −0.27 |
| long-20.4 | 1 | (cell too tall to compare) → 6.18 | → 3.31% | +0.01, −0.30 |

- **JetBrains Mono** (`colors`, `nvim`, `nvim-checklist`, `boxes`, `images`) is on Ghostty's
  pixels: no pixel off by more than 64 at 2x, a mean difference under 1 of 255, and the ink
  within 0.03 px.
- **Operator Mono** (`styles`, `long`, `long-20.4`), Eli's font, is mixed. It lost its horizontal offset (−0.18 px at 2x, +0.16 at 1x, now 0.01), which was
  the centering, and 20.4 pt at 1x has Ghostty's cell. But it sits 0.1 to 0.3 px higher than
  Ghostty's, more of its pixels are off by more than 64 than under `Off` (2% to 3%, from 1% to
  1.7%), `long` at 1x and `long-20.4` at 2x have a larger mean difference than under `Off`, and
  at 1x it's further off vertically than `Off` left it.
- **Why Operator Mono is off.** It's a CFF font. FreeType's CFF driver declares
  `FT_MODULE_DRIVER_HINTS_LIGHTLY` (`cffdrivr.c:1328`), so in light mode FreeType hints it with
  the driver's own (Adobe's) CFF hinter rather than the autohinter (`ftobjs.c:1013-1015`). Rune's
  `Hinted` always autohints. JetBrains Mono, a TrueType font, is autohinted in light mode by both,
  which is why it matches. It's known and accepted ([CFF fonts](#cff-fonts)).

All of it is behind `terminal::face::FREETYPE` and `Engine`: macOS draws, measures and centers
exactly as before.

### CFF fonts

FreeType picks its hinter in `FT_Load_Glyph` (`ftobjs.c`): in light mode it autohints unless the
font's driver declares `FT_MODULE_DRIVER_HINTS_LIGHTLY`. The CFF driver does (`cffdrivr.c`); the
TrueType driver doesn't (`ttdriver.c`), so JetBrains Mono is autohinted and Operator Mono takes
the CFF driver's Adobe hinter. Rune's `Hinted` reaches skrifa through `skrifa_hinted`
(`rune-text/src/outline.rs`), which always asks for `Engine::Auto(None)`. skrifa has FreeType's
CFF hinter too: `Engine::Interpreter` on a CFF or CFF2 font.

Measured on Eli's machine with that line changed in a scratch build of Rune (CFF and CFF2 take
`Engine::Interpreter`, every other font keeps `Engine::Auto(None)`), against the same Ghostty
1.3.1 captures as the table above:

| Screen | Scale | Mean difference, `main` → CFF hinter | Pixels off by > 64 | Ink dy (px) |
| --- | --- | --- | --- | --- |
| styles | 2 | 3.71 → 0.63 | 2.02% → 0.00% | −0.21 → 0.00 |
| long | 2 | 3.86 → 0.68 | 2.27% → 0.00% | −0.20 → 0.00 |
| long-20.4 | 2 | 3.31 → 0.89 | 1.78% → 0.19% | +0.09 → +0.04 |
| styles | 1 | 5.23 → 1.18 | 2.49% → 0.02% | −0.13 → 0.00 |
| long | 1 | 6.25 → 1.39 | 3.10% → 0.00% | −0.27 → 0.00 |
| long-20.4 | 1 | 6.18 → 1.32 | 3.31% → 0.01% | −0.30 → 0.00 |

Operator Mono is then on Ghostty's pixels as JetBrains Mono is, with ink 1.02 times Ghostty's at
2x and 1.04 at 1x. JetBrains Mono's numbers don't move (`colors` 0.64 at 2x, 1.26 at 1x).

The change is Rune's to make: the grid's text is Rune's `GridRow` line, rasterized by Rune, and
our glyph atlas draws only the cells it constrains. Drawing every Linux cell through an atlas of
our own, or saving pre-hinted outlines as per-size font files, would work around Rune rather than
fix it. Eli decided (2026-11-30) to leave it: no fork or patch of Rune. Operator Mono on Linux
stays as the "after" column of the table in [The text on Linux](#the-text-on-linux), and the
gap is known and accepted.

## The glyph atlas on Linux

The cells Ghostty constrains or falls back for (Nerd Font icons, emoji, wide and fallback
characters) go through the glyph atlas on Linux too, drawn as Ghostty 1.3.1's FreeType face draws
them (`glyph/freetype.rs`). Before, Rune shaped them, and with no Nerd Font of its own on Linux
it drew the prompt's file-type icons as empty boxes.

- **Fallback order:** the terminal font; the JetBrains Mono backup behind another terminal font;
  the Symbols Nerd Font; the color emoji face; the text emoji face; then the faces fontconfig
  sorts for the character's set at the font's size (`discoverFallback`). Ghostty embeds Noto
  Color Emoji and Noto Emoji on Linux. Noto Emoji (868 KB, OFL) is embedded here too, Linux
  only: `✔`, `⚠` and the like are text by default and draw from it. Noto Color Emoji is the
  installed one (Omarchy's `noto-fonts-emoji`), which draws as Ghostty's does.
- **Size:** a fallback face is resized by its ideograph width against the terminal font's, as
  `Collection.scaleFactor` does, both measured as Ghostty's FreeType `getMetrics` measures them:
  on light-hinted glyphs, advances in whole pixels, at FreeType's whole-pixel ppem. Measured
  unhinted, CJK came out 7% small.
- **Outlines:** through skrifa. A glyph its constraint moves or sizes is unhinted, and any other
  is light-hinted (CFF by its own hinter, the rest autohinted). Its points are moved to the
  constrained box, centered by whole pixels in a cell wider than the face, and rasterized by
  exact area, as FreeType's smooth rasterizer does (`glyph/coverage.rs`).
- **Color glyphs:** a bitmap strike's PNG, quantized to whole pixels, resized as
  `stbir_resize_uint8` resizes it (Mitchell down, Catmull-Rom up), with the darker edges
  Ghostty's shader gives them.

Against Ghostty 1.3.1 on Eli's machine (mean difference, 0 to 255):

| cells | 2x before | 2x after | 1x before | 1x after |
| --- | --- | --- | --- | --- |
| `long`'s icons | 2.80 | 0.84 | 3.79 | 1.86 |
| `long`'s statusline | 5.02 | 2.93 | 7.53 | 5.76 |

On a screen of emoji, text emoji and CJK (a scratch capture, not one of `ghostty-diff`'s):
color emoji differ by 0.5 to 1.3, `✔︎`, `〰` and `☺︎` by 0.05 to 0.26, and 日本語 中文 by 0.05 to
0.56 at 2x and 0.09 to 1.96 at 1x.

## Testing

CI runs `just test` on Linux, and the e2e scenarios in a window on a headless sway (`docs/e2e.md` "On CI"). It can't show the
window on Hyprland, the IME, the clipboard with Omarchy's bindings, or the real GPU. For that,
Eli runs, on the Omarchy machine, from a checkout of the PR's branch:

```sh
# Once. Omarchy already has git, curl and fontconfig; these add the toolchain and the build's
# one linked library.
sudo pacman -S --needed rustup just clang libxkbcommon vulkan-icd-loader   # clang: just test's bindings check
curl -fsSL https://releases.herdr.dev/core/install.sh | sh     # if `hc --version` fails
fc-list 'Operator Mono' style   # Operator Mono is already in ~/.local/share/fonts/operator-mono

# Each branch.
git clone https://github.com/eli0shin/herdr-frontend && cd herdr-frontend   # or git fetch
git switch <branch>
just test          # the first build also builds libghostty-vt with the pinned Zig, once
just run           # the window, on the default core
ln -sfn "$PWD/target/debug/herdr-frontend" ~/.local/bin/herdr-frontend   # for the CLI and the tools
```

And checks to report back:

- `hyprctl clients -j | jq '.[] | select(.class == "dev.herdr.frontend") | {class, floating, size}'`
  shows the window, tiled;
- `herdr-frontend status` has no `font … isn't installed` error, and the terminal shows
  Operator Mono Book;
- `ctrl-g s`, `ctrl-h/j/k/l` and `ctrl-g [` work; typing with fcitx5 composes;
- with the Hyprland rules in place, `Super+C`/`Super+V` copy and paste;
- `herdr-frontend ls` from a terminal in the window lists it, and `repos`/`spawn-worker` open a
  space in it with `~/.config/herdr-frontend/frontend` set to `herdr-frontend`.

This worker could also build and run the Linux side locally in a Linux VM on this Mac (`colima`
and `docker` are installed but not running), for headless runs closer to the machine than CI's.

## Answers from Eli's Omarchy machine

Read on 2026-11-29 over SSH (`ssh elioshinsky@omarchy`, Tailscale), read-only: nothing was
installed, edited or restarted there. `hyprctl` ran against the live session
(`HYPRLAND_INSTANCE_SIGNATURE` from `$XDG_RUNTIME_DIR/hypr`). Output is trimmed.

The machine runs **Omarchy 4.0.4** (`pacman -Q omarchy`: `4.0.4-1`) with Hyprland 0.56.2, not the
v4.5.0 sources the sections above read. Where the two differ, the answers say so and the live
machine wins.

### 1. The machine

```
$ uname -m; hostnamectl
x86_64
  Hardware Vendor: Intel_R_ Client Systems
   Hardware Model: NUC11TNKi5
          Chassis: desktop
           Kernel: Linux 7.2.5-3-omarchy
$ lspci -k | grep -A3 VGA
00:02.0 VGA compatible controller: Intel Corporation TigerLake-LP GT2 [Iris Xe Graphics] (rev 01)
	Kernel driver in use: i915
$ vulkaninfo --summary
	deviceName = Intel(R) Iris(R) Xe Graphics (TGL GT2)
	deviceType = PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU
	driverName = Intel open-source Mesa driver
	driverInfo = Mesa 26.2.2-arch1.1
$ pacman -Q mesa vulkan-intel vulkan-icd-loader libxkbcommon fontconfig hyprland
mesa 1:26.2.2-1 / vulkan-intel 1:26.2.2-1 / vulkan-icd-loader 1.4.357.0-1
libxkbcommon 1.13.2-1 / fontconfig 2:2.18.3-2 / hyprland 0.56.2-2
$ hyprctl monitors
Monitor HDMI-A-1 (ID 1):
	4096x2160@60.00000 at 0x0
	description: BBC HDP-V104 demoset-1
	scale: 1.3333334
	focused: yes
```

- **An x86_64 Intel NUC with Iris Xe graphics** (i915, Mesa's ANV Vulkan driver). No NVIDIA, so
  Rune's NVIDIA fix doesn't apply. wgpu gets Vulkan 1.4 from Mesa.
- **One monitor right now:** HDMI-A-1, 4096×2160 at scale 1.333, so windows get 3072×1620 logical
  pixels (`hyprctl clients` shows Ghostty tiles at 3070×1592). `~/.config/hypr/monitors.lua` asks
  for 1.25 on any output without a rule, and Hyprland runs 1.3333334. It also has rules for two
  monitors that aren't plugged in: a Samsung LS27D80xE 4K at scale 1.5, and a DisplayLink
  `DVI-I-1` 1280×800 at scale 1. So the window runs at a fractional scale (1.333 or 1.5) or at 1,
  depending on what's plugged in, and `wp_fractional_scale_v1` is the path that matters.
  `GDK_SCALE` is 1.

### 2. Keys: Super, Ctrl, and what `cmd` maps to

**What Eli does on Omarchy.** Super belongs to Omarchy. His `~/.config/hypr/bindings.lua` keeps
every Omarchy default except two, and frees no Super chord for applications:

```lua
o.bind("CTRL + SHIFT + 4", "Screenshot", "omarchy-capture-screenshot")
-- Paste from the normal clipboard everywhere. Do not route terminals through
-- the primary-selection Shift+Insert binding.
hl.unbind("SUPER + V")
o.bind("SUPER + V", "Universal paste", function()
  hl.dispatch(hl.dsp.send_key_state({ mods = "CTRL", key = "V", state = "down" }))
  ... -- and "up" 50 ms later
end)
hl.unbind("SUPER + SHIFT + M")
```

- The dotfiles' Omarchy key layer (`lib/settings.sh` `_keyboard_omarchy`, generated
  `~/.config/hypr/dot-keyboard.lua`) only remaps Caps Lock → Escape and Right Alt → Right Ctrl,
  as on the Mac. It doesn't touch Super. `hyprctl devices`: one US-layout keyboard
  (`2.4g-rf-keyboard-&-mouse`), options `shift:both_capslock_cancel,caps:escape,ctrl:ralt_rctrl`.
- Eli's Linux Ghostty is the shared dotfiles config (`~/.config/ghostty` links to
  `~/.dotfiles/home/.config/ghostty`). Its only key lines are `ctrl+v=paste_from_clipboard` and
  `shift+insert=ignore`. Everything else is Ghostty's GTK defaults, all Ctrl or Ctrl+Shift
  (`ghostty +show-config`): `ctrl+shift+c` and `ctrl+insert` copy, `ctrl+shift+v` paste,
  `ctrl+shift+p` palette, `ctrl+shift+f` search, `ctrl+shift+enter` split zoom,
  `ctrl+shift+t`/`ctrl+shift+w` tabs, `ctrl+shift+o`/`ctrl+shift+e` splits, `ctrl+alt+<arrow>`
  split focus, `ctrl+=`/`ctrl+-`/`ctrl+0` font size, `ctrl+,` config.

**Universal clipboard on 4.0.4.** Omarchy's `default/hypr/bindings/clipboard.lua` sends a window
tagged `terminal` Ctrl+Insert for `Super+C` and Shift+Insert for `Super+V`, and any other window
Ctrl+C and Ctrl+V. It doesn't send Ctrl+Shift+C/V, as the v4.5.0 sources do ([Keys](#keys)).
Eli's override makes `Super+V` send Ctrl+V to every window. `Super+X` sends Ctrl+X everywhere.
So for herdr-frontend:

| Chord | Untagged window | Window tagged `terminal` |
| --- | --- | --- |
| `Super+V` | Ctrl+V | Ctrl+V (Eli's override) |
| `Super+C` | Ctrl+C: interrupts the program | Ctrl+Insert |

**What reaches the window.** Matching the 51 `cmd` chords in `crates/model/src/keys.json`, read as
Super, against the live `hyprctl binds -j` (228 binds; keycode binds read from Omarchy's
`bindings/tiling.lua` and `utilities.lua`): **37 are taken and 14 reach the window**. On 4.0.4,
`Super+Q` is unbound, so `cmd-q` reaches the window. The other 13 that reach it match
[Keys](#keys).

```
taken: cmd-+ cmd-, cmd-- cmd-/ cmd-0..9 cmd-= cmd-alt-<arrows> cmd-alt-shift-<arrows>
       cmd-backspace cmd-c cmd-f cmd-left cmd-p cmd-right cmd-shift-/ cmd-shift-d
       cmd-shift-enter cmd-shift-p cmd-shift-w cmd-t cmd-v cmd-w
free:  cmd-[ cmd-] cmd-alt-[ cmd-alt-] cmd-alt-h cmd-b cmd-d cmd-h cmd-n cmd-q cmd-r
       cmd-shift-[ cmd-shift-] cmd-shift-l
```

**Recommendation.**

- **`cmd` is Super on Linux** (`m.logo`), and `ctrl` is Ctrl, as Phase 1 step 1 plans. Then the
  14 free chords work, and one `keys.json` holds on both machines. Don't expect Eli to free
  Super chords: he hasn't freed any for Ghostty or anything else.
- **The actions that only taken chords reach get Linux defaults from Ghostty's Linux keys**, the
  ones Eli's Linux Ghostty uses: `ctrl-shift-p` palette, `ctrl-shift-f` search,
  `ctrl-shift-enter` pane zoom, `ctrl-shift-c` and `ctrl-insert` copy, `ctrl-=`, `ctrl-+`,
  `ctrl--` and `ctrl-0` zoom, `ctrl-shift-t` new tab, `ctrl-shift-w` close tab,
  `ctrl-shift-o`/`ctrl-shift-e` split right/down, `ctrl-alt-<arrow>` pane focus, and `ctrl-,`
  settings. None of them clashes with the default keymap's own Ctrl chords (`ctrl-1..9`,
  `ctrl-h/j/k/l`, `ctrl-;`, `ctrl-tab`, `ctrl-v`, `ctrl-shift-v`, `ctrl-g …`). The picker
  (`cmd-p`), help (`cmd-/`) and pane swap (`cmd-alt-shift-<arrow>`) have no Ghostty
  counterpart. They need a choice from Eli, or stay on the `ctrl-g` sequences he adds.
- **Paste works with no rule:** `Super+V` arrives as Ctrl+V, and the default keymap already has
  `ctrl-v` → `terminal.paste`, as Eli's Ghostty has `ctrl+v=paste_from_clipboard`. **So
  `ctrl-shift-v` doesn't need to paste text.** Eli's setup never sends it, so it stays
  `terminal.paste_image`, as on the Mac.
- **Copy needs the `terminal` tag and `ctrl-insert`.** Tag `dev.herdr.frontend` `terminal` so
  `Super+C` arrives as Ctrl+Insert, and bind `ctrl-insert` → `terminal.copy` on Linux, as Ghostty
  does. Untagged, `Super+C` sends Ctrl+C, which interrupts the program in the pane.

### 3. Text size

```
$ cat ~/.config/ghostty/ghostty-local.conf
# Linux-specific font size. The shared macOS configuration remains at 16.
font-size = 13
$ ghostty +show-config | grep '^font'
font-family = Operator Mono Medium
font-size = 13
$ gsettings get org.gnome.desktop.interface text-scaling-factor
1.0
```

- **Eli's Linux Ghostty draws Operator Mono Medium at 13 pt.** The shared config says 16, and
  the machine's git-ignored `ghostty-local.conf` overrides it to 13. The Mac has no
  `ghostty-local.conf`, so its Ghostty is at 16.
- **DPI and scale:** Ghostty sizes text at 96 DPI on Linux, and the text-scaling factor is 1.0,
  so nothing else scales it. 13 pt is 17.3 logical pixels, or 23.1 device pixels at scale 1.333.
  On the Mac, 16 pt at 72 DPI is 16 logical pixels. Eli's Linux text is about 8% larger in
  logical pixels than his Mac text, not 33% larger, as the same point size would make it.
- **Decision (Eli, 2026-11-30): the same `font_size` as the Mac.** No per-machine or per-OS size,
  override file or Linux key. Nothing OS- or device-specific in settings for now; he changes the
  size himself if he wants.

### 4. Operator Mono

```
$ fc-list | grep -i operator
~/.local/share/fonts/operator-mono/OperatorMono-Book.otf: Operator Mono,Operator Mono Book:style=Book,Regular
~/.local/share/fonts/operator-mono/OperatorMono-Bold.otf: Operator Mono,Operator Mono Bold:style=Bold,Regular
~/.local/share/fonts/operator-mono/OperatorMono-BookItalic.otf: ...:style=Book Italic,Italic
~/.local/share/fonts/operator-mono/OperatorMono-BoldItalic.otf: ...:style=Bold Italic,Italic
~/.local/share/fonts/operator-mono/OperatorMono-Medium.otf: ...:style=Medium,Regular
(also MediumItalic, Light, LightItalic, XLight, XLightItalic)
$ fc-match "Operator Mono"; fc-match "Operator Mono Book"
OperatorMono-Bold.otf: "Operator Mono" "Bold"
OperatorMono-Book.otf: "Operator Mono" "Book"
```

**It's installed:** all ten original `.otf` faces, in `~/.local/share/fonts/operator-mono/`. No
copy step is needed. A bare `Operator Mono` match gives Bold, because Bold's weight class is 400,
fontconfig's regular. That's why discovery has to match the default family by style name
([Font discovery](#font-discovery-and-the-centered-font-builder)).

### 5. The download

`x86_64`. glibc is 2.44 (`ldd --version`), so a build on Ubuntu 24.04 (glibc 2.39) runs.
`~/.local/bin` is on fish's `PATH`. Eli's Linux tools already install the way the tarball plan
does: `~/.local/bin/herdr-core` (with `hc` → `herdr-core`), and `~/.local/bin/herdr-app` linking
into `~/.local/share/herdr-app/`.

**Recommendation:** the tarball, as planned, into `~/.local/share/herdr-frontend` with a
`~/.local/bin` link. Only `x86_64` is needed for Eli's machine. `aarch64` costs one more matrix
entry on a free runner, but nothing of Eli's runs on it.

### 6. The look on Linux

```
$ ghostty --version
Ghostty 1.3.1-arch2
  - app runtime   : .gtk
  - font engine   : .fontconfig_freetype
  - renderer      : renderer.generic.Renderer(renderer.OpenGL)
$ ghostty +show-config --default | grep -E 'freetype|thicken|alpha-blending'
font-thicken = false
alpha-blending = linear-corrected
freetype-load-flags = hinting,no-force-autohint,no-monochrome,autohint,light
$ gsettings get org.gnome.desktop.interface font-hinting; ... font-antialiasing
'slight'
'grayscale'
```

**Yes, match Ghostty on Linux.** Eli's config sets nothing for Linux text: no `font-thicken`, no
`freetype-load-flags`, no `alpha-blending`, and no fontconfig file of his own
(`~/.config/fontconfig` doesn't exist). The only rendering line is the shared
`font-synthetic-style = true`. So his Linux text is Ghostty 1.3.1's defaults: FreeType with light
autohinting, no thickening, linear-corrected blending, and grayscale antialiasing. The desktop's
fontconfig agrees (`10-hinting-slight.conf`, `10-yes-antialias.conf`). For TrueType fonts that's
Rune's `Hinted` mode; CFF fonts take FreeType's CFF hinter in light mode
([The text on Linux](#the-text-on-linux)). The diff's reference is Ghostty 1.3.1 on
this machine, not the v1.4.0 our ports cite.

### Also found

- **`misc.focus_on_activate` is false** in Eli's `input.lua` ("Do not let application popup
  activation requests steal keyboard focus"). Omarchy's default is true, as [§1](#1-rune-on-linux-as-pinned)
  says. So an activation token forwarded by `herdr-frontend` (from `repos` or `spawn-worker`)
  won't move focus to the window on his machine. That's his choice, not something to work around.
- **Input:** `follow_mouse = 0` (click to focus), `cursor.no_warps = true`, natural scrolling, and
  `sensitivity = 0.35`.
- **Layout:** gaps 0 and a 1 px border, not Omarchy's 5/10 px gaps and 2 px border.
- **fcitx5 is running** (`/usr/bin/fcitx5 --disable notificationitem`), so the IME check in
  [Testing](#testing) applies.
- **Build tools:** `cargo` is in `~/.cargo/bin` and `clang` 22 is installed. `just` isn't. The
  `pacman` line in [Testing](#testing) adds it.
- **Herdr app runs there too**, as class `herdr-app` on workspace 1, with no `terminal` tag. The
  Herdr TUI is also installed, from Homebrew (`/home/linuxbrew/.linuxbrew/bin/herdr`).

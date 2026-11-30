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

Nothing here has run on a Linux desktop yet: no Linux machine is reachable from this worker. What
needs one is marked, and [Testing](#testing) says what Eli would run.

## Summary

- **Rune runs on Wayland and on Hyprland in particular.** Windows, keyboard (xkbcommon), IME
  (`zwp_text_input_v3`), clipboard and primary selection, fractional scale, frame-callback pacing,
  `wp_presentation` timestamps, file drops and activation tokens are all in the pinned tree, and
  Rune's changelog carries Hyprland-specific fixes. Nothing blocks a first run.
- **Ctrl chords were broken on every Linux build:** Rune reports Ctrl as `cmd` off macOS, so the
  keymap read every Ctrl chord (`ctrl-g`, `ctrl-h`) as `cmd-ctrl-…`, and the terminal dropped
  Ctrl+C. That's fixed (`chord::command`). Which key is `cmd` on Linux (Super, Rune's `logo`, is
  the proposal) is still open.
- **Fonts are the main macOS-only piece.** Off macOS, `config::fonts::discover` finds nothing, so
  the terminals always fall back to JetBrains Mono, and the glyph atlas rasterizes nothing (Rune
  shapes those cells). Ghostty on Linux discovers with fontconfig and rasterizes with FreeType.
  Discovery has to come first, so Operator Mono shows at all. The atlas is a parity step.
- **Omarchy owns Super.** Every Super chord it binds (workspaces, `Super+W`, `Super+T`,
  `Super+1..0`, the universal clipboard) never reaches a window: 38 of the default keymap's 51
  `cmd` chords. The `ctrl-g` sequences and Ctrl chords still reach most actions. The picker,
  palette, help, zoom, search, copy, pane zoom and pane swap have no other key. The universal
  clipboard reaches the app only if Hyprland tags its window `terminal`.
- **Ship a tarball** for `x86_64` and `aarch64` (Omarchy also runs on Asahi), installed by
  `install.sh` into `~/.local/share/herdr-frontend` with a link in `~/.local/bin`, as Eli's other
  tools install on Linux. Not an AppImage, and not an Arch package.
- **Eli's tools need no change.** They read `~/.config/herdr/frontend` and call `herdr-frontend`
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
| Activation | `WindowHandle::activate(token)` focuses a mapped window with a forwarded `XDG_ACTIVATION_TOKEN` (`platform/activation.rs`). `focus()` alone only asks for attention on Wayland. | Omarchy sets `misc.focus_on_activate = true`. A bare `herdr-frontend` launch has to forward its token over the socket ([§2](#the-control-socket-and-cli)). |
| File drops | `wl_data_device` drops (`platform/wayland/drop.rs`). | `docs/research/rune.md` §7 says Linux has no drag and drop. That's stale at this pin. |
| Menus | No native pop-up menus on Linux. | Our menus are our own views (`view/menu.rs`). Nothing to do. |
| Theme | The desktop's dark or light setting through the Settings portal, with Rune's default `dbus` feature. | We build Rune with its defaults, so it's there. |
| Text | Fonts through fontconfig, opened at run time (fontique `fontconfig-dlopen`, `rune-text/src/fonts/system_fonts/fontconfig.rs`). Rasterizing is Rune's own (swash/skrifa outlines) on every OS: `FontSmoothing::Off` runs the CoreGraphics-like pipeline arithmetically, and `FontSmoothing::Hinted` is FreeType's light autohint (`hintslight`) on whole-pixel pens, as Chromium draws on Linux (`rune-text/src/raster/coretext_match.rs`). | We set `Off` on every OS today (`lib.rs` `app`). Which one Linux takes is a parity question ([Fonts](#fonts)). |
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
with Ctrl. Now all three ask `chord::command`: ⌘ on macOS; off macOS, `cmd` only without Ctrl,
which no keyboard sends. So on Linux Ctrl is Ctrl, no key is `cmd` yet, and Super chords name
nothing.

**Proposed counterpart (question 2):** on Linux, the keymap's `cmd` is `m.logo` (Super, the key where ⌘ sits on a Mac
keyboard and what Omarchy's manual calls "the Windows or Command key"), and `ctrl` is `m.ctrl`.
Then one `keys.json` means the same physical keys on both machines.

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
  Omarchy those need other keys, [question 2](#questions-for-eli).
- **Copy and paste.** Omarchy's universal clipboard turns `Super+C`/`Super+V` into
  `Ctrl+Shift+C`/`Ctrl+Shift+V` for a window tagged `terminal`, and into `Ctrl+C`/`Ctrl+V` for any
  other (`default/hypr/bindings/clipboard.lua`). Hyprland tags a window `terminal` only by class
  (`default/hypr/apps/terminals.lua`: Alacritty, kitty, Ghostty, foot, WezTerm, Omarchy's own).
  Untagged, `Super+C` would send `Ctrl+C` to the program, which interrupts it. So herdr-frontend
  needs a user rule tagging `dev.herdr.frontend` as a terminal (README "With Hyprland", the
  counterpart of "With AeroSpace"), and the keymap needs `ctrl-shift-c` for copy. Eli's default
  `ctrl-shift-v` is `terminal.paste_image`, so `Super+V` would paste an image. That's
  [question 2](#questions-for-eli).
- The `terminal` tag also brings Omarchy's terminal opacity (`0.985` focused, `0.96` not,
  `o.transparent_window`), which costs the compositor a blend every frame. An
  `opacity = "1.0 override 1.0 override"` rule after it keeps the window opaque, as Omarchy's
  floating workspaces do.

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
Linux, against an 18.7 pt one on macOS. Ghostty does the same, and Eli's Ghostty config allows a
machine-local `ghostty-local.conf`. Whether herdr-frontend's settings need a per-machine size is
[question 3](#questions-for-eli).

**Rendering.** `lib.rs` sets `FontSmoothing::Off` on every OS, because on macOS that's Ghostty's
look. On Linux, Ghostty's text is FreeType's light hinting. Rune's `Hinted` mode is that pipeline.
The choice should come from a pixel diff against Ghostty on the same Linux machine
(`scripts/ghostty-diff`'s counterpart, [Phase 4](#phase-4-parity)).

### Window placement, shadow, AeroSpace rules and Hyprland

- `window::options` restores `position` and `physical_size` from `window.json`. On Wayland the
  position does nothing and the size is the tiler's. On Linux, skip both, and save nothing.
- `window::mac()` (no shadow) and `no_zoom()` (`NSUserDefaults`) are macOS-only and stay so.
  Hyprland draws no client shadow (Omarchy: `decoration.shadow.enabled = false`). Omarchy
  suppresses maximize, which stands in for `no_zoom` there.
- **AeroSpace → Hyprland.** AeroSpace needs a rule to tile us. Hyprland tiles us unasked. The
  rules worth having are the ones above, in Omarchy's Lua config (`~/.config/hypr/hyprland.lua`,
  after Omarchy's defaults):

  ```lua
  -- herdr-frontend is a terminal: Super+C/V send it Ctrl+Shift+C/V.
  o.window("dev\\.herdr\\.frontend", { tag = "+terminal" })
  -- ...but opaque, without the terminal tag's transparency.
  o.window("dev\\.herdr\\.frontend", { opacity = "1.0 override 1.0 override" })
  ```

  Hyprland animates windows opening, closing and moving (Omarchy: `windowsIn` "popin 87%").
  That's the compositor's motion, not the app's. A `no_anim` rule would remove it for this window,
  in the spirit of "no animations". That's [question 7](#questions-for-eli).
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

**Measure first.** `just latency --idle` reads Metal's `accumulatedGPUTime` from `ioreg`. Its
Linux counterpart is the kernel's DRM client usage stats in `/proc/<pid>/fdinfo/<fd>`
(`drm-engine-gfx` and the like, in ns), for herdr-frontend and for Hyprland. amdgpu, i915 and xe
publish them. Whether the machine's driver does is a check on the machine.
`/sys/class/drm/card*/device/gpu_busy_percent` (amdgpu) gives the busy share. With two agents
working:

- **If Rune-drawn rings are cheap**, keep them. That's the expected outcome, since Hyprland has
  no shadow pass.
- **If they aren't**, the Wayland counterpart of a layer is a `wl_subsurface`: a small surface of
  its own, placed with `set_position`, which in synchronized mode lands with the parent's next
  commit (what `presentsWithTransaction` buys on macOS). Each ring would cycle through its
  pre-drawn frames as `wl_shm` buffers, so a tick costs Hyprland a damage the size of the ring and costs
  us no GPU frame. That needs Rune to expose its `wl_surface` (`WindowHandle::with_raw_handle`
  does), and it's real work, so only if the numbers ask for it.

### presentsWithTransaction

`spinners::stage` makes the Metal layer present inside Core Animation's transaction, so the
frame and the ring layers land in one refresh. It's macOS-only and stays so. With Rune-drawn rings
there's nothing to synchronize. With subsurfaces, Wayland's synchronized subsurface commits do
the same thing.

### The control socket and CLI

`control.rs` is a Unix socket at `<state folder>/herdr-frontend.sock` (`$XDG_STATE_HOME`, else
`~/.local/state`). Everything in it is portable:

- The path stays well under Linux's 108-byte `sun_path` (macOS's is 104).
- `$XDG_RUNTIME_DIR` is the usual Linux place for a socket. Keep the state folder anyway, so the
  window, the CLI and the tools agree on one rule on every OS (`docs/cli.md` "Transport").
- **`raise`.** A bare `herdr-frontend` brings the window forward with `handle.focus()`, which on
  Wayland only asks for attention. The CLI should send its own `XDG_ACTIVATION_TOKEN` (a launcher
  or terminal sets one) in the request, `{"raise": true, "token": "…"}`, and the window should call
  `handle.activate(token)`. With no token, it stays a request for attention.
- `lib.rs` `reveal` runs `open <dir>` for Finder. On Linux that's `xdg-open`, or Rune's
  `open_path`, which links already use.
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

`install.sh` skips Linux with exit 0 (#87). The update path is built for a bundle:

- `update::installed_app` looks for `herdr-frontend.app/Contents/MacOS/herdr-frontend`.
- `install.sh` uses `hdiutil`, `ditto`, `codesign`, `plutil` (to read the release JSON) and
  `shasum` (which Arch's coreutils lacks; `sha256sum` is there).
- `Release::dmg` names the asset.

**Counterpart:** a tarball install with the same shape as the bundle's:

- `herdr-frontend-<version>-linux-<arch>.tar.gz` holds one folder, `herdr-frontend/`:
  `bin/herdr-frontend`, `share/applications/dev.herdr.frontend.desktop`,
  `share/icons/hicolor/scalable/apps/dev.herdr.frontend.svg` and the license files.
- `install.sh` checks the SHA-256 with `sha256sum`, checks that `bin/herdr-frontend --version`
  is the release's, and swaps the folder in at `~/.local/share/herdr-frontend/` with the same
  two renames as the bundle (`HERDR_FRONTEND_APP_DIR` moves it). A running binary keeps its open
  file across the rename, as on macOS.
- It links `~/.local/bin/herdr-frontend`, links or copies the `.desktop` file and icon into
  `~/.local/share/applications` and `~/.local/share/icons/hicolor`, and runs
  `update-desktop-database` when it exists, so Omarchy's launcher lists the app.
- It reads `tag_name` with `sed`, as herdr-core's installer reads its manifest, since `jq`
  isn't guaranteed.
- It skips glibc-less (musl) systems in one line, as `code-review-tui`'s installer does.
- `stage` and `swap` work as on macOS, and `installed_app` becomes a per-OS seam: on Linux, the
  `herdr-frontend/` folder holding `bin/herdr-frontend`.
- There's no signature on Linux. The SHA-256 comes from the same GitHub release, which is the
  trust Eli's other Linux installs (`review`, `repos`) have. GitHub's artifact attestations could
  add provenance later, but checking them needs `gh`.

### Release artifacts

`release-artifacts.yml` has one `macos` job. Add a `linux` job, a matrix on `ubuntu-24.04`
(`x86_64`) and `ubuntu-24.04-arm` (`aarch64`). Both are free on a public repository
([GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)).
It would run `scripts/release-linux`, upload the tarball and its `.sha256`, and add a Linux line
to the notes' Install section. The build links glibc 2.39 (Ubuntu 24.04), which every current
Arch has.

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
| `repos` | `readHerdrFrontend` reads `${XDG_CONFIG_HOME:-~/.config}/herdr/frontend`. `Bun.which` finds the binary on `PATH`. A terminal is a Herdr-app terminal when `HC_TERMINAL_ID` is set and `<frontend> ls` lists it. | Unchanged. |
| `spawn-worker` | Reads the same file in bash, and runs `$frontend ls` and `do` plus `hc run`. | Unchanged. |
| `agent-status` | `herdr_frontend()` reads the same file. It runs `<frontend> ls` and `hc get`. | Unchanged. |
| Pi `auto-session-name.ts` | The same file and `ls` / `do tab.rename`. | Unchanged. |

What each Linux machine needs:

- `herdr-frontend` on `PATH`, which `install.sh` links into `~/.local/bin` and Eli's fish config
  already adds;
- `hc` on `PATH`;
- `~/.config/herdr/frontend` containing `herdr-frontend`. Eli's dotfiles keep
  `~/.config/herdr/config.toml` (the TUI's) and no `frontend` file, so it's set per machine, as on
  the Mac.

One interplay is specific to Omarchy: Eli runs the herdr TUI there, and its panes set
`HERDR_ENV=1`. `repos` resolves a terminal that `herdr-frontend ls` lists as `herdr-app` before
it looks at `HERDR_ENV` (`resolveWorkspaceManagerProvider`), so a terminal in herdr-frontend
picks the right manager even when herdr-core was started from inside a TUI pane.

## 4. The plan

Each step is one PR into `main`, sized as a ticket. macOS behavior doesn't change in any of them:
every split goes behind a function or module with a macOS and a Linux side, as `glyph::rasterize`
and `fonts::discover` are today.

### Phase 1: it runs on Omarchy

1. **Keys on Linux.** Done for Ctrl: off macOS, Ctrl reads as Ctrl in the keymap, the
   terminal and mouse reports (`chord::command`). Left for question 2: `cmd` comes from
   `m.logo`, with Linux tests for `cmd-d` (Super+D), and `no_animations`'s palette test on
   Linux with Super.
2. **The window on Linux.**
   - `rune::set_app_id("dev.herdr.frontend")`.
   - Skip `window.json`'s position and size on Wayland.
   - `reveal` through `xdg-open`.
   - `raise` forwards `XDG_ACTIVATION_TOKEN` and the window calls `activate(token)`.
   - `app.hide` does nothing on Linux.
   - README "With Hyprland", with the rules above.
3. **Font discovery with fontconfig.** A `discovery` module behind the same seam as CoreText's: a
   port of Ghostty's `Fontconfig.discover`, with `libfontconfig` opened at run time. Operator
   Mono is then found by style name, and the centered faces and the private family work
   unchanged. Tests run on CI with fonts Ubuntu ships (DejaVu Sans Mono by traits, a style name
   it lacks).
4. **A Wayland smoke test in CI.** It starts the real app on an isolated core under a headless
   compositor (`weston --backend=headless`, or `sway` with `WLR_BACKENDS=headless`, on lavapipe).
   It checks that a window maps with app id `dev.herdr.frontend`, answers `status` on its socket
   and draws its first frame, and stops everything. That's the first test that runs the window
   on Linux.

Then Eli runs it on Omarchy from a checkout ([Testing](#testing)).

### Phase 2: releases ship a Linux build

5. **`scripts/release-linux` and the `linux` release job.**
   - The tarball layout above, with a `.desktop` file and an SVG icon.
   - A `--version` check of the built binary.
   - `release-artifacts.yml`'s matrix on `ubuntu-24.04` and `ubuntu-24.04-arm`, the uploads, and
     the notes' Install line.
   - `just package` builds the tarball on Linux and the `.dmg` on macOS.
   - `docs/release.md` gains a Linux section.

### Phase 3: `install.sh` and `herdr-frontend update` on Linux

6. **`install.sh` on Linux.** OS and arch detection (skip musl, and anything but Linux and macOS
   on Apple silicon). `sha256sum`, a `sed` JSON read, the folder swap into
   `~/.local/share/herdr-frontend`, the `~/.local/bin` link, and the desktop entry and icon.
   `tests/install_script.rs` runs on Linux too, with a fake release served from disk, as it does
   on macOS.
7. **Updates on Linux.**
   - `update::installed_app` becomes a per-OS seam.
   - `Release` names the Linux asset for this arch.
   - `stage` and `swap` on Linux; the window's "Restart to update" and `herdr-frontend update`.
   - `tests/updates.rs` and `tests/update_race.rs` on Linux.
   - README and `docs/release.md`.

### Phase 4: parity

Each of these is its own ticket, and the order follows what Eli sees most:

8. **Ghostty diff on Linux.** `scripts/ghostty-diff`'s counterpart on Linux: Ghostty for Linux
   and our window side by side under Hyprland, captured with `grim` at each window's geometry
   from `hyprctl clients -j`. That's the measuring tool for the next two.
9. **The terminal text on Linux.** `FontSmoothing::Off` against `Hinted` (and FreeType itself, if
   neither matches), chosen by the diff against Ghostty on the same machine.
10. **The glyph atlas on Linux.** The FreeType port of `renderGlyph` with fontconfig fallback,
    emoji and the Nerd Font, behind `glyph::rasterize`. The diff checks Nerd Font icons and emoji.
11. **Spinners and the GPU at rest.** `just latency --idle` on Linux (DRM fdinfo GPU time for us
    and Hyprland). Then keep Rune's rings, or move them to subsurfaces if the numbers say so.
12. **Latency on Linux.** `just latency` with Rune's `wp_presentation` timestamps for
    presented-at times, and the same report.
13. **The end-to-end harness on Linux**, herdr-frontend's side only: Herdr app is a macOS app, so
    there is no second app to put beside it. `grim` screenshots replace `screencapture -l`.
14. **Omarchy keys.** The copy and paste chords Omarchy sends a terminal (`ctrl-shift-c`, and
    whatever Eli picks for `ctrl-shift-v`), and the Linux defaults for the Super chords Omarchy
    keeps, if Eli wants them elsewhere.

## Testing

CI runs `just test` on Linux and will run the Wayland smoke test (step 4). It can't show the
window on Hyprland, the IME, the clipboard with Omarchy's bindings, or the real GPU. For that,
Eli runs, on the Omarchy machine, from a checkout of the PR's branch:

```sh
# Once. Omarchy already has git, curl and fontconfig; these add the toolchain and the build's
# one linked library.
sudo pacman -S --needed rustup just clang libxkbcommon vulkan-icd-loader   # clang: just test's bindings check
curl -fsSL https://releases.herdr.dev/core/install.sh | sh     # if `hc --version` fails
mkdir -p ~/.local/share/fonts && cp OperatorMono-{Book,BookItalic,Bold,BoldItalic,Medium,MediumItalic}.otf ~/.local/share/fonts/
fc-cache -f && fc-list 'Operator Mono' style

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
  space in it with `~/.config/herdr/frontend` set to `herdr-frontend`.

This worker could also build and run the Linux side locally in a Linux VM on this Mac (`colima`
and `docker` are installed but not running), for headless runs closer to the machine than CI's.

## Questions for Eli

1. **The machine.** `uname -m` on Omarchy: `x86_64`, or `aarch64` (Omarchy runs on Asahi)? Its
   GPU (AMD, Intel or NVIDIA), and its monitor scale (`hyprctl monitors -j | jq '.[].scale'`)?
2. **Keys.** On Linux, should `cmd` in `keys.json` mean Super, so one file works on both
   machines? Omarchy takes 38 of the default's 51 `cmd` chords before the app sees them
   ([Keys](#keys)). The `ctrl-g` sequences reach most actions. The picker, palette, help, zoom,
   search, pane zoom and pane swap would need Linux keys (Ghostty's Linux defaults use
   `ctrl-shift-*`), or Eli frees the Super chords he wants in `~/.config/hypr/bindings.lua`.
   And for Omarchy's `Super+V` (which sends `Ctrl+Shift+V` to a terminal), should
   `ctrl-shift-v` paste text on Linux, or stay `terminal.paste_image`?
3. **Text size.** On Linux, Ghostty sizes text at 96 DPI, so the same point size is 4/3 as large
   as on macOS. What `font-size` does Eli's Ghostty use on Omarchy (`ghostty-local.conf`)? Should
   herdr-frontend take a per-machine size, or does one `settings.json` hold for both?
4. **Operator Mono** isn't on the Omarchy machine unless Eli copied it. Is it there, and is
   copying the `.otf` files into `~/.local/share/fonts` fine?
5. **The download**: a tarball for `x86_64` and `aarch64` (recommended), not an AppImage or an
   Arch package?
6. **The look on Linux**: should the terminal text match Ghostty on Linux (FreeType's light
   hinting), which is the stated rule, or the Mac app's look?
7. **Compositor animations**: Hyprland animates windows opening and moving. Should the Hyprland
   rules turn that off for herdr-frontend's window (`no_anim`)?

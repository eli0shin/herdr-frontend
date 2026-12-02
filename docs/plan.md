# Horde: architecture and build plan

This is the plan the implementation tickets come from. The research it rests on:

- `docs/research/herdr-core-protocol.md`: the client protocol and the rules for sharing a core with Herdr app.
- `docs/research/terminal-rendering.md`: libghostty-vt and our own renderer.
- `docs/research/rune.md`: building the app on Rune.
- `docs/research/feature-inventory.md`: Eli's parity checklist (the spec).
- `docs/research/linux.md`: running on Linux, Omarchy first, and its phased plan.
- `docs/research/ios.md`: an iPhone and iPad mini app: reaching the core, stack reuse, touch input, the
  feature matrix and the layout prototype (`prototypes/ios/`).

Scope rules are in `AGENTS.md`.

## Decisions

- **Client of herdr-core, side by side with Herdr app.** It uses the same core, machines,
  terminals and labels, and the same per-machine `herdr-app` layout document under herdr-app's
  exact schema. Writes go through CAS, with the edit replayed on conflict. Per-screen view state
  (focus, zoom, active tab, recents, seen) stays in Horde's own home, never in shared
  state. Protocol rules 1-10 (`herdr-core-protocol.md` "The rules in one place") are binding.
- **Terminals:** libghostty-vt 1.0.2, from the pinned and checksummed xcframework (macOS slice,
  no Zig; CI's Linux runner builds the release's source with the pinned Zig), behind our own
  `ghostty-vt-sys`. Each terminal runs on its own worker thread and
  hands out one snapshot per frame. We draw it ourselves, first on `rune::grid`. Cell metrics
  are Ghostty's, computed in whole device pixels. Ligatures are off.
- **The terminal is Ghostty with Herdr around it.** Its font is an installed family found the way
  Ghostty finds `font-family`, each style its own face (`docs/settings.md` "Fonts"). Eli's is
  Operator Mono's Book and Bold, as installed, at 18.7 pt (17 × zoom 1.1). Herdr app's prepared
  "Operator Mono Book Herdr" files are its own workaround and aren't used.
- **UI:** Rune, pinned to one `dev` rev, with its `[patch.crates-io]` block, its toolchain, and
  rune-kit for shell pieces. There is one keymap and prefix-mode machine. Effects run outside
  handlers, and there is no I/O on the UI thread.
- **Features are Rust**, configured by files in Horde's config folder: `keys.json`
  (`docs/keys.md`), `settings`, and the theme. The app never writes them; what it writes is state,
  in its own state folder (`docs/settings.md` "Config and state"). Eli's Herdr mods are specs, not code to port. There is no mod
  runtime.
- **A herdr-core client, not a Herdr app integration.** Only herdr-core state is shared. Nothing
  reads, writes, imports or syncs Herdr app's files; app preferences live in Horde's home.
- **No OS notifications and no sounds.** Attention shows up in-app only.
- **No collapsible sidebar sections.** Eli collapses them by accident; sub-agent folding stays.
- **Window like Eli's Ghostty** (`window-decoration = false`): borderless, square corners, no
  frame, no traffic lights, no title bar. Unlike Ghostty's, it has no shadow: WindowServer
  renders a shadow again for every frame the window presents, and with the working spinners
  turning that kept the GPU 45% busy instead of 10% (ticket 062, `latency.md` "At rest"). Without the
  shadow there is no rim either: WindowServer draws a 1 pt light line just inside a window with a
  shadow, which showed between SketchyBar and the tab strip (ticket 063,
  [before and after](images/window-top-edge.png)). AeroSpace floats a borderless window (it has no
  full-screen button) unless it knows the app by ID (Ghostty, kitty, Alacritty, …), so Eli's
  `aerospace.toml` tiles `com.eli0shin.horde` with an `on-window-detected` rule (README "With
  AeroSpace"); a titled window with a hidden title bar would tile unasked but has rounded
  corners and a frame, and Eli chose the borderless one.
  The tiler owns the frame: the window saves its place only on close and quit, never reopens
  zoomed or full screen, and a double click on its drag rows does nothing.
- **The CLI surface Eli's tools drive** (`herdr-app ls | do | status` from repos, spawn-worker,
  agent-status, Pi and dot): Horde serves a compatible `ls | do | status` through its
  own binary. After parity, each tool reads one frontend setting and calls
  Horde, herdr-app or `hc` directly, with no shim; switching back is one edit (ticket 035).
  The setting is `${XDG_CONFIG_HOME:-$HOME/.config}/horde/frontend`, in
  Horde's own config folder (`docs/cli.md` "Frontend selection").

## Workspace layout

```text
crates/
  ghostty-vt-sys/   libghostty-vt bindings + link of the pinned release (xcframework; Linux: Zig build)
  herdr-proto/      pure: frame codec, JSON-RPC types, Event, TerminalSet::apply
  herdr-client/     I/O: Connection (hc connect / socket), threads, calls, attach, subscribe, Supervisor
  herdr-shared/     pure: lossless herdr-app Document, Mirror with CAS replay, labels, seen, attention, adoption
  copy-mode/        pure: copy mode's Vim grammar, motions and text objects over a Buffer of rows
  terminal/         libghostty-vt wrapper, per-terminal worker, snapshots, input encoders, metrics
  model/            pure app state: spaces/tabs/pane trees from the mirror, focus, view state, Intents
  app/              Rune binary: views, keymap, scenes, headless tests, control CLI
```

## Tickets and order

The tracker holds the dependency graph. These are the stages:

1. **Foundation:** the workspace skeleton (Rune pin, toolchain, CI, a hello window with a
   headless test).
2. **In parallel:**
   - the protocol crate, then the client and the shared-state crates;
   - the vt bindings, then the terminal core;
   - cell metrics.
3. **Renderer MVP** on `rune::grid`, plus the app state model.
4. **App shell with live terminals.** The first build Eli can run against his real core,
   read-mostly.
5. **Input and keymap, then features in parallel:**
   - fidelity, scrollback and search, links, copy mode;
   - tabs, panes, the agents sidebar, agent navigation, toasts, pickers and palette;
   - the new-space flow, the PR finder, machines, review and peek;
   - theme and settings, the control CLI, multi-viewer sizing, packaging.
6. **End-to-end harness** (ticket 034): the full app running for real against an isolated core,
   driven by scripts, with full-window screenshots, and the same scenarios run in Herdr app.
7. **Parity audit** (ticket 033) against `feature-inventory.md`, item by item, with side-by-side
   full-app screenshots of both apps. Gaps are fixed. Only then is it "ready for Eli to test".
8. **Tool routing** (ticket 035): one frontend setting, read by each of Eli's tools directly (no shim).

## Testing rules for every ticket

- Never touch Eli's live core except for read-only calls. Integration tests start an isolated
  core (`HC_SESSION=test-*` with scratch XDG dirs, as `herdr-core-protocol.md` "Probe" does) and
  an isolated Horde home.
- UI is checked headlessly: Rune scenes, `--snap`, `--tree`, `--script`, and
  `App::headless_runtime` tests. Never drive input on Eli's real display.
- A test where other threads spawn long-lived children (a window's or a core connection's
  `hc connect`, in this test or one running beside it) never waits for a child's output pipe to
  close. On macOS a pipe is made close-on-exec only after it is made, so a child that another
  thread spawns in between inherits its write end, and the pipe closes only when that child
  exits too. Those test children write to files instead
  (`crates/herdr-client/tests/support/child.rs`), and are killed when the test lets go of them.
- Every child a test starts goes through `herdr_client::process::spawn` (or `output`, or
  `child.rs`, which use it). A test binds a listener in `herdr_client::process::without_children`
  (and accepts with `process::accept`): a child that starts meanwhile would keep it open after
  it's dropped. A test that needs a dropped listener gone waits for `process::unanswered`: a child
  that is starting, or failed to start, holds a copy for a moment either way.
- The window tests (`crates/app/tests/window/`) watch every step that can block: opening and
  closing the window, frame loops, CLI calls, core calls. A step that times out fails with what
  it waited on: the command, the socket, the window's state and the child processes still alive.
  A step stuck in a call that never returns trips the watchdog, which prints the same report,
  stops that test's isolated cores and kills the child processes that test started; the test
  fails with the report when the call returns. Other tests' cores and processes are left alone,
  and the test binary runs on.
- Two harnesses are the exceptions that open windows on his display, each app on an isolated
  core and home, with keys sent to Horde through its control socket, never OS-level
  input. The end-to-end harness (`just e2e`, `docs/e2e.md`) runs the full app and Herdr app;
  feature tickets add their steps to `crates/app/tests/e2e/scenarios/`. The latency harness
  (`just latency`, `docs/latency.md`) runs the release app and times its keys to the screen.
- PR CI is the check before a merge (Eli, 2026-11-30): GitHub Actions runs the full test suite
  and the e2e scenarios on macOS and Linux runners, and every job must be green. Nobody runs
  `just ci` locally as a merge gate.

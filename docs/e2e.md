# The end-to-end harness

Component snapshots (`--snap`, `--tree`, headless tests) check pieces. Before Eli gets a build, the
harness runs the **whole app**: Horde in a real window, on a real herdr-core, driven
through scenarios that cover every area of `docs/research/feature-inventory.md`. Every step must
work in Horde, and a step can say what its window then shows (`expect`). PR CI runs it
this way, Horde alone, on macOS and Linux ([On CI](#on-ci)). Locally, where Herdr app is
installed, it also runs Herdr app through the same scenarios and puts the two apps' screenshots
side by side: the comparison is local only.

## Run it

```sh
just e2e                                  # every scenario, both apps (Horde only without Herdr app)
just e2e --only 03 --only peek            # scenarios whose file name contains 03 or peek
just e2e --app frontend                   # Horde only, as CI runs it (or --app herdr-app)
just e2e --settle 2.5                     # give Herdr app 2.5 s per step (default 1.5)
just e2e --list                           # list the scenarios
```

`just e2e` is `HERDR_E2E=1 cargo test --workspace --test e2e -- <args>`: the workspace's tests,
as `just test` builds them, so it runs on that build instead of compiling again
([`ci.md`](ci.md)). Without
`HERDR_E2E`, `cargo test` only builds the harness and prints that it skipped, so CI and plain
`cargo test` never open windows.

It needs:

- `hc` (herdr-core), found as the tests find it: `HERDR_TEST_HC`, else on the usual paths.
- For the Herdr app side, `herdr-app` (`HERDR_E2E_HERDR_APP`, else on `PATH`, else
  `~/.local/bin/herdr-app`) and the config its home copies (`HERDR_E2E_APP_CONFIG`, else
  `~/.dotfiles/home/.config/herdr-app`). Without them it runs Horde alone and says so.
- On macOS, Screen Recording permission for the terminal you run it from: Horde's
  screenshots are `screencapture -l <window>`.
- On Linux, a Wayland session and `grim`: Horde's screenshots are `grim` of its window,
  placed by `swaymsg -t get_tree` under sway or `hyprctl clients -j` under Hyprland (elsewhere,
  the whole screen). The harness hands the app `WAYLAND_DISPLAY` as an absolute path, since the
  isolated core gives it a scratch `XDG_RUNTIME_DIR`.

A full run takes about ten minutes. Windows open and close on your display while it runs. Leave
them uncovered: macOS stops drawing a window that is hidden. Run it with the cores free, too: on
a machine saturated by a build or `just test`, a capture can take seconds and fail with "could
not create image from window" (`docs/ci.md` "After ticket 103"). A tiling window manager (AeroSpace)
may tile the Herdr app window, so its screenshots can be a different size from Horde's.

## On CI

`ci.yml` runs `just e2e --app frontend` on every PR that can affect the scenarios (`docs/ci.md` "Work avoidance"), on a macOS 27 runner (Apple silicon, the
`xcode-27` image, in the `macos` job, after its `just test` and `just ios-check`, alone; `docs/ci.md`) and on Linux (the
`e2e (linux)` job), with the pinned `hc` (`HERDR_TEST_HC`). Herdr app isn't on the runners, so CI never compares: it checks
that Horde opens on each seeded core, does every step, captures every step, and shows
what each `expect` asks for. Any of those failing fails the job.

- **macOS:** the runner's logged-in desktop; the window opens on its display.
- **Linux:** `scripts/headless-wayland just e2e --app frontend` starts sway with
  `WLR_BACKENDS=headless` (no screen, no input devices, software rendering) and one 1200×800
  output, and runs the harness in it. The app draws with Mesa's lavapipe. Before each scenario the
  harness waits for the window to map with app id `com.eli0shin.horde` (`swaymsg -t get_tree`).
  The same script runs it locally on a Linux machine without opening a window on its screen.

Each run uploads its `target/e2e/<run>/` (report, screenshots, trees, the app's logs) as the
`e2e-macos` or `e2e-linux` artifact, whether it passed or not.

## What it touches, and what it never does

- **Its own cores only.** Each app run of each scenario gets a fresh herdr-core: `HC_SESSION=test-hfe<pid>-<n>`
  with scratch XDG directories under `/tmp/hfe-<pid>-<n>/`, every inherited `HC_*` variable
  removed, and the harness's `hc` first on `PATH`, so the apps run the same herdr-core. Both apps
  start with that environment. When the run ends, the harness stops that core with
  `hc server stop` and removes the scratch folder.
- **Its own homes only.** Horde gets `HORDE_HOME=<scratch>/frontend`, one
  folder for its config and state. Herdr app
  gets `HERDR_APP_HOME=<scratch>/herdr-app`, a copy of Eli's config without his running
  window's socket, `view.json`, `window.json` and `seen.json`, and without what his use left
  behind: the mods' stores (`data/`) and `shared.json`, which starts as his tracked
  `shared.defaults.json`. So neither app starts with his hidden machines, his agents' times or
  his recent commands. The source config is only read.
- **Not Eli's core.** Once an app opens, the harness waits until it lists exactly the seeded spaces. An app that lists any
  other space is not on the isolated core: the harness kills it at once and fails the scenario.
- **Not Eli's Herdr app.** The harness talks only to its own copy, through `herdr-app ls | do | status | shot` with
  `HERDR_APP_HOME` set to the copy's home. It quits that copy with `app.quit` and kills only the
  processes it started. The copy's update checks and telemetry go to a closed local port
  (`HERDR_RELEASES_URL`, `HERDR_TELEMETRY_URL`), so it never downloads an update next to Eli's install.
- **No OS-level input.** Keys reach Horde through its control socket and Rune's
  `Tx::send_key`, which delivers them as typed keys. Herdr app has no way to take keys from a script. Steps
  drive it through `herdr-app do`, the equivalent command for each key.

## How a run goes

For each scenario, and for each app in turn:

1. Start an isolated core and seed it (below).
2. Open the app's window on that core with an isolated home, and wait for it to list the seeded
   spaces.
3. Capture the start, then run each step and capture after it.
4. Quit the app and stop the core.

Then write the report.

A capture first waits for the window to come to rest and to show what the step's `expect` asks for.
Horde is at rest once the element tree of its drawn frames has stayed the same for 200 ms, looked
at every 50 ms from the moment the step is done. While the tree doesn't yet meet the step's
`expect`, the harness keeps waiting, up to 6 s, so a step whose effect lands late (output from the
core, a redraw) is captured once it has; one that never does fails after the 6 s. The tree leaves
out the working spinners' frames, which move as long as an agent works: elements whose last path
part is `arc-<n>` (the arcs of a ring Rune draws: the picker's, under Wayland while a list scrolls,
and always where the rings have no layers of their own) or `frame-<n>` (the peek bar's braille
glyph). Herdr app gets a fixed `--settle`.
Then the harness saves:

- the whole window as a PNG: `screencapture -x -o -l <window id>` (macOS) or `grim` (Linux) for
  Horde, and Herdr app's own `herdr-app shot`;
- `status` and `ls` from the app's CLI (`*.state.json`);
- Horde's element tree (`*.tree.json`), from the frame it last drew.

## Output

```text
target/e2e/<YYYYMMDD-HHMMSS>/
  index.html                 every scenario, each step's two screenshots side by side
  run.json                   the same as data: what each step did, how each app answered
  logs/<scenario>.<app>.log  the apps' stdout and stderr
  <scenario>/NN-<step>.frontend.png   .frontend.state.json   .frontend.tree.json
  <scenario>/NN-<step>.herdr-app.png  .herdr-app.state.json
```

The harness rewrites the report after each scenario, so a run stopped halfway still has one. A
red action in the report means the app refused the step (a command it doesn't serve). The harness
exits 1 when:

- either app's run failed: it didn't start, didn't show the seed, wasn't on the isolated core,
  exited during the scenario, or didn't open again after a `restart`. The scenario stops there for
  that app, and the report keeps the steps captured before it;
- Horde refused a step (a `do` that exited non-zero, keys or text its socket refused);
- a capture of Horde failed: no screenshot, no tree;
- a step's `expect` isn't met.

Each is listed in red at the top of its scenario and printed as the run goes. A step Herdr app
refuses is only reported: that's part of the comparison, so it fails nothing.

## The seed

Every scenario starts from the same world (`crates/app/tests/e2e/seed.rs`). Another client
writes it to the core before either app opens:

| Space | Tab | Panes |
| --- | --- | --- |
| `work` (named) | `work-1` | shells `w1` \| (`w2` / `w3`) |
| | `work-2` | agent `pi`: working, `app=pi`, title `π - fix-login - work` |
| | `work-3` | agent `done`: working, then done, `app=claude` |
| `api` (unnamed, after its folder) | `api-1`, named `server` | shell `a1` |
| | `api-2` | agent `blocked`: blocked (permission), `app=claude` |
| `notes` (named) | `notes-1` | shell `n1` |
| | `notes-2` | agent `idle`: idle, `app=pi` |

The `explore` sub-agent (`parent` = `pi`, working, `app=claude`) has no pane. Folders are
`<scratch>/code/<space>`.

Fake agents are `sh` scripts that report OSC 7501 status the way Pi and Claude do. Each reads
its status from a control file every 200 ms and reports it when it changes, so a step can move
an agent to a new status without typing into it.

Ids come from names and are the same on every core. Scenarios write `{{sp:work}}`,
`{{tb:work-2}}`, `{{p:w2}}`, `{{s:work-1}}` (a split), `{{t:pi}}` (a terminal's address, which
differs per core) and `{{folder:notes}}`. An id for something a step makes later
(`{{sp:worker-space}}`) resolves the same way.

## Scenarios

`crates/app/tests/e2e/scenarios/NN-<area>.json`, one per area of the feature inventory (§0–§19).
When a feature ticket adds behavior, it adds steps to its area's file, or a new file:

```json
{
  "title": "Spaces",
  "inventory": "§3",
  "notes": "Shown above the steps in the report.",
  "steps": [
    {"name": "select space 2", "do": "space.select", "args": {"index": 2}},
    {"name": "space picker", "keys": "ctrl-g s",
     "herdr-app": {"do": "mod.open", "args": {"name": "space-picker"}},
     "expect": {"shows": ["Go to space…"]}},
    {"name": "type in it", "type": "api", "herdr-app": {"skip": "typing goes to Horde only"}},
    {"name": "pi finishes", "status": {"agent": "pi", "to": "state=done:app=pi"}, "wait": 0.8}
  ]
}
```

A step does these in order, then waits `wait` more seconds (Herdr app waits the `herdr-app`
part's `wait` when it gives one), captures, and checks `expect`:

1. Changes the core both apps see:
   - `status {agent, to}` moves a fake agent to another OSC 7501 status;
   - `adopt {name, space, tab, status}` starts an agent labeled `herdr.space`/`herdr.tab`, as
     `spawn-worker` does;
   - `send {terminal, text}` runs `hc send`.
2. `restart: true` quits the app and opens it again on the same home and core.
   `launch_from_exec: true` quits Horde and opens it again as `open Horde.app` does from inside an
   `hc exec` or a pane: a process outside the exec's process tree, with the exec's `HC_*`
   variables (LaunchServices hands the caller's environment to the app). Once the window is
   ready the exec ends, and herdr-core ends every process that still carries the exec's
   `HC_SCOPE`. Horde must still run 5 s later (`crates/app/src/detach.rs`). Herdr app opens again directly.
3. Drives the app:
   - `do` with `args` runs through each app's CLI (`horde do` / `herdr-app do`);
   - `keys` (`keys.json` syntax, `ctrl-g s`) and `type` (text, `\n` is Return) go to
     Horde;
   - `herdr-app` replaces what Herdr app does: `{"do", "args"}` with the command its key runs in
     Eli's `keys.json`, or `{"skip": "why"}`. Its `wait` (alone, or beside `do`) is how long
     Herdr app waits instead of the step's: Horde's harness window runs its dead-space sweep every
     2 s (`HORDE_E2E_SWEEP_EVERY`), Herdr app every 30 s.
4. Checks Horde's window: `expect {shows, hides}` lists texts that must, or must not,
   be in the text or label of an element of the frame it drew (`*.tree.json`). The match is a
   substring, so pick text only that state shows (a toast, a space's name), not what other
   elements carry too. Herdr app isn't checked.

## Horde's harness requests

A Horde window started with `HORDE_E2E=1` answers four more requests on its
control socket (`docs/cli.md` "Transport"), one JSON line each way (`crates/app/src/e2e.rs`). A
window started without it refuses them like any unknown request, so Eli's own window takes no
keys from scripts.

| Request | Answer |
| --- | --- |
| `{"keys": "ctrl-g s"}` | `{"ok": true}`. The chords, in order, as typed keys (Cmd chords as macOS sends them) |
| `{"type": "echo hi\n"}` | `{"ok": true}`. The text, one key per character |
| `{"tree": true}` | The element tree of the last frame the window drew: `{frame, viewport, scale, focused, elements}`, each element as `--tree` writes it (`path`, `key`, `role`, `label`, `text`, `rect`, colors, `focused`) |
| `{"window": true}` | `{"window": <CGWindowID or null>, "pid": <pid>}` |

The tree comes from `App::on_frame_drawn`, so a headless run (no drawn frames) answers
`{"error": "the window has drawn no frame yet"}`.

Tests: `crates/app/tests/suite/harness_probes.rs` runs the app headless on an isolated core and drives
these requests, and `crates/app/src/e2e.rs` tests the key parsing.

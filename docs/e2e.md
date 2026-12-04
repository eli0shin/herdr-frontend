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

Plain `cargo test` only builds the harness and skips it, so it never opens windows.

It needs:

- `hc` (herdr-core), found as the tests find it: `HERDR_TEST_HC`, else on the usual paths.
- For the Herdr app side, `herdr-app` (`HERDR_E2E_HERDR_APP`, else on `PATH`, else
  `~/.local/bin/herdr-app`) and the config its home copies (`HERDR_E2E_APP_CONFIG`, else
  `~/.dotfiles/home/.config/herdr-app`). Without them it runs Horde alone and says so.
- On macOS, Screen Recording permission for the terminal you run it from: Horde's
  screenshots are `screencapture -l <window>`.
- On Linux, a Wayland session and `grim`: Horde's screenshots are `grim` of its window,
  placed by `swaymsg -t get_tree` under sway or `hyprctl clients -j` under Hyprland (elsewhere,
  the whole screen).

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
- **Linux:** a headless sway (no screen, no input devices, software rendering through Mesa's
  lavapipe) with one 1200×800 output. `scripts/headless-wayland just e2e --app frontend` runs it
  the same way on a Linux machine without opening a window on its screen.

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
- **No OS-level input.** Keys reach Horde through its control socket, as typed keys. Herdr app has no way to take keys from a script. Steps
  drive it through `herdr-app do`, the equivalent command for each key.

## How a run goes

For each scenario, and for each app in turn, the harness starts an isolated core and seeds it
with the same spaces, tabs, shells and fake agents, opens the app on it with an isolated home,
waits for it to list the seeded spaces, then captures the start and every step. A capture waits
for Horde's window to come to rest and to show what the step expects, up to 6 s; Herdr app gets a
fixed `--settle`. Each capture saves the whole window as a PNG, `status` and `ls` from the app's
CLI, and Horde's element tree.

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

## Scenarios

One per area of the feature inventory (§0–§19). When a feature ticket adds behavior, it adds steps
to its area's scenario, or a new one. A step can change the core both apps see (an agent's
status, a labeled worker, text sent to a terminal), restart the app, drive it (a `do` command,
keys, typed text, with the command Herdr app takes instead), and say what Horde's window must or
must not show. Horde's harness window sweeps dead spaces every 2 s, Herdr app every 30 s.

## Horde's harness requests

A Horde window started with `HORDE_E2E=1` answers four more requests on its
control socket (`docs/cli.md` "Transport"), one JSON line each way. A window started without it refuses them like any unknown request, so Eli's own window takes no
keys from scripts.

| Request | Answer |
| --- | --- |
| `{"keys": "ctrl-g s"}` | `{"ok": true}`. The chords, in order, as typed keys (Cmd chords as macOS sends them) |
| `{"type": "echo hi\n"}` | `{"ok": true}`. The text, one key per character |
| `{"tree": true}` | The element tree of the last frame the window drew: `{frame, viewport, scale, focused, elements}`, each element as `--tree` writes it (`path`, `key`, `role`, `label`, `text`, `rect`, colors, `focused`) |
| `{"window": true}` | `{"window": <CGWindowID or null>, "pid": <pid>}` |

A headless run, which draws no frames, answers `tree` with
`{"error": "the window has drawn no frame yet"}`.

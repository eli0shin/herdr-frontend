# CI

`.github/workflows/ci.yml` runs on every PR and on every push to `main`. Every job must pass on a
PR; nothing is run locally as a gate (AGENTS.md). The version PR is the exception: it runs none of
these jobs, only `version check` ([The version PR](#the-version-pr)). This page covers how the jobs are laid out, what they cache, what each option measured
on GitHub's runners, and the timings before and after ticket 083.

## Jobs

| Job | Runner | Runs | Cargo cache |
| --- | --- | --- | --- |
| `check` | `ubuntu-latest` | `just test`: pins, fmt, clippy, the tests, the bindings check | `linux`, saved |
| `e2e (linux)` | `ubuntu-latest` | `just e2e --app frontend` on a headless sway (`docs/e2e.md`) | `linux`, restored only |
| `tagged-build` | `ubuntu-latest` | `just tagged-build`: libghostty-vt's Zig build at a release tag | `tagged-build` |
| `macos` | `xcode-27` | `just test`, then `just ios-check`: clippy for an iPhone and the simulator, the simulator bundle | `macos-ios`, saved |
| `e2e (macos)` | `xcode-27` | `just e2e --app frontend` in the runner's desktop | `macos-ios`, restored only |
| `changeset` | `ubuntu-latest` | `changeset status` (`changeset-check.yml`) | none |
| `versions agree` | `ubuntu-latest` | `scripts/sync-version --check` (`version-check.yml`), on the version PR only | none |

Two macOS jobs per run, not one per check. GitHub allows 5 concurrent macOS jobs per account on the
Free, Pro and Team plans ([Actions limits](https://docs.github.com/en/actions/reference/limits)), and the
`macos-26` runners once kept failing to pick jobs up at all (PR #125), which is why the macOS checks
had become a single job. The two split the work evenly (ticket 088): `macos` runs the tests and
then the iOS checks, and `e2e (macos)` builds what the scenarios need from the `macos-ios` cache
(30–45 s warm) and runs them while the tests do. Before, `macos` ran the tests and then the
scenarios on the same build, 10.5 to 11.5 minutes, while the `ios` job finished in under 3 and left
its runner idle.

## The version PR

The "chore: version packages" PR (`docs/release.md` "The flow") changes no code: it bumps the
version in `package.json`, `Cargo.toml` and `Cargo.lock`, writes `CHANGELOG.md` and deletes the
changesets. Its only check is `versions agree`, which `version.yml` starts on
`changeset-release/main` with a dispatch of `version-check.yml` each time it updates the branch:
`scripts/sync-version --check`, that the three files carry one version. The release builds and
notarizes the macOS app on the tag, and builds the Linux tarball there too.

Before ticket 089, `version.yml` dispatched all of `ci.yml` there, so every merge to `main` started
four macOS jobs: `main`'s `macos` and `e2e (macos)`, and the same two on the version branch. With
GitHub's 5 macOS jobs at a time per account, open PRs then waited for a runner, and some of
`main`'s macOS jobs were cancelled, never picked up ("not acquired by Runner", the runs for #168
and #169). Now a merge starts two.

The version PR's `pull_request` runs (`ci`, `changeset check`, `package linux`) wait for an approval,
since `GITHUB_TOKEN` opened the PR. Each of their jobs skips on `changeset-release/main`, so
approving one by mistake still builds nothing.

## Why the macOS job compiled three times

Its three steps each paid for a full compile (25+ minutes on PR #159's run 46794052567):

- **`just e2e` selected one package.** It ran `cargo test -p herdr-frontend --test e2e`. Cargo
  unifies features across the packages it builds, and `crates/ios` turns on herdr-client's `ssh`
  feature, which adds tokio's `rt-multi-thread` and more. Without the iOS crate in the build, tokio
  had other features, so tokio, rune, wgpu and the crates built on them built again with their own
  hashes: 48 crates, 4 m 22 s cold. `just e2e` now runs `cargo test --workspace --test e2e`,
  the same feature set as `just test`'s `cargo test`, and builds nothing after it (1.5 s).
- **`just ios-check` builds for other targets.** `aarch64-apple-ios` and `aarch64-apple-ios-sim`
  share nothing with the macOS build, so this can't be avoided, only moved: it became the `ios`
  job, beside `macos` instead of after it, and later (ticket 088) went back into `macos`, with the
  scenarios moving out to `e2e (macos)`.
- **The cache restored nothing.** Three separate causes:
  - The repository's rename to `horde` changed the workspace path. A cache's version hashes its
    paths, so no cache saved under `herdr-frontend/herdr-frontend/target` could be restored again.
    Only a new save fixes that, which the first `main` run after this change makes.
  - rust-cache keys a cache on every installed rustc. The runner image ships its own `stable`, and
    each image update changed the key, so a PR on a newer image than main's last run found nothing
    (main's `check` cache was `…-17add8f6`, the PR's `…-2c31b657`). The setup action now uninstalls
    every toolchain except the one `rust-toolchain.toml` pins.
  - The repository held 10.7 GB of caches against GitHub's 10 GB per repository, so GitHub evicted
    the oldest ones. Every PR and the version branch saved its own copy of each job's cache
    (0.3 to 1.5 GB each), pushing out main's.

## Caches

- **Only `main` saves the Cargo caches.** A PR restores main's and saves nothing
  (`save-if: github.ref == 'refs/heads/main'` in `.github/actions/setup`), so PRs can't evict
  main's caches and the total stays around 3 GB: `macos-ios` 1.2 GB (the macOS build and both iOS
  targets'), `linux` 0.86 GB,
  `tagged-build` 0.34 GB, plus the libghostty-vt and apt caches. A PR that changes `Cargo.lock`
  restores main's cache by its prefix and builds only the dependencies that changed.
- **Jobs that build the same thing share one cache.** `check` and `e2e (linux)` both use `linux`,
  and `macos` and `e2e (macos)` both use `macos-ios`: `just e2e`'s build is a subset of
  `just test`'s, so only `check` and `macos` save them.
- **rust-cache caches dependencies, not the workspace's crates.** Checkout gives every file a new
  mtime, and Cargo rebuilds a path crate whose sources are newer than its build, so caching the
  workspace's own crates would restore nothing usable. rust-cache also sets `CARGO_INCREMENTAL=0`:
  with no incremental state carried between runs, there's nothing to reuse.
- **apt's downloads are cached** (`.github/actions/packages`), keyed on the runner image's version
  and the package list. One run's 21 MB took 5 minutes from a slow Ubuntu mirror; a cached run
  downloads only the packages whose version changed.

## Test binaries

Cargo makes every file in a crate's `tests/` a test binary of its own: it compiles each one apart,
links each against everything it uses (for the app, Rune and wgpu too), and `cargo test` runs the
binaries one after another. `app`, `model` and `terminal` had 59 such files, so after the app
crate, most of a warm build's time went to compiling and linking them, and a slow file held up
every file after it.

- **One binary per crate.** Each of those crates has `tests/suite/main.rs`, with each test file a
  module of it in `tests/suite/`. A new test file goes there, with a `mod` line in `main.rs`, and
  its tests run in parallel with every other file's. Helpers shared by test files stay where they
  were (`tests/support/`, `tests/common/`, `tests/frames/`) and `main.rs` declares them once. Of the
  workspace's 79 test binaries, 33 are left.
- **A test that changes what the whole process shares keeps its own binary**, as a file in
  `tests/`. These are 12 of the app's: `update_race.rs` sets `PATH` and the release URL,
  `sidebar.rs` sets `HERDR_APP_HOME`, and the 10 that start isolated cores with a window, whose
  watchdog stops every core the process started (`stop_all`, `tests/window/watchdog.rs`). Run one
  file's tests with `cargo test -p <crate> --test suite <module>::`, or `--test <file>` for these.
- **No passes that test nothing.** No crate has a doc test, so each lib sets `doctest = false` and
  `cargo test` skips rustdoc. `horde` and `pixel-diff` have no unit tests, so they set `test =
  false`: `cargo test` still builds `horde` for the tests that run it, but skips a unit-test build
  of each, the size of the app.

## Options measured

Each was measured on GitHub's runners on a throwaway branch, by running CI there twice: once cold,
then again with the caches the first run saved, as a PR restores main's.

| Option | Result | Kept |
| --- | --- | --- |
| One feature set for `just test` and `just e2e` | macOS e2e build: 4 m 22 s → 1.5 s cold | yes |
| `ios` as its own job | 9 min out of the macOS job's critical path | until ticket 088 |
| Caches saved on `main` only, only the pinned rustc in the key | PRs restore main's cache instead of starting cold | yes |
| apt cache | "Need to get 0 B/21.3 MB": `packages` 10–15 s, and a slow mirror no longer costs minutes | yes |
| `[profile.test] debug = "line-tables-only"` | warm `cargo test` build: Linux 1 m 17 s → 44 s, macOS 1 m 44 s → 1 m 38 s | yes |
| cargo-nextest | test run: Linux 2 m 02 s → 1 m 28 s, macOS 2 m 19 s → 1 m 51 s | no |
| macOS e2e as a third macOS job | warm run 11 m 29 s → 7 m 29 s (run 46810305811) | no |
| `just ios-check` in `macos`, `just e2e` as `e2e (macos)` in place of `ios` (ticket 088) | warm run 10 m 35 s–11 m 31 s → 7 m 21 s (run 46828807286), still two macOS jobs | yes |
| `IPHONEOS_DEPLOYMENT_TARGET` for `just ios-check`'s clippy too | ring and russh stop rebuilding: `just ios-check` 1 m 25 s–1 m 49 s → 1 m 07 s | yes |
| A faster linker | Already in place: Rust 1.90+ links with rust-lld on x86_64 Linux, macOS uses Apple's ld | n/a |
| sccache (GHA backend) | Not adopted, reasoning below | no |
| e2e capture settle: 200 ms at rest, 50 ms polls, waiting on `expect` | e2e scenarios: macOS 5 m 09 s → 3 m 58 s, Linux 2 m 53 s → 1 m 44 s | yes |
| One integration-test binary per crate (`app`, `model`, `terminal`) | warm clippy + `cargo test` build + tests: macOS 4 m 14 s → 3 m 17 s, Linux 2 m 46 s → 2 m 23 s (run 46823869813) | yes |

- **Line tables only.** Dependencies already build without debug info (`[profile.dev.package."*"]`),
  so this changes only the workspace's crates, and a panic's backtrace still names its files and
  lines. Linux gains most: its binaries carry their debug info, which the linker writes into each
  of the 76 test binaries then. macOS leaves debug info in the object files (`split-debuginfo =
  "unpacked"`), so its links were already light. `cargo clippy` checks without codegen and isn't affected.
- **cargo-nextest** ran the same tests (1280 on Linux, 1268 on macOS) in their own processes, all
  binaries at once. The test run is CPU-bound on both runners (lavapipe drawing frames on Linux,
  4 cores; 3 cores on macOS), so it saved about 30 seconds a job. Not worth it: `just test` would
  need cargo-nextest installed on every machine and worktree, and the `e2e` and `latency`
  harnesses can't list tests, so they and the doctests would still need `cargo test`.
- **A third macOS job for the macOS e2e** (`e2e (macos)`, restoring the `macos` cache, saving
  none) builds what the scenarios need in 25 s warm and runs them in 6 minutes, beside `macos`
  (6 m 12 s) instead of after it: the run's slowest job became `e2e (macos)` at 7 m 29 s. It
  isn't done here because each run would ask for three macOS runners: the 5-job limit holds a
  second PR's jobs back, and the pickup failures that PR #125 fixed were worse with three.
- **The e2e capture's settle** was its largest cost: before each of the 138 captures the harness
  slept 250 ms, then wanted the window's tree unchanged for 500 ms, looking every 100 ms, which took
  758 ms a capture on Linux and 992 ms on macOS (105 s of Linux's 173 s, 137 s of macOS's 309 s;
  probe run 46819360007). The window was almost always at rest at the first look. It now wants
  200 ms unchanged, looking every 50 ms from the start, and keeps waiting (up to 6 s) while a
  step's `expect` isn't met yet, so a late effect is waited for rather than missed (`docs/e2e.md`).
  Probe run 46821454809: macOS 309 s → 238 s, Linux 173 s → 104 s and 98 s.
- **sccache** caches each compile by content, so unlike rust-cache it could skip the workspace's
  unchanged crates. But in a warm build every crate except the app's starts and finishes within
  the first few seconds, beside the app crate, and the time goes to the app crate and the test
  binaries, which link and aren't cacheable. Its cache would also come out of the same 10 GB.
- **One test binary per crate** was timed on one runner per OS, both trees back to back from
  main's caches, after a fresh checkout's mtimes. macOS: clippy 24.0 s → 14.5 s, the test build
  1 m 22 s → 54 s, the tests 2 m 29 s → 2 m 09 s. Linux: clippy 11.1 s → 8.6 s, the build 39 s →
  29 s, the tests 1 m 55 s → 1 m 46 s. The same 1281 tests ran on macOS and 1292 on Linux. A
  first try that put all 40 of the app's files in its suite failed 3 tests on both: a window
  test's watchdog stopped the cores of tests running beside it.

## Timings

Wall-clock time per job, from start to finish. A run takes as long as its slowest job.

| | Cold before | Cold after | Warm before | Warm after |
| --- | --- | --- | --- | --- |
| Run | 46794052567 (PR #159) | 46801757995 | 46759172207 (PR) | 46806683423 |
| `check` | 14 m 24 s | 13 m 27 s | 4 m 49 s | 3 m 48 s |
| `e2e (linux)` | 13 m 32 s | 11 m 42 s | 4 m 42 s | 4 m 49 s |
| `tagged-build` | 3 m 21 s | 4 m 08 s | 3 m 59 s | 4 m 54 s |
| `macos` | 33 m 23 s | 22 m 58 s | 14 m 12 s | 11 m 29 s |
| `ios` | (in `macos`) | 11 m 23 s | (in `macos`) | 2 m 01 s |
| **Run** | **33 m 23 s** | **22 m 58 s** | **14 m 12 s** | **11 m 29 s** |

- **Cold** means no Cargo cache restored: before, the rename had left every cache unreachable;
  after, a branch's first run. A cold run now happens only when the toolchain or the Rune pin
  changes everything, or a week without a `main` run expires the caches.
- **Warm** is a PR run that restored main's caches (before), and a second run on the probe branch
  that restored its first run's caches (after), with this change's final settings. "Cold after"
  ran without line tables.
- **macOS runners vary.** The same cold `cargo test` build took 6 m 02 s on one run and 8 m 48 s on
  another, so cold macOS times move by a few minutes from run to run.
- **What's left in the `macos` job** (warm): setup 45 s, clippy 30 s, the test build 1 m 40 s, the
  tests 2 m 20 s, the bindings check 10 s, then the e2e scenarios, 6 minutes of the 11.5. Of those
  6, `03-spaces` waited 75 seconds for the dead-space sweep (every 30 s, and a space must be
  found dead on two sweeps in a row). The harness window now sweeps every 2 s
  (`HORDE_E2E_SWEEP_EVERY`, `docs/dead-spaces.md`) and the step waits 15 s: `03-spaces` went from
  1 m 45 s to 52 s on macOS and from 1 m 34 s to 34 s on Linux (run 46813680178).

### After ticket 088

Warm runs, before on `main` (46821230625) and on PR #164 (46819441531), after on a probe branch's
second run, restoring the combined cache its first run saved (46828807286). The Linux jobs
didn't change.

| | Before (`main`) | Before (PR #164) | After |
| --- | --- | --- | --- |
| `macos` | 11 m 31 s: `just test` 5 m 17 s, `just e2e` 5 m 25 s | 10 m 35 s | 7 m 11 s: setup 51 s, `just test` 4 m 59 s, `just ios-check` 1 m 07 s |
| `ios` | 2 m 48 s: `just ios-check` 1 m 48 s | 2 m 32 s | (in `macos`) |
| `e2e (macos)` | (in `macos`) | (in `macos`) | 7 m 06 s: setup 59 s, `just e2e` 5 m 47 s |
| **Run** | **11 m 31 s** | **10 m 35 s** | **7 m 21 s** |

The "After" runs predate two changes measured above, the e2e capture's settle (#166) and one test
binary per crate (#167). With both, on `main`'s saved `macos-ios` cache, a PR's warm run
(46837170149, attempt 2):

| Job | Warm |
| --- | --- |
| `macos` | 5 m 59 s: setup 50 s, `just test` 3 m 38 s, `just ios-check` 1 m 17 s |
| `e2e (macos)` | 5 m 51 s: setup 1 m 05 s, `just e2e` 4 m 26 s |
| `check` | 3 m 01 s |
| `e2e (linux)` | 2 m 54 s |
| `tagged-build` | 4 m 55 s |
| **Slowest job** | **5 m 59 s** |

The two macOS jobs finish within ten seconds of each other. That run's `macos` job waited 5 m 03 s
for a runner, behind other runs' macOS jobs (GitHub's 5 at a time per account), so it took
11 m 05 s from start to finish: a merge then started `main`'s run and the version PR's at once,
four macOS jobs, and one more PR filled the fifth. The version PR no longer runs `ci.yml`
([The version PR](#the-version-pr)), so a merge starts two.

- **`just ios-check` rebuilt ring every time.** `scripts/bundle-ios` sets
  `IPHONEOS_DEPLOYMENT_TARGET`, which ring's build script watches, and the clippy steps didn't, so
  ring, russh and the crates on them rebuilt for the simulator's clippy and again for its bundle,
  on every run. The clippy steps now set the same value, read from the script
  (`scripts/bundle-ios deployment-target`), so the two can't drift.
- **A cold run is slower.** `macos` now builds both the macOS and the iOS targets: cold, it took
  26 m 48 s on `main` (46836974200) and 23 m 51 s on a PR (46837170149, attempt 1), where the
  slowest cold job was 23 to 25 minutes before (46814546599, 46814850054).
- **The combined cache has a new name, `macos-ios`.** rust-cache saves only after a restore that
  missed: under the old `macos` name, main's runs would have restored the macOS-only cache in full
  and never saved the iOS targets, so every run would have built them cold (`just ios-check`
  7 m 19 s and `macos` 12 m 02 s on the probe's first run, 46826693612, which restored main's
  `macos` cache). With the new name, this change's PR and the first `main` run after it start
  cold, once, and main saves the combined cache; the old `macos` and `ios` caches expire after 7
  days unused.

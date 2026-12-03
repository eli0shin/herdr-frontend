# CI

`.github/workflows/ci.yml` runs on every PR and on every push to `main`. Each of its jobs, and each
part of the `macos` job, runs only when the change can affect it ([Work avoidance](#work-avoidance)),
and every job that runs must pass on a PR; nothing is run locally as a gate (AGENTS.md). The version
PR is the exception: it runs none of these jobs, only `version check`
([The version PR](#the-version-pr)). This page covers how the jobs are laid out, which changes run
which of them, what they cache, what each option measured on GitHub's runners, and the timings
before and after ticket 083.

## Jobs

| Job | Runner | Runs | Cargo cache |
| --- | --- | --- | --- |
| `changes` | `ubuntu-latest` | `scripts/ci-affected github`: which of the jobs below this change can affect ([Work avoidance](#work-avoidance)) | none |
| `check` | `ubuntu-latest` | `just test`: pins, fmt, clippy, the tests, the bindings check | `linux`, saved |
| `e2e (linux)` | `ubuntu-latest` | `just e2e --app frontend` on a headless sway (`docs/e2e.md`) | `linux`, restored only |
| `tagged-build` | `ubuntu-latest` | `just tagged-build`: libghostty-vt's Zig build at a release tag | `tagged-build` |
| `macos` | `xcode-27` | `just test-build`, `just test`, `just ios-check` (clippy for an iPhone and the simulator, the simulator bundle), then `just e2e --app frontend` in the runner's desktop, alone | `macos-ios`, saved |
| `changeset` | `ubuntu-latest` | `changeset status` (`changeset-check.yml`) | none |
| `versions agree` | `ubuntu-latest` | `scripts/sync-version --check` (`version-check.yml`), on the version PR only | none |

One macOS job per run, never more. GitHub allows 5 concurrent macOS jobs per account on the
Free, Pro and Team plans ([Actions limits](https://docs.github.com/en/actions/reference/limits)), and
the `macos-26` runners once kept failing to pick jobs up at all (PR #125), which is why the macOS
checks became a single job. Tickets 083 and 088 split them across two runners again (`ios`, then
`e2e (macos)`), and the runs for #168 and #169 had macOS jobs cancelled, never picked up ("not
acquired by Runner"); ticket 090 put them back in one job. A release follows the same rule: its
.dmg and its TestFlight upload share one `macos` job in `release-artifacts.yml`, which ticket 102
made one job after the TestFlight job went unpicked twice (`docs/release.md` "One macOS runner").

That job runs its parts one after another: `just test-build` builds the tests, which builds what
`just e2e` runs too, then `just test`, `just ios-check`, and the scenarios last, with nothing
beside them. From ticket 090 to ticket 103 the scenarios ran in the background beside `just test`
and `just ios-check`, which saved about four minutes a run
([After ticket 090](#after-ticket-090)), but the 3 cores they shared were saturated, and the
window's capture took seconds and now and then failed
([After ticket 103](#after-ticket-103)). Each part fails its own step: `build`,
`macos (just test)`, `ios (just ios-check)`, `e2e (just e2e)`.

## Jobs GitHub never started

GitHub's arm64 macOS pool sometimes never hands a queued job a runner, and cancels it about 15
minutes later with the annotation "The job was not acquired by Runner of type hosted even after
multiple attempts" (ticket 102). It happened four times on 2026-12-02 and 03: `main`'s ci run
47135279164, PR #173's `macos`, and the release runs 46913106434 and 47129391986 (twice). Each was
re-run by hand, and each re-run got a runner.

`.github/workflows/rerun-unacquired.yml` re-runs them. It starts when a `ci` or `version` run
(the release, `docs/release.md`) finishes without passing, on PRs and `main` alike, and
`scripts/rerun-unacquired` decides:

- **Only a job that never started counts**: cancelled, with no runner, no steps, and that
  annotation. A job that ran and failed, or was cancelled for anything else (a newer push's
  concurrency, a person, a timeout), never starts a re-run, and the run stays as it is.
- **Re-run failed jobs**, as the button does, when every failed job is one that never started.
  When another job failed as well, only the jobs that never started are re-run (each with its
  dependents), so the real failure stays.
- **At most twice per run.** Attempts 1 and 2 may be re-run; attempt 3 is left failed.
- **Not over a newer run.** A `ci` re-run joins its concurrency group and would cancel a newer
  push's run, and the `version` job would version or tag from an older `main`, so neither is re-run
  once a newer run of its workflow has started on the branch. The release's own jobs
  (`artifacts / …`) build their tag, so they're re-run anyway.
- **It waits for its own attempt.** GitHub starts no workflow for something `GITHUB_TOKEN` did, so
  the attempt it starts may never start this workflow again. It waits for that attempt to finish
  (up to 130 minutes, looking every minute) and looks at it the same way, which is how a second
  re-run happens. Runs of it for the same run take turns, so if GitHub does start it for that
  attempt, that run finds the attempt already handled.
- **The job summary says what it did**: each job that never started, with its annotation, and what
  it re-ran, or why it re-ran nothing.

Its token has `actions: write` (reading and re-running the run), `checks: read` (a job's
annotations are its check run's) and `contents: read` (checking out the script). A `workflow_run`
workflow always runs from `main`, never from the run's commit or a PR, so a change to it takes
effect once merged, and it can't be tried on a PR. Its tests take its place:
`scripts/rerun_unacquired_test.py`, which `just test` runs, checks what it decides for the jobs and
annotations API's JSON in `scripts/fixtures/rerun-unacquired/` (real runs', and cases built from
them, each fixture saying which), and how it re-runs, waits and stops.

## Work avoidance

A change runs only the work it can affect: a docs change runs nothing, an iOS-only change no
scenarios, an app change no tagged build. Ticket 093 added it after PR #173, two shell scripts
nothing in CI runs, started every job, and its `macos` job waited for the one macOS runner the
release's TestFlight job held.

**The map** is `.github/ci-paths`, the one place that says which paths can affect which part. Each
line is a path pattern and its parts; the first pattern that matches a path decides it, and a path
that matches none runs every part, so a new file is tested everywhere until someone maps it. The
parts:

| Part | Where it runs |
| --- | --- |
| `linux` | the `check` job |
| `linux-e2e` | the `e2e (linux)` job |
| `macos` | the `macos` job's `just test`, after its `just test-build` |
| `macos-e2e` | the `macos` job's scenarios, after its `just test-build` |
| `ios` | the `macos` job's `just ios-check` |
| `tagged-build` | the `tagged-build` job |

It follows how the code is divided:

- **Everything CI reads runs everything**: `ci.yml`, `.github/actions/`, the map and
  `scripts/ci-affected`, the workspace `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, the
  `justfile` (every job parses it), each crate's `Cargo.toml` (Cargo unifies features across the
  workspace) and `build.rs`, and ghostty-vt-sys, which every build links.
- **The app and the crates under it** run everything but the tagged build, the iOS app included:
  `crates/ios` depends on the app crate. So do `assets/` (embedded and read by the tests) and
  `install.sh` (embedded in the app for the update).
- **Code only one platform compiles** runs that platform's parts: the `cfg(target_os = "linux")`
  modules (Wayland spinners, fontconfig, FreeType) the Linux ones, the macOS-only ones the macOS
  ones, CoreText and font discovery (`target_vendor = "apple"`) macOS's and iOS's, and the iOS
  host (`crates/ios/src/host/`, `app.rs`) `just ios-check` plus `check` for cargo fmt, which
  `just ios-check` doesn't run.
- **The iOS bundle's files** run `just ios-check`, which builds the simulator's bundle: the Icon
  Composer icon, `LICENSE` and `THIRD-PARTY-NOTICES.md`.
- **Tests, examples and `#[cfg(test)]` modules** run `just test` on both, not the scenarios or
  iOS: a crate's tests may read another crate's files, but all of them run in `just test`. The
  scenarios and their harness (`crates/app/tests/e2e/`) run both e2e parts and `just test`, whose
  clippy builds them.
- **Each script CI runs** runs the part that runs it (`scripts/headless-wayland` the Linux
  scenarios, `scripts/bundle-ios` iOS, `scripts/sync-version` and the pin check `just test`);
  every other script is run by hand or by a release, and runs nothing.
- **Nothing runs** for docs, changesets, the changelog, `licenses/`, prototypes, the other workflows,
  bun's lock, or the release-only assets (the macOS icon files and entitlements).

Run it on a change to see what it runs: `scripts/ci-affected diff origin/main`, or
`scripts/ci-affected files <path>...`. `scripts/ci-affected check`, which `changes` runs too,
fails when a pattern no longer matches any file, so a rename doesn't leave the map naming a path
that's gone.

**What's compared.** On a PR, the merge commit against the base it merged onto: the PR's own
change. On a push to `main`, each part against the commit of the last `main` run where that part
passed (its job, or for the `macos` job's parts its step, concluded `success`), read through the
Actions API. A run that was cancelled (a newer push cancels the one before), failed, or skipped the
part doesn't count, so the next run tests everything since the part last passed, and a skipped run
never leaves a change on `main` untested. A part with no pass among `main`'s last 50 finished runs,
or a commit that can't be read, runs.

**When it can't tell, it runs.** Every job's `if` runs its part when `changes` didn't finish
(`needs.changes.result != 'success'`), so a broken map or a failed checkout runs everything, and
`changes` fails where it's seen. The script sets every part on any error, and on an event other
than a PR or a push.

**Skipping a job or a step.** A job skipped by its `if` shows as skipped, which GitHub counts as
passed. The `macos` job stays one job ([Jobs](#jobs)): work avoidance skips its steps, and the job
when none of its three parts runs. `just test-build` runs for the tests or the scenarios, not for
`just ios-check` alone, which builds for other targets. `changes` runs first, on a Linux runner,
and the other jobs start when it's done.

The `changeset check` and the version PR's `version check` aren't in `ci.yml` and run as before.
`package linux` keeps its own `paths` filter.

### Measured

The 30 PRs merged before ticket 093, each its squash commit against its parent
(`scripts/ci-affected diff <commit>^ <commit>`). Before, every one ran every job.

| PR | Change | Would run | Why the tagged build runs |
| --- | --- | --- | --- |
| #173 | bootstrap scripts take only what they need | none | |
| #165 | version packages | all | `Cargo.toml`, `Cargo.lock` |
| #172 | shift and end on the iOS key bar | all | `Cargo.lock`, a crate's `Cargo.toml` |
| #171 | one macos job per run | all | `ci.yml`, `justfile` |
| #170 | the version PR runs only the version check | all | `ci.yml` |
| #169 | ios-check reads the deployment target from bundle-ios | all | `justfile` |
| #168 | split the macOS runners evenly | all | `ci.yml`, `justfile` |
| #167 | one integration test binary per crate | all | crates' `Cargo.toml` and `build.rs` |
| #166 | e2e captures settle in 200 ms | `linux`, `linux-e2e`, `macos`, `macos-e2e` | |
| #164 | the e2e window sweeps dead spaces every 2 s | all but `tagged-build` | |
| #163 | horde keeps running when its terminal ends | all but `tagged-build` | |
| #162 | run ios beside macos, keep caches main's | all | `ci.yml`, actions, `Cargo.toml`, `justfile` |
| #160 | measure the durable iOS connection | all but `tagged-build` | |
| #161 | version packages | all | `Cargo.toml`, `Cargo.lock` |
| #159 | rename the app to horde | all | `ci.yml`, crates' `Cargo.toml`, `justfile` |
| #157 | version packages | all | `Cargo.toml`, `Cargo.lock` |
| #158 | the terminal rounds to the nearest row | all but `tagged-build` | |
| #156 | iOS keeps its core through a quick app switch | all | `Cargo.lock`, a crate's `Cargo.toml` |
| #155 | research a durable transport | none | |
| #147 | version packages | all | `Cargo.toml`, `Cargo.lock` |
| #154 | the photos picker numbers photos as picked | `linux`, `ios` | |
| #153 | iOS share button sends photos or files | all | `Cargo.lock`, a crate's `Cargo.toml` |
| #151 | iOS pastes images and files | all | `Cargo.lock`, a crate's `Cargo.toml` |
| #150 | files sent show their progress | all but `tagged-build` | |
| #149 | TestFlight builds | all | `justfile` |
| #148 | research reaching remote localhost servers | none | |
| #146 | the tab strip scrolls sideways | all but `tagged-build` | |
| #145 | iOS key bar scrolls on iPhone | all but `tagged-build` | |
| #144 | resize redraw waits for the old grid | `linux`, `macos` | |
| #137 | version packages | all | `Cargo.toml`, `Cargo.lock` |

- Of the 30, 3 run nothing, so no macOS runner at all, and 10 more skip part of the work: the
  tagged build in all 10, the scenarios on both platforms in 2 (#154, #144), `just ios-check` in 2
  (#166, #144), and the macOS `just test` in 1 (#154, whose `macos` job runs only
  `just ios-check`).
- The other 17 run everything: 5 version PRs (`Cargo.toml` and `Cargo.lock` carry the version), 5
  that changed `ci.yml` or its actions, 4 that added a dependency (`Cargo.lock`), and 3 that changed a recipe or crate
  manifest (`justfile`, `Cargo.toml`). Each of those files is read by every job, so a finer map
  would need to know what changed inside it.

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
and #169). Now a merge starts one (ticket 090 also put `e2e (macos)` back in `macos`).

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
  scenarios moving out to `e2e (macos)`, until ticket 090 put every macOS check back in one job.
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
  and `macos` holds both macOS builds and the iOS targets' in `macos-ios`: `just e2e`'s build is a
  subset of `just test`'s, so only `check` and `macos` save them.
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
  were (`tests/support/`, `tests/common/`, `tests/frames/`, the app's `tests/window/`, and
  herdr-client's `tests/support/` for isolated cores) and `main.rs` declares them once. Run one
  file's tests with `cargo test -p <crate> --test suite <module>::`. Of the workspace's 79 test
  binaries, 21 are left; the app's integration tests are `suite` and the `e2e` and `latency`
  harnesses.
- **No test in a suite changes what the whole process shares.** None sets an environment
  variable or stops what another test started:
  - What a test needs goes into the code under test (its home, its core's transport) or into the
    child process it starts (`HORDE_HOME`, an isolated core's `HC_SESSION` and `PATH`).
  - The window tests' watchdog (`tests/window/watchdog.rs`) keeps each core and child process by
    the test that started it: a hung test has only its own stopped and killed, and fails, and the
    binary runs on.
  - Children start under herdr-client's spawn lock with their output in files
    (`support::child`), so no test's child holds another's pipes or sockets.
  - A check of the app's environment runs the real `horde` binary with the variable set on that
    child alone: `sidebar`'s check that `HERDR_APP_HOME` is never read or written, for one.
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
| `just ios-check` in `macos`, `just e2e` as `e2e (macos)` in place of `ios` (ticket 088) | warm run 10 m 35 s–11 m 31 s → 7 m 21 s (run 46828807286), still two macOS jobs | until ticket 090 |
| One macOS job, its parts one after another (ticket 090) | warm 11 m 19 s (run 46885774002) | no |
| One macOS job, `just e2e` beside `just test` once the tests are built (ticket 090) | warm 11 m 19 s → 6 m 57 s (run 46885774002), but the scenarios' captures fail now and then | until ticket 103 |
| One macOS job, `just e2e` started before the build, building its own part | warm 7 m 29 s (run 46885774002) | no |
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

### After ticket 090

Every macOS check back in one job, on one runner. Each variant ran as that one job on a probe
branch (run 46885774002), restoring `main`'s warm `macos-ios` cache, as a PR does.

| Variant | Warm | Steps |
| --- | --- | --- |
| One after another | 11 m 19 s | setup 1 m 05 s, `just test` 4 m 23 s, `just ios-check` 1 m 22 s, `just e2e` 4 m 08 s |
| `just e2e` beside `just test`, once built (kept until ticket 103) | 6 m 57 s | setup 44 s, `just test-build` 1 m 01 s, `just test` 3 m 39 s, `just ios-check` 1 m 16 s; `just e2e` took 3 m 54 s beside them |
| `just e2e` started at once, building its own part | 7 m 29 s | setup 48 s, `just test` 5 m 09 s, `just ios-check` 1 m 14 s |

- **Beside the tests, the scenarios take as long as alone**: 3 m 54 s, against 3 m 56 s in
  `main`'s own `e2e (macos)` job (46846246929). `just test` slows by about half a minute (its tests
  ran in about 3 m 10 s without the scenarios) and finishes with them, and `just ios-check` runs
  last, alone.
- **Starting the scenarios before the build** sets the scenarios' build against clippy and the
  test build for Cargo's lock and the 3 cores, so `just test` took 5 m 09 s and the job half a
  minute longer.
- **Two scenarios at a time** (ticket 087's item 1) can't shorten this job: the scenarios already
  finish beside `just test`, and the job's longest path is the build, `just test` and
  `just ios-check`. It would also need an e2e-only window placement in the app.
- **Against the two jobs**: `main`'s run took 6 m 45 s for `macos` and 5 m 02 s for `e2e (macos)`
  (46846246929), on two runners. The single job takes about as long as the slower of the two did,
  on one.

### After ticket 103

Twice on `main`, a scenario step failed taking its screenshot: "screencapture failed: could not
create image from window", in `07-agent-navigation` "start" (run 46977477283, attempt 1) and in
`06-agents-list` "look at done" (run 47144096897), and the next run passed. Both failed at the same
point of `just test` beside them: its `isolated_core` tests, which flood a terminal with `yes`
through an isolated core and run live terminals, had just started after the `ios_input` tests.
`screencapture -l` asks ScreenCaptureKit for the window's image, and prints that message whenever
it gets none, for a window number that doesn't exist too. Here the window existed: CoreGraphics
and ScreenCaptureKit both listed it, on screen, at the moment the capture failed.

A probe branch ran the scenarios on the runner beside each load in turn, with each step captured
ten times more, or with a loop capturing the window back to back, and the load average read each
second (runs 47155490284, 47159348418, 47163186079 and 47172541900):

| Beside the scenarios | Load average | Captures | Failed |
| --- | --- | --- | --- |
| Nothing | (not read) | 2,800, the slowest 0.8 s | none |
| The `isolated_core` and `ios_input` tests, eight times over | up to 98 | 1 to 12 s in every `isolated_core` phase, mostly 0.1 to 0.2 s between | a step, after 2.0 s |
| The same tests under `nice -n 20` | up to 113 | 1 to 12 s, as without | a step, after 7.1 s |
| `just ios-check`, three times, building each time | up to 56 | up to 3.0 s while it compiles | none |
| `just ios-check` once, as the job runs it, five jobs | (not read) | 341 beside it, up to 2.5 s, 2.1 s and 1.7 s | none |
| `just test` | up to 91 | up to 7.8 s while it builds and tests | none |

The capture takes CPU in WindowServer, in the capture service and in `screencapture`. On the
runner's 3 cores, saturated, it takes seconds, and some of the time it fails. Lowering the tests'
priority doesn't give the time back. There is nothing to wait for in the window, which is drawn
and on screen, so the scenarios run last, alone, as in ticket 090's "one after another" variant.
A warm run took 9 m 29 s that way (47176325698), against about 7 minutes beside the tests.

An in-between was measured too: the scenarios beside `just ios-check` alone, which only compiles,
then `just test` after both (run 47178709672, the whole job five times). None of the 700 captures
failed, and the job took 7 m 43 s to 8 m 57 s warm, 8 m 32 s in the middle. But beside
`just ios-check` the slowest captures took 2.5 s, 2.1 s and 1.7 s, past the 2.0 s after which a step
had failed, so the scenarios stay alone. Alone, one capture of 3,100 took 2.9 s (the first of
`17-terminal`) and none failed.


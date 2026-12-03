# Releases

Horde is versioned with [Changesets](https://changesets.dev), as Eli's other repos
(eli0shin/repos, eli0shin/code-review-tui) are: each user-visible PR adds a changeset, a bot PR
gathers them into a version bump and changelog, and merging that PR tags the version and creates
its GitHub Release, and one macOS job builds, signs, notarizes and uploads the release's .dmg
and uploads the iOS and iPadOS app to TestFlight. Everything else runs on Linux.
All of it is free: standard GitHub-hosted runners, macOS included, cost nothing in a public
repository.

## The version

The version lives in the root `package.json`, a private package that exists only for versioning
(nothing is published to npm). Bun installs the Changesets CLI from `bun.lock`.
`scripts/sync-version` copies that version into the workspace `Cargo.toml`
(`[workspace.package] version`, which every crate inherits) and into `Cargo.lock`. It edits the
lock as text: cargo isn't needed, and every git dependency doesn't have to be fetched. From there
it reaches:

- `horde --version`, which prints `horde <version>`;
- `CARGO_PKG_VERSION` in every crate;
- the bundle's `Info.plist` (`CFBundleShortVersionString` and `CFBundleVersion`), which
  `scripts/bundle-macos` reads from `Cargo.toml`.

Never edit the version by hand. `just test` runs `scripts/sync-version --check`, which fails when
`package.json`, `Cargo.toml` and `Cargo.lock` disagree, and `crates/app/tests/suite/version.rs`
checks that `--version` prints `package.json`'s version.

## Adding a changeset

Every user-visible PR adds a changeset: a change Eli would notice in the app, its CLI, its bundle
or its install. Run `bun install` once, then:

```sh
bunx changeset          # pick the bump and write the summary
```

or write `.changeset/<any-name>.md` by hand:

```md
---
"Horde": patch
---

Switching tabs keeps the scroll position of each pane.
```

The summary is one line in the release notes, written for Eli: what changed for him, not how. The
package is still 0.x, so use `minor` for a new feature or a change in behavior and `patch` for a
fix. `major` (1.0.0) is Eli's call.

The `changeset check` workflow runs `changeset status` on each PR. It fails when files matching
`changedFilePatterns` in `.changeset/config.json` changed and the PR added no changeset. Those
files are the crates' sources, build scripts and manifests, `Cargo.toml`, `Cargo.lock`,
`rust-toolchain.toml`, `assets/`, `scripts/bundle-macos`, `scripts/install-macos` and
`install.sh` (which the binary carries for its updates). Tests, docs
and the other scripts don't count. A PR that touches those files but changes nothing Eli would see
(a refactor, say) adds an empty changeset with `bunx changeset --empty`.

## The flow

1. A PR adds `.changeset/*.md` and merges to `main`.
2. `version.yml` runs on the push to `main`. With changesets present, `changesets/action` runs
   `bun run version-packages` (`changeset version`, then `scripts/sync-version`) on the
   `changeset-release/main` branch, and opens or updates the **"chore: version packages"** PR. That
   PR bumps `package.json`, `Cargo.toml` and `Cargo.lock`, writes `CHANGELOG.md` (with links to
   each PR and its author, from `@changesets/changelog-github`) and deletes the changesets. More
   changesets merged to `main` before it lands update the same PR.
3. The version PR changes no code, so its only check is `version check` (`version-check.yml`):
   `scripts/sync-version --check`, that `package.json`, `Cargo.toml` and `Cargo.lock` carry one
   version. A push or PR made with the workflow's `GITHUB_TOKEN` starts no workflows, so
   `version.yml` starts it on `changeset-release/main` itself (a `workflow_dispatch`), and the
   check lands on the version PR's head commit. `ci`, the `changeset check` and `package linux`
   don't run on it: their `pull_request` runs wait for an approval, and their jobs skip on
   `changeset-release/main` if one is approved. No macOS job runs for the version PR; the release
   builds and notarizes the macOS app on the tag (`docs/ci.md` "The version PR").
4. Merging the version PR leaves `main` with no changesets. The `version.yml` run for that merge
   checks that the three files agree, then runs `changeset git-tag`, which tags `v<version>`
   (skipped when the tag exists). The action pushes the tag and creates the GitHub Release `v<version>`, its notes
   that version's `CHANGELOG.md` entry.

   A run only tags when `main` has no changesets. So merge the version PR after the run for the
   latest push to `main` has updated it. If a changeset lands on `main` first, the run after the
   merge opens a new version PR instead, and the merged version is never tagged.
5. The same run then calls `release-artifacts.yml` with the tag (below).

`version.yml` runs one at a time, each push's in turn (`queue: max`), so two pushes to `main`
can't race on the version branch or a tag. No run waiting is cancelled either: the run after a
version PR merges is the only one that tags that version, since a later run tags only the version
`package.json` has then.

## Artifacts

`.github/workflows/release-artifacts.yml` builds each release's downloads and uploads them to
the release:

- `horde-<version>-macos.dmg`: `Horde.app`, an arm64 binary for Apple silicon
  only (no Intel build), beside an Applications link to drag it onto;
- `horde-<version>-macos.dmg.sha256`, its SHA-256 (`shasum -a 256 -c` checks it);
- `horde-<version>-linux-x86_64.tar.gz` and its `.sha256`, from the `linux` job
  ([Linux](#linux)).

Its `macos` job also uploads the release's iOS and iPadOS app to TestFlight
([TestFlight](#testflight)); nothing of that goes on the release.

It takes the release's `tag` and runs:

- from `version.yml`'s `artifacts` job, right after a release is created. A release created with
  `GITHUB_TOKEN` starts no `release` or tag `push` workflow, so this call is the only trigger.
  `version.yml` passes the signing secrets by name (a called workflow gets none unless passed);
- by hand, for a release that needs its artifacts again (after setting the secrets, say):
  Actions > release artifacts > Run workflow from `main` with the tag, or
  `gh workflow run release-artifacts.yml -f tag=v<version>` (which runs from `main`, the default
  branch). Uploads replace the release's existing files. A run from any other branch fails at the
  `macos` job, which the signing environment only lets `main` start.

Its `check` job, on Linux, checks that the release exists and that the tag's `package.json`,
`Cargo.toml` and `Cargo.lock` carry the tag's version. Its `macos` job then runs
`scripts/release-macos` on an `xcode-27` runner (GitHub's macOS 27 image on Apple silicon, with
Xcode 27; there is no `macos-27` label), uploads the two files with `gh release upload --clobber`,
and writes an **Install** section into the release notes, between
`<!-- release-artifacts: install -->` markers that each run replaces. The section says whether the
download is notarized, and the job summary says the same. The `macos` job needs `contents: write`
for the upload and the notes edit, which `version.yml` grants the `artifacts` job.

### One macOS runner

A release takes one macOS runner, never two: the `macos` job builds the .dmg and the TestFlight
upload, and the `linux` job builds the tarball beside it on its own Linux runner. Until ticket 102
the TestFlight upload was an `ios` job of its own, also on `xcode-27`, and the two asked for a
macOS runner at once. One of them waited, and twice GitHub cancelled the `ios` job after 15
minutes without a runner ("The job was not acquired by Runner of type hosted even after multiple
attempts": v0.4.1's run 46913106434 and v0.5.2's run 47129391986), so the TestFlight upload had to
be run again by hand. `docs/ci.md` "Jobs" has the same rule for PRs.

The two builds run side by side in the job, not one after the other. Each spends most of its
time in one single-threaded step, the fat-LTO optimization and code generation of the final
binary (`[profile.release]` has `lto = "fat"` and `codegen-units = 1`), and the runner has three
cores. The TestFlight build starts first, in the background, from a second checkout of the tag
(`testflight/`), so it has a target folder of its own and neither build waits for Cargo's lock
on the other's. Then the .dmg builds, signs, notarizes and uploads in the foreground, and the
step `TestFlight (build, sign, upload)` waits for the background build, shows its log, and fails
if it failed. Each part fails its own steps and neither stops the other: a failed TestFlight
upload still uploads the .dmg and writes its notes, and a failed .dmg still uploads to
TestFlight. The background build is started inline, not with `scripts/ci-background`, because a
tag run again by hand may predate that script.

Measured cold on one `xcode-27` runner, from the same commit, without signing, notarization or
the upload (run 47136891702): the two builds side by side took 22 m 08 s, one after the other
24 m 46 s. Side by side reached about 0.8 GB of swap on the runner's 7 GB, and finished. The
same build's time varies between runners: the macOS build took 6 m 40 s in v0.5.1's release and
13 m 11 s in that run. End to end, v0.5.1's release (run 47116309879), the clean one before this,
took 22 m 49 s with two macOS runners at once. v0.5.2's (run 47129391986) took 34 minutes and
lost its TestFlight upload, which a third attempt redid.

One job per release halves the runners a release asks for; it doesn't remove the wait. GitHub's
limit of 5 macOS jobs at a time per account isn't what cancelled those jobs: at most 3 ran at
once that day. Its arm64 macOS pool sometimes doesn't hand a queued job a runner and cancels it
about 15 minutes later with that message, while a job queued after it gets one at once. The
remedy is re-running the job, which `rerun-unacquired.yml` does by itself, at most twice per run:
when a `version` run finishes with a job cancelled that way, it re-runs the job, the
release's even after a newer push to `main` (`docs/ci.md` "Jobs GitHub never started").

The release notes are edited by two jobs, the `macos` job's **Install** section and the
`linux-notes` job's **Install on Linux**. They share the concurrency group
`release-artifacts-<tag>`, so they never edit at once. Before ticket 102 the `linux` job held that
group for its whole build, and in v0.5.1's run the `macos` job waited 13 minutes for it after its
runner was free. Now the `linux` job builds and uploads under a group of its own
(`release-artifacts-<tag>-linux`, so a run again by hand still waits for the running one), and
only `linux-notes`, seconds long, waits for the `macos` job's group.

### Where it builds

On a macOS runner. Cross-compiling from Linux was the first choice and isn't
allowed:

- Linking the app needs the macOS SDK. Rune links AppKit, Metal, QuartzCore and CoreText, and the
  libghostty-vt xcframework is a macOS static library. Neither `cargo-zigbuild` nor osxcross
  carries Apple's frameworks: Zig ships no framework stubs, and osxcross packages an SDK taken out
  of Xcode. So either way the build needs Apple's SDK on a Linux machine.
- Apple's [Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf)
  (EA2002, 2026-06-08) forbids that. Its opening note: "use of Apple software ... is authorized
  only for execution on an Apple-branded product running macOS." §2.2.A grants installing the
  Apple Software (which includes the macOS SDK) "on Apple-branded computers that are owned or
  controlled by You". §2.5 expressly prohibits "separately using the Apple SDKs or attempting to run
  any part of the Apple Software on non-Apple-branded hardware". §2.7: you agree not to "install,
  use or run the Apple Software ... on any non-Apple-branded computer or device".
- Signing and notarization could run on Linux (`rcodesign`), but they'd only help if the build
  could.

So the release build runs on GitHub's macOS runner, which is Apple hardware, from this workflow
only. Standard runners, macOS included, are free and unlimited in public repositories
([GitHub Actions billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions)),
so a release costs nothing, and neither does `ci.yml`'s `macos` job, which builds and tests
every PR on the same kind of runner (but never signs or packages). If the repository goes
private, the macOS minutes draw on the account's included Actions usage.

### What it builds

`scripts/release-macos [<out-dir>]` (default `target/dist`; `just package` runs it):

1. Sets up signing (below) before building, so bad secrets fail in a minute, not after the build.
2. `scripts/bundle-macos`: the release build for the runner, `aarch64-apple-darwin`, into
   `target/release/Horde.app`, the same bundle `just bundle` makes. Horde is
   Apple silicon only, so it fails unless `lipo -archs` reports `arm64` alone, and its
   `Info.plist` says so: `LSArchitecturePriority` is `arm64` alone, `LSRequiresNativeExecution`
   keeps it off Rosetta, and `LSMinimumSystemVersion` is the binary's own minimum macOS (its
   `LC_BUILD_VERSION` minos, from `vtool`). The icon is `assets/icon/Assets.car`, named by
   `CFBundleIconName`, with `herdr-frontend.icns` as `CFBundleIconFile`; both are compiled from the
   Icon Composer icon `assets/icon/herdr-frontend.icon` by `just icon` and committed. An app with
   only an .icns shows on a gray tile on macOS 26 and later. The libghostty-vt xcframework's
   macOS slice is universal; `ghostty-vt-sys` thins it to arm64. The build takes about 4.5 minutes here (fat
   LTO); the final link peaks at 2.6 GB, well inside the runner's 7 GB.
3. Signs the app (below), with the hardened runtime and `assets/macos/herdr-frontend.entitlements`.
4. With the Developer ID: zips the app with `ditto`, notarizes the zip, staples the ticket to the
   app (stapler can't staple a zip; only an .app or a .dmg), and checks it with
   `spctl --assess --type execute`.
5. Builds the .dmg with `hdiutil` (UDZO, compressed) from the stapled app, signs it, notarizes
   and staples it, and checks it with `spctl --assess --type open`.
6. Mounts the .dmg read-only and checks what a download gets: the Applications link, the app's
   signature, that the binary is arm64 alone, the license files and icon, the stapled ticket when
   notarized, and that the app's own `--version` reports the version being released.
7. Writes the SHA-256 file and prints both paths. On Actions it also writes `dmg`, `sha256` and
   `signing` to the step's outputs.

The `horde` command is the app's own binary, `Contents/MacOS/horde`: the window, `--version`,
`update`, `migrate` and the `ls | do | status` CLI (`docs/cli.md`). `herdr-frontend`, its old name,
is a second link to the same binary, for the tools that call it. The release notes give the two
links to make, as `just install` does; `install.sh` makes it itself
([Installing and updating](#installing-and-updating)).

**Why a .dmg, not a .zip.** A .dmg can be signed, notarized and stapled itself, so Gatekeeper
checks the download offline before it opens; a .zip can't carry a ticket, only the app inside it
can. The app inside is stapled too, so it keeps passing once copied out. It's also the usual Mac
download (drag to Applications), and what eli0shin/macparakeet ships.

`scripts/bundle-macos` (so `just bundle` and `just install` too) copies `LICENSE`,
`THIRD-PARTY-NOTICES.md` and every local file the notices link to into `Contents/Resources`, at
the same relative paths, so the notices' links resolve in the bundle. It skips the licenses of
files only the tests use, and fails if a linked file is missing.

### Signing

`scripts/release-macos` follows eli0shin/macparakeet's release (`publish_signed_artifact.sh` and
`sign_notarize.sh`) and its secret names. As there, they're secrets of a GitHub environment,
`signed-release` (Settings > Environments), not repository secrets:

| Secret | What |
| --- | --- |
| `DEVELOPMENT_ID_CERTIFICATE_BASE64` | The Developer ID Application certificate and its private key, a .p12, base64 |
| `DEVELOPMENT_ID_CERTIFICATE_PASSWORD` | The .p12's password |
| `DEVELOPER_ID_APPLICATION_IDENTITY` | `Developer ID Application: <name> (<team ID>)` |
| `APPLE_TEAM_ID` | The 10-character team ID |
| `NOTARY_APPLE_ID` | The Apple ID notarytool signs in with |
| `NOTARY_APP_SPECIFIC_PASSWORD` | An app-specific password for that Apple ID |

The environment's deployment branch policy allows only `main`, and the `macos` job names the
environment (`environment: signed-release`), so only a run on `main` gets the secrets: the run
`version.yml` starts after a push to `main`, or a manual run from `main`. A workflow on any other
branch, such as one a worker pushes, can't read them, and a run of `release-artifacts.yml` from
another branch fails before the job starts. Repository secrets, by contrast, reach a workflow on
any branch of the repository. A called workflow only gets the secrets its caller passes by name,
so `version.yml` still passes all six; GitHub gives the job that names the environment the
environment's values, which take precedence over same-named repository secrets.

- **All six set:** the .p12 is imported into a temporary keychain with a random password, which
  joins the keychain search list until the script exits, then is deleted (and the search list put
  back). The identity must be valid there. `notarytool store-credentials` checks the Apple ID,
  team and password into the same keychain. The app is signed with `--options runtime --timestamp`
  and the entitlements, and must show the hardened runtime, the identity as `Authority` and the
  team as `TeamIdentifier`. Each notarization is `notarytool submit --wait --timeout 1h`, and its
  log is printed (rejections list their problems there, acceptances their warnings). notarytool
  sometimes crashes mid-upload (SIGBUS) without a verdict, so a submission with no verdict is
  retried once. `Invalid` or `Rejected` fails the job.
- **None set:** the app is signed ad hoc, still with the hardened runtime, so it runs exactly as
  the notarized one does, and the .dmg isn't signed. Gatekeeper stops a downloaded copy until it's allowed
  in System Settings > Privacy & Security, or its quarantine attribute is removed. The release
  notes' Install section says, in bold, that it isn't notarized and how to open it, and the job
  summary and a warning annotation say it too.
- **Some set:** the step `build, sign, notarize` fails and names the missing ones, rather than
  ship something other than what was configured. The TestFlight upload still runs.

**Entitlements:** none. The entitlements file is an empty dictionary, explained in its comment: the
app uses no JIT or unsigned executable memory, no DYLD variables, no plug-ins or other teams'
libraries, no camera, microphone, location or Apple Events. Metal, CoreText and AppKit work under
the hardened runtime as they are, and the processes it starts (`hc`, `open`, link openers) aren't
limited by it. Terminal programs run under herdr-core, not this process, so nothing they do needs
an entitlement here. The ad hoc build checked below runs under the hardened runtime and renders
through Metal and CoreText.

### Setting the secrets

`scripts/bootstrap-release-secrets` sets all six in eli0shin/horde's `signed-release`
environment:

```sh
scripts/bootstrap-release-secrets              # export the identity from your login keychain
scripts/bootstrap-release-secrets cert.p12     # or use a .p12 you exported
```

Without a .p12 it lists the valid Developer ID Application identities in your keychains, exports
the one you pick with its private key (macOS asks you to allow the export), and asks for a
password for it (empty generates one). `security export` can only export every identity in a
keychain, so the script exports just that one through the Security framework (`SecItemExport`).
It then checks the .p12 opens with its password and holds exactly one private key and a
Developer ID Application certificate, and asks for:

- **Team ID**, defaulting to the one in the certificate's name: developer.apple.com/account >
  Membership details;
- **Apple ID**: the email you sign in to developer.apple.com with;
- **App-specific password**: account.apple.com (formerly appleid.apple.com) > Sign-In and Security >
  App-Specific Passwords. Revoking it there cuts off the release job.

It shows what it's about to set and asks before setting anything. Then it creates or updates the
environment so only `main` can deploy to it: custom branch policies on
(`gh api --method PUT repos/<repo>/environments/signed-release`), a `main` branch policy added if
missing, and any other policy removed. Only then does it set the six with
`gh secret set --env signed-release`. If same-named repository secrets exist, it lists the
`gh secret delete` commands to remove them, since those would still reach any branch.
Everything stays in memory: it writes no file, and the values reach `gh` on stdin, never on a
command line. It's safe to run again (a renewed certificate, a new app-specific password): it puts
the branch policy back to `main` only and sets all six again. It doesn't check the Apple ID and
password itself; the next release run does that first, in its first minute.

### Checking it without the secrets

- `just package` runs `scripts/release-macos` with no secrets: the arm64 build, the ad hoc
  signature with the hardened runtime, the .dmg and its checks, as the release job runs them.
- `just package-dry-run` (`scripts/release-signing-dry-run`) runs the Developer ID path with a
  throwaway self-signed "Developer ID Application: Horde dry run (DRYRUN0000)" certificate,
  passed through the same six variables. It covers the temporary keychain, the import, the
  identity check, signing the app and the .dmg with a secure timestamp, and putting the search
  list back. It skips notarization (`RELEASE_SKIP_NOTARIZE=1`), since the notary service only takes
  a real Developer ID: `release-macos` runs the same notarize steps up to the submission, checks
  that what each staples is an .app or a .dmg, and logs what it would submit and staple. The dry
  run checks that log's order (the app's zip and stapling the app, then the .dmg, built after,
  and stapling it), then the signatures' authority, timestamp and hardened runtime.

What only a real run shows: the Developer ID chain on the runner, `notarytool`'s credentials check,
notarization and stapling, and `spctl`'s verdict.

### Left for Eli

1. Run `scripts/bootstrap-release-secrets` once and pick the Developer ID Application identity
   macparakeet signs with; it's in your login keychain. Make an app-specific password for
   Horde when it asks. It creates the `signed-release` environment (main only) and puts
   the secrets there.
2. Merge the version PR. The release's artifacts job builds, notarizes and uploads the .dmg; its
   summary says whether it was notarized. A release made before the secrets were set can be
   redone with `gh workflow run release-artifacts.yml -f tag=v<version>`.
3. For TestFlight: make an App Store Connect API team key with Admin access and run
   `scripts/bootstrap-testflight-secrets` with its `.p8` ([TestFlight](#testflight)).

No Actions budget is needed while the repository is public.

### Linux

`scripts/release-linux [<out-dir>]` (default `target/dist`; `just package` runs it on Linux)
builds the Linux download, for x86_64 only:

- `horde-<version>-linux-x86_64.tar.gz`: one folder, `horde/`, holding `bin/horde`,
  `bin/herdr-frontend` (a link to `horde`, the command's old name), the desktop entry
  `share/applications/com.eli0shin.horde.desktop` (named for the app id the window reports), its icon
  `share/icons/hicolor/scalable/apps/com.eli0shin.horde.svg` (the Icon Composer icon
  `assets/icon/herdr-frontend.icon` flattened as its `icon.json` says, its fill and then its
  layers from the bottom up, in a rounded tile, since Linux draws no mask of its own), and in `share/doc/horde/`
  `LICENSE`, `THIRD-PARTY-NOTICES.md` and every local file the notices link to, as the macOS
  bundle's `Resources` has them;
- `horde-<version>-linux-x86_64.tar.gz.sha256`, its SHA-256 (`sha256sum -c` checks it).

It builds the release profile, as `just bundle` does, then:

1. Checks what the binary needs from the machine (`readelf -d`): glibc and libxkbcommon. Wayland,
   X11, Vulkan and fontconfig are opened at run time, so a library outside that list fails the
   build rather than a launch on a machine without it. It reports the newest glibc symbol version
   the binary uses. Built on Ubuntu 24.04, that's at most glibc 2.39.
2. Writes the tarball with sorted names, no owner and the release commit's time, so the same tree
   gives the same bytes.
3. Unpacks it as a download would, and checks the one folder, the entry, the icon and the
   licenses, and that the binary's own `--version` reports the version being released.
4. Writes the SHA-256 file and prints both paths. On Actions it also writes `tarball` and `sha256`
   to the step's outputs.

There's no signing on Linux. The checksum comes from the same release, which is the trust Eli's
other Linux tools' installs have (`docs/research/linux.md` "Auto-update and `install.sh`").

`release-artifacts.yml`'s `linux` job runs it on `ubuntu-24.04` after the `check` job, uploads the
two files with `gh release upload --clobber`, and writes its own **Install on Linux** section into
the release notes, between `<!-- release-artifacts: install-linux -->` markers, beside the macOS
one. It needs no secrets and no environment. It builds at the release's tag, so libghostty-vt's
Zig build must not read our git state; CI's `tagged-build` job checks that on every PR
that changes ghostty-vt-sys or what builds it (`docs/ci.md` "Work avoidance")
([`terminal-rendering.md`](research/terminal-rendering.md) §1). The **Install on Linux** section
is written by the `linux-notes` job after it, on the `macos` job's concurrency group, so the two
never edit the notes at once; the second waits for the first ([One macOS
runner](#one-macos-runner)). A tag from before the Linux build, run again by hand, has no
`scripts/release-linux`: the job uploads nothing, its summary says so, and `linux-notes` doesn't
run.

A release is the only time that job runs, so `package-linux.yml` runs the same script on every PR
that changes what goes into the tarball (the script, the justfile, these two workflows, the Cargo
files, `assets/` and the license files), and uploads nothing.

### TestFlight

`release-artifacts.yml`'s `macos` job uploads every release's iOS and iPadOS app to TestFlight,
for the team's internal testers (`docs/ios.md` "TestFlight"), beside the .dmg ([One macOS
runner](#one-macos-runner)). In its `testflight/` checkout of the tag it adds the
`aarch64-apple-ios` target and runs `scripts/ios-testflight`, the script `just testflight` runs on
a Mac: the release build of the app, an archive around it, and `xcodebuild -exportArchive`, which
signs it with the team's cloud-managed Apple Distribution certificate and uploads it to App Store
Connect. The build is the tag's version, its build number the UTC time of the build. The job
summary gives both. When it fails, the job keeps `testflight/target/ios/testflight/xcodebuild.log`
as the `testflight-xcodebuild-log` artifact.

On the runner, Xcode signs in with an App Store Connect API key, three more secrets of the
`signed-release` environment, which `version.yml` passes by name like the others:

| Secret | What |
| --- | --- |
| `APP_STORE_CONNECT_API_KEY_ID` | The key's 10-character ID |
| `APP_STORE_CONNECT_API_ISSUER_ID` | The team's issuer ID, a UUID |
| `APP_STORE_CONNECT_API_KEY_P8` | The `.p8` file's contents |

The key is a team key with **Admin** access (App Store Connect > Users and Access > Integrations >
App Store Connect API > Team Keys): signing with the cloud-managed distribution certificate
through an API key needs Admin, and App Manager fails with "Cloud signing permission error". No
certificate or profile is a secret: Xcode makes or reuses the App Store profile and Apple keeps
the certificate's key. `scripts/ios-testflight` writes the `.p8` to a file in a private temporary
folder for `xcodebuild`, never on a command line, and removes it on exit.

- **All three set:** it builds, signs and uploads. A failed signing or upload fails the step
  `TestFlight (build, sign, upload)`, and with it the job; the .dmg still ships.
- **None set:** it builds nothing and uploads nothing. The job summary and a warning
  annotation say the secrets are missing; the release's downloads still ship.
- **Some set:** the step `TestFlight (build, sign, upload)` fails and names them.

A tag from before `scripts/ios-testflight`, run again by hand, has no TestFlight build, and its
summary says so. Running the workflow again for a tag uploads a new build of the same version
with a later build number.

`scripts/bootstrap-testflight-secrets <AuthKey_XXXXXXXXXX.p8>` sets the three. It checks the
`.p8` holds a private key, asks for the key ID (from the file name by default) and the issuer ID
(above the list of team keys), checks that `signed-release` exists and lets only `main` deploy
(`scripts/bootstrap-release-secrets` makes it so), and asks before setting them with
`gh secret set --env signed-release`, the values on stdin. Delete the `.p8` afterwards: App Store
Connect lets it be downloaded once, and revoking the key there cuts off the job.

The App Store Connect app record for `com.eli0shin.horde` must exist before the first upload;
`docs/ios.md` "TestFlight" lists the one-time setup.

## Installing and updating

Releases install and update the way Eli's other tools do (eli0shin/repos and
eli0shin/code-review-tui): an `install.sh` piped to bash, and an `update` command that reads
GitHub's `releases/latest` and compares versions. Here the download is a signed `.app` in a
`.dmg`, so both copy an app bundle instead of one binary, and the window also updates itself.

### `install.sh`

```sh
curl -fsSL https://raw.githubusercontent.com/eli0shin/horde/main/install.sh | bash
```

`install.sh`, at the repository root:

1. Skips anything but macOS on Apple silicon and Linux on x86_64 with glibc: Windows and other
   architectures have no build, an Intel Mac has no Intel build, and the Linux build links glibc
   (a musl `ldd` says musl). It prints one line,
   `horde: macOS on Apple silicon and Linux on x86_64 only; skipping install on <os>/<arch>.`
   (`Linux/x86_64 (musl)` for musl), and exits 0
   having installed nothing, so a dotfiles run (dot's bash package runs it wherever
   `herdr-frontend` isn't on `PATH`) doesn't fail on another machine. The update's `stage` and
   `swap` still fail there. A shell under Rosetta still installs, since `hw.optional.arm64`
   reports the hardware. On a supported machine every real error (a download, the checksum, the
   signature) still exits non-zero. Linux takes the steps below with its own tools; they're
   [On Linux](#on-linux).
2. Reads the latest release's tag from `releases/latest` (`plutil` parses the JSON, so it needs
   no `jq`). When the GitHub CLI is installed and logged in, the request carries its token
   (`gh auth token --hostname github.com`), as the app's check does ([The token](#the-token)).
3. Downloads `horde-<version>-macos.dmg` and its `.sha256` and checks the SHA-256. A
   mismatch stops it before anything is mounted or installed. A release whose macOS job is still
   building has no `.dmg` yet; the failed download says to try again in a few minutes.
4. Mounts the `.dmg` read-only, checks that the app inside is validly signed
   (`codesign --verify --deep --strict`) and that its own `--version` is the release's, and
   copies it out.
5. Swaps it in for `~/Applications/Horde.app`, the app's one place on a Mac and the one
   `just install` uses, making `~/Applications` if it's missing: beside the old bundle, then two
   renames, so a running window keeps running until it restarts. Then it checks the signature
   again and runs `lsregister`, so Launchpad and Spotlight know it. No step needs sudo or admin
   rights, so it works on a managed Mac where `/Applications` isn't writable.
6. Removes `/Applications/Horde.app`, where a copy dragged from the .dmg lands, if there is one and
   that needs no sudo: it's renamed aside, then deleted, so a removal stopped partway leaves no
   broken app named `Horde.app`. When it can't, it leaves it in place and says so in one
   line on stderr (with the `sudo rm -rf` that would remove it), and carries on.
7. Links `~/.local/bin/horde` and `~/.local/bin/herdr-frontend` to the app's binary, as
   `just install` does, and says how to add `~/.local/bin` to `PATH` when it isn't there. When it
   finds an older herdr-frontend's app or folders, it says to quit herdr-frontend and run
   `horde migrate` (`docs/cli.md` "migrate"), and moves nothing itself.
8. Looks for herdr-core where the app does (`find_hc`: `PATH`, `~/.local/bin`, Homebrew, mise,
   Nix, cargo and herdr-core's own app). Without one it says so and prints herdr-core's
   installer (`curl -fsSL https://releases.herdr.dev/core/install.sh | sh`). It never installs
   herdr-core or anything else itself.
9. When a window is open, says it still runs the old version until `horde update`
   restarts it (or it's quit and reopened). When step 6 removed the `/Applications` copy, a
   window of 0.2.1 or older from it couldn't start itself again from there, so the script
   restarts it on the new app at once (`horde restart`, `docs/cli.md`), and says to quit
   and reopen it if that fails. A release of 0.2.1 or older has no `restart` (it would take the
   word for a window's arguments and open a second window), so installing one only says to quit
   and reopen. When step 6 left the copy in place, it says to quit the window and
   open the `~/Applications` app, since an older window would come back from the old copy.

It's safe to run again: the same version already installed and validly signed is left alone (the
link and the notes are redone), and an older one is replaced. It writes nothing else.
`HORDE_APP_DIR` and `HORDE_BIN_DIR` move the app and the link, as for
`just install`. `HORDE_VERSION` installs a given version. `HORDE_OLD_APP_DIR`
names that folder (`/Applications`), so the tests can make a stand-in that
isn't writable.
`HORDE_RELEASE_URL` (the latest release's JSON) and `HORDE_DOWNLOAD_URL`
(each release's files, under `v<version>/`) point it at another server: the tests serve a
release from disk with `file://` URLs (`crates/app/tests/suite/install_script.rs`, and
`install_script_linux.rs` for Linux).

#### On Linux

The same steps, with the tarball ([Linux](#linux)) and Linux's tools (`curl`, `sha256sum`,
`tar`):

- The latest release's tag is read with `sed`, since there's no `plutil` and `jq` isn't certain.
- It downloads `horde-<version>-linux-x86_64.tar.gz` and its `.sha256`, checks the
  SHA-256 with `sha256sum`, unpacks it, and checks that it holds one `horde` folder with
  the desktop entry, whose binary's own `--version` is the release's. Nothing is signed.
- It swaps that folder in for `~/.local/share/horde` (`$XDG_DATA_HOME`, or
  `HORDE_APP_DIR`) with the same two renames, so a running window keeps its open
  binary.
- It writes the desktop entry to `~/.local/share/applications/com.eli0shin.horde.desktop`, its
  `Exec` naming the installed binary (a launcher's `PATH` may lack `~/.local/bin`), copies the icon
  into `~/.local/share/icons/hicolor/scalable/apps/`, and runs `update-desktop-database` where
  there is one. An update's swap does the same, so the entry follows the app.
- It links `~/.local/bin/horde` and `~/.local/bin/herdr-frontend` to
  `~/.local/share/horde/bin/horde`.

### Updates

The app's updates use the same script: `install.sh` is built into the binary (`include_str!`),
and run with `HORDE_UPDATE` set to one of two modes, which don't print the notes:

- `stage` downloads a version and checks it exactly as an install does (checksum, signature,
  version), into the state folder's `update/<version>/Horde.app` (`horde` on
  Linux), and leaves the
  installed app alone. It writes into a hidden partial folder first and renames it into place,
  and removes older downloads.
- `swap` checks the downloaded app's signature and version again and swaps it in, as an install
  does. On macOS that's into `~/Applications` (`update::destination`, which passes it as
  `HORDE_APP_DIR`), wherever the running copy is, and like an install it then removes
  an `/Applications` copy where it may and links `~/.local/bin/horde` and
  `~/.local/bin/herdr-frontend` to the new app.
  The line about a copy it had to leave is passed on: `horde update` prints it, and the
  window logs it to stderr. On Linux it swaps the running folder and links nothing.

The installed app is the bundle the running binary is in, or on Linux the `horde` folder
whose `bin/horde` it is (`update::Layout`). On macOS an update moves one that isn't in
`~/Applications` there: a window started from `/Applications` updates into `~/Applications`, and
`horde update` run from such a copy moves it even when it's up to date. A binary outside one (`just run`,
`cargo test`, `target/debug`) has nothing to update: it never checks, and asking it to update says
so. The window looks for its platform's download: the `.dmg` on macOS, the tarball on Linux.

**From herdr-frontend to Horde.** The app was called herdr-frontend up to 0.3.6, with the
repository at `eli0shin/herdr-frontend` (GitHub redirects it to `eli0shin/horde`, releases and raw
files included). An app of 0.3.6 or older reads the latest Horde release through that redirect,
but never installs it: it looks for `herdr-frontend-<version>-…` downloads, and the `install.sh`
built into it wants a `herdr-frontend.app` (on Linux a `herdr-frontend` folder) that reports
`herdr-frontend <version>`. The first Horde release is installed by hand with the `curl … | bash`
line above, then `horde migrate` moves the old folders and removes the old app
(`docs/cli.md` "migrate"). From there Horde updates itself.

**In the window.** An installed app checks `releases/latest` when it starts and then every
`update_check_minutes` of `settings.json` (60 by default, 5 at least; `docs/settings.md`), on its
own thread: twelve requests an hour at the shortest interval, plus one after each wake, inside
GitHub's 60 requests an hour for an address without a token, and far inside the 5000 an hour a
user gets with one ([The token](#the-token)). The thread looks at the clock every 30 s (`update::due`), so an edit to
`update_check_minutes` counts from the last check at once, without a restart. It also checks at
the first look after the machine wakes from sleep: the wall clock ran ahead of the monotonic one,
which stops while the machine sleeps. A check whose request never left the machine (`curl` exits
5, 6 or 7: it couldn't resolve the proxy or host, or connect) means no network; it's tried again
at each look, and none of those tries reach GitHub, so the check runs as soon as the network is
back. When the latest release is newer than the running version
and has its `.dmg` and `.sha256` up, the window downloads it (`stage`) in the background without
asking. Once it's downloaded and checked:

- the sidebar's bottom row says "Horde <version> is ready", with a **Restart to update**
  button (`docs/sidebar.md`);
- one toast says the same; a click on it restarts to update too.

**Restart to update** (the button, the toast, or "Update Horde" in the palette, command
`app.update`) checks for the latest release first, since one may have come out after the check
that downloaded what's ready (the row says "Checking for updates…"). When that's the latest it
swaps it in (`swap`) and restarts at once; when there's a newer one, it downloads that one (the
row says "Downloading <version>…") and swaps it in instead, so one click restarts once, onto the
latest release. When the check fails (no network, say), the latest release's files aren't up
yet, or the newer one's download fails, it restarts on the download that's ready. With nothing
downloaded yet it checks, downloads and then restarts the same way. A download that a restart found from an earlier run is ready
at startup. Failures are in-app toasts: a download or a swap that fails, or a check asked for by
hand. A background check that can't reach GitHub says nothing (it only logs to stderr) and tries
again at the next interval, or at the next look when there's no network. Nothing shows outside the window: no notification and no sound.

**The restart.** The window starts a small shell in its own process group, which waits for the
window's process to end and then runs the binary of the app the update swapped in (on macOS the
one in `~/Applications`, also for a window that ran from `/Applications`), with the
same environment (by its path in the app: on Linux the running process's own path names the
swapped-out folder, which is gone) and so the same home and core session. The window then quits as it does on
⌘Q, saving its place. herdr-core keeps every terminal running meanwhile, and the new window
connects to it again through `hc connect`, as at any start.

**`horde update`** does the same from the command line (`docs/cli.md` "`update`"):
check, download unless the window already did, swap, and restart the window serving the same
home over its control socket (`{"restart": true}`). A window of 0.1.4 or older doesn't know that
request: the update says to quit and reopen it. Any other error the window answers (one too busy
to answer, say) is a failed restart, not an old window. A window of 0.2.1 or older starts itself
again from its own binary, not from `~/Applications`. Before the swap, the update reads that
binary from the socket's peer process (`LOCAL_PEERPID`, then `proc_pidpath`, which fails once
the file is removed). After the swap it decides what to do (`update::start_after`):

- The binary is still there (the swap kept its path): the window starts itself again.
- The binary is gone (the swap removed the `/Applications` copy): the update starts the new app
  itself once the old process has ended.
- The binary was already gone when the update looked (`install.sh` had moved or replaced it):
  the update waits 10 s for the window to come back by itself, and starts the new app if it
  doesn't.

Newer windows always start from where updates go, so the update never starts a second one for
them.

**Waiting on children.** The checks run `curl` and the updates run `install.sh` while other
threads start children of their own, `hc connect` among them. On macOS a child started on another
thread at the moment one's pipes are made inherits them (Rust makes them with `pipe()` and only
then sets close-on-exec), and reading the first child's output to its end would wait for that
unrelated child to exit. So every child Horde starts goes through one process-wide lock
(`herdr_client::process::spawn`), and a child whose output is read writes it to scratch files,
opened close-on-exec and removed at once, and is waited for with a deadline
(`herdr_client::process::output`). The updates' files are in the state folder's `update/`, and
they wait 60 s for a check and 30 minutes for a download or a swap; `find_hc`'s probes of `hc`
and the login shell use the temporary folder. `install.sh` runs in a process group of its own:
one still running at its deadline is stopped with its downloads (`SIGTERM` to the group, so its
exit trap clears what it left, then `SIGKILL` after 5 s).

#### The token

GitHub's API allows 60 requests an hour from an address without a token, shared by every program
on it, and 5000 an hour for a user with one. Eli is logged in with the GitHub CLI on every
machine, so the checks (the window's and `horde update`'s) and `install.sh` use its
token when they can: `gh auth token --hostname github.com`, found on `PATH` or where programs
usually are (`herdr_client::usual_dirs`, since an app opened from the Dock lacks the shell's
`PATH`), given 5 s. It goes in an `Authorization: Bearer` header that `curl` reads from its stdin
(`-H @-`), so it's in no process's arguments (`ps` doesn't show it), in no log, and on no disk:
the app reads `gh`'s answer through a pipe (`herdr_client::process::secret_output`) and writes
it into `curl`'s through another (`herdr_client::process::output_with_input`); `install.sh`
pipes it from `printf`, a bash builtin. Only GitHub's API (`https://api.github.com/`) gets it,
never a `HORDE_RELEASE_URL` elsewhere, and the downloads from github.com go without it.
When `gh` isn't installed, isn't logged in, answers no token or takes too long, the request goes
unauthenticated, as before, and nothing is said. A token GitHub refuses (`curl` exits 22: a
revoked one, say) is dropped, and the request is made once more without it.
`crates/app/src/update.rs`'s tests and `crates/app/tests/suite/install_script_linux.rs` check it
with a fake `gh` and `curl`.

### herdr-core

Nothing here installs or touches herdr-core. The app reaches it through `hc connect`, which
starts the core when none runs (`crates/herdr-client/src/transport.rs`), at every start: the
first after an install, and each restart into an update. A window opened from the Dock finds
`hc` on `PATH`, in the usual install places, or on the login shell's `PATH` (`find_hc`), so an
app in `~/Applications` finds the `hc` herdr-core's installer put in `~/.local/bin`. A restart
keeps the old window's environment, `PATH` and `HC_SESSION` included.

## Repository settings

`changesets/action` opens the version PR with `GITHUB_TOKEN`, so Settings > Actions > General >
Workflow permissions must have **Allow GitHub Actions to create and approve pull requests** on (as
Eli's other repos do). Without it, the run fails with "GitHub Actions is not permitted to create or
approve pull requests". Each job declares the token permissions it needs, so the default
workflow permissions can stay read-only.

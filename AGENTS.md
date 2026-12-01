# herdr-frontend

A Rust/Rune desktop client of herdr-core. It must interoperate with a running Herdr app on the same
core: never break the shared layout documents, labels, or terminal state that Herdr app relies on.

## Scope (decided with Eli)

- Targets: macOS on Apple silicon (no Intel build), Linux (Omarchy, Eli's Linux desktop, first),
  and iOS/iPadOS. Not Windows. Rune and libghostty-vt are cross-platform; keep platform-specific
  code behind a seam so every target builds. CI builds and tests the whole workspace on Linux.
- UI is anomalyco/rune, the GPU-rendered native Rust UI framework, not a TUI library. Sidebar, tabs,
  popups, palette and toasts are native Rune elements; terminal panes are GPU-rendered views.
- Features are built in Rust, configured by files (keys, theme, settings). No JS mod runtime.
- Parity target is Eli's own setup (`docs/research/feature-inventory.md`): his eli layout and arctic
  theme, with the real Operator Mono family (Book weight) at his current 18.7 pt. Shipped-but-unused Herdr features are out of scope.
- herdr-frontend is a client of herdr-core, not of Herdr app. Shared state is exactly what lives in
  herdr-core (terminals, agents, labels, the per-machine layout document). Never read, write,
  import from or sync with Herdr app's files (`~/.config/herdr-app`, its `shared.json`, its fonts,
  its sockets). Everything else lives in herdr-frontend's own home. (The e2e harness may run Herdr
  app with an isolated copy of a config, for side-by-side screenshots only.)
- The terminal is Ghostty with Herdr around it. Eli's Herdr config contains workarounds for Herdr
  app's limits (for example split "Operator Mono Book Herdr" font files, traffic lights parked
  off-screen). Never port a workaround; build what it was working around, the way Ghostty or the
  intent does. Terminal look and behavior follow Eli's Ghostty config
  (`~/.dotfiles/home/.config/ghostty/config`). If unsure whether something is a workaround, ask.
- No animations (Eli's rule): every state change lands in one frame. No fades, slides, springs,
  crossfades, expand or collapse, or animated resizing, anywhere in the app: popups, menus,
  lists, sidebar, panes, tabs, switching. The only motion allowed is a status indicator that
  loops while something is working (the working spinner Eli's mods draw).
  One exception, on iOS: native UIKit screens (the settings and their pages) keep the system's
  own transitions, the sheet's and a page's push. Everything Rune draws stays instant.
- No native OS notifications and no sounds, ever. Attention shows in the app only (sidebar,
  markers, in-app toasts).
- When you need "the latest" version of anything, look it up live without putting a version or
  date in the query; don't trust remembered versions.

## Tracker

Tickets live in the `herdr-frontend` Tickets project (`tickets --project herdr-frontend ...`).
A worker claims its ticket by writing its identity to `Assigned-To`, moves it to `in-progress`,
and runs `tickets lint`. Only the orchestrator runs `tickets done`.

## Conventions

- Commit messages: lowercase conventional commits, single line, no AI co-author lines.
- Work on a branch via `repos`, open a PR to the landing branch, the required checks must pass,
  squash merges.
- CI on the PR is the check. GitHub Actions runs the full test suite and the e2e scenarios on
  macOS and Linux runners, and every job must be green on the PR. Don't run the whole suite or
  `just ci` locally before pushing: push, and let PR CI run it. Run only what you need while
  developing. When the PR is pushed, tell the orchestrator with `ask_orchestrator`, including the
  head SHA. Never poll or wait on CI: PR Watch tells you when a check fails.
- Run commands through the `justfile` recipes. Never report a recipe as passing unless you ran it
  and it passed; if a tool is missing, say so and stop instead of substituting other commands.
- Never leave a failing build. If a check fails or hangs and you think your change didn't cause it,
  tell the orchestrator straight away with `ask_orchestrator`: the failing check, its output, and
  why you think it isn't yours, so the orchestrator can get it fixed. "It fails, but not because
  of my change" is never a reason to skip it, re-run it until it passes, or move on.
- Every user-visible PR adds a changeset (`bunx changeset`, or a `.changeset/*.md` by hand), as in
  Eli's other repos. The `changeset check` workflow fails a PR that changes the app's sources
  without one; a change there that Eli wouldn't see adds `bunx changeset --empty`. Never edit the
  version by hand: the "chore: version packages" PR sets it (`docs/release.md`).
- Research and design docs go in `docs/`; keep them current with the code they describe.

## Safety

Never stop, signal or restart the user's running herdr-core or Herdr app. Test against an isolated
core (its own socket/home) and an isolated app home. Read-only queries (`hc ls`, `hc schema`,
`hc events`) against the real core are fine.

# herdr-frontend

A Rust/Rune desktop client of herdr-core. It must interoperate with a running Herdr app on the same
core: never break the shared layout documents, labels, or terminal state that Herdr app relies on.

## Tracker

Tickets live in the `herdr-frontend` Tickets project (`tickets --project herdr-frontend ...`).

## Conventions

- Commit messages: single line, no AI co-author lines.
- Work on a branch via `repos`, open a PR to the landing branch, the required checks must pass,
  squash merges.
- CI on the PR is the check. GitHub Actions runs the full test suite and the e2e scenarios on
  macOS and Linux runners, and every job must be green on the PR. Don't run the whole suite or
  `just ci` locally before pushing: push, and let PR CI run it. Run only what you need while
  developing. Never poll or wait on CI: PR Watch tells you when a check fails.
- Run commands through the `justfile` recipes. Never report a recipe as passing unless you ran it
  and it passed; if a tool is missing, say so and stop instead of substituting other commands.
- Never leave a failing build. "It fails, but not because of my change" is never a reason to skip
  it, re-run it until it passes, or move on.
- Every user-visible PR adds a changeset (`bunx changeset`, or a `.changeset/*.md` by hand). The
  `changeset check` workflow fails a PR that changes the app's sources without one; a change there
  that nobody using the app would notice adds `bunx changeset --empty`. Never edit the version by
  hand: the "chore: version packages" PR sets it (`docs/release.md`).
- Docs and comments never describe code; the code itself describes the code.

## Safety

Never stop, signal or restart the user's running herdr-core or Herdr app. Test against an isolated
core (its own socket/home) and an isolated app home. Read-only queries (`hc ls`, `hc schema`,
`hc events`) against the real core are fine.

---
"herdr-frontend": minor
---

The app is now called Horde, with the bundle ID `com.eli0shin.horde` on macOS and iOS and as its app id on Linux. It installs as `~/Applications/Horde.app` (on Linux `~/.local/share/horde`, with a "Horde" desktop entry), and its window, menus, toasts and messages say Horde. The command is `horde`; `herdr-frontend` still works beside it, with the same subcommands. Config now lives in `~/.config/horde` and state in `~/.local/state/horde`, and `$HORDE_HOME` replaces `$HERDR_FRONTEND_HOME` (every `HERDR_FRONTEND_*` variable is now `HORDE_*`). Downloads are named `horde-<version>-…` and come from `eli0shin/horde`. herdr-frontend 0.3.6 can't update itself to Horde: install it once with the `curl … | bash` line from the README, quit herdr-frontend, and run `horde migrate`. That moves the old config and state folders over (it leaves a dotfiles-linked config folder alone) and removes the old `herdr-frontend.app`.

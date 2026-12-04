# Horde's control CLI: `ls | do | status`

Eli's tools drive the Herdr app window with `herdr-app ls | do | status`
(`docs/research/feature-inventory.md` §0 "CLI surface other tools drive"). Horde serves
the same subcommands from its own binary, for the commands those tools use. A tool reads which
app to drive from one file ([Frontend selection](#frontend-selection)), then calls `horde` (or
`herdr-frontend`, the same binary under its old name) where it calls `herdr-app`, with the same
arguments, and reads the same JSON and exit codes.

## Frontend selection

The contract every tool follows. There is no shim: no wrapper binary or dispatch layer sits
between a tool and the apps. Each tool reads the file itself and calls the app it names.

- **File:** `${XDG_CONFIG_HOME:-$HOME/.config}/horde/frontend`, so
  `~/.config/horde/frontend` unless `XDG_CONFIG_HOME` is set. It sits in
  Horde's config folder, which Eli's dotfiles track, so every machine has it. An empty
  `XDG_CONFIG_HOME` counts as unset, as in herdr-core's rule for its config folder.
  `$HORDE_HOME` doesn't move it: the file is the tools', and only `XDG_CONFIG_HOME` does.
  This is the only place a tool looks; the herdr TUI's `~/.config/herdr/frontend`, where the
  file used to be, is never read. Tests select an app through a scratch `XDG_CONFIG_HOME`, never
  the real file.
- **Contents:** one word, `herdr-app` or `herdr-frontend` (the word names Horde, as before the
  rename). Whitespace around it, including the trailing newline, is ignored.
- **Default:** a missing or unreadable file means `herdr-app`, which is how the tools behave
  today. Any other contents also mean `herdr-app`.
- **When:** a tool reads the file each time it runs (each call for a long-running one such as Pi's
  extension), so a switch applies to the next call without restarting anything.
- **Switching** is one edit:

  ```sh
  mkdir -p ~/.config/horde                         # the first time
  echo herdr-frontend > ~/.config/horde/frontend   # drive Horde
  echo herdr-app > ~/.config/horde/frontend        # back to Herdr app (or delete the file)
  ```

What changes with `herdr-frontend` (Horde) selected:

| | `herdr-app` | Horde |
| --- | --- | --- |
| Command | `herdr-app` | `horde`, or `herdr-frontend` |
| Home variable | `HERDR_APP_HOME` | `HORDE_HOME` ([Transport](#transport)) |
| Socket | `<home>/herdr-app.sock` | `<state folder>/horde.sock` ([Transport](#transport)) |

A tool never builds the socket path itself: it runs `horde ls | do | status`, and the
binary finds the socket.

The subcommands, arguments, JSON fields, exit codes, the `no Herdr window at` message and the bare
launch that brings the window forward stay the same. Work herdr-core does itself (starting a
terminal with `hc run`, the `herdr.space` and `herdr.tab` labels that place it, `hc send`,
`hc get`) goes to `hc` directly, whichever app is selected.

### Opening a tab

A tool opens, names and focuses a tab, shows a space, and says where a window goes when a tab
closes with labels on terminals, not with `ls` and `do`. The labels live in herdr-core, so every
Horde window on any machine sees them, while `ls` and `do` reach only the window on the tool's
own machine. Only a window whose shown tab holds the caller's terminal moves; nothing moves a
window anywhere else.

```sh
hc run --bg --keep --no-parent --cwd <folder> \
  --label herdr.space=<space> --label herdr.tab=<new id> \
  --label herdr.tab_name=<name> --label herdr.focus_from="$HC_TERMINAL_ID" -- <program>
```

| Label | What it does |
| --- | --- |
| `herdr.space`, `herdr.tab` | Place the terminal: a fresh tab id makes a new tab after the selected one in that space, and a fresh space id a new space ([`docs/research/feature-inventory.md`](research/feature-inventory.md) §0). |
| `herdr.tab_name=<name>` | The new tab's name, written to the shared layout as a rename would, once, when the tab lands unnamed. A later rename wins. On a terminal joining a tab that's already there, it does nothing. |
| `herdr.focus_from=<terminal id>` on a terminal that lands in a new tab | A window whose shown tab holds that terminal when the new tab lands focuses the new tab. That holds for the first tab of a new space too: the window shows the new space, focused on the terminal. Any other window places the tab and leaves focus alone, so a window on another tab, or on a machine you're away from, doesn't move. A new tab in the shown space then goes back to the tab it was opened from when it closes ([`review-and-peek.md`](review-and-peek.md#the-tabs-review-opens)). |
| `herdr.focus_from=<terminal id>#<nonce>` set on a terminal already in a pane | A window whose shown tab holds the terminal before `#` focuses the labelled terminal's pane, showing its tab and space. It acts when the label changes, so a fresh nonce makes asking again a change; a plain `<terminal id>` works once. Set it with `terminal.label` (`hc connect`). A window that starts with the label already there doesn't move. |
| `herdr.close_to=<terminal id>` | When the tab a window shows goes (closed, or its space removed) and a terminal in it carried this label, that window focuses the named terminal's pane, showing its tab and space, ahead of the opener and slot rules ([`review-and-peek.md`](review-and-peek.md#the-tabs-review-opens)). Only windows that were showing the closing tab move. The window records the label while the tab is shown, so it holds when the terminal carrying it ends in the same batch as the tab or space. A named terminal no pane holds leaves the usual rules. |

Terminal ids are bare, on the labelled terminal's machine, as `HC_TERMINAL_ID` is.

The tab "lands" when a window first sees it in a layout it has already read, whichever client
placed it (a Horde window, Herdr app, or a tool writing the layout, as repos does for a new
space). Tabs already there when a window reads a layout for the first time aren't landings, so a
restart neither renames nor focuses. Herdr app ignores these labels: it places the tab unnamed,
and a Horde window seeing it land names it. Code: `Model::landed`, `Model::close_to` and
`Model::focus_requests` (`crates/model/src/model.rs`), `herdr_shared::labels`.

### Opening a link where you are

A program that opens links itself (Neovim's `gx`, anything that honors `$BROWSER`) runs
`horde-open <url>` instead of `open` or `xdg-open`. The link opens on the device whose Horde
window owns the program's pane: the Mac, the Linux desktop, the iPad or the iPhone, wherever the
program runs. Herdr app ignores these labels.

| Label | Who writes it | What it does |
| --- | --- | --- |
| `herdr.owner=<window id>` | Each Horde window, on taking the terminal's size | Names the window that holds the terminal's size: the one that last sent it RESIZE, typing or FOCUS(1) (focusing the pane, a click, typing, the window coming to the front, a grid change, and on the desktop the mouse moving over the pane; [`interop.md`](interop.md)). A window writes it only when it names another window, or none. Input never waits on that write: it goes out as it always did. |
| `herdr.open_url=<nonce> <url>` | `horde-open` | The window `herdr.owner` names opens the URL on its device, as Cmd-click does. No other window acts. The nonce makes the same link asked for again a change; a window acts only when the label changes, never on one it first sees when it connects. A path or `file:` URI gets no answer: it names a file on the terminal's machine. Nor does a link the system's opener refuses (only `http:`, `https:` and `mailto:` open) or fails to open; the window shows "Can't open the link". |
| `herdr.opened=<nonce>` | The owner window | Its answer, once the system took the link with that nonce (`Tx::open_url_then`). On the desktop that's when the opener said it opened the link. On iOS it's when Rune handed the link to the host: the embedded host doesn't open links natively, so Rune queues the link and reports success, and the host opens it with `UIApplication openURL` on its next frame. iOS never reports whether that worked. |

A window id is the device's name and 16 random hex digits (`mac-3f9a…`, `iphone-…`), made when
the window opens (`crate::owner`), and kept for its life, across reconnects. The iOS app's
window keeps its id through the background and back, and opens nothing while it's away.

`horde-open` is a POSIX shell script, `assets/bin/horde-open`, for Eli's dotfiles to install
on every machine programs run on (Horde itself isn't installed on a server):

- Inside a herdr-core terminal (`$HC_TERMINAL_ID` set) that a Horde window owns, it runs
  `hc label $HC_TERMINAL_ID herdr.open_url="<nonce> <url>"`, then reads `hc get` until
  `herdr.opened` is its nonce. That's exit 0. After `$HORDE_OPEN_WAIT` seconds (2) with no
  answer, it prints `horde-open: no Horde window opened it: <url>` to stderr and exits 1: the
  owner window is closed, or an iPhone in the background. It never guesses another device.
- Outside a herdr-core terminal, in one no Horde window has owned (no `herdr.owner`: a plain
  `hc run`, Herdr app, Ghostty with `hc attach`), and for a path or `file:` URI, it runs the
  machine's own opener: `open` on macOS, else `xdg-open`.
- Usage errors exit 2.

Code: `Model::claim` and `Model::open_requests` (`crates/model/src/owner.rs`), `State::own`
and `State::take_back` (`crates/app/src/state.rs`). Tests: `crates/model/tests/suite/owner.rs`,
`crates/app/tests/suite/open_links.rs` (the script against an isolated core and two windows).

### What each tool calls

Every call below is in `crates/app/tests/suite/tool_calls.rs`, made the way the tool makes it.

| Tool | Calls |
| --- | --- |
| `repos` (`src/workspace-manager/horde-adapter.ts`, `herdr-core.ts`) | Spaces through herdr-core: `hc connect` for `doc.get` and `doc.set` of the layout (find, create, rename and remove a space), `terminal.get`, `terminal.label` and `terminal.kill`; a new space's shell with `hc run --bg --json --no-parent --keep --cwd <worktree> --label herdr.space=<new id> --label herdr.tab=<new id> --label herdr.seen=0`. With Horde's focus labels ([Opening a tab](#opening-a-tab)), nothing else: `--label herdr.focus_from=$HC_TERMINAL_ID` on that `hc run` shows the new space; `terminal.label herdr.focus_from=$HC_TERMINAL_ID#<nonce>` on an existing space's first live terminal shows it; `repos clean` inside the space it closes labels its own terminal `herdr.close_to=<a terminal of the space to go to>` as it clears its `herdr.space` and `herdr.tab`, removes the space, then ends that terminal. Releases before that: `do space.select '{"id"}'` (again while it answers `no such space`) and the bare command to bring the window forward; `/no Herdr window/` on stderr |
| `spawn-worker` | `ls`; `hc run --bg --keep --no-parent --cwd <worktree> --label herdr.space=<new or found id> --label herdr.tab=<new id>`, then `ls` until the space appears; `do space.rename --id <space> --name <worker>` |
| `agent-status` skill (`scripts/agent-status`, `ACTIONS.md`) | `ls` (spaces' `id`, `name`, `machine`; tabs' `id`, `name`; terminals' `terminal`, `pane`, `app`, `status`); `do agent.focus --terminal <t>`; `do pane.close --pane <p>`; resume with `hc run … --label herdr.space=<space> --label herdr.tab=<new id>`, then `do tab.rename --id <tab> --name <label>` |
| Pi `auto-session-name.ts` | `ls` (the tab holding `HC_TERMINAL_ID`, its first terminal with `app: "pi"`); `do tab.rename '{"id", "name"}'` |
| code-review-tui `review` (`src/tools/herdr-adapter.ts`) | With Horde's tab labels ([Opening a tab](#opening-a-tab)): `hc run --bg --keep --no-parent --json --cwd <folder> --label herdr.space=<space> --label herdr.tab=<new id> --label herdr.tab_name=<name> --label herdr.focus_from=$HC_TERMINAL_ID`, and nothing else. The window showing the Review Queue focuses the tab; the tab's program just exits, and the window goes back to the Review Queue, as it does when the tab is closed from the window ([`review-and-peek.md`](review-and-peek.md#the-tabs-review-opens)). Releases before that: `ls` (the local space holding `HC_TERMINAL_ID`); the same `hc run` without the last two labels, then `ls` until that tab shows the terminal; `do tab.rename '{"id", "name"}'`; `do agent.focus '{"terminal"}'`; the tab's program ends with `do agent.focus '{"terminal": <Review Queue>}'` |

Code: `crates/app/src/control.rs` (socket and client) and `crates/model/src/control.rs` (commands,
`ls` and `status`).

## Transport

- **State folder:** `$HORDE_HOME`, else `$XDG_STATE_HOME/horde`, else
  `~/.local/state/horde`; empty variables count as unset. The socket is state, not
  config, so it lives here and not beside `settings.json` (`docs/settings.md` "Config and
  state"). herdr-app keeps its socket in its home (`$HERDR_APP_HOME`, `$XDG_CONFIG_HOME/herdr-app`,
  `~/.config/herdr-app`; `src/mods.rs` `app_dir`). The window and the CLI use the same rule
  (`control::state_home`), so they agree on the socket. `$HORDE_HOME` is one folder for
  config and state both, which tests use to isolate a window.
- **Socket:** `<state folder>/horde.sock`. The window serves it. When nothing answers
  there, the CLI and a bare launch try `<config folder>/horde.sock`
  (`$XDG_CONFIG_HOME/horde`, else `~/.config/horde`; `control::socket_paths`),
  where a window of 0.1.1 or older keeps serving until it's quit. Without that, right after an
  install, tools would find no window, and a bare launch would open a second one. With no
  window on either, the `no Herdr window at` message names the state folder's socket. One window serves a home: a
  second one finds the live socket and doesn't take it. A socket that nobody answers on is left
  from a window that died, and the next window replaces it. A window removes its socket when it
  closes.
- **Wire:** one JSON line each way, as `herdr-app.sock` uses (herdr-app `src/control.rs`).
  Requests are `{"ls": true}`, `{"status": true}`, `{"commands": true}`, `{"raise": true}`,
  `{"restart": true}` or `{"do": "<command>", "args": <object or null>}`. `restart` is
  [`update`](#update)'s: the window answers `{"ok": true, "pid": <its process id>}`, then starts
  its binary again once it has quit, and quits. The reply is the JSON the CLI prints. The window
  answers within 5 s or the reply is `{"error": "the window did not answer"}`.
- A window the end-to-end harness started (`HORDE_E2E=1`) also answers `keys`, `type`,
  `tree` and `window` (`docs/e2e.md` "Horde's harness requests"). Any other window
  refuses them as unknown requests. The CLI has no subcommand for them.
- The window runs every request on its UI thread, through the model (`Model::ls`,
  `Model::status`, and `Model::step` with a `Call` for `do`), so a command changes state exactly as
  the same key or click would.

## Subcommands

```sh
horde ls                            # spaces > tabs > terminals, with ids
horde status                        # what the window shows, and layout errors
horde commands                      # the served commands and their arguments
horde do <command> --arg value ...  # or: horde do <command> '<json object>'
horde                               # bring the window forward, or open one
horde --version                     # the released version (docs/release.md)
horde update                        # install the latest release and restart the window
horde migrate                       # once: move herdr-frontend's folders and app to Horde's
```

`herdr-frontend` is the same binary under the app's old name: `install.sh` and `just install`
link both commands, and the Linux tarball holds both (`bin/herdr-frontend` links to
`bin/horde`). Every subcommand works under either name, and says `horde` in its messages.

- `horde` with no arguments, while a window serves its home, brings that window forward
  (restored if minimized, the app activated) and exits 0 without opening another, as herdr-app's
  bare launch does. It sends `{"raise": true}`; the window answers `{"ok": true}`. With no window
  on the home, it opens one.
- `do` takes `--key value` pairs or one JSON object. A value that parses as JSON (and isn't a
  JSON string) is that JSON: `--focus false` is the boolean, `--index 3` the number and
  `--argv '["pi"]'` the array. Other values are strings. This is herdr-app's `parse_args`.
- The reply is printed to stdout as pretty JSON. Object key order isn't part of the contract.
- `commands` prints the list without a window.
- `--version` prints `horde <version>` and exits 0, without a window or a core.
- `update` is [below](#update). It isn't a window command: it works with or without a window.
  Neither is [`migrate`](#migrate).

### Exit codes and errors

| Code | When | Output |
| --- | --- | --- |
| 0 | The reply has no `error` | the reply on stdout |
| 1 | The reply is `{"error": "…"}` | the reply on stdout |
| 2 | Usage error, or no window | `horde: <message>` on stderr |

With no window, the message is `horde: no Herdr window at <socket>: <os error>`. It keeps
herdr-app's `no Herdr window at` phrase, which `repos` (`/no Herdr window/`) matches.

## `update`

`horde update` updates the installed app from GitHub releases, as the window's own
"Restart to update" does (`docs/release.md` "Installing and updating"):

1. Finds the installed app: the `Horde.app` its own binary is in, or on Linux the
   `horde` folder in `~/.local/share` (the `~/.local/bin/horde` and
   `~/.local/bin/herdr-frontend` links resolve to it). A binary outside one (`just run`, a
   checkout's `target/`) fails: a checkout updates with `just install` on macOS, and by building
   it again on Linux.
2. Reads `releases/latest` and compares its version with its own, by number (`0.1.10` is newer
   than `0.1.9`; a `-pre` version is older than its release). It sends the GitHub CLI's token
   when `gh` is logged in, as the window does (`docs/release.md` "Updates").
3. Up to date: says so and exits 0. A window started before `install.sh` replaced the app still
   runs the version before; when it reports an older version, it's restarted on this one. On
   macOS an app that isn't in `~/Applications` (one copied into `/Applications` by hand) is
   installed there again at this version, as in 4.
4. Newer: downloads it into the state folder's `update/` and checks it, unless the window has
   downloaded it already, then swaps it in. On macOS that's always
   `~/Applications/Horde.app` (`HORDE_APP_DIR` moves it, as for `install.sh`),
   wherever the running copy is: it also removes a copy in `/Applications` where that needs no
   sudo (else it leaves it, and says so in one line on stderr) and links
   `~/.local/bin/horde` and `~/.local/bin/herdr-frontend` to the new one. On Linux it's the
   installed folder. Both are `install.sh`'s steps, built into the binary. When GitHub can't be reached but the window has
   downloaded a newer version, it installs that one.
5. With a window serving this home (the socket rules above, so `$HORDE_HOME` picks the
   window), asks it to restart (`{"restart": true}`), waits up to 30 s for that process to end
   and a window to answer again, and reports the version it runs. The window starts again from
   the new app (on macOS the `~/Applications` one, even when the old window ran from
   `/Applications`). A window of 0.2.1 or older starts itself again from its own binary, which the
   update reads from the socket's peer process before it swaps anything in. When the update
   removed that binary (the `/Applications` copy), the update starts the new app itself, with
   its own environment, once the old window has quit. When the binary was gone before the update
   looked, the update gives the window 10 s to come back by itself first. When it's an older copy
   left in place, the window comes back on that version, and the update says to quit it and open
   the `~/Applications` one. The new window keeps the old one's environment, so the same home and core;
   the terminals keep running in herdr-core.

```text
$ horde update
Horde 0.1.4 at /Applications/Horde.app
Checking for updates...
Downloading Horde 0.1.5...
horde: left the older copy at /Applications/Horde.app in place: removing it needs sudo (sudo rm -rf '/Applications/Horde.app')
Updated Horde 0.1.4 to 0.1.5 at /Users/eli/Applications/Horde.app.
Restarted the Horde window: it runs 0.1.5.
```

| Code | When | Output |
| --- | --- | --- |
| 0 | Up to date, or updated (and the window restarted, if one was open) | progress on stdout |
| 1 | It failed: not an installed app, GitHub unreachable, the release's files not up yet, the download's checksum or signature, the swap, or the window didn't come back | `horde: <reason>` on stderr |
| 2 | Usage error (`update` takes no arguments) | `horde: usage: horde update` on stderr |

A window of 0.1.4 or older doesn't serve `restart`. The update still succeeds, and says to quit
and reopen Horde to run the new version.

An app from before the rename (herdr-frontend 0.3.6 and older) never updates to Horde: it looks for
`herdr-frontend-<version>-macos.dmg` (or `-linux-x86_64.tar.gz`) among the release's files, and
the built-in `install.sh` it runs wants a `herdr-frontend.app` (a `herdr-frontend` folder) that
reports `herdr-frontend <version>`. A Horde release has none of them, so the old app keeps
reporting that the new version's download isn't up. GitHub's redirect from
`eli0shin/herdr-frontend` to `eli0shin/horde` gets it as far as reading the release. Install the
first Horde release by hand with the `curl … | bash` line in the README (the old `install.sh` URL
redirects to the new script too), then run [`horde migrate`](#migrate).

## `restart`

`horde restart` restarts the window serving this home on the installed app, as step 5
of `update` does, whatever version either runs. `install.sh` runs it when it has moved the app
out of `/Applications` while a window from that copy was open, since that window can't start
itself again from there.

| Code | When | Output |
| --- | --- | --- |
| 0 | The window restarted | `Restarted the Horde window: it runs <version>.` on stdout |
| 1 | Not an installed app, no window open, or the window didn't come back | `horde: <reason>` on stderr |
| 2 | Usage error (`restart` takes no arguments) | `horde: usage: horde restart` on stderr |

## `migrate`

`horde migrate` moves what the app left under its old name, herdr-frontend, to Horde's places. It's
run by hand, once on each machine, after Horde is installed and with herdr-frontend quit. Neither
the app nor its updates migrate anything themselves (`crates/app/src/migrate.rs`).

1. Checks first, and moves nothing if any check fails: no herdr-frontend window answers on its
   socket (`<old state folder>/herdr-frontend.sock`, or the old config folder's), no Horde window
   answers on `horde.sock`, `$HORDE_HOME` isn't set (Horde wouldn't use the folders it moves
   into), and each new folder something moves into is missing or an empty folder. It never
   overwrites: a new folder with files in it stops it, naming the folder.
2. The config folder, `${XDG_CONFIG_HOME:-~/.config}/herdr-frontend`, moves to
   `${XDG_CONFIG_HOME:-~/.config}/horde`, the frontend selection file with it. When the old folder
   is a link (Eli's dotfiles link it), it stays where it is and `migrate` says so: the dotfiles
   track the folder and move it themselves.
3. The state folder, `${XDG_STATE_HOME:-~/.local/state}/herdr-frontend`, moves to
   `${XDG_STATE_HOME:-~/.local/state}/horde`, less the old window's `herdr-frontend.sock`.
4. Once Horde is installed beside it, the old app is removed: `~/Applications/herdr-frontend.app`
   on macOS (`HORDE_APP_DIR` moves both, as for `install.sh`), and on Linux
   `~/.local/share/herdr-frontend` with its desktop entry and icon (`dev.herdr.frontend.desktop`
   and `dev.herdr.frontend.svg` in `$XDG_DATA_HOME`). A
   `~/.local/bin/herdr-frontend` link that pointed into it is pointed at Horde's binary. With
   Horde not installed yet, the old app stays and `migrate` says to run it again after the
   install.

It doesn't look in `/Applications`: a `herdr-frontend.app` an older install left there is
removed by hand. A folder moves with one rename, or, across volumes, a copy and then the old one's
removal. Run
again, it finds nothing left to move and says so.

```text
$ horde migrate
~/.config/herdr-frontend is a link to ~/.dotfiles/home/.config/herdr-frontend: left it for your dotfiles to move to ~/.config/horde.
Moved ~/.local/state/herdr-frontend to ~/.local/state/horde.
Removed ~/Applications/herdr-frontend.app.
```

(It prints full paths.) `install.sh` says to run it when it finds an old app or old folder, and
otherwise leaves them alone.

| Code | When | Output |
| --- | --- | --- |
| 0 | Everything there was moved, or there was nothing | each step on stdout |
| 1 | A check failed, or a move or removal did | `horde: <reason>` on stderr |
| 2 | Usage error (`migrate` takes no arguments) | `horde: usage: horde migrate` on stderr |

## `ls`

herdr-app's shape (herdr-app `src/window.rs` `world`):

```json
{
  "spaces": [
    {
      "id": "sp1", "name": "work", "folder": "/Users/eli/code/x", "machine": null, "active": true,
      "tabs": [
        {
          "id": "tb1", "name": "1", "active": true, "settled": false,
          "terminals": [
            {"terminal": "t2", "pane": "p2", "status": "idle", "app": "pi", "name": null,
             "sub_agents": ["t5"]}
          ]
        }
      ]
    }
  ],
  "recent": [{"name": "old", "folder": "/Users/eli/code/old"}]
}
```

- Spaces come in Horde's order: this machine's, then each other machine's by name.
  Another machine's ids carry its prefix (`devbox/sp9`, `devbox/t2`), as in herdr-app, and
  `machine` names it (`null` here).
- `name` is what the window shows. An unnamed space is called after its first terminal's git
  checkout (a worktree's own folder), else that terminal's folder, and an unnamed tab by its
  number.
- `active`: the shown space, and each space's selected tab. `settled`: the tab is put away.
- `status` is the displayed agent status (`idle`, `working`, `done`, `blocked`), `null` for a
  terminal that isn't an agent. `app` is the program its status names. `name` is the core's
  terminal name.
- `sub_agents`: live terminals whose `parent` is this one.
- `recent`: closed spaces, most recent first.

## `status`

```json
{
  "space": "sp1", "tab": "tb1", "focused_pane": "p2", "layout": "eli", "agent": "t2",
  "floats": {}, "overlays": [], "errors": ["layout devbox: <why>"],
  "zoom": 1.1, "font_size": 17.0, "ui_font_size": 13.0, "version": "0.1.5"
}
```

- `space`, `tab`, `focused_pane`: what is shown and focused.
- `layout` is always `"eli"`, the only layout Horde has.
- `agent`: the focused terminal when it's an agent, else the first agent in the agent order.
- `floats` is always `{}`.
- `overlays`: the open popup (`picker`, `palette`, …, `agent-jump`), `prompt`, `confirm` or
  `copy-mode`.
- `errors`: the window's own errors (settings, keys) first, then `layout <machine|local>: <why>`
  for each machine whose layout can't be read or written.
- `version`: the version the window runs, which [`update`](#update) reports after a restart.
- `zoom`, `font_size` and `ui_font_size` come from the window, not the model
  (`State::window_status`, with the settings files' errors; `docs/settings.md`).

## `do` commands

Arguments follow herdr-app's rules (`src/commands.rs` `validate_args`, `missing`):

- An unknown argument fails: `<command>: unknown argument(s): <names>; valid arguments: <list>`.
- Target ids (`id`, `pane`, `space`, `terminal`, `target`) must be strings:
  `<command>: argument <key> must be a string (or null to omit it)`.
- `null` is the same as leaving the argument out. Arguments that aren't an object fail.
- A required argument that is missing, null or blank fails: `<command> needs <arg>`.
- `name:value` works as in key files: the value fills the first argument, and a number fills
  `index` (`space.select:2`).
- An unknown command fails:
  ``unknown command "<name>": see `horde commands` for the ones it serves``.
- A script is never asked anything. A rename without a name, or a close without `confirmed`,
  fails instead of opening a dialog, as herdr-app does for commands from `do`.
- Edits need the core connection and the target machine's layout. Without them the command fails
  (`Horde is not connected to herdr-core`, or the layout's error) before it changes
  anything.

Success is `{"ok": true}` unless a command below says otherwise.

| Command | Arguments | What it does |
| --- | --- | --- |
| `space.new` | `name?`, `folder?`, `tab?`, `machine?`, `focus?` (`argv`, `task` refused) | Starts a terminal labeled for a new space, then puts the space in the layout and answers `{"space", "tab", "terminal"}`. Its name leaves `ls`'s `recent`. `folder` defaults to the focused terminal's when it's on that machine, else home (another machine's home there). `machine` defaults to this computer, and `""` also means this computer. An unknown machine fails. `focus: false` keeps the shown space and tab; with no space shown, the new one shows. A `focus` that isn't a boolean fails. |
| `space.select` | `id?` or `index?` (1 = first) | Shows the space. A missing one fails: `no such space`. |
| `space.rename` | `id?` (default: shown), `name` | Writes the trimmed name. `""` goes back to the automatic name. |
| `space.close` | `id?` (default: shown), `confirmed` | Without `confirmed: true` it fails: `space.close ends its terminals: pass confirmed: true`. With it, removes the space and ends its terminals. While they end, they still carry the space's `herdr.space` label, but they aren't adopted back into it. |
| `tab.rename` | `id?` (default: shown), `name` | Writes the trimmed name. `""` goes back to the tab's number. |
| `pane.close` | `pane?` (default: focused) | Removes the pane and ends its terminal. A tab's last pane closes the tab. A space's last pane fails as `space.close` without `confirmed` does, which matches herdr-app. A non-pane id fails: `no pane "<id>"`. |
| `agent.focus` | `terminal` | Focuses the terminal's pane, showing its tab and space. A terminal that isn't running fails: `no running terminal "<id>"`. A sub-agent without a pane is peeked instead (`docs/review-and-peek.md`). |
| `terminal.peek` | `terminal` | Peeks at a running terminal: shows it over the window without moving focus. A terminal that isn't running fails: `no running terminal "<id>"`. While the peek is open, `status`'s `overlays` starts with `terminal-peek`, Herdr app's id for it. |
| `layout.switch` | `name?` | `"eli"` or no name succeeds and changes nothing. Any other name fails: `no layout "<name>": Horde has only the "eli" layout`. herdr-app ignores unknown names; Horde reports them. |

`space.new`'s answer arrives once `terminal.run` returns, within the 5 s answer window. If the
terminal fails to start, the answer is the core's error. If the core connection drops first, it
is `the connection to herdr-core dropped`.

## Not served

These are herdr-app commands Eli's tools don't use: `tab.new`, `pane.split`, `terminal.*` (except `terminal.peek`),
`agent.next`/`prev`/`select`, the rest of `layout.*`, `mod.*`, `shot`, `feedback` and the mods'
own `<mod>.<command>`. Each one gets the unknown-command error.

## Status

The window serves the socket. `State::setup` listens on the socket in its state folder before the core link
starts. Each `State::pump` runs the requests that came in through `Control::drain`, carries out
their effects as it does any step's, and sends each later `Effect::Answer` (`space.new`'s) through
`Control::answer`. `on_close` takes the socket away. A window with no home (scenes, `--snap`,
headless tests on `app()`) serves nothing.

Tests:

- `crates/app/tests/suite/window_control.rs` runs the whole app (`live`, headless) on an isolated core
  and an isolated home, and drives every command above with the real binary.
- `crates/app/tests/suite/tool_calls.rs` does the same with each tool's own calls
  ([What each tool calls](#what-each-tool-calls)), one isolated core and home per tool.
- Both share `crates/app/tests/window/`, which bounds every step and reports what a stuck one
  waited on (`docs/plan.md` "Testing rules").
- `crates/app/tests/suite/control.rs` and `crates/model/tests/suite/control.rs` cover the socket, the
  client and each command's rules against the model on a fake core.

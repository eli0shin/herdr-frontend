# The review view and the peek

`research/feature-inventory.md` §13 and §15, as Horde builds them. The model side is
`crates/model/src/review.rs` and `crates/model/src/peek.rs`. The window side is
`crates/app/src/view/peek.rs` plus the peek surface in `State` (`state::PEEK`), and "Review on"
in `crates/app/src/view/machines.rs`. Tests: `crates/model/tests/suite/review.rs` and
`crates/model/tests/suite/peek.rs`, and headless in `crates/app/tests/suite/machines.rs`.

## The review view (`cmd-r`)

This is Eli's `navigator-status.review` (`cfg/mods/navigator-status/review-view.js`). It shows his
review TUI (`review`) as a view of the window.

- **One per machine.** The review is a live terminal with a non-empty `dotfiles.review` label.
  Each machine runs its own.
- **`cmd-r`** focuses the review of the machine this screen reviewed last, showing its tab and
  space (`Model::review_machine`). With no machine reviewed yet, or one the core no longer has,
  it's the shown space's machine. The machine reviewed last is per screen and saved with the view
  (`View::reviewed`, `""` for this computer), so it survives a restart. A press right after a
  start, before the core's machine list has arrived, falls back without forgetting it. On the review, `cmd-r`
  goes back to the terminal it came from, if that terminal still runs. The terminal to go back
  to is per screen and kept in memory only.
- **None running.** A review starts in a new tab named `review`, after the selected tab of a
  space on that machine:
  1. the shown space, when it's on that machine (the tab starts in the focused terminal's
     folder);
  2. else the space last shown on that machine (`View::machine_spaces`, saved with the view);
  3. else that machine's first space;
  4. else a new space in the machine's home folder (on another machine, its core's default).

  In a space that isn't shown, the tab starts in the space's folder; with none, in the
  machine's home folder (on another machine, its core's default). It runs
  `/bin/sh -c 'hc label "$HC_TERMINAL_ID" dotfiles.review=1 >/dev/null 2>&1; review; hc kill "$HC_TERMINAL_ID"'`:
  the terminal labels itself, and it ends when `review` quits. The next press then starts a
  fresh one, and no shell is left behind. As Herdr app's `tab.new` does with any program, the
  command runs inside the login shell (`model::shell`), so `hc` and `review` are on `PATH`. On
  this computer that shell is `$SHELL`; on another machine it is the `$SHELL` there. The review needs to live in a space because it opens
  its Review and Diff tabs in the space and folder it runs in.
- **Its tab is hidden** from the tab bar and the tab keys, the same as an agent's tab
  (`Model::is_hidden_tab`). A review started by hand has no label, so its tab stays an ordinary
  one. The tab bar's end names the review's machine, as it names any shown space's.

### Review on another machine (`ctrl-g /` on the review)

On the review (its pane focused, no peek open), the keys bound to the machine filter open
"Review on" instead (`Model::review_key`); elsewhere they stay the machine filter
(`docs/machines.md`). It works from Eli's key file as it is: no binding is added. The keys help
lists those keys again as "Review on", labelled "on the review", and the which-key popup names
`/` "Review on" after `ctrl-g` while the review has the keyboard.

- **Drawn like the machine filter:** 340 wide, 40 from the top, at most half the window
  (`view::machines::review_view`). "Review on", then this computer and each machine the
  connected core has (`model::review::machine_rows`; temporary ones left out), each with its
  status dot (up, connecting, not working) and "offline" when it isn't up. The machine whose
  review shows has a check, and the cursor starts on it. The cursor's row says "⏎ review". On
  iOS the machines are the ones the connected core relays, and this computer is called by the
  core's machine name.
- **Single choice.** Enter or a click shows that machine's review, starting one there if none
  runs (above), and makes it the machine `cmd-r` opens. From the review, `cmd-r` still goes back
  to the terminal the first review was opened from.
- **Keys:** ↑/↓ or J/K move (wrapping), Enter picks, Esc or Q closes. It has no text field
  (`docs/keys.md` "Modes").

### The tabs review opens

Review opens its Diff and Review tabs with one `hc run`, labeled with its space, a new
`herdr.tab`, the tab's name (`herdr.tab_name`) and `herdr.focus_from=$HC_TERMINAL_ID`, the
Review Queue's terminal (`docs/cli.md`, "Opening a tab"). The tab goes after the selected one,
named.

- **Focus follows the window, not the machine.** A window focuses the new tab only if, when it
  lands, its shown tab is the one holding the Review Queue. Another window, on another tab or on
  a machine you're away from, places the tab and stays where it is. This holds whichever window
  or Herdr app placed the tab, on the desktop and on iOS.
- **Closing goes back to the queue**, however it closes:
  - **Its program quits** (`:qa` in Neovim, the review command ending). The tab leaves, and the
    window goes back to the queue.
  - **It's closed from the window** (`cmd-w`, the close-pane key, `do pane.close`). Ending the
    terminal sends SIGHUP to the whole tab program, and the window goes back to the queue.

Review releases from before these labels find their space with `ls`, then name and focus the tab
with `do tab.rename` and `do agent.focus`, and their tab's program focuses the queue before it
exits. Those calls still work, on the window of review's own machine only.

The window doesn't know these tabs are review's. Any tab a program opens works this way:

- When this screen places a labeled terminal in a new tab of the shown space, it remembers the
  tab shown then as the new tab's opener (`TabView::opener`, saved with the view, so it
  survives a restart). So does a window that focuses the new tab because its shown tab holds
  the terminal `herdr.focus_from` names, whoever placed it.
- Closing the new tab while it is shown goes back to its opener, ahead of the other close rules
  (the nearest tab to the left, the next agent). The opener can be hidden: the review's tab is.
  The review command is often an agent (Pi), and its tab still goes back to the queue.
- With the opener closed or settled, the usual rules apply. So do they for a tab placed in a
  space that wasn't shown, or one another screen placed without focusing it here.
- A `herdr.close_to` label on one of the tab's terminals goes ahead of the opener: closing the
  tab focuses the terminal it names ([`docs/cli.md`](cli.md#opening-a-tab)).

## The peek

The peek is Herdr app's `terminal.peek` plus its shipped `peek` mod (`app/src/window.rs`
`peek_terminal`, `keep_terminal`; `cfg/mods/peek/main.js`). It shows a running terminal over the
window without moving focus.

### Opening and closing it

- **It opens from:**
  - a sub-agent's row in the Agents list;
  - a jump to an agent that has no pane (`agent.next`/`prev`, the numbered rows, the agent-jump
    bar, `agent.focus`);
  - `do terminal.peek {terminal}`;
  - a Cmd-click on a live terminal's address in terminal text.

  A new peek replaces the one that's open, and it closes any open popup or copy mode. A terminal
  that isn't running isn't peeked.
- **The keyboard** goes to the peeked terminal (`Focus::Peek`, element `peek-terminal`), and so
  does Esc, because agents use it. A popup can open over the peek and gives the keyboard back to
  it when it closes. The focused pane stays focused behind the peek, but doesn't draw as focused.
- **Terminal commands follow the keyboard** (`Model::keyboard_terminal`): copy, paste, select
  all, `send:` bindings, pastes, dropped files and copy mode go to the peeked terminal. Copy mode
  (`ctrl-g [`) runs in the peeked terminal's buffer with its bar over the peek; leaving it (or a
  press beside its bar) gives the keyboard back to the peek, which stays open. Closing the peek
  ends copy mode. Find (`cmd-f`) opens the peeked terminal's find bar at the top right of the
  peek's terminal area (`view::find`, under the key `find-bar-@peek`); Escape in it, or its ×,
  gives the keyboard back to the peek, which stays open. A terminal's find bar shows where it's
  in front: over the peek while it's peeked, not over its pane behind as well.
- **The terminal menu.** A right-click in the peek opens the terminal menu for the peeked
  terminal (`Action::PeekMenu`, `model::popups::peek_menu`) at the pointer, without the pane
  items (Rename, Split right, Split down, Zoom, Close pane), as Herdr app's menu mod leaves them
  out for a terminal shown outside a tab. What's left is where its right-clicks go and, for a
  sub-agent, "Send back to \<parent\>". With no pane to take away, sending back takes its place
  labels off and turns `keep` off, as Herdr app's `terminal.park` does. A terminal that sends
  right-clicks to its program gets them there, as in a pane (Shift+right-click still opens the
  menu).
- **The size.** While the peek has the keyboard and the window is in front, the peeked terminal
  is the one in use (`herdr-core-protocol.md` §4). It takes the size of the peek's terminal area,
  then gives it back when the peek closes (FOCUS(0)).
- **Attention.** A peeked agent counts as on screen: what it shows is marked seen while the
  window is in front.
- **It closes on:**
  - its ✕, or a press outside it;
  - "↗ go to" or "↗ keep";
  - a key that closes a tab or pane (`cmd-w`, `ctrl-g q`, …), which closes the peek instead of
    what's behind it, as Herdr app's `run_key` does;
  - its terminal ending.

### The dialog and its bar

The dialog is 80% × 80% of the window, centered over the window dimmed 35%. It uses the popups'
frame (popover color, 1 pt border, radius 8, shadow). A 34 pt bar sits above the terminal and
shows, from left to right:

- **A status glyph** in the status's color. While the terminal works, it cycles through braille
  frames (`⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`), one every 90 ms. Otherwise it is `○` for idle, `●` for done or
  needs-you, and `·` with no status.
- **The program's icon.**
- **A name:** the terminal's name, else its template, else its program's name, else its address.
- **A status word:** working, needs you, finished or idle.
- **"from \<parent\>":** the terminal that started it, by name, else by address.
- **"↗ go to"** focuses the terminal's pane, when it has one.
- **"↗ keep"** gives a terminal with no pane a pane of its own. The new tab goes after the
  selected tab, in a space on the terminal's machine (a pane must stay on its machine): the
  shown space when it's on that machine, else the space of the nearest ancestor that has a pane
  there, else that machine's first space. The button is hidden when the machine has no space.
  Keeping works like Herdr app's `terminal.keep`:
  1. The space is shown.
  2. The terminal is labeled `herdr.space` and `herdr.tab` (bare ids on its machine).
  3. `keep` is set.
  4. Only then does the tab go into the layout, named after the terminal (its name, else its
     program, else its address), and get focus.

  This screen's own adoption leaves the terminal alone while a keep is under way. If the space
  closed in the meantime, the labels come back off and `keep` is turned off, the way parking
  does.
- **✕** closes the peek.

### Terminal addresses

Cmd-click works as in Herdr app's `link_at`. Horde looks only at the soft-wrapped line
under the pointer in the last snapshot (`view::peek::word_at`), not at lines a program broke
itself.

1. **The word** under the pointer is the run of letters, digits, `-`, `_`, `/` and `.` around
   it, without dots at its ends (`terminal::links::word`).
2. **The address** (`model::peek::terminal_address`). A bare word means the machine of the
   terminal that shows it. `machine/address` names another machine. Only a live terminal's
   address counts, so names aren't links.
3. **The click** opens the peek and goes no further: no selection, nothing to the program. A
   Cmd-click that isn't on an address goes on as a plain click.

While Cmd is held, the address under the pointer is underlined the way URLs and paths are
(`docs/research/terminal-rendering.md` §2, "Links"), in a pane and in the peek. The window finds
the word and checks it names a live terminal, then hands the word to the terminal's worker with
the pointer (`terminal::Terminal::hover`). The worker underlines that word ahead of any link
there, the order a Cmd-click follows, for as long as it's still the word under the pointer
(`terminal::links::word`). Moving the pointer, or pressing Cmd again, looks again, so a terminal
that ended stops being underlined.

## Scenes

- `just snap shell-review-on`: "Review on" over this computer's review on the machines core,
  the cursor on devbox.
- `just snap shell-peek`: the agents core peeking the `explore` sub-agent.
- `just snap shell-peek-find`: the same with its find bar open on `sidebar`.
- `just snap shell-peek-menu`: the same with the terminal menu a right-click opens there.

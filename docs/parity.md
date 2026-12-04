# Parity audit against the feature inventory

Ticket 033 checked every **[Eli]** and **[Shipped, used]** item of
`docs/research/feature-inventory.md` §0–§19, its keybinding table (§22) and the regression checks
in its appendix against Horde. This page records the result for each one, with its
evidence.

## How it was checked

- **Side by side, the whole app.** `just e2e` ran Horde and Herdr app 0.1.18 through the
  same 20 scenarios. Each app had its own isolated
  herdr-core with the same seeded content, and its own isolated home (Herdr app got a copy of
  Eli's config, `docs/e2e.md`). In the run on this branch's head (`20261127-095629`), every step
  of both apps ran and was captured. The screenshots, one image per step with Horde on
  the left and Herdr app on the right, are in [`images/parity/`](images/parity/), named
  `<scenario>--<step>.jpg`. Each is the run's two PNGs scaled to 720 px high and joined
  (`magick <frontend.png> -resize x720 ( -size 10x720 xc:#5a5a5a ) ( <herdr-app.png> -resize x720 )
  +append -quality 80`).
- **Headless and isolated-core tests** for what a screenshot can't show: key handling, shared
  labels, the layout document, timing.
- **Terminal rendering against Ghostty**, not Herdr app (`AGENTS.md`). `just ghostty-diff` draws
  the same bytes in Ghostty.app (Eli's settings for `styles`) and in Horde's renderer and
  compares them cell by cell ([Terminal rendering](#terminal-rendering-against-ghostty)).

Verdicts:

- **Pass:** Horde does what the item says.
- **Intentional:** it differs on purpose: one of the scope decisions (`AGENTS.md`,
  `docs/plan.md`), a Herdr app workaround that isn't ported, or a Herdr app limit that is fixed.
- **Fixed:** a gap this ticket closed.
- **Follow-up:** a gap too large for this ticket, filed as its own ticket.
- **Out of scope:** shipped but not something Horde targets (Linux and Windows).

Differences that come from the harness, not from either app:

- The Herdr app window is tiled by AeroSpace (756 × 949 pt), while Horde's opens at
  1200 × 800 pt. Wrapping and the number of rows that fit differ for that reason alone.
- Herdr app names a terminal that never set a title by its address, so the adopted fake worker
  reads "t11" in its Agents list. Horde reads "Pi": an untitled terminal has no title,
  and the program name stands in for it, as the inventory's row-title rule says. Real agents
  always set a title.

## Summary

Every item passes, differs on purpose, or was fixed here, except four gaps filed as their own
tickets, all now done:

- **040** dead-space sweep (§3, and its toast in §8): done (`docs/dead-spaces.md`);
- **041** space names and branches from git checkouts (§3, and the space picker's branch matching): done;
- **042** kitty graphics (§17): done, with its colors in sRGB on purpose;
- **043** the peek's find bar, terminal menu and Cmd-hover address underline (§15, §10): done.

Fixed in this ticket: the lone tab pill (§1), the Agents list's icon colors (§2), the hollow
cursor under popups (§1), `cmd-shift-l` (§1), the picker's spinner and the keys help's header
(§10), and the "Terminal failed to start" toast and the login card (§8).

## §0 Interop contract

| Item | Verdict | Notes |
| --- | --- | --- |
| Layout document: newest write wins, per-screen view state stays local, mod props kept | Pass | |
| Terminal adoption labels: an unknown space or tab is created unnamed, without focus | Pass | [`00-interop--01-adopt-a-labeled-worker`](images/parity/00-interop--01-adopt-a-labeled-worker.jpg): "worker-space" appears in both, the shown space stays |
| App labels `herdr.pinned`, `herdr.right-click`, `herdr.seen` | Pass | |
| Eli's labels: the Neovim bridge, `dotfiles.review`, `dotfiles.pi_pr_watch`, `dotfiles.pi_session`/`pi_shell` | Pass | Horde never reads or writes the Pi resume labels |
| App-local shared state | Intentional | The keys that apply here (`space.colors`, `agents.sort`, `dotfiles.agents.order`, `dotfiles.agents.hidden-machines`, the sidebar's width and shown state) live in Horde's own `shared.json`, never Herdr app's (`AGENTS.md`, `docs/sidebar.md`). `layout`, `workspace.panels`, `frame.welcomed` and `dotfiles.agents.jumping` have nothing to configure here: there is one layout, no panels, no welcome frame, and the jump bar isn't stamped |
| CLI surface tools drive (`ls | do | status`) | Pass | Both apps' CLIs take `space.new {focus:false}`, `space.rename` and `tab.rename`. The selection file: `docs/cli.md` "Frontend selection" (ticket 035) |

## §1 Window chrome and layout regions

| Item | Verdict | Notes |
| --- | --- | --- |
| No system title bar; the tab bar and the sidebar's top row drag the window and double-click zooms | Intentional | Borderless, no title bar band; the drag rows drag it (controls keep their presses); every screenshot. A double click there does nothing : macOS's zoom fills the display's visible frame, under AeroSpace's bar and over its layout, and Ghostty's borderless window has no title bar to double-click |
| No macOS traffic lights | Intentional | None at all. Herdr app parks them at x = −80 because it can't hide them; that workaround isn't ported (`AGENTS.md`). The tab bar keeps its 10 pt inset |
| Bare panes, a 1 px border-colored gap between splits only, focus shown by the cursor | Pass | [`01-window-chrome--01-split-tab`](images/parity/01-window-chrome--01-split-tab.jpg) |
| No status bar row | Pass | Terminals reach the window's bottom in every screenshot |
| Sidebar lists agents only; `cmd-b` / `ctrl-g b`; no dividers; drag 200–600 | Pass | [`01-window-chrome--02-hide-the-sidebar`](images/parity/01-window-chrome--02-hide-the-sidebar.jpg) |
| 38 px rows, 6 above the 29 px tabs and 3 below | Pass | |
| A lone tab's pill | Fixed | A space with one shown tab drew its pill across the whole strip (Rune's scroll viewport made the lone pill its full-width content). The pills now sit in a row of their own; compare [`01-window-chrome--00-start`](images/parity/01-window-chrome--00-start.jpg) |
| Window state persists; `ctrl-g d` closes the window, terminals keep running | Pass | `window.json` keeps the size and position the window closed at, and a place mostly off every display (AeroSpace's parking corner, a display that's gone) reopens centered. It never reopens zoomed or full screen; under a tiling window manager the tiler sizes it, and on Linux the window keeps no place of its own; `window.close` is , and core keeps the terminals |
| Terminal grid centering | Fixed | Herdr centers the grid, leaving part of a row above and below. The leftover now goes above the grid, so the bottom row sits on the pane's bottom edge, and split panes are whole cells wide and tall, so only the panes at the window's right and top edges have any. When the top panes' leftover is close to a whole row, the tab bar and the sidebar's top row lend up to 6 pt of their padding (never the tabs) and those panes get the row: rows round to the nearest count, columns still round down ([before and after](images/terminal-rounds-to-nearest-row.png)). In a nested split, a pane beside one split again the same way keeps that split's 1 pt gaps |
| Escape hatch `ctrl-alt-shift-escape` | Pass | There are no layouts to set aside |
| Layout switch `cmd-shift-l` | Fixed | It showed a "Not yet" toast. `eli` is the only layout, so it now stays on `eli` quietly, as `do layout.switch` does |
| Cursor while a popup has the keyboard | Fixed | The focused pane kept a solid cursor under popups and dialogs; Herdr app draws it hollow, as Ghostty draws an unfocused surface. Now hollow until the popup closes; compare [`07-agent-navigation--05-jump-bar`](images/parity/07-agent-navigation--05-jump-bar.jpg) |

## §2 Look: theme, fonts, settings

| Item | Verdict | Notes |
| --- | --- | --- |
| Arctic theme | Pass | the canvas reads (30, 30, 30) = `#1e1e1e` in both apps' screenshots |
| Settings (zoom 1.1, 17 pt, ligatures off, metrics 1.0, minimum contrast 1, no scrollbars, dark; `copy_on_select`, OSC 52, `option_as_alt` at their defaults) | Pass | `docs/settings.md` defaults. Sounds and telemetry don't exist |
| Fonts with corrected weights | Intentional | The installed Operator Mono's Book, Bold and italics, each style its own face, found as Ghostty finds them (ticket 039, `docs/settings.md` "Fonts"). Herdr app's prepared "Operator Mono Book Herdr" family is its workaround and isn't used. Herdr app's terminal text looks a little heavier in the screenshots; the reference is Ghostty ([below](#terminal-rendering-against-ghostty)). The panels draw in Operator Mono Medium, which gives them the weight of Herdr app's font-smoothed Book (`docs/settings.md` "Why the panels are Medium") |
| Program look: Pi purple, Neovim's full-color logo, tab bar glyphs in the program's color | Pass | The e2e screenshots' tab pills |
| Agents list icons | Intentional | The Agents list, the PR finder and the peek draw a one-color glyph in the program's color, as the tab bar does (Pi purple). `eli-agents`, `pr-finder` and `peek` draw them in the foreground; Eli prefers the purple Pi. Compare [`06-agents-list--00-start`](images/parity/06-agents-list--00-start.jpg) |
| Chrome sizes at the same zoom | Fixed | Zoom and the panels' 13 pt text were already Herdr app's, but tab pills drew 2 pt narrower and Agents rows 2 pt shorter (Eli's v0.1.1 feedback): GPUI's 1 pt border takes room in an auto-sized box, and a Rune border takes none unless it's set to. The pills' and rows' borders now take room, so both measure as Herdr app's: a 51 pt row at zoom 1 |
| Zoom keys | Pass | [`02-look--01-zoom-in`](images/parity/02-look--01-zoom-in.jpg) |
| Settings window | Intentional | Horde is set up by files: `cmd-,` lists them and opens one in the editor (`docs/popups.md`), and the Machines dialog covers Settings → Machines (§9). [`02-look--03-settings`](images/parity/02-look--03-settings.jpg) |
| Preferences applied without a restart | Pass | Whoever writes the files, the window follows (`docs/settings.md` "Live reload") |

## §3 Spaces

| Item | Verdict | Notes |
| --- | --- | --- |
| Space model: one machine each, order, rename to "" goes back, last tab closes the space | Pass | |
| An unnamed space is called after its first terminal's repo | Pass (041) | Its first terminal's git checkout top, looked up over `machine.exec` on its machine (`docs/popups.md`) |
| Space picker (`ctrl-g s`) | Pass | [`03-spaces--04-space-picker`](images/parity/03-spaces--04-space-picker.jpg). A space's git branch matches too (041) |
| Select by number `ctrl-1…9` | Pass | [`03-spaces--02-ctrl-3-selects-space-3`](images/parity/03-spaces--02-ctrl-3-selects-space-3.jpg) |
| Next/previous space | Pass | [`03-spaces--03-next-space`](images/parity/03-spaces--03-next-space.jpg) |
| Rename space `shift-f2` | Pass | |
| Close space `ctrl-g x` asks first | Pass | [`03-spaces--08-ask-before-closing-a-space`](images/parity/03-spaces--08-ask-before-closing-a-space.jpg) |
| Space colors | Pass | The picker's avatars ([`10-pickers--01-tab-picker`](images/parity/10-pickers--01-tab-picker.jpg)) |
| Close spaces whose folder was deleted | Pass | Built in 040 (`docs/dead-spaces.md`), with the mod's current rule: only a working agent keeps a space |
| `repos` integration | Pass | `ls` reports each space's folder |

## §4 Tabs

| Item | Verdict | Notes |
| --- | --- | --- |
| Tab bar: 29 px pills, radius 7, 12.8 px, ≤ 170 px, icon, spinner, dot, " Z", × on the active one, scrolls | Pass | [`05-panes--05-zoom`](images/parity/05-panes--05-zoom.jpg) |
| Agents' tabs stay out of the bar (the review's too) | Pass | [`06-agents-list--03-pi-needs-you`](images/parity/06-agents-list--03-pi-needs-you.jpg) |
| Unnamed tabs numbered among the shown tabs | Pass | |
| Tab names from Pi | Pass | |
| Mouse on tabs | Pass | The wheel scrolls the bar sideways instead of stepping tabs (Eli's call) |
| Machine label at the bar's end | Pass | every screenshot ("This computer") |
| No Files/Changes buttons | Pass | none exist |
| Window buttons where the OS draws none | Out of scope | macOS only (`AGENTS.md`) |
| Numbered tabs skip hidden tabs | Pass | [`04-tabs--05-tab-1-by-number`](images/parity/04-tabs--05-tab-1-by-number.jpg) |
| Next/previous tab skips hidden and settled tabs; on an agent's tab it walks the Agents list | Pass | [`04-tabs--02-next-tab`](images/parity/04-tabs--02-next-tab.jpg) |
| Focus after closing a tab | Pass | |
| Jump list `ctrl-g o` / `ctrl-g i` | Pass | |
| Tab commands (`cmd-t`, `cmd-w`, `f2`; closing the last tab asks) | Pass | [`04-tabs--04-new-tab`](images/parity/04-tabs--04-new-tab.jpg), [`04-tabs--07-rename-prompt`](images/parity/04-tabs--07-rename-prompt.jpg) |
| Lone pill | Fixed | see §1 |

## §5 Panes, splits and zoom

| Item | Verdict | Notes |
| --- | --- | --- |
| Split right/down, on the pane's machine | Pass | [`05-panes--04-split-right`](images/parity/05-panes--04-split-right.jpg) |
| Close pane | Pass | [`05-panes--08-close-w2`](images/parity/05-panes--08-close-w2.jpg) |
| Zoom (`cmd-shift-enter`) | Pass | [`05-panes--05-zoom`](images/parity/05-panes--05-zoom.jpg), [`05-panes--06-unzoom`](images/parity/05-panes--06-unzoom.jpg) |
| Focus by direction | Pass | [`05-panes--03-focus-down`](images/parity/05-panes--03-focus-down.jpg) |
| Neovim-aware Ctrl+H/J/K/L | Pass | |
| Swap | Pass | |
| Resize from the keyboard | Intentional | Herdr moves the divider 40 px. Horde moves it 5 columns across or 2 rows down, whole cells of the terminal, as Eli asked for bigger steps that keep panes on cell edges; [`05-panes--07-resize`](images/parity/05-panes--07-resize.jpg) |
| Drag to rearrange | Pass | |
| Drag dividers | Pass | |
| Pane rename | Pass | |

## §6 Agents list

| Item | Verdict | Notes |
| --- | --- | --- |
| Header row: "Agents", the machine button ("N hidden"), the sort button | Pass | |
| Sort menu | Pass | |
| Sections: Pinned, Needs you / Done / Working / Idle with counts, or space headers | Pass | [`06-agents-list--03-pi-needs-you`](images/parity/06-agents-list--03-pi-needs-you.jpg) |
| Clicking a header folds it | Intentional | Headers never fold: Eli folds them by accident (`docs/plan.md` decision). |
| Rank (parents take sub-agents' and workers' rank) | Pass | [`08-attention--04-done-needs-you`](images/parity/08-attention--04-done-needs-you.jpg) (a done Pi under Needs you because its sub-agent is blocked, in both) |
| A viewed done agent stays in Done until you leave | Pass | |
| Row layout (two lines, live edge, focused wash and outline) | Pass | [`06-agents-list--04-look-at-done`](images/parity/06-agents-list--04-look-at-done.jpg) |
| Status marks | Pass | spinner, "!" pill, dot and ring match in every e2e sidebar |
| Row title | Pass | |
| Times survive restarts, 30 s refresh | Pass | `agents.json` in the state folder |
| Sub-agents nest, peek on click, fold | Pass | |
| Pi orchestrator and worker nesting | Pass | |
| Jump labels on every row | Pass | [`07-agent-navigation--05-jump-bar`](images/parity/07-agent-navigation--05-jump-bar.jpg) |
| Published order | Pass | |
| Machine filter applied | Pass | |
| Empty states | Pass | |
| Click a row focuses its pane | Pass | |
| Old local pins carried over | Intentional | Those pins live in Herdr app's mod storage, which Horde never reads. Pins are the core's `herdr.pinned` label |
| Icons in the foreground | Fixed | see §2 |
| Status change moves the row | Pass | [`06-agents-list--02-idle-starts-working`](images/parity/06-agents-list--02-idle-starts-working.jpg) |

## §7 Agent navigation and jump

| Item | Verdict | Notes |
| --- | --- | --- |
| Next/previous agent in the published order | Pass | [`07-agent-navigation--01-next-agent`](images/parity/07-agent-navigation--01-next-agent.jpg). From a terminal that isn't an agent it goes to the first agent (Herdr app lands on the second; `docs/sidebar.md`) |
| Numbered agents `ctrl-g shift-1…0` | Pass | [`07-agent-navigation--04-agent-2`](images/parity/07-agent-navigation--04-agent-2.jpg) |
| Agent jump `ctrl-;` | Pass | [`07-agent-navigation--08-jump-bar-shows-the-sidebar`](images/parity/07-agent-navigation--08-jump-bar-shows-the-sidebar.jpg), [`07-agent-navigation--09-jump-to-row-1-the-sidebar-hides-again`](images/parity/07-agent-navigation--09-jump-to-row-1-the-sidebar-hides-again.jpg) |
| `agent.focus` shows sub-agents | Pass | |

## §8 Agent status, attention and toasts

| Item | Verdict | Notes |
| --- | --- | --- |
| Attention rule | Pass | [`08-attention--03-explore-needs-you`](images/parity/08-attention--03-explore-needs-you.jpg) (a sub-agent alerts in neither) |
| What an alert does: toast "<name> needs you" / "finished", "<space> / <tab>", click focuses | Pass | [`08-attention--02-pi-finishes`](images/parity/08-attention--02-pi-finishes.jpg), [`08-attention--04-done-needs-you`](images/parity/08-attention--04-done-needs-you.jpg). Never a sound, never a native notification (`AGENTS.md`) |
| Done becomes idle on any client | Pass | [`08-attention--05-go-to-pi`](images/parity/08-attention--05-go-to-pi.jpg) |
| Toasts: 340 × 72, bottom right 16 in, 8 gaps, 5 s / 8 s, level dot, click runs and dismisses | Pass | the cards measure 358 window points wide in both apps' screenshots (340 × zoom) |
| The login card: "<m> needs a login: run", the command and Copy | Fixed | Missing before. A new space, tab or split on a machine that needs a login now shows the card, and Copy copies the command and leaves the card up |
| Notes about agents on hidden machines close at once | Pass | |
| Other toasts: Neovim navigation failed, copy mode without a terminal, terminal failed to start | Fixed | "Terminal failed to start" was missing: a terminal this window started that exits non-zero within 2 s now says so with its last lines |
| What "Terminal failed to start" says | Intentional | "Exit code 127 · <its last lines>" on one line. Herdr app puts the lines below "Exit code 127", and `eli-toast` shows a body's first line only, so Eli's card reads just "Exit code 127". The program's own last words are what says why it failed |
| Other toasts: edits moved to `<name>-edited`, layout needs missing mods, core update failed, `set-shared` misuse | Intentional | Horde has no layout or mod files, doesn't update herdr-core, and serves no `set-shared` |
| Other toasts: dead space closed | Pass | "Closed space <name>", "Its folder no longer exists: <folder>" |

## §9 Machines

| Item | Verdict | Notes |
| --- | --- | --- |
| Remote spaces | Pass | |
| Which machine is shown (the tab bar's end) | Pass | |
| Agents' machine on line 2 | Pass | |
| Machine filter popup | Pass | [`09-machines--01-machine-filter`](images/parity/09-machines--01-machine-filter.jpg), [`09-machines--02-hide-this-computer`](images/parity/09-machines--02-hide-this-computer.jpg). The header button opens it where `ctrl-g /` does (Herdr app: a 280 × 260 popup under the button); `docs/machines.md` |
| Remote-aware features | Pass | Neovim, links, new space and review run on the pane's machine; the PR finder and toasts honor the filter (§6, §8) |
| Machine management | Intentional | A Machines dialog and an add dialog instead of Settings → Machines; [`09-machines--05-machines-dialog`](images/parity/09-machines--05-machines-dialog.jpg). `docs/machines.md` lists the differences |

## §10 Pickers, palette, prompt, confirm, menus, help

| Item | Verdict | Notes |
| --- | --- | --- |
| Tab/agent picker `cmd-p` | Pass | [`10-pickers--01-tab-picker`](images/parity/10-pickers--01-tab-picker.jpg). It filters with Eli's matching, not Herdr app's substring filter (`docs/popups.md`) |
| The picker's working spinner | Fixed | It was a static ◐; the shipped picker spins one |
| Command palette | Pass | [`10-pickers--03-command-palette`](images/parity/10-pickers--03-command-palette.jpg), [`10-pickers--04-type-in-the-palette`](images/parity/10-pickers--04-type-in-the-palette.jpg) |
| The palette's key hints and entries | Intentional | Each row, like each menu item, shows the command's prefix key when it has one (New tab: `ctrl-g t`, Rename tab: `ctrl-g r`), else its other key. Herdr app shows the alphabetically first one (`cmd-t`), a side effect of the map its keys come from. The palette also lists Eli's own commands (the jump list, copy mode, agent jump, review), which Herdr app's palette doesn't list, and has no "reset to the default keys" command |
| Lists scroll, the cursor stays | Intentional | The palette and pickers are one flat scroll list; the wheel scrolls it and never moves the cursor, a list that fits doesn't scroll, and a moved cursor's row is revealed. Eli's space-picker, new-space and PR-finder mods drew a window of rows with "↑ N more" / "↓ N more" and no wheel; Horde scrolls instead |
| Prompt dialog | Pass | [`04-tabs--07-rename-prompt`](images/parity/04-tabs--07-rename-prompt.jpg) |
| Confirm dialog | Pass | |
| Tab menu | Pass | |
| Terminal menu | Pass | Inside the peek, without the pane items (043, §15) |
| Keys help | Pass, Intentional, Fixed | [`10-pickers--06-keys-help`](images/parity/10-pickers--06-keys-help.jpg). The header now reads "Keybinds" and Esc over the field, as the help mod's does (fixed). Rows show each command's title with its keys instead of raw command words, which fixes the limit the inventory notes (intentional) |
| Welcome / What's new / Feedback frames | Intentional | Herdr app's product frames (its onboarding, release notes and feedback channel). Horde has none |

## §11 New space

| Item | Verdict | Notes |
| --- | --- | --- |
| New space in a picked folder (`cmd-n`, `ctrl-g ctrl-s`) | Pass | [`11-new-space--01-new-space-picker`](images/parity/11-new-space--01-new-space-picker.jpg) (the same folders, in the same order), [`11-new-space--02-type-a-path`](images/parity/11-new-space--02-type-a-path.jpg) |

## §12 PR finder

| Item | Verdict | Notes |
| --- | --- | --- |
| Which agent owns this PR (`ctrl-g f`) | Pass | [`12-pr-finder--02-type-a-pr-number`](images/parity/12-pr-finder--02-type-a-pr-number.jpg) |

## §13 Review view

| Item | Verdict | Notes |
| --- | --- | --- |
| `cmd-r` focuses this machine's review, starts one when none runs, goes back | Pass | [`13-review--01-review`](images/parity/13-review--01-review.jpg) (the real `review` running in both, its tab hidden), [`13-review--02-back`](images/parity/13-review--02-back.jpg) |

§14 (Files and Changes panels) is shipped but unused, so there's nothing to check: there are no
panel buttons ([`14-panels--01-a-shell-tab`](images/parity/14-panels--01-a-shell-tab.jpg)).

## §15 Peek

| Item | Verdict | Notes |
| --- | --- | --- |
| Peek a terminal: 80% × 80% over a dimmed window, the 34 px bar, go to, keep, ✕, Esc to the terminal | Pass | [`15-peek--01-peek-explore`](images/parity/15-peek--01-peek-explore.jpg) (the window behind reads (19, 19, 19) in Herdr app and (20, 20, 20) here: dimmed 35% in both) |
| Find bar, terminal menu and the Cmd-hover underline inside the peek | Pass (043) | The find bar and the menu without the pane items open in the peek. Cmd-hover underlines a live terminal's address ahead of a link, in panes and in the peek |

## §16 Copy mode

| Item | Verdict | Notes |
| --- | --- | --- |
| Keyboard copy mode (`ctrl-g [`): bar, motions, selections, yank, leave | Pass | [`16-copy-mode--03-copy-mode`](images/parity/16-copy-mode--03-copy-mode.jpg) to [`16-copy-mode--11-leave`](images/parity/16-copy-mode--11-leave.jpg) |
| The mod's limits (no word motions, no search, `^`/`$` tricks, no history on the alternate screen) | Intentional | Lifted: Horde owns the buffer, so copy mode has Vim's words, search, marks, text objects and blocks (`docs/keys.md` "Modes") |

## §17 Terminal behavior

| Item | Verdict | Notes |
| --- | --- | --- |
| Search (`cmd-f`) over screen and scrollback, per-terminal query | Pass | [`17-terminal--05-find-a-word-in-the-screen-and-scrollback`](images/parity/17-terminal--05-find-a-word-in-the-screen-and-scrollback.jpg) |
| Copy/paste: `cmd-c`, `cmd-v`/`ctrl-v`, files paste as dropped, images, `ctrl-shift-v`, copy on select | Pass | |
| Editing keys sent as bytes | Pass | |
| Mouse: drag past the edge scrolls, Shift+click extends, tracked mouse, right-click per label, no scrollbars | Pass | |
| The wheel scrolls the pane under the pointer, without focusing it, the window in the background too | Pass | Was a regression from Herdr app: only the focused pane of the window in front passed the wheel to its program. |
| Links: Cmd-click URLs, paths through nvim-links, addresses peek | Pass | Plain clicks on another machine's links open here |
| File links open in Neovim (local and remote) | Pass | |
| OSC 52 writes (≤ 1 MiB, reads never), `minimum_contrast`, drag and drop (remote: copied there) | Pass | |
| Kitty graphics | Pass, Intentional | Drawn as Ghostty draws them (ticket 042, `docs/research/terminal-rendering.md` §2 "Kitty graphics"). `just ghostty-diff images` puts every image on Ghostty's pixels. Intentional: pixels show as sRGB, as kitty shows them and as Ghostty intends; Ghostty.app shows them as Display P3 values, so saturated images look more vivid there (`docs/research/renderer-gates.md` "Kitty graphics") |
| Select all (palette) | Pass | [`17-terminal--09-select-all`](images/parity/17-terminal--09-select-all.jpg). Ghostty's select all ends at the last cell with text, the prompt row included. Herdr app's selection stops a row short in the screenshot |

## §18 Session continuity and naming

| Item | Verdict | Notes |
| --- | --- | --- |
| Pi resumes after a reboot: a reopened terminal is the same address with its labels, and 7501/DA aren't answered in a way that breaks Pi | Pass | Panes follow addresses. The renderer leaves OSC 7501 queries to herdr-core: libghostty-vt never answers them. Replies the core confirms go as AUTOMATIC_INPUT. OSC 7577 resume reports are herdr-core's: the viewer draws, answers and raises nothing for them and `hc` never inherits a token. Pi comes back by itself with Pi 1.7.0 and the herdr-core release after 0.1.22 ([`osc-7577.md`](research/osc-7577.md)) |
| Tab names follow Pi session names (`do tab.rename`) | Pass | [`18-session--02-pi-names-the-tab`](images/parity/18-session--02-pi-names-the-tab.jpg) |
| Kept terminals: new panes are `keep: true`, closing a pane ends its terminal | Pass | |

## §19 Housekeeping state

| Item | Verdict | Notes |
| --- | --- | --- |
| Mod storage: the Agents list's times and pins, the tab bar's panel memory | Intentional | Times are in `agents.json` in Horde's state folder (§6). Pins are core labels. There are no panels to remember |
| Layout clicks persist: the sidebar's shown state and width survive restarts | Pass | |
| `view.json`: space, tab, pane, zoom, settled tabs, recent spaces, seen attention | Pass | [`19-housekeeping--03-restart`](images/parity/19-housekeeping--03-restart.jpg) (both reopen on the blocked agent's tab) |

## §22 Keybinding table

Every binding in the table is in Horde's default key file, which is Eli's `keys.json`
verbatim, and each key's action is covered by its section above, as are the keys inside Eli's
popups (§22 "Keys inside Eli's popups"). The mouse gestures are the §4, §5, §6 and §17 rows. Two
keys behave differently:

- `cmd-h` and `cmd-alt-h` hide the app through macOS's app menu, which takes them before the
  window does. The window's own `app.hide` would say "Not yet", but no key or palette entry
  reaches it.
- `cmd-shift-l` stays on `eli` (§1).

## Appendix: Eli's regression checks

Each check in `~/.dotfiles/tests/` has its cases covered by Horde's own tests. The checks that
test copies of mod files staying identical, or key file entries, have nothing to port: Horde has
one copy of each rule, and its default key file is Eli's. `hc-pi-resume.sh` is herdr-core's and
fish's, not Horde's (§18); OSC 7577 replaces it once Pi 1.7.0 and the herdr-core release after
0.1.22 are installed ([`osc-7577.md`](research/osc-7577.md)). `herdr-font-preparation.py` and
`herdr-app-font.swift` aren't ported: the prepared fonts are Herdr app's workaround.

## Terminal rendering against Ghostty

`just ghostty-diff` on this branch (Ghostty.app 1.4.0; `colors`, `boxes`, `nvim` and
`nvim-checklist` in JetBrains Mono 14 pt, `styles` in Eli's Operator Mono Book at 18.7 pt with
its Bold and italics). Backgrounds are identical in every screen, and text sits within a quarter
of a device pixel of Ghostty's with the same ink weight:

| Screen | Cells | Identical | Pixels differing | > 64 of 255 | Mean abs diff | Ink weight (ours / Ghostty) |
| --- | --- | --- | --- | --- | --- | --- |
| colors | 9027 | 8267 | 3.39% | 0.00% | 0.08 | 1.000 |
| boxes | 9027 | 8735 | 0.39% | 0.00% | 0.03 | 1.001 |
| nvim | 9027 | 6545 | 9.16% | 0.00% | 0.35 | 1.000 |
| nvim-checklist | 9027 | 8368 | 2.30% | 0.00% | 0.08 | 1.000 |
| styles | 6048 | 5219 | 1.63% | 0.00% | 0.33 | 0.999 |

The differing pixels are anti-aliasing at glyph edges: under 0.01% of them differ by more than a
quarter of the range, and the text's centroid moves at most 0.21 px
(`docs/research/renderer-gates.md` explains where the rest comes from). Herdr app's heavier text in the e2e screenshots is its prepared font
family (§2), not a renderer difference to match.

The `images` screen (ticket 042, `kitten icat` in each layer) places every image on the same
pixels as Ghostty. Its colors differ on purpose: Ghostty shows image pixels as Display P3 values,
Horde as sRGB (`docs/research/renderer-gates.md` "Kitty graphics").

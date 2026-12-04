# Keys: the keymap, the key file and the keys help

Horde has one keymap and one mode machine (`docs/plan.md`). The keymap is data in
`crates/model` (`keys.rs`), and the model's `Mode` holds the sequence, popup or copy mode in
progress. The app turns each Rune key event into a press and steps the model with it.

## The key file

`keys.json` sits in Horde's config folder (`$XDG_CONFIG_HOME/horde`, else
`~/.config/horde`; `docs/settings.md` "Config and state"). It uses the format of Eli's
Herdr app `keys.json`, and the default file is that file verbatim (`crates/model/src/keys.json`,
the table of `research/feature-inventory.md` §22). On Linux the default is
`crates/model/src/keys-linux.json`: the same file with Ghostty's Linux keys beside it
([On Linux](#on-linux)).

```json
{
  "global":        { "cmd-t": "tab.new", "ctrl-g s": "mod.open:space-picker" },
  "layout:eli":    { "ctrl-h": "navigator-status.left" },
  "terminal":      { "alt-left": "send:\u001bb", "ctrl-h": "terminal" },
  "popup":         { "ctrl-j": "popup.down" },
  "mod:copy-mode": { "escape": "copy-mode.escape" }
}
```

- **Sections** are key contexts. `global` holds the base bindings. `layout:eli` wins over
  `global`. `terminal` applies while a terminal pane has the keyboard and wins over both. `popup`
  applies while a popup or dialog is open, and is read before the popup's own keys. `copy` (or
  Eli's `mod:copy-mode`) applies in copy mode, before copy mode's own keys. The app skips other
  `layout:<name>` and `mod:<name>` sections, which belong to layouts and mods Horde
  doesn't have. Any other section name is an error.
- **Keys** use Eli's syntax: modifiers `cmd` (⌘), `ctrl`, `alt` and `shift` joined to the key by
  `-`, and a sequence separated by spaces (`ctrl-g shift-q`: press Ctrl+G, release, then
  Shift+Q). A shifted key matches when written either way: `ctrl-g shift-1` and `ctrl-g !`, or
  `cmd-shift-]` and `cmd-}`. Popups and copy mode take single keys only.
- **Actions** are command names (`model::Action::parse`, including Herdr app's names such as
  `navigator-status.tab-next` and `mod.open:picker`) or `send:<text>`. The action `"terminal"`
  passes the key to the program over a less specific binding. It takes a single key, outside
  popups and copy mode.
- The file is the whole keymap, as Herdr app's is: a key it leaves out is unbound.
- `ctrl-alt-shift-escape` is built in and can't be bound. It works in every mode and sets the
  file aside as `keys.json.reset-<seconds>`, then writes the defaults in its place.

### Live reload

A background thread (`crates/app/src/keyfile.rs`) reads the file every 500 ms and parses each
new text off the UI thread. A good file replaces the keymap at once. A bad file keeps the last
good keys. Its problems, every one with its section and key, go to an error toast and to
`keys.error` in the state folder, which is removed once the file is good again. A text that doesn't
parse counts as bad only after it stays the same for another look, so the app doesn't report a
half-saved file. At start, a config folder without a key file gets the defaults written to it.
That and the escape hatch above are the only writes the app makes in the config folder.

## On Linux

`cmd` is Super, the key in ⌘'s place, and `ctrl` is the Control key, so one `keys.json` means
the same keys on both machines (`chord::command`). Rune reports Ctrl as its `cmd` on Linux (its
primary shortcut key). The app reads Super for `cmd` instead.

Omarchy keeps most Super chords for itself, so they never reach the window
(`docs/research/linux.md` "Keys"). The Linux default file adds, beside Eli's keys, the Ghostty
Linux keys Eli's Linux Ghostty runs, for the actions only those Super chords reach
(`model::keys::LINUX_ADDITIONS`):

| Keys | Action | macOS key |
| --- | --- | --- |
| `ctrl-shift-t`, `ctrl-shift-w` | New tab, close tab | `cmd-t`, `cmd-w` |
| `ctrl-shift-o`, `ctrl-shift-e` | Split right, split down | `cmd-d`, `cmd-shift-d` |
| `ctrl-alt-<arrow>` | Pane focus | `cmd-alt-<arrow>` |
| `ctrl-shift-enter` | Pane zoom | `cmd-shift-enter` |
| `ctrl-shift-p` | Palette | `cmd-shift-p` |
| `ctrl-,` | Settings | `cmd-,` |
| `ctrl-=`, `ctrl-+`, `ctrl--`, `ctrl-0` | Zoom in, out, reset | `cmd-=`, `cmd-+`, `cmd--`, `cmd-0` |
| `ctrl-shift-f` (terminal) | Search | `cmd-f` |
| `ctrl-shift-c`, `ctrl-insert` (terminal and copy mode) | Copy | `cmd-c` |

Omarchy's Super+C sends a window tagged `terminal` Ctrl+Insert (Ctrl+Shift+C on Omarchy 4.5),
which copies; README "With Hyprland" has the rule that tags it. Eli's Super+V sends Ctrl+V, which
pastes (`ctrl-v`), and `ctrl-shift-v` stays the image paste. The picker, help and pane swap stay
on the `ctrl-g` sequences.

## How a key travels

1. `chord::press` names the key by what it types with no modifiers (`Tx::key_base`). When Shift
   changed the character, the press carries that spelling too. A headless key with no base
   counts a shifted US symbol as its key.
2. While something has focus, the window root's `on_key_preview` (`State::preview_key`) steps
   the model with the press, before the focused pane sees the key. The terminal context applies
   when the focused element is a pane.
3. While nothing has focus, previews don't run. `AppSpec::on_key` (`State::on_key`) steps the
   model instead, and types an unused key into the model's focused pane. Keys a focused element
   passed on reach `AppSpec::on_key` with `tx.focused()` set and go nowhere, so no key is
   matched twice.
4. When the model uses a key (`Effects::handled`), nothing else gets it. Otherwise the focused
   pane's `on_key` types it.

## On the review

While the review has the keyboard (its pane focused, no peek open), a key bound to the machine
filter (`popup.agent-machines`, Eli's `ctrl-g /`) opens "Review on" instead: which machine's
review shows (`docs/review-and-peek.md` "Review on another machine"). The rule is the model's
(`Model::review_key`), not a key file section, so Eli's key file needs no new binding; elsewhere
the key stays the machine filter. The keys help lists it as "Review on", labelled "on the
review", and the which-key popup titles the key "Review on" while the review has the keyboard.
`popup.review-on` names the dropdown in a key file, as any popup's name does.

## Modes

- **Prefix.** A key that starts longer bindings waits for the next one however long it takes:
  there is no timeout. The sequence runs, or is dropped (an unbound sequence is swallowed whole).
  Esc cancels it and goes no further, so it never reaches the terminal. An unbound Backspace goes
  back a level (out of the prefix from its first key). The which-key popup shows the keys that can
  follow it, in the frame the prefix lands ([Which key](#which-key)).
- **Popup.** The file's `popup` keys come first, then the popup's own keys (§22 "Keys inside
  Eli's popups"), then one-key global bindings. `tab.close` and `pane.close` close the popup
  instead. Lists read ↑/↓, Ctrl+P/N, Page Up/Down (ten rows, `popup.page_up` and
  `popup.page_down`), Enter and Esc; the picker also Ctrl+D. A context menu (the tab menu, the
  terminal menu, a machine's menu) reads ↑ and ↓ (wrapping), Enter and Esc, and holds every other
  key; prompts and confirm dialogs read Enter and Esc. What each popup lists is `docs/popups.md`.
- **H/J/K/L in a popup without a text field.** The settings dialog, the Machines dialog, the
  machine filter, "Review on", the sort menu, the context menus and the confirm dialog have no
  field, so plain H, J, K and L stand for ←, ↓, ↑ and → there and do what that popup's arrow does
  (`model::mode::popup_key`, one place for all of them): J and K move the cursor, wrapping as ↓
  and ↑ do. No popup reads ← or → yet, so H and L do nothing, and the confirm dialog reads no
  arrow, so none of the four does anything there. A popup with a field (the palette, the pickers,
  the keys help, the add-a-machine dialog, the prompt) types the letters into it. The agent-jump
  bar takes them as labels. With Shift, Ctrl, Cmd or Alt they are other keys. The key file's
  `popup` section still comes first.
- **Copy** (`ctrl-g [`). The file's `copy` keys come first, then Cmd+C (copy and leave), then
  copy mode's Vim grammar (`crates/copy-mode`, `model::mode::vim_key`), then one-key global
  bindings for keys the grammar doesn't read (Cmd and Alt chords, Ctrl-H/J/K/L). `tab.close` and
  `pane.close` leave copy mode instead. A key the file binds to `copy_mode.<name>` stands for the
  keys that name (`copy_mode.top` is `g g`, `copy_mode.yank` is Enter). Copy mode holds the
  keyboard: no key reaches the program. The keys:

  | Keys | What |
  | --- | --- |
  | `h` `j` `k` `l`, arrows, Backspace, Ctrl-N/P, with a count (`5j`) | Cells and rows; `j`/`k` keep the column |
  | `w` `b` `e` `ge`, `W` `B` `E` `gE` | Words (Vim's character classes), across soft wraps |
  | `0` / Home, `^`, `$` / End, `\|`, `+`, `-` | The row's start, first text, last text; a column; the next or previous row's first text |
  | `gg`, `G`, `5G`, `50%` | The top, the last row with text, row 5, halfway down |
  | `H` `M` `L` | The view's top, middle and bottom |
  | `f` `F` `t` `T` and a character, `;` `,` | Along the line, and again |
  | `%`, `{` `}` | The matching bracket; the previous or next empty line |
  | Ctrl-U/D, Ctrl-B/F or Page Up/Down, Ctrl-Y/E | Half a view, a view, a row: the view and the cursor |
  | `/` `?` and a query, Enter (`3/foo`: the third match); `n` `N`; `*` `#` | Search down or up (literal, ASCII letters either case), again, the word under the cursor |
  | `m` and a letter; `'` or `` ` `` and a letter; `''` | Set a mark; go to its row or its cell; back before the last jump |
  | `v` or Space, `V`, Ctrl-V; `o` | Select characters, lines, a block (the same key again drops it); the other end |
  | `iw` `aw` `iW` `aW` `ip` `ap` `i"` `a'` `` i` `` `i(` `a[` `i{` `a<` `ib` `aB` | Text objects, in a selection or after `y`; again in a selection, the next one grows it (`viwiw`, `va(a(`) |
  | `y`, Enter, Cmd+C | Copy the selection and leave (Enter with nothing selected just leaves) |
  | `yy` / `Y`, `y` and a motion or object (`yw`, `y$`, `yiw`, `y/foo`) | Copy rows, or what the motion or object covers, and leave |
  | A yank that finds nothing (`y/nowhere`, `yiw` past a line's text) | Stays in copy mode and says why in the bar |
  | Esc | Cancel a key part-way through, else drop the selection, else leave |
  | `q`, Ctrl-C, a press beside the bar | Leave without copying |

  The bar (420 × 32 at the top) says COPY, or VISUAL, VISUAL LINE or VISUAL BLOCK, then the hints,
  the `/` prompt or what the last command said, the keys typed so far, and the cursor's row of
  all the rows. How it runs on the terminal's buffer is `research/terminal-rendering.md` §6.
  Scene: `shell-copy-mode`.

## Which key

A popup of the keys that can come next, as Eli's Neovim shows them (folke/which-key.nvim,
`preset = 'helix'`), drawn natively in Horde's theme and font. `model::which_key` builds its
rows from the effective keymap; `view::which_key` draws them.

- **When.** A prefix part-way through (`ctrl-g`) shows the keys that can follow it, at once; a
  further prefix moves it to that level, Backspace goes back one, and Esc or an unbound key
  closes it with the prefix; it stays until then. Cmd, Ctrl or Alt held on their own for 100 ms
  (`which_key::HOLD_DELAY`), with or without Shift, show every binding whose first key is held
  with exactly those modifiers (Ctrl: `ctrl-1`, `ctrl-h`, `ctrl-g`, …; Ctrl+Shift:
  `ctrl-shift-tab`, …). A modifier tapped and let go within 100 ms shows nothing; Shift alone
  never does (typing capitals holds it). A key pressed while they're held runs as ever and hides
  the popup; held on another 100 ms, it shows again. Letting go of them, or the window going to
  the background, closes it. A prefix comes
  before held modifiers.
- **Where.** The window's top right corner, 320 wide and at most the window tall (its rows
  scroll), over everything else. It never takes the keyboard or moves anything, and appears and
  goes in one frame.
- **What.** Its title is the keys so far (`ctrl-g`, or the held `ctrl`, `cmd-shift`). A row per
  next key: the key in Eli's syntax (after a prefix the whole chord, `shift-q`, `ctrl-s`; with
  held modifiers the key alone, `1`, `tab`), `➜`, the action's icon where the window already draws
  one for it (the menus' rename, new, close, split and zoom, the palette's and picker's fields,
  the machine filter's monitor, the Machines row's server; none otherwise), and its title, the
  one the keys help and palette show (`help::title`). A key that leads to more keys is a group,
  `+N keymaps`. Rows are what pressing the key would do: `layout:eli` over `global`, `terminal`
  over both while a terminal has the keyboard, and a key the program gets is left out. A shifted
  symbol bound both ways (`layout:eli`'s `ctrl-g shift-1` and `ctrl-g !`) is one key, as it types.
  A run of keys that does one thing in turn is one row too, at every level (after the prefix and
  for any held modifiers), its keys in the key hints' style and the title without the number or
  direction (`which_key::collapse`): digits bound to `tab.select`, `space.select` or
  `agent.select` at their own numbers (0 for 10), two or more in a row (`ctrl-g 1`…`9`,
  `cmd-1`…`9`: `1–9 ➜ Go to tab`; `ctrl-1`…`9`: `1–9 ➜ Go to space`; ⌃G and Shift on the iOS key
  bar: `1–9 · 0 ➜ Go to agent row`), the shifted symbols of such digits as they type, first and
  last (`layout:eli`'s `ctrl-g !`…`)`: `!–) ➜ Go to agent row`), and H, J, K and L, or the
  arrows, bound to one pane action's left, down, up and right (`ctrl-h`…`l`: `h j k l ➜ Focus the
  pane (Neovim-aware)`; `cmd-alt` and the arrows: `← ↓ ↑ → ➜ Focus the pane`). Other modifiers on
  the keys are written once, before them (`ctrl-1–3`, `shift-h j k l`). A key the effective keymap binds to anything else keeps its own
  row and breaks the run (`layout:eli` rebinding `ctrl-g 5`: `1–4`, `5`, `6–9`); the run's row
  stands where its first key's would.
  Single keys come first, then groups; letters and digits, then those symbols (in their digits'
  order), then other keys, keys with more modifiers last. A prefix's popup ends with "esc close ·
  backspace back".
- **Popups and copy mode** list their own section's keys (the key file's `popup` or `copy`,
  the keys help's popups and copy mode rows), not the global ones; Eli's file has none but copy
  mode's Esc, so holding a modifier there shows nothing.
- **iOS.** A hardware keyboard's modifiers are read as on the desktop (the host's
  `State::on_modifiers`). On the software key bar a modifier applies to the next key, so the
  popup shows at once: ⌃G armed lists `ctrl-g`'s next keys, and ctrl, opt or cmd armed or latched
  list theirs (`Model::which_key_armed`). With ⌃G and a modifier armed together, or a prefix
  part-way through while one is, it lists the keys after the prefix held with exactly those
  modifiers, which is what the next key sends: ⌃G and ctrl show `s` as the new-space picker
  (`ctrl-g ctrl-s`), titled `ctrl-g ctrl`. Shift armed keeps only shifted keys; without it the
  keyboard's capitals and symbols still reach them. The key that spends it, or the tap that turns it off,
  closes it.

Scenes: `shell-which-key` (the prefix), `shell-which-key-held` (Ctrl held).

## Not yet

Every action goes through `model::step`. An action whose feature isn't built yet shows a
"Not yet" toast that names the command. A popup the window doesn't draw yet closes at once with
that toast, so it can't hold the keyboard unseen. The window draws the keys help, the palette,
the pickers (the new-space folder picker and the PR finder too), the prompt and confirm
dialogs, the menus, the settings dialog (`docs/popups.md`), the sidebar's sort menu, the
agent-jump bar (`docs/sidebar.md`), the machine popups (`docs/machines.md`) and copy mode's bar
(above). The terminal's sends, paste, copy, paste-image, select all and copy mode run in the
terminal that has the keyboard (`Model::keyboard_terminal`): the peeked one while a peek is open
(`docs/review-and-peek.md`), else the focused pane's (`docs/research/terminal-rendering.md` §3).
So does find (`cmd-f`, the terminal's find bar, §2 "What Horde does (ticket 019)"): its
bar opens over the peek while one is open, else over the focused pane.

## Keys help

`cmd-/` (or `cmd-shift-/`) opens a 640 × 520 dialog. `model::help::rows` builds its rows from the
effective keymap. A `global` key that `layout:eli` rebinds shows only under its new action. Each
row lists its prefix sequences first, then its single keys (`ctrl-g t, cmd-t`), the order every
key hint follows (`docs/popups.md`). Rows
are grouped spaces, tabs, panes, agents, terminal and window, then popups and copy mode. Keys
from the `terminal`, `popup` and `copy` sections carry their section's name. The machine
filter's keys are listed a second time as "Review on", labelled "on the review"
([On the review](#on-the-review)). Typing filters by
substring over titles, command names and keys. Esc, `cmd-/` again or a click outside closes the
dialog. Scenes: `shell-keys-help`, `shell-not-yet`.

A row's title (`help::title`) is also the palette's and the which-key popup's. A `send:` binding
is titled by what its text does in the shell: `\u000c` (ctrl-l) "Clear screen", `ESC b` and
`ESC f` "Word back" and "Word forward", `\u0017` (ctrl-w) "Delete word", `\u0001`
and `\u0005` (ctrl-a, ctrl-e) "Line start" and "Line end", `\u0015` (ctrl-u)
"Delete to line start". Any other text is "Send" and the keys that type it, in the
key hints' style: a control byte as `ctrl-<key>` (`tab`, `enter`, `esc` and `backspace` by
name), printable text as itself (`send:\u001bd` is "Send esc d").

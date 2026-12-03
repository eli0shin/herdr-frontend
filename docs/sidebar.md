# The Agents sidebar

The sidebar is Eli's `eli-chrome` top row over his `eli-agents` list
(`docs/research/feature-inventory.md` §1 and §6), built in Rust. The list itself is pure logic in
`crates/model/src/agents.rs` (`Tracker::build` returns a `List`), covered by
`crates/model/tests/suite/agents.rs`. The app draws it in `crates/app/src/view/sidebar.rs` and
keeps its state in `crates/app/src/state.rs`. `crates/app/tests/suite/sidebar.rs` and the
`shell-agents*` and `shell-sort-menu` scenes test it headless;
`crates/app/tests/suite/agent_jump.rs` and the `shell-agent-jump` scene test the jump bar.

![the shell-agents scene](images/agents-sidebar.png)

## What it shows

- **Top row** (38 pt, drags the window; the tab strip's height and padding, so it shrinks with
  the strip when that lends the terminals a row, `view::top_bar`): "Agents", the machine filter button (a monitor; "N
  hidden" in the working blue while machines are hidden), and the sort button (a clock for
  priority, layers for grouped). The machine filter button opens the machine filter
  (`docs/machines.md`).
- **Sections.** Pinned agents first, under "Pinned". In the priority view, Needs you, Done,
  Working and Idle follow, each with a count. An agent sorts at its most urgent sub-agent's or
  worker's rank, then by its last state change, then by the change sequence. In the grouped view
  each space gets a header, in model order. **Section headers never fold and aren't clickable**
  (`docs/plan.md`): Eli folds them by accident in Herdr app. The first header sits right under the
  top row.
- **Rows.** Line 1 has the program icon (a one-color glyph in the program's color, Pi purple, as
  the tab bar has it), the title, a fold control (for an agent with
  sub-agents), the status and the jump label. Line 2 has the space in its color (without a space
  header above), an orchestrator's ticket, "N workers" and PR chips, the machine of a remote
  agent, and the time since the last change. Live rows have a status-colored left edge. An
  orchestrator's edge is its section's instead (the rank its workers and sub-agents lift it to,
  in every view), so an idle one with a working worker has the working edge; a worker under
  it has none, though it keeps its status mark. Its title and time keep its own status. The
  focused row gets a faint working-blue wash and outline, and an idle agent's title brightens
  while it's focused; both move to another row at once when the focus does.
- **Status marks.** Working is a spinner that turns every 900 ms in 12 steps, at the same angle
  as every other spinner on screen (`view::spinner`; see [Spinners](#spinners)). Blocked is
  "Needs you", or a compact "!" under a priority header. Done is a dot, idle a ring.
- **Titles.** A named tab's name. For an unnamed tab, or one named after its program, the agent's
  live terminal title, with leading marks stripped. The title is ignored if it is a path,
  contains `@` or equals the program. A Pi session's name comes from its title (`π - <name> -
  <folder>`). A bare tab number shows only when two rows in a space would otherwise read the same;
  otherwise the program's name stands in.
- **Sub-agents** (core `parent`) nest under their agent with tree lines. Clicking one peeks it
  (`docs/review-and-peek.md`); its row is raised while the peek shows it. The agent's icon or
  chevron folds them.
- **Pi orchestrations** (`dotfiles.pi_pr_watch`, trusted only while the terminal runs Pi).
  Workers nest under their orchestrator, which shows them only while it or one of them has
  focus. A working or blocked worker lifts its orchestrator; a done one doesn't. A worker whose
  orchestrator isn't listed is an ordinary row.
- **A viewed done agent stays in Done** until you leave it, even though looking made it idle.
- **Jump labels** (1–9, 0, then letters; two letters each past 36 rows) on every row. They
  brighten (working blue, semibold) while the jump bar is open.
- **Empty states.** "No agent status yet…", or "Every agent is on a hidden machine…".
- **The update row**, at the bottom, only while there's an update: "Horde <version> is
  ready" in the working blue over a **Restart to update** button, once a newer release is
  downloaded and checked; "Checking for updates…", "Downloading <version>…" or "Restarting on
  <version>…" after a click
  (`docs/release.md` "Installing and updating"; the `shell-update` scene).

A click on a row focuses its agent's pane. `cmd-b` and `ctrl-g b` show and hide the sidebar. Its
right edge drags its width between 200 and 600 pt.

## Spinners

The working ring (here, on the tab pills and in the picker) turns once every 900 ms, in 12 steps
of 30°: about 13 steps a second (`view::spinner::STEPS`). It was 36 steps (40 a second). Each
step costs WindowServer a composite, and 12 still read as turning, as the system's own
twelve-spoke spinner does. The turn's period stayed.

In the window, each ring is a small Core Animation layer of its own over Rune's Metal layer
(`src/spinners.rs`), so a step redraws only that layer and the window presents nothing while
nothing else changes (`docs/latency.md` "At rest"). Rune lays out an empty box where the ring
goes; after every frame Rune draws, the layer moves onto that box in the same Core Animation
transaction as the frame (the Metal layer presents with transactions, set as each frame takes
its drawable: Rune turns the flag off whenever its own reasons for it end), so it follows its
row in the same refresh: a scroll, the sidebar shown or hidden, a resize, the zoom. A row the list cuts
off shows only its visible part, and a hidden or off-screen row has no layer. The toasts are cut
out of a layer they overlap. Every layer takes the theme's working color and turns on one timer,
all at the same step. With motion reduced in System Settings, they hold still at the first step.

On Linux under Wayland, each ring is a subsurface of the window's own surface instead
(`src/spinners/wayland.rs`), its twelve steps drawn once into shared-memory buffers: a step
commits only that small surface, and the window draws nothing. While Rune draws frames anyway, a
step commits right after Rune's next one, for the compositor to take both in one composite. After each frame Rune draws, a
ring that moved, came or went takes its new place and the window's surface is committed again,
for it to land with that frame. The compositor may apply that commit a refresh later, so on a
zoom or a live resize a ring can land a frame after its row; that's known and accepted. A frame
that scrolls the Agents list or the tab strip draws its rings in Rune
(`spinners::SCROLL_HANDOVER`), because Rune reports where a box went a frame after a scroll
moves it, and hands them back once the list has been still for 150 ms. Each ring's surface sits
where a logical pixel meets a device pixel, and the ring is drawn into its buffer at the offset
left over, so at a fractional scale it lands on the device pixels Rune laid its box out on. Off
Wayland (X11), Rune draws the rings.

A popup, a menu, a dialog, copy mode's bar and the peek draw in a surface of their own over the
rings (`src/over.rs`), so the rings stay in their layers while one is open and keep turning
on their own. Rune still draws the whole window in one
runtime: the views mark what goes over the shell (`over::OVER`), and a frame with any of it draws
its instances up to the first marked one into the window's surface and the rest (what's marked,
and the toasts and tooltip after it) into the upper one, cleared to transparent. On macOS that's
a CAMetalLayer above the rings' host that presents in Core Animation's transaction, as the
window's does; on Linux, a synchronized subsurface above the rings', with no input region, that
presents just before the window's frame and lands with its commit. Input, focus, the IME, hit
testing (a press on the scrim closes the popup) and the zoom stay the window's: the upper
surface is only pixels. A frame with nothing over the shell draws as before, with Rune's partial
redraws; the upper layer is hidden (on Linux, its subsurface cleared and shrunk to a pixel). One
with something over the shell draws the window whole. The picker lists working tabs with their
rings, which are inside it and so Rune's: while it shows one, the window still draws a frame for
each step, and draws it whole. Where the upper surface can't be made,
`State::over_layer` goes false and Rune draws the rings while something is over them, as it did
before. The picker's rings are inside the popup, so they're always Rune's, and so is the peek
bar's braille spinner. Headless runs (`--snap`, `--script`, the tests) draw every ring in Rune.

Every ring reads one clock: Rune's window clock (`Runtime::wall_start`), the one its `Cycle`s
sample. A drawn frame puts the layers at the step of the clock it was built at
(`Runtime::clock`), so a ring Rune draws and a layer show the same step in the same frame, and the
timer's steps and the frames' never take a layer back a step (`spinners::Shown`): a frame built
just before a step the timer has already shown keeps that step.

## The sort menu

The sort button opens a popup under it: "Sort agents", then "Priority" and "Grouped by space", with
a check on the current one. A click picks one; ↑/↓ (or J/K, Ctrl+N/P), Enter and Esc work too. It sets
`agents.sort`.

## The order it publishes

Each build hands the model two orders (`Event::AgentOrder`). The rows' order drives the row
numbers and jump labels. The navigation order holds every listed agent and all its workers, open
or folded, and `agent.next`/`agent.prev` follow it. The rows' order also goes to the shared
`dotfiles.agents.order` (`{inputs, addresses}`, where `inputs` signs the sort, the focused agent
and each agent's address, status and pin), as `eli-agents` writes it. Unlike Herdr app, where the
mod only runs while the sidebar shows, the list is built whether or not the sidebar is visible,
so the order is never stale.

## Agent navigation and the jump bar

These follow the published orders (`feature-inventory.md` §7). The model's
`crates/model/src/actions.rs` runs them, and `crates/model/tests/suite/modes.rs` covers them.

- **`agent.next` / `agent.prev`** (`cmd-]` / `cmd-[`, `ctrl-g j` / `ctrl-g k`) step through the
  navigation order and wrap. Agents the list leaves out (on hidden machines) come after it. A
  focused sub-agent steps from its agent, the top of its chain of live parents (a terminal
  that reports no status is not a sub-agent, whoever started it). From a terminal
  that isn't an agent, `agent.next` goes to the first agent and `agent.prev` to the last.
- **Numbered agents** (`ctrl-g shift-1` to `shift-9` and `shift-0`, also `ctrl-g !` to `)`) focus
  the Nth row of the rows' order, the number its label shows.
- **The jump bar** (`ctrl-;`, Eli's `agent-jump`; `crates/app/src/view/jump.rs`). A 360 × 32 pt
  bar hangs centered below the window's top edge, in the popover frame: 6 pt down, zoomed, but
  never closer than 8 window points, as Herdr app places a top popup. It reads "JUMP",
  then the labels it takes (`1–6 · Esc`, `1–9 · 0 · a s d · Esc`, `… · letters`, `… · two
  letters`; "No agents to jump to · Esc" with no rows), then the letter typed so far. It holds
  the keyboard. A whole label closes the bar, then focuses its row's agent (a sub-agent's is a
  peek). The first of two letters waits for the second. Any other key is dropped, and keys with
  Cmd, Ctrl or Alt are ignored. Esc, `ctrl-;` again, or a press beside the bar (either button)
  leaves without a jump. A hidden sidebar is shown while the bar is open and hidden again when it
  closes; that isn't saved, and toggling the sidebar meanwhile keeps the toggle.

Where it differs from Herdr app and the mods:

- From a terminal that isn't an agent, Herdr app's `agent.next` steps from the first agent, so it
  lands on the second. Its "shown agent" falls back to the first agent, a fallback meant for
  layouts with an agent block, which eli has none of. Its own code goes to the first agent when
  nothing is shown, so here `agent.next` does that.
- The mod stamps the shared `dotfiles.agents.jumping {at}` every 20 s so `eli-agents` knows to
  brighten its labels, and drops a stamp a minute old in case the jump died. Here the list reads
  the open bar from the model directly, so there is no stamp and nothing to go stale.
- In Herdr app, a press beside the bar also reaches what is under it (GPUI hit-tests through the
  overlay's backdrop), so clicking a row while jumping both closes the bar and clicks the row.
  The mod means "a click elsewhere leaves without a jump", so here the press only leaves.

## Files in the state folder

Both are state the app writes, in `~/.local/state/horde` (`docs/settings.md` "Config
and state"), never in the config folder.

| File | What it is |
| --- | --- |
| `shared.json` | The app-local shared state (§0): `space.colors`, `agents.sort`, `dotfiles.agents.order` and `dotfiles.agents.hidden-machines` (the names Eli's mods gave them), plus `sidebar.px` and `sidebar.hidden` |
| `agents.json` | Each agent's last state change, `{"changed": {address: {s, at}}}` as `eli-agents` stores it. Gone agents are forgotten after 30 days |

**Defaults.** A state folder without these files starts from the defaults: the priority sort, no hidden
machines, colors assigned as spaces appear, a 366 pt sidebar that shows, and no times. Everything
lives only in Horde's state folder. Horde is a client of herdr-core, so it never reads,
imports from or syncs with Herdr app's files (`AGENTS.md`); what the two share is what herdr-core
holds (terminals, labels such as `herdr.pinned`, and the layout documents).

**Space colors** are assigned as the shipped picker does: a space without a color gets the one the
fewest spaces use, from `ansi6, ansi3, ansi4, ansi5, ansi2, ansi1`; home (`~`) gets none. The list
draws the name in that color, lifted 28% toward `#e8e8e8`. Colors of spaces that are gone are
dropped, but not those of a machine whose layout hasn't been read yet, so a slow machine keeps
its colors.

## Where it differs from the mod

- Section headers don't fold (Eli's decision, above).
- The mod tests a title for a path only after stripping its leading marks, which removes the `/`
  or `~` it looks for. Here the raw title is tested too, so a path title is ignored, as the
  inventory says.
- Focusing marks an agent seen in the same model step, so the hold remembers that the agent was
  done in the previous build when focus arrives.
- Times and the change sequence move when a build sees a new state. A state that comes and goes
  between two builds isn't stamped (Herdr app renders on every change; here the list is rebuilt
  after each batch of core news).
- A sub-agent's `parent` is matched as given, then normalized (a machine named by its core's id
  or host, or this core named by its own id or name, `docs/machines.md`), else as the same id on
  the child's own machine.
- Space colors of spaces on a machine whose layout hasn't been read yet are kept; `colors.js`
  drops every stored id `spaces()` doesn't return, so a slow machine's spaces lost their colors.
- The mod's "old local pins" carry-over (pins kept in its `localStorage` from before pins were
  core labels) isn't built: that storage is Herdr app's. Pins are the core's `herdr.pinned` label.
- The narrow rail (a sidebar under 160 pt) isn't built: Eli's 200 pt minimum never reaches it.

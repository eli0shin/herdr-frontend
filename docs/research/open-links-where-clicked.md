# Opening links on the device that clicked them

Ticket `108-links-open-on-the-device-where-they-were-clicked`, researched 2026-12-04 from the
code: Pi 1.8.0 (`~/.pi/agent/install/current-version`), Neovim 0.12.7, Eli's dotfiles, Horde
`main` at `8bdf151`, Rune at the pinned `15041b2`, herdr-core 0.1.23 (`hc schema`).

Built: options A, B and C, in ticket `109-horde-opens-the-links-it-draws-on-the-device-clicked`
(`docs/ios.md` "Touch", `docs/research/terminal-rendering.md` "Links"). The opener route is
built too, in ticket 110, with two changes from this design. The window named is the one that
owns the pane, `herdr.owner`, the window that holds the terminal's size, not
`herdr.input_from`, the window that last typed there (Eli: "There's always a owner of a pane");
the mouse moving over a desktop pane takes it back. And no window holds input for the label
(Eli: "Why would it hold its typing?"; the note in step 2). `horde-open` is
`assets/bin/horde-open` in this repo, for the dotfiles to install. The labels and the command
are in [`docs/cli.md`](../cli.md#opening-a-link-where-you-are). The sections below describe
Horde as it was before.

Eli: "when I'm on my phone or my iPad and I click a link in a chat, it opens it on the computer
because Pi opens it ... It should open on the device where I clicked that link, not on the device
where that terminal was running."

## Answer

- **Pi opens links itself, on the machine it runs on.** Eli runs Pi fullscreen. In that mode Pi
  turns mouse reporting on, and a plain click that lets go on the same cell of an OSC 8 link
  runs `open <url>` (`xdg-open` on Linux). Pi offers no setting or environment variable for
  that command.
- **The phone did nothing, and the Mac got 15 tabs, because Horde iOS hands every tap to Pi as a
  click.** Each tap was a left click at the link's cell. Pi heard it and ran `open` on the Mac.
  The iOS app never looks for a link under a tap. Even its own opener does nothing on iOS: Rune
  queues the URL for the host, and the iOS host never collects it.
- **Desktop Horde already opens links on the device for Cmd-click,** even when the program has
  the mouse. Plain clicks go to the program, so Pi opens the link on its own machine. That's
  this Mac when Pi runs here, and the wrong machine when the pane is on another one.
- **Recommendation, in two parts:**
  1. **Horde opens the links it can see.** On iOS, a tap on a link opens it on the device, and
     the program doesn't hear the tap. On the desktop, a plain click on an OSC 8 link in a
     program that has the mouse does the same, when the terminal runs on another machine. The
     iOS host also learns to open URLs. This covers Pi entirely, with no change to Pi.
  2. **Programs that open links themselves hand them to Horde through labels.** This covers
     Neovim's `gx` and anything that honors `$BROWSER`. The command is `horde-open`, a script
     in Eli's dotfiles. It labels its own terminal with the URL. The Horde window that last
     sent input to that terminal opens it, on whichever device that window is. Each window
     records that it was last to send input in a label it writes on the terminal.

## Why the phone did nothing and the Mac opened 15 tabs

1. Pi runs fullscreen: `"tuiMode": "fullscreen"` (`~/.dotfiles/home/.pi/agent/settings.json:7`).
   Its fullscreen TUI turns on mouse reporting (`CSI ?1000h ?1002h ?1006h`,
   `pi-tui/dist/tui-alt-screen.js:16`).
2. Pi marks links with OSC 8. Horde starts its terminals with `TERM_PROGRAM=herdr`
   (`crates/model/src/model.rs:969`), and Pi turns hyperlinks on for herdr
   (`pi-tui/dist/terminal-image.js:57`).
3. A finger lifting where it landed is a tap (`crates/app/src/state/ios.rs:293`
   `finger_drag`). The tap brings up the keyboard. For a program that tracks the mouse,
   `tap_click` (`ios.rs:360`) sends a left press and release at that cell. Nothing checks for
   a link there first.
4. Pi saw a press on a cell holding an OSC 8 link. It kept the URL as `pressedUrl`
   (`tui-alt-screen.js:1188`). Then it saw the release on the same cell, so the gesture was a
   click, and it called `openUrl` (`tui-alt-screen.js:1130-1136`). That's `openBrowser`
   (`pi-coding-agent/dist/utils/open-browser.js`): `spawn("open", [url])` on macOS,
   `xdg-open` elsewhere, detached and ignoring errors.
5. Pi was running on the Mac, so the Mac's browser opened a tab. Each tap more than 500 ms
   after the one before opened another one. Pi counts a tap on the same word within 500 ms as
   a double or triple click (`DOUBLE_CLICK_INTERVAL_MS`, `tui-alt-screen.js:30`;
   `getClickCount`, `:1037`). Those select the word or line and open nothing. So 15 tabs means
   at least 15 taps spaced out. The phone drew nothing because nothing was meant to happen
   there.

## How each case opens a link today

### Pi

- **Fullscreen (Eli's mode):** a plain click on an OSC 8 link runs `open` or `xdg-open` on the
  machine Pi runs on (above). A press that becomes a drag is a selection. A double or triple
  click selects a word or line, and opens nothing. Pi's
  docs say Ghostty's own link handling needs Shift+Cmd while Pi has the mouse
  (`pi-coding-agent/docs/terminal-setup.md:68`). Horde doesn't need that: plain Cmd works
  (below).
- **The opener can't be changed.** `openBrowser` hard-codes the command
  (`open-browser.js`, bundled in `dist/bundle/chunks/chunk-6FED4JSS.js`). It ignores
  `$BROWSER`, and no setting changes it. `openUrl` is a constructor option of `TuiAltScreen`
  that Pi fills itself (`chunk-F5RK6SS3.js`, `createInteractiveTui`). The extension API has no
  hook for it, and Eli's extensions don't touch it. Login and MCP server sign-in also call `openBrowser`.
  Those aren't clicks, so they're outside this ticket.
- **Regular (non-fullscreen) mode** leaves the mouse to the terminal
  (`pi-coding-agent/docs/tui.md:64`). There, OSC 8 links are the terminal's to open.

### Neovim

- `vim.opt.mouse = 'a'` (`~/.dotfiles/home/.config/nvim/lua/nvim-config.lua:16`): clicks go
  to Neovim, which moves the cursor and never opens a link on a click.
- `gx` is Neovim's default mapping (`runtime/lua/vim/_core/defaults.lua:157`). It calls
  `vim.ui.open` on the LSP document link or `<cfile>` under the cursor. The right-click
  PopUp menu's "Open in web browser" runs `gx`. Oil maps `gx` to `actions.open_external`
  (`lua/plugins/oil.lua:76`), which calls `vim.ui.open` too (`oil/actions.lua:318`).
- `vim.ui.open` (`runtime/lua/vim/ui.lua:178`) runs `open` on macOS, otherwise the first of
  `xdg-open`, `wslview`, `explorer.exe` and `lemonade` that it finds (`ui.lua:211`), on the
  machine Neovim runs on. It ignores `$BROWSER`. It's a plain Lua function, so a config can
  replace it.
- Neovim marks markdown links with OSC 8: `markdown_inline/highlights.scm:44` sets a `url`, and
  the TUI writes it as OSC 8.

### A shell

- Fish doesn't track the mouse. Links in a shell are plain text, or OSC 8 from tools like
  `ls --hyperlink`, `gh` and `delta`. Only the terminal opens them.
- Commands that open a browser themselves run on the terminal's machine: `open`,
  `gh pr view --web`, Python's `webbrowser`. `gh` and Python honor `$BROWSER`, which Eli
  doesn't set. These aren't clicks, so they're outside this ticket, but the opener route below
  would cover the ones that honor `$BROWSER`.

### Horde, desktop

- **Cmd-hover underlines the link under the pointer, and Cmd-click opens it** (`crates/terminal/src/vt/link.rs`).
  The link is an OSC 8 URI, or else a URL or path in the text, found with Ghostty's pattern.
  The Cmd-click is taken "whatever the program does with the mouse": the program never hears
  it (`crates/app/src/state.rs:3704-3711`). So Cmd-click works the same in Pi, in Neovim and in
  a shell.
- **A URL opens on this device** (`crates/model/src/actions.rs:468` `open_link`, then
  `Effect::Open`). `State::open_externally` (`state.rs:1941`) uses Rune's `open_url`:
  `NSWorkspace openURL:` on macOS, `xdg-open` on Linux. A path or `file:` URI is looked up on
  the pane's machine. A Neovim file opens in a split there, and anything else opens here only
  when the pane is on this machine (`actions.rs:510` `link_found`).
- **A plain click goes to the program if it tracks the mouse.** Otherwise it starts a selection.
  So a plain click on a link in Pi opens it on Pi's machine. When the pane is on another
  machine, that's the wrong device: the same bug as on the phone.

### Horde, iOS

- **A finger tap never opens a link.** For a program that tracks the mouse, it's a click sent to
  the program (above). Otherwise it brings up the keyboard and does nothing else
  (`docs/ios.md` "Touch"). A long press selects the word under the finger.
- **The pointer (an iPad trackpad) goes the desktop's way** (`finger_drag` returns false when
  the touch isn't a finger). With a hardware keyboard, Cmd-click finds the link and raises
  `Effect::Open`. `tx.open_url` then does nothing, without an error:
  - The iOS app embeds Rune through `rune::embed::LayerHost`. Rune only opens URLs itself for
    its own windows (`open_urls_natively`, `rune/src/runtime/window_requests.rs:215`; set in
    `window/host.rs:561`). Otherwise it queues the URL for the host
    (`rune/src/open_url.rs:240`, `push_url_request`) and returns `Ok`. Rune also has no iOS
    opener (`open_url.rs:352`).
  - The host would collect the queue with `Runtime::take_url_requests` (`runtime/api.rs:782`).
    The iOS host only collects `take_ios_requests` (`crates/ios/src/host/view.rs:150`). So
    every URL Horde opens on iOS is dropped.
- So no gesture on an iPhone or iPad opens a link on the device. Path links behave the same
  way: on iOS the connected core counts as "local", so `link_found` sends a path on the Mac to
  the device's opener, where Rune drops it too.

## What Horde can know about which window clicked

- **herdr-core knows, but doesn't say.** A terminal's size comes from the viewer with the latest
  `active_at`. A viewer becomes active by sending DATA (human input), RESIZE or FOCUS(1)
  (`docs/research/herdr-core-protocol.md` §4). No method or event names that viewer. A viewer
  that isn't the leader gets only `size` events. Those don't change when two viewers have the
  same grid, and they say nothing about which client is behind them (`hc schema` 0.1.23).
- **Each window knows what it did itself.** It knows when it last sent DATA to a terminal, and
  whether another viewer has moved that terminal's grid since (`state.rs` `Viewer::moved`). It
  can't know whether a window on another device typed later. Comparing timestamps across
  devices would need their clocks to agree.
- **So the windows have to say so, through herdr-core**, as tickets 106 and 107 did for focus.
  A window labels the terminal `herdr.input_from=<its id>` when it sends input there and the
  label doesn't already name it. That's one write when the device in use changes, not one
  per key. The window waits for that write's reply before it sends the input (below), so the
  label always leads the input it describes. Every window on every device sees label changes
  in its events. Herdr app ignores the label.
- **No window on that terminal:** the label is missing when no Horde window has ever typed in
  the terminal: a plain `hc run`, Ghostty with `hc attach`, or Herdr app. The opener then uses
  the machine's own opener, as today. When the label names a window that doesn't answer
  (closed, or an iPhone app in the background), nothing opens anywhere. The command says so.
  Opening on the machine is exactly the bug this ticket is about.

## Options

### Links Horde can see (clicks and taps)

The terminal engine already knows where every link is (`Vt::link_at_cell`). OSC 8 links are
the program saying "this is a link", and Pi's are all OSC 8.

| Option | Covers | Cost |
|---|---|---|
| **A. iOS: a tap on a link opens it on the device.** On an OSC 8 link the program doesn't hear the tap. On a URL found in the text, the same, but only when the program doesn't track the mouse: in Pi or Neovim, a tap on plain text stays the program's. Paths and `file:` URIs stay as they are. | Pi on the phone and iPad. Links in a shell. Neovim's markdown links. | `finger_drag` asks the terminal for the link at the tapped cell before `tap_click`. Opening needs the host change (C). A tap on a link doesn't bring up the keyboard. |
| **B. Desktop: a plain click on an OSC 8 link in a program that has the mouse opens it on the device, when the terminal runs on another machine.** The press is held until the button lets go. A release on the same cell opens the link and sends nothing. Moving off the cell sends the held press, then the motion, so a drag-select that starts on a link still works. | Pi on a remote pane from either desktop (the Mac viewing the Linux box, or the reverse). | A small state in `pane_drag`. A terminal on this machine keeps Ghostty's behavior: the program hears the click, and Pi opens the link here anyway. |
| **C. The iOS host opens URLs.** Every frame it collects `take_url_requests()` and calls `UIApplication.openURL:options:completionHandler:`. Path requests stay unopened. The model treats the iOS app's core as another machine for paths, so a path on the Mac is never sent to the device's opener. | Every iOS open: A, and Cmd-click with an iPad's keyboard and trackpad. | A few lines in `crates/ios/src/host/view.rs`, beside `take_ios_requests`. |
| Always take plain clicks on OSC 8 links, on local terminals too | Nothing more than B: Pi opens local links on this device already | Departs from Ghostty everywhere. Plain-clicking a markdown link in a local Neovim would open it instead of moving the cursor. |

### Programs that open links themselves

| Option | Verdict |
|---|---|
| **An opener command that hands the URL to Horde through a terminal label** (below) | Recommended for Neovim and `$BROWSER` users. It works across devices because herdr-core carries it. |
| `horde do open-url` over Horde's socket | No. It only reaches a Horde window on the terminal's own machine (`docs/cli.md` "Transport"), which is the Mac, not the phone. |
| A PATH shim named `open` in front of `/usr/bin/open`, for Pi | No. It's a workaround that catches every `open` the process makes, files included. A, B and C already cover Pi's clicks. |
| Ask Pi upstream to honor `$BROWSER` or an opener setting | Not needed for clicks, given A and B. It would let Pi's sign-in flows use the opener. It's Earendil's call, not ours. |

**The opener route, in detail:**

1. **Each window has an id.** It's made when the window opens: the device's name and a random
   suffix, for reading in `hc get`. The iOS app has one per scene.
2. **A window marks its input.** Before the first DATA it sends to a terminal (keys, paste, a
   mouse report, a tap's click), the window writes `herdr.input_from=<id>`, unless the label
   already names it. This is the same input that makes its viewer active in the core.
   Writing the label first isn't enough on its own. `terminal.label` is a call on channel 0,
   and the core runs calls concurrently (`docs/research/herdr-core-protocol.md` "Framing"). So
   DATA sent right after it on the terminal's channel could reach the program first. The
   window therefore holds that input, and anything typed after it, until the `terminal.label`
   reply comes back, then sends it in order. That costs one round trip, and only on the first
   input after the device in use changes. Every later key goes out at once, because the label
   already names this window. If the call fails, the held input is sent anyway: typing never
   waits on a label. So by the time the program reacts and runs an opener, the label names
   this window.
3. **`horde-open <url>`** (`~/.dotfiles/home/.local/bin/horde-open`, beside `herdr-share`):
   - With `$HC_TERMINAL_ID` set and the terminal labelled `herdr.input_from`, it runs
     `hc label $HC_TERMINAL_ID herdr.open_url="<nonce> <url>"`. The nonce comes first, because
     URLs contain `#` but never a raw space. The nonce makes a repeat a change, as with 107's
     `focus_from`.
   - Then it waits up to about 2 seconds for `herdr.opened=<nonce>` (`hc get`). If that doesn't
     arrive, it prints "No Horde window opened it: <url>" to stderr and exits 1.
   - Without the label, or outside herdr-core, it runs `open` or `xdg-open`.
4. **Horde acts when `herdr.open_url` changes**, as 107's `focus_from` does. The window whose id
   `herdr.input_from` names opens the URL (`Effect::Open`; on iOS through C) and writes
   `herdr.opened=<nonce>`. Every other window ignores it. So does a window that first sees the
   label in a resync, after a reconnect or on starting: an iPhone coming back from the
   background doesn't open a request that has already timed out.
5. **Hooking it up in Eli's dotfiles:**
   - Neovim replaces `vim.ui.open` when `$HC_TERMINAL_ID` is set. URLs go to `horde-open`.
     Paths keep the stock function, because they name files on Neovim's machine. A failure
     shows through `vim.notify`.
   - Fish sets `BROWSER=horde-open` in herdr-core terminals.

## Recommendation: what changes where

| Where | Change |
|---|---|
| Horde, iOS host | C: open URL requests with `UIApplication`. |
| Horde, app (`state/ios.rs`, `state.rs`, `crates/model`) | A and B. The window id. `herdr.input_from` before input, holding that input until the label call replies. Act on `herdr.open_url` and answer with `herdr.opened`. iOS treats its core as another machine for paths. Label constants in `crates/herdr-shared/src/labels.rs`, model tests, `docs/cli.md` (the labels), `docs/ios.md` "Touch", and a changeset. |
| Eli's dotfiles | `horde-open`. The `vim.ui.open` override. `BROWSER` in fish for herdr-core terminals. |
| Pi config | Nothing. Pi keeps its fullscreen mode and its own clicks. Horde takes the clicks that would open on the wrong device. |
| herdr-core | Nothing. |

Build A, B and C first: they fix what Eli hit, with no dotfiles change. The opener route is a
second ticket. It needs the Horde half released before the dotfiles half is useful.

## What it can't cover

- **Pi's own non-click opens** (`/login`, MCP server sign-in) still run `open` on Pi's machine. Pi has no
  hook for them.
- **A link Pi opens from a key, not a click.** Pi 1.8.0 has none outside sign-in, but a future one
  would open on Pi's machine.
- **Plain-text URLs in a program that has the mouse,** tapped on iOS or plain-clicked on a
  remote desktop pane. Those taps and clicks stay the program's. Cmd-click opens them on the
  desktop, as today. On iOS a long press selects the text to copy.
- **On a remote desktop pane, plain-clicking a link in Neovim** (a markdown link marked with
  OSC 8) opens it instead of moving the cursor. On a terminal on this machine, Neovim still
  gets the click.
- **Input that doesn't come from Horde** (Herdr app, `hc attach` in Ghostty, `hc send`)
  doesn't move `herdr.input_from`. A `gx` typed there goes to the last Horde window that typed
  in that terminal. If no Horde window ever typed there, it falls back to the machine's opener.
- **The window that typed last is closed or asleep:** nothing opens, and `horde-open` reports
  that after about 2 seconds. It doesn't guess another device.
- **Paths and `file:` links stay on the terminal's machine** (Neovim splits and lookups, as
  today). They name files there, so another device can't open them.
- **Commands that open a browser without `$BROWSER`** (`open <url>` typed in a shell) still
  open on the machine. That's what the command asks for.

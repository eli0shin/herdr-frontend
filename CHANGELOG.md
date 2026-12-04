# herdr-frontend

## 0.8.0

### Minor Changes

- [#196](https://github.com/eli0shin/horde/pull/196) [`f8aac54`](https://github.com/eli0shin/horde/commit/f8aac5420f1dd0e99586379f0e54fd5ccb6be82c) Thanks [@eli0shin](https://github.com/eli0shin)! - A link a program opens itself now opens on the device whose Horde window owns the program's pane. Each window labels a terminal `herdr.owner` when it takes the terminal's size: focusing the pane, a click, typing, and on the desktop the mouse moving over it, which now takes a pane back from the phone. The new `horde-open <url>` script (`assets/bin/horde-open`, for your dotfiles to install) labels its terminal `herdr.open_url`. Only the owner window opens the link, on its Mac, Linux desktop, iPad or iPhone, and then it answers. When no window answers, `horde-open` says so. Outside a herdr-core terminal it uses the machine's own opener.

- [#195](https://github.com/eli0shin/horde/pull/195) [`ccaf0f2`](https://github.com/eli0shin/horde/commit/ccaf0f2decbcfba903c924454403adecfc32581d) Thanks [@eli0shin](https://github.com/eli0shin)! - Links open on the device where you click them. On iPhone and iPad, a tap on a link opens it on the device, and the program never hears that tap, so Pi no longer opens it on the Mac. That covers Pi's links whether or not the program tracks the mouse, and URLs in the text when it doesn't. Cmd-click with an iPad keyboard and trackpad opens links too. On the desktop, a plain click on a Pi link in a terminal on another machine opens it on this computer instead of that one. A press that moves still drags and selects. Terminals on this computer work as before. On iOS, tap and hold on a link still selects.

## 0.7.0

### Minor Changes

- [#192](https://github.com/eli0shin/horde/pull/192) [`f6fd80b`](https://github.com/eli0shin/horde/commit/f6fd80ba163d783ee63b4ae66221bca069506fdb) Thanks [@eli0shin](https://github.com/eli0shin)! - Two more labels move a window for a program, so repos no longer calls `horde`. `herdr.focus_from=<terminal id>#<nonce>` set on a terminal that's already in a pane focuses that pane, its tab and its space, in a window whose shown tab holds the named terminal; a fresh nonce asks again. `herdr.close_to=<terminal id>` on a terminal in the shown tab sends the window to the named terminal when that tab closes or its space is removed, ahead of the usual close rules. `herdr.focus_from` on the shell of a new space shows the new space the same way. Only a window on the caller's terminal moves, on the desktop and on iPhone and iPad; windows elsewhere stay put.

- [#189](https://github.com/eli0shin/horde/pull/189) [`2035430`](https://github.com/eli0shin/horde/commit/203543067a2eb23509c85b7e4740eb87fdd71130) Thanks [@eli0shin](https://github.com/eli0shin)! - Review on another machine. On the review, `ctrl-g /` opens a "Review on" dropdown, drawn like the machine filter: This computer, then each machine the core has, with its status dot. Pick one with ↑/↓ or J/K and Enter, or a click, and the window shows that machine's review, starting one there if none runs (in the space you last showed on that machine, else its first space, else a new space in its home folder). `cmd-r` now opens the review of the machine you reviewed last instead of the shown space's machine, and remembers it across a restart. Off the review, `ctrl-g /` is still the machine filter.

## 0.6.0

### Minor Changes

- [#190](https://github.com/eli0shin/horde/pull/190) [`68f6da2`](https://github.com/eli0shin/horde/commit/68f6da2318b65f8fb74ed2a1d4d67fd9e7196520) Thanks [@eli0shin](https://github.com/eli0shin)! - A program can name and focus the tab it opens with two labels on the terminal it starts: `herdr.tab_name=<name>` names the new tab once, when it lands unnamed (a later rename wins), and `herdr.focus_from=<terminal id>` focuses the new tab only in a window whose shown tab holds that terminal. Every other window places the tab and stays where it is, on any machine, on the desktop and on iPhone and iPad. This works whichever window or Herdr app placed the tab, so review can open its Diff and Review tabs with one `hc run` instead of `horde ls` and `horde do`, and a window on another computer doesn't move unless it's on the Review Queue. When the tab's program quits, the window goes back to the tab it was opened from.

## 0.5.3

### Patch Changes

- [#182](https://github.com/eli0shin/horde/pull/182) [`8eb084b`](https://github.com/eli0shin/horde/commit/8eb084bc52635f404b1f563b60dc06573ad3da1a) Thanks [@eli0shin](https://github.com/eli0shin)! - `send:` bindings have readable names in the which-key popup, the keys help and the palette: `ctrl-g ctrl-l` is "Clear screen", `alt-left` / `alt-right` "Word back" / "Word forward", `alt-backspace` "Delete word", `cmd-left` / `cmd-right` "Line start" / "Line end", and `cmd-backspace` "Delete to line start". Any other `send:` text shows the keys that type it, such as "Send ctrl-k" or "Send esc d", instead of a Rust escape like `Send \u{c}`.

## 0.5.2

### Patch Changes

- [#181](https://github.com/eli0shin/horde/pull/181) [`3d6786b`](https://github.com/eli0shin/horde/commit/3d6786b06a673ede44a3052cfb72d70a381ef0f6) Thanks [@eli0shin](https://github.com/eli0shin)! - Restart to update checks for the latest release before it restarts. When a newer release came out after Horde downloaded the one it offered, it downloads the newer one and restarts onto that, so one click updates you to the latest release with one restart, not two. If the check fails or you're offline, it restarts onto the download it already has.

## 0.5.1

### Patch Changes

- [#179](https://github.com/eli0shin/horde/pull/179) [`3dfb885`](https://github.com/eli0shin/horde/commit/3dfb885ae77e72ae40d3d94feb2e2911bf1a5c2d) Thanks [@eli0shin](https://github.com/eli0shin)! - The which-key popup lists a run of keys that does one thing in turn as one row: the tab digits after the prefix and with Cmd are `1–9 ➜ Go to tab`, Ctrl's space digits are `1–9 ➜ Go to space`, the agent rows after the prefix are `!–) ➜ Go to agent row` (`1–9 · 0` with Shift on the iOS key bar), and H/J/K/L or the arrows bound to one pane action's four directions are one row, such as `h j k l ➜ Focus the pane (Neovim-aware)` with Ctrl or `← ↓ ↑ → ➜ Focus the pane` with Cmd+Alt. A key your `keys.json` binds to something else keeps its own row.

## 0.5.0

### Minor Changes

- [#177](https://github.com/eli0shin/horde/pull/177) [`b91d197`](https://github.com/eli0shin/horde/commit/b91d1978035792bdc91c502fb566f2f2309cc4d5) Thanks [@eli0shin](https://github.com/eli0shin)! - A which-key popup shows the keys you can press next, like which-key in Neovim, in the window's top right corner. Press the prefix (`ctrl-g`) and it lists every key that can follow, at once: press one to run it, Backspace to go back a level, or Esc to close. Hold Ctrl, Cmd or Alt on its own for a tenth of a second and it lists every key that goes with that modifier (with Shift held too, that combination's); let go and it closes. A quick tap or a Ctrl+C shows nothing, and Shift alone never does. Each row shows the key, the action's icon where Horde has one, and its name, the same name the keys help and palette use, so your `keys.json` changes show up there too. On iPhone and iPad, a modifier or ⌃G tapped on the key bar shows the popup at once, and a hardware keyboard's held modifiers work as on the Mac.

### Patch Changes

- [#176](https://github.com/eli0shin/horde/pull/176) [`01887f9`](https://github.com/eli0shin/horde/commit/01887f96d328dc12c4661e73c6b05acb0d82415f) Thanks [@eli0shin](https://github.com/eli0shin)! - A key that starts a sequence (`ctrl-g`) no longer gives up after a second: it waits for the next key however long you take, on the desktop and on iPhone and iPad. Esc cancels it, and the Esc doesn't reach the terminal.

## 0.4.1

### Patch Changes

- [#172](https://github.com/eli0shin/horde/pull/172) [`8846c2c`](https://github.com/eli0shin/horde/commit/8846c2cfac017c38a84d11aa6b04c199a096d9d5) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad the key bar has Shift and End, right before the arrow keys. Shift works like ctrl, opt and cmd: tap it once for the next key, or twice to keep it on until you tap it again. It sends real Shift to the terminal, the same as the desktop: Shift with the arrows, Shift+Tab, Shift+Return, Shift+End, capital letters and shifted symbols, and with ctrl, opt or cmd. End sends the End key. Capitals and symbols like `:` typed with the on-screen keyboard's own Shift now reach programs that use the kitty keyboard protocol as shifted keys, instead of as their lowercase key.
  
  The iPad key bar now works like the iPhone's. It stays under the terminal with the keyboard up or down, its keys, paste and share scroll sideways when they don't fit, and a keyboard button pinned on the right puts the keyboard away or brings it back. That button replaces the iPad's Hide key. While a hardware keyboard is connected, the key bar is hidden on iPhone and iPad and the terminal gets the space. It comes back when the keyboard disconnects, with the on-screen keyboard as it was.

- [#163](https://github.com/eli0shin/horde/pull/163) [`c313e02`](https://github.com/eli0shin/horde/commit/c313e02e4cdabc87ea7c176c764096b225f3f7d1) Thanks [@eli0shin](https://github.com/eli0shin)! - Horde no longer quits when the terminal or `hc exec` it was opened from ends. `open Horde.app` passes that terminal's environment to the app, and herdr-core ends every process that still carries an ended exec's `HC_SCOPE` token. The window now starts itself again without the terminal's variables (`HC_SCOPE`, `HC_TERMINAL_ID`, `HC_TERMINAL_SOCKET`, `OSC7577_TOKEN`) before anything else runs. The `horde` CLI keeps them, as before.

## 0.4.0

### Minor Changes

- [#159](https://github.com/eli0shin/horde/pull/159) [`2f19b47`](https://github.com/eli0shin/horde/commit/2f19b476f2ddd34d310fd85649d487710ba6b6a7) Thanks [@eli0shin](https://github.com/eli0shin)! - The app is now called Horde, with the bundle ID `com.eli0shin.horde` on macOS and iOS and as its app id on Linux. It installs as `~/Applications/Horde.app` (on Linux `~/.local/share/horde`, with a "Horde" desktop entry), and its window, menus, toasts and messages say Horde. The command is `horde`; `herdr-frontend` still works beside it, with the same subcommands. Config now lives in `~/.config/horde` and state in `~/.local/state/horde`, and `$HORDE_HOME` replaces `$HERDR_FRONTEND_HOME` (every `HERDR_FRONTEND_*` variable is now `HORDE_*`). Downloads are named `horde-<version>-…` and come from `eli0shin/horde`. herdr-frontend 0.3.6 can't update itself to Horde: install it once with the `curl … | bash` line from the README, quit herdr-frontend, and run `horde migrate`. That moves the old config and state folders over (it leaves a dotfiles-linked config folder alone) and removes the old `herdr-frontend.app`.

## 0.3.6

### Patch Changes

- [#156](https://github.com/eli0shin/herdr-frontend/pull/156) [`fef3a8d`](https://github.com/eli0shin/herdr-frontend/commit/fef3a8dfb905d43b989b35be2a5fe1d43a7deb84) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad the connection to a core holds up better on mobile networks: the SSH session is compressed, so a reconnect on a slow link takes a fraction of the time; a quick switch to another app and back keeps the connection, so the panes come back at once; and a move from Wi-Fi to cellular, or the network coming back, tests or replaces the connection straight away instead of after up to a minute.

- [#158](https://github.com/eli0shin/herdr-frontend/pull/158) [`e72f952`](https://github.com/eli0shin/herdr-frontend/commit/e72f952fa0b6f2afde4a772ce1c4a0c662b9180a) Thanks [@eli0shin](https://github.com/eli0shin)! - The terminal no longer comes out a sliver short of another row. When the space left above the panes' last whole row is close to a full row, the tab bar and the sidebar's top row give up up to 6 pt of their padding (the tabs keep their size) and the panes get the extra row, so rows round to the nearest count instead of down. It follows splits, zooming a pane, the zoom, the font and window resizes, in the same frame, on the desktop and on iOS.

## 0.3.5

### Patch Changes

- [#145](https://github.com/eli0shin/herdr-frontend/pull/145) [`7057c0b`](https://github.com/eli0shin/herdr-frontend/commit/7057c0b48d32ccbcf7cbf4fcb325f41230ba1937) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone the key bar's keys scroll sideways and a pinned keyboard button shows or hides the keyboard; paste and hide are icons; the terminal runs into the bottom inset with the keyboard down; a long-press selection keeps the keyboard up.

- [#151](https://github.com/eli0shin/herdr-frontend/pull/151) [`30e46b3`](https://github.com/eli0shin/herdr-frontend/commit/30e46b3584805836395de1024c76be96767012e3) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad, pasting an image or files (a copied photo, files copied in Files) into a terminal sends them to the machine the terminal runs on and pastes their paths there; HEIC images go as JPEG, and an image over 8 MB is made smaller to fit.

- [#153](https://github.com/eli0shin/herdr-frontend/pull/153) [`1c9e608`](https://github.com/eli0shin/herdr-frontend/commit/1c9e608b77a030f5b36edf27c5dd29d92dd0ab61) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad the key bar has a share button: it offers Photos or Files, and what's picked is sent to the machine the terminal runs on, with its paths there pasted into the terminal.

- [#149](https://github.com/eli0shin/herdr-frontend/pull/149) [`98db7d7`](https://github.com/eli0shin/herdr-frontend/commit/98db7d75cbbc1a709c0eca60858493d974704a96) Thanks [@eli0shin](https://github.com/eli0shin)! - The iOS and iPadOS app is on TestFlight: every release uploads a build for the team's internal testers, and `just testflight` uploads one from a Mac.

- [#154](https://github.com/eli0shin/herdr-frontend/pull/154) [`0994d76`](https://github.com/eli0shin/herdr-frontend/commit/0994d76582c882b377909cda534d86a8173af507) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad the share button's Photos picker numbers photos as they're picked and sends them in that order.

- [#150](https://github.com/eli0shin/herdr-frontend/pull/150) [`3ab65df`](https://github.com/eli0shin/herdr-frontend/commit/3ab65df6b61e1636dba4c1ced7bb2134d01784b7) Thanks [@eli0shin](https://github.com/eli0shin)! - Files and images pasted or dropped into a terminal on another machine show a toast with how far the upload got while it takes a while, and a file that can't be sent (over 8 MB, unreadable, refused) says why instead of being left out silently.

- [#146](https://github.com/eli0shin/herdr-frontend/pull/146) [`80d379f`](https://github.com/eli0shin/herdr-frontend/commit/80d379f25de05cffa1a618e7f4c2a6bfb965357e) Thanks [@eli0shin](https://github.com/eli0shin)! - The tab strip scrolls sideways when its tabs don't fit, and they keep their width. On the desktop a trackpad's sideways swipe, Shift and the wheel, or the plain wheel scrolls it (one notch, one step, landing in its frame; the wheel no longer steps through tabs). On iPhone and iPad a finger's swipe across the tabs scrolls them, and the sidebar button stays put; a tab held for half a second drags to a new place when moved, or opens its menu when let go. Showing a tab by any means (a key, a click, the picker, a new tab) scrolls it into view at once.

## 0.3.4

### Patch Changes

- [#142](https://github.com/eli0shin/herdr-frontend/pull/142) [`f3627c6`](https://github.com/eli0shin/herdr-frontend/commit/f3627c651df7827a4ed746df4df9a3d378db6b9f) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad, the Agents sidebar's header drops its "Agents" title and adds Spaces and Settings buttons. Settings are native: a floating window on iPad and full screen on iPhone, with the font (a page of its own, with fonts added from Files), the font size (a stepper), and Machines, where each machine connects with a tap and can be edited, deleted or added, beside the machines the connected core relays and this device's key to copy.

- [#141](https://github.com/eli0shin/herdr-frontend/pull/141) [`125f1f3`](https://github.com/eli0shin/herdr-frontend/commit/125f1f3141b443d5d0fc9fe3069ad531cf43aa91) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad, a three-line button at the tab strip's start and a swipe in from the left edge open the Agents sidebar, and a swipe to the left across it closes it. On iPhone and in iPad portrait it's a drawer over the terminal, which keeps its size, closed by a tap or a swipe beside or across it or by opening an agent; iPad landscape keeps pushing the terminal aside. A short tap on a terminal clears a selection before its click, as the pointer's does, and `just ios-sim` and `just ios-install` take a name with spaces.

- [#140](https://github.com/eli0shin/herdr-frontend/pull/140) [`aebb7f8`](https://github.com/eli0shin/herdr-frontend/commit/aebb7f8a6a005d4b37f022bf77ff32abcb064694) Thanks [@eli0shin](https://github.com/eli0shin)! - The working spinners no longer stutter or jump back a step when a popup, menu, dialog, copy mode's bar or the peek opens or closes. Those now draw in a surface of their own above the spinners, so the spinners keep turning in their own layers the whole time instead of being handed to the window and back, and the window no longer redraws for each step while a popup with no spinner of its own is open. The spinners also read the same clock as everything else the window animates, so a spinner the window draws (the picker's) and the sidebar's always show the same step.

- [#143](https://github.com/eli0shin/herdr-frontend/pull/143) [`2a013ac`](https://github.com/eli0shin/herdr-frontend/commit/2a013ac722340d2290c1ce4e5cdaccac68d9247a) Thanks [@eli0shin](https://github.com/eli0shin)! - A narrow sidebar row (the iPhone's drawer) truncates its ticket instead of drawing it under the workers chip.

- [#136](https://github.com/eli0shin/herdr-frontend/pull/136) [`c73d505`](https://github.com/eli0shin/herdr-frontend/commit/c73d5053c4b14952aa283a981240df62956c5c20) Thanks [@eli0shin](https://github.com/eli0shin)! - The update check, `herdr-frontend update` and `install.sh` read the latest release with the GitHub CLI's token when `gh` is installed and logged in, so they get GitHub's 5000 requests an hour instead of the 60 an address gets without one. The token goes to `curl` on its stdin, never in its arguments or on disk; without `gh`, or logged out, the check works as before.

## 0.3.3

### Patch Changes

- [#134](https://github.com/eli0shin/herdr-frontend/pull/134) [`24eacb6`](https://github.com/eli0shin/herdr-frontend/commit/24eacb63d25b1eb62c6a39324a87797ff67880c6) Thanks [@eli0shin](https://github.com/eli0shin)! - The app checks for a new release every hour instead of every 6 hours, and `update_check_minutes` in `settings.json` sets how often (at least 5 minutes; an edit applies without a restart). It also checks right after the machine wakes from sleep or the network comes back.

## 0.3.2

### Patch Changes

- [#132](https://github.com/eli0shin/herdr-frontend/pull/132) [`a5a664d`](https://github.com/eli0shin/herdr-frontend/commit/a5a664d06f1669d0bf5f0ad5e375e946d96f35f5) Thanks [@eli0shin](https://github.com/eli0shin)! - A machine whose core refuses its layout ("needs update" or "needs login") right after announcing a change is no longer read again and again in a tight loop. It's read again on the next change, a reconnect or a resync.

- [#122](https://github.com/eli0shin/herdr-frontend/pull/122) [`4745a4c`](https://github.com/eli0shin/herdr-frontend/commit/4745a4c017fe3f23636191799ade911046bad004) Thanks [@eli0shin](https://github.com/eli0shin)! - On macOS, right-clicking herdr-frontend's Dock icon shows its menu, with its window and Quit, instead of "Application Not Responding".

- [#127](https://github.com/eli0shin/herdr-frontend/pull/127) [`c4ade1c`](https://github.com/eli0shin/herdr-frontend/commit/c4ade1cc21617148ffdfa625569f5e5871b81e28) Thanks [@eli0shin](https://github.com/eli0shin)! - The frontend selection file, which tells Eli's tools whether to drive herdr-frontend or Herdr app, moved to herdr-frontend's own config folder: `~/.config/herdr-frontend/frontend` (or `$XDG_CONFIG_HOME/herdr-frontend/frontend`). The herdr TUI's `~/.config/herdr/frontend` is no longer read.

- [#128](https://github.com/eli0shin/herdr-frontend/pull/128) [`5834d41`](https://github.com/eli0shin/herdr-frontend/commit/5834d418650fbb0f544e78575698c79b819ef0fa) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux, Nerd Font icons, emoji, wide characters and characters the terminal font lacks are drawn as Ghostty draws them there. The prompt's icons showed as empty boxes before.

- [#120](https://github.com/eli0shin/herdr-frontend/pull/120) [`86cf491`](https://github.com/eli0shin/herdr-frontend/commit/86cf49143cca039d6c2ccc83f005553068010321) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux under Wayland, the working spinners turn in small surfaces of their own, so a spinner's step no longer redraws the window: with two agents working, the GPU is about 6% busy instead of 15%.

- [#131](https://github.com/eli0shin/herdr-frontend/pull/131) [`32785ef`](https://github.com/eli0shin/herdr-frontend/commit/32785ef9523ace23a429126c15f790c29223487b) Thanks [@eli0shin](https://github.com/eli0shin)! - The "Layout changed elsewhere" and "Layout kept changing elsewhere; edits were not saved" toasts are gone: when another screen's change to the layout overtakes an edit made here, the window just shows that layout. "Layout unavailable" now shows only when an edit, new tab, new space or split can't be made, never on its own from a background layout read.

- [#123](https://github.com/eli0shin/herdr-frontend/pull/123) [`18bd3e9`](https://github.com/eli0shin/herdr-frontend/commit/18bd3e925ad2403fd4b0c8baf343027aeb1a3c93) Thanks [@eli0shin](https://github.com/eli0shin)! - J and K move the selection in every popup without a text field: the settings dialog, the Machines dialog and a machine's menu, the machine filter, the sort menu, and the tab and terminal menus. H and L do what that popup's ← and → do. Popups with a field still type the letters.

- [#130](https://github.com/eli0shin/herdr-frontend/pull/130) [`a5cc25b`](https://github.com/eli0shin/herdr-frontend/commit/a5cc25ba3683a3d5f053f6447827c50e3ed37da6) Thanks [@eli0shin](https://github.com/eli0shin)! - Closing a tab that review opened (a Diff or Review tab) goes back to the Review Queue however it closes: its program quitting, or closing its tab or pane from herdr-frontend. Closing it from herdr-frontend used to show the tab to its left instead. Any tab a program opens from the shown tab goes back there when you close it.

- [#133](https://github.com/eli0shin/herdr-frontend/pull/133) [`fbeca53`](https://github.com/eli0shin/herdr-frontend/commit/fbeca53ca57cc302bf0f910b8358f3d1cef95101) Thanks [@eli0shin](https://github.com/eli0shin)! - Scrolling goes to the pane under the pointer, as in Herdr app, without focusing it. That includes a pane beside the focused one, and the window while another app is in front. Before, the wheel did nothing over a pane whose program takes the mouse or is on the alternate screen, such as an agent's chat, unless that pane was focused and the window was in front.

## 0.3.1

### Patch Changes

- [#118](https://github.com/eli0shin/herdr-frontend/pull/118) [`f28b675`](https://github.com/eli0shin/herdr-frontend/commit/f28b675af5d6df8e6ae299c90cbb91deb9c3d187) Thanks [@eli0shin](https://github.com/eli0shin)! - Releases build their Linux download. 0.3.0 has none: libghostty-vt's build took the release's tag for a Ghostty release of its own and stopped.

## 0.3.0

### Minor Changes

- [#107](https://github.com/eli0shin/herdr-frontend/pull/107) [`75636dd`](https://github.com/eli0shin/herdr-frontend/commit/75636dd84007ef44131d87771ef14155bf251ca8) Thanks [@eli0shin](https://github.com/eli0shin)! - herdr-frontend builds for iPhone and iPad (`docs/ios.md`): a UIKit host draws the app through Rune, connected to herdr-core on a machine over SSH with the app's own key, with the desktop's keymap on a hardware keyboard (held keys repeat), a key bar with Escape, latching modifiers and paste over the on-screen keyboard, which resizes the terminal, touch scrolling with iOS momentum, iOS-style touch selection with Copy and Paste, trackpad scrolling on iPad, the desktop's icon, and SF Mono or a font picked in Files. `just ios-sim` opens it in the simulator and `just ios-install` installs it on paired devices. Its screens come next.

### Patch Changes

- [#103](https://github.com/eli0shin/herdr-frontend/pull/103) [`778bb8c`](https://github.com/eli0shin/herdr-frontend/commit/778bb8c3b487dd5350db3fd05f89ab326c9c5653) Thanks [@eli0shin](https://github.com/eli0shin)! - The app icon fills its whole shape in the Dock and Finder on macOS 26 and later, with no gray tile around it. It's now an Icon Composer icon in an asset catalog; older macOS shows the same design.

- [#99](https://github.com/eli0shin/herdr-frontend/pull/99) [`0a99a56`](https://github.com/eli0shin/herdr-frontend/commit/0a99a56487cd4525fd80535075a2ad442998bdc5) Thanks [@eli0shin](https://github.com/eli0shin)! - On macOS, a window that quit unexpectedly no longer looks like it's still running. A program the window started just as it opened its control socket could keep that socket answering after the window was gone. The next launch then opened no window.

- [#114](https://github.com/eli0shin/herdr-frontend/pull/114) [`b31013f`](https://github.com/eli0shin/herdr-frontend/commit/b31013fe638ab8003dd7fac3d031fe493f6e5c4a) Thanks [@eli0shin](https://github.com/eli0shin)! - On macOS, `install.sh`, `herdr-frontend update` and the window's own update always install herdr-frontend into `~/Applications` and link the `herdr-frontend` command to it, so installing never needs sudo or admin rights. An older install's copy in `/Applications` moves there: it's removed where that needs no sudo, and otherwise left in place with one line saying so. A window restarts from the new copy.

- [#110](https://github.com/eli0shin/herdr-frontend/pull/110) [`eceeafe`](https://github.com/eli0shin/herdr-frontend/commit/eceeafe1138aa67f75bbd38d9b125250b7ec6d9a) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad, a touch selection's handles stand on the highlight's edges instead of about a character and a half to their left.

- [#111](https://github.com/eli0shin/herdr-frontend/pull/111) [`a26c75b`](https://github.com/eli0shin/herdr-frontend/commit/a26c75b4ff40aeef71d185961bdef73d7ce4d736) Thanks [@eli0shin](https://github.com/eli0shin)! - On iPhone and iPad, a short tap on a terminal reaches a program that takes the mouse as a click at that cell, so taps open Pi's message groups; it still brings up the keyboard.

- [#94](https://github.com/eli0shin/herdr-frontend/pull/94) [`c3be2e7`](https://github.com/eli0shin/herdr-frontend/commit/c3be2e76072d3a7338bf05eeb0fe099bde57bf21) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux, Ctrl chords work: the keymap reads `ctrl-g` sequences and `ctrl-h/j/k/l` as Ctrl, and Ctrl+C, Ctrl+D and the rest reach the terminal. Before, Rune's report of Ctrl as its primary key made every one a Cmd chord.

- [#101](https://github.com/eli0shin/herdr-frontend/pull/101) [`4eba2e6`](https://github.com/eli0shin/herdr-frontend/commit/4eba2e66896f69d570c85771eb8e68df1d632f3b) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux, the terminal font is found among the installed fonts through fontconfig, as Ghostty finds it, so Operator Mono draws Book and its own Bold by style name instead of the bundled JetBrains Mono.

- [#105](https://github.com/eli0shin/herdr-frontend/pull/105) [`f651a66`](https://github.com/eli0shin/herdr-frontend/commit/f651a66df6928ece68ca8a753c0ec9d193449df3) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux (x86_64), `install.sh` installs herdr-frontend into `~/.local/share` with its desktop entry and icon and links the `herdr-frontend` command, and the app updates itself from releases there as on macOS: "Restart to update" in the window, or `herdr-frontend update`.

- [#100](https://github.com/eli0shin/herdr-frontend/pull/100) [`5776aea`](https://github.com/eli0shin/herdr-frontend/commit/5776aea0c218265ca438d712fa22051399f0992f) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux, `cmd` in `keys.json` is Super, and the default keys add Ghostty's Linux keys for what Omarchy's Super chords keep from the window: Ctrl+Shift+T/W for tabs, Ctrl+Shift+O/E to split, Ctrl+Alt+arrows to move between panes, Ctrl+Shift+Enter to zoom a pane, Ctrl+Shift+P for the palette, Ctrl+, for settings, Ctrl+= / Ctrl+- / Ctrl+0 to zoom, Ctrl+Shift+F to search, and Ctrl+Insert or Ctrl+Shift+C to copy.

- [#104](https://github.com/eli0shin/herdr-frontend/pull/104) [`9961067`](https://github.com/eli0shin/herdr-frontend/commit/9961067e56f7aa4107b25aff8a910871802e7c8e) Thanks [@eli0shin](https://github.com/eli0shin)! - Releases can build a Linux download: `herdr-frontend-<version>-linux-x86_64.tar.gz`, with the binary, its desktop entry and icon, and the license files.

- [#112](https://github.com/eli0shin/herdr-frontend/pull/112) [`889d0f8`](https://github.com/eli0shin/herdr-frontend/commit/889d0f84daf9265a8fd468eeaa8ac084521cfe29) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux, terminal text is closer to Ghostty's there: hinted like FreeType's light hinting, glyphs centered by whole pixels, and the cell sized from FreeType's whole-pixel font size, so Operator Mono at 20.4 pt gets Ghostty's cell. JetBrains Mono matches Ghostty's pixels; Operator Mono's hinting doesn't yet.

- [#98](https://github.com/eli0shin/herdr-frontend/pull/98) [`7c7c562`](https://github.com/eli0shin/herdr-frontend/commit/7c7c562861e9c9105275454fb0587b5ffe94a8cd) Thanks [@eli0shin](https://github.com/eli0shin)! - On Linux, the window has the app id `dev.herdr.frontend` for Hyprland's window rules, leaves its place and size to the compositor, and shows folders with `xdg-open`. The README's "With Hyprland" has Omarchy's rules.

## 0.2.1

### Patch Changes

- [#92](https://github.com/eli0shin/herdr-frontend/pull/92) [`1804bea`](https://github.com/eli0shin/herdr-frontend/commit/1804beae71860761eb79b2b9d59a23a38bd82c7a) Thanks [@eli0shin](https://github.com/eli0shin)! - What you type shows up about 15 ms sooner (the median, on a 60 Hz display). The frame that sends a key, an input method's commit or a click waits up to 4 ms for the program's echo and draws it. An echo that comes later draws in an urgent frame that doesn't wait for the display's next refresh. Output you didn't type, a flood included, keeps the display's pace and costs the GPU what it did.

- [#91](https://github.com/eli0shin/herdr-frontend/pull/91) [`36a4eee`](https://github.com/eli0shin/herdr-frontend/commit/36a4eeed6aeaab6c1a5b585df34c3aa5d67ba5fb) Thanks [@eli0shin](https://github.com/eli0shin)! - Terminal text in an installed font now sits centered in its cells where Ghostty draws it, within a fiftieth of a pixel. Before, every glyph was up to a quarter of a pixel off, to the left at some zooms and to the right at others, so narrow letters and icons in a column looked slightly out of line. The centered copies of the font are made the first time each size is drawn and kept in the state folder (`fonts/centered/`). Until they're ready, text draws as it did before.

- [#89](https://github.com/eli0shin/herdr-frontend/pull/89) [`b309bd9`](https://github.com/eli0shin/herdr-frontend/commit/b309bd97e64c8c27bc9eb72a9dc7c7883d24d75b) Thanks [@eli0shin](https://github.com/eli0shin)! - Resizing the window or zooming in or out now lays the panes out in the same frame. Before, panes stayed at their old size for one frame. Working spinners also move with their row in the same refresh every time. Before, a spinner could trail its row by one refresh, for example just after a window resize ended.

## 0.2.0

### Minor Changes

- [#79](https://github.com/eli0shin/herdr-frontend/pull/79) [`3bda7e3`](https://github.com/eli0shin/herdr-frontend/commit/3bda7e31d89829293d12bf17ed0e9e20445985c5) Thanks [@eli0shin](https://github.com/eli0shin)! - herdr-frontend installs with `curl -fsSL https://raw.githubusercontent.com/eli0shin/herdr-frontend/main/install.sh | bash` and keeps itself up to date: it downloads each new release in the background, says "herdr-frontend <version> is ready" at the bottom of the sidebar, and one click on Restart to update (or `herdr-frontend update` in a shell) swaps it in and restarts, with your terminals still running.

### Patch Changes

- [#82](https://github.com/eli0shin/herdr-frontend/pull/82) [`1656e05`](https://github.com/eli0shin/herdr-frontend/commit/1656e0573287e78f48703c9bad787d0e222fb5aa) Thanks [@eli0shin](https://github.com/eli0shin)! - The "herdr-frontend <version> is ready" notice now appears reliably: the update check and download no longer stall when the window connects to herdr-core at the same moment, and Restart to update no longer gets stuck on "Checking…" or "Restarting…". `herdr-frontend update` no longer says a window that's slow to answer is too old to restart.

## 0.1.4

### Patch Changes

- [#73](https://github.com/eli0shin/herdr-frontend/pull/73) [`96afb71`](https://github.com/eli0shin/herdr-frontend/commit/96afb7123eb438b561b954b5ea69512ad365e7d2) Thanks [@eli0shin](https://github.com/eli0shin)! - herdr-frontend uses far less GPU. A spinner step now redraws only the spinner instead of the whole window (Rune's macOS damage redraw). Each frame paints the window's background once, from the frame's clear, instead of filling it again under the tab area and every pane. And the window has no shadow anymore: macOS redrew it for every frame, which cost more than drawing the frame. Without it, the light line macOS drew along the window's edges is gone too, so tiled under SketchyBar the terminal background runs right up to the bar. Full screen on a 5K display, with agents working the GPU goes from 67% to 13% busy, and with a terminal streaming output from 70% to 25%.

- [#77](https://github.com/eli0shin/herdr-frontend/pull/77) [`38e07f6`](https://github.com/eli0shin/herdr-frontend/commit/38e07f6ca748121f369e222dc221a374dbf079c8) Thanks [@eli0shin](https://github.com/eli0shin)! - Working spinners no longer cost the GPU anything you'd notice. Each one turns in a small layer of its own, so a step redraws only that spinner and the rest of the window stays untouched. They also step 12 times a turn instead of 36, still once every 0.9 s. Full screen on a 5K display with an agent working, herdr-frontend goes from about 13% GPU busy to under 1%, about what it costs with no agent working. While a popup, menu, dialog or the peek is open, spinners turn the way they did before, so nothing draws over it.

## 0.1.3

### Patch Changes

- [#61](https://github.com/eli0shin/herdr-frontend/pull/61) [`33a378e`](https://github.com/eli0shin/herdr-frontend/commit/33a378e4847689eaa45db5e0650b1f3d1764bf9b) Thanks [@eli0shin](https://github.com/eli0shin)! - Keys, typed text and clicks a program tracks go out to the program in the frame that handled them, instead of sometimes waiting for the next one. `HERDR_FRONTEND_LATENCY=<file>` traces where each key's and click's time goes on its way to the screen, and `just latency` measures it on an isolated core (`docs/latency.md`).

- [#71](https://github.com/eli0shin/herdr-frontend/pull/71) [`5a62a27`](https://github.com/eli0shin/herdr-frontend/commit/5a62a27a7eb76df161e392040c3a0dd9a63cb390) Thanks [@eli0shin](https://github.com/eli0shin)! - Neovim started in the focused pane keeps herdr-frontend's grid with Herdr app open on the same core: when a program there turns on in-band size reports, herdr-frontend tells it its size again a moment later, after Herdr app has answered, so Neovim no longer lays out at Herdr app's grid.

- [#70](https://github.com/eli0shin/herdr-frontend/pull/70) [`f825c43`](https://github.com/eli0shin/herdr-frontend/commit/f825c4379127b3fb88afb9d7dbe94c068e9a9884) Thanks [@eli0shin](https://github.com/eli0shin)! - Neovim keeps herdr-frontend's grid with Herdr app open on the same core: a new pane's terminal starts at that pane's grid, and focusing a pane tells the program herdr-frontend's size again, so its first frame no longer comes out cut up and wrapped.

## 0.1.2

### Patch Changes

- [#63](https://github.com/eli0shin/herdr-frontend/pull/63) [`ce7f5d9`](https://github.com/eli0shin/herdr-frontend/commit/ce7f5d9641aa31ff96297e78618572c0a8093895) Thanks [@eli0shin](https://github.com/eli0shin)! - The app never writes its config folder (`~/.config/herdr-frontend`) any more, so `settings.json`, `keys.json`, themes and programs can live in dotfiles without diffs. Everything it writes now goes in `~/.local/state/herdr-frontend`: the window's place, the view, the sidebar's shared state, the Agents list's times, `keys.error`, the control socket, and the zoom. The zoom keys no longer change `settings.json`. Its `zoom` is the starting value, and editing it still changes the zoom. State files left in the config folder by older versions are moved over at the first launch.

- [#54](https://github.com/eli0shin/herdr-frontend/pull/54) [`efc7e6d`](https://github.com/eli0shin/herdr-frontend/commit/efc7e6d2868f33e6222eff5f9f41892573ac0b4a) Thanks [@eli0shin](https://github.com/eli0shin)! - Terminal text stays on its cells at every zoom. When zoomed (1.1 by default), each glyph sat a fraction of a pixel further off its column than the last. By the end of a long line the cursor, the selection and copy mode's cursor covered the wrong letters, and text crowded the Nerd Font icons beside it. Each glyph now sits on its own cell across the whole line, under the cursor and selection that mark it.

- [#62](https://github.com/eli0shin/herdr-frontend/pull/62) [`ca8be95`](https://github.com/eli0shin/herdr-frontend/commit/ca8be95672243b3389a97a855b13d43d97296aad) Thanks [@eli0shin](https://github.com/eli0shin)! - No more animations. Every change now shows in the frame that draws it: the sidebar opening and closing, panes splitting and resizing, popups, menus and the palette opening and closing, the palette's list moving, toasts, selections and hover highlights, and a mouse wheel's notch scrolling the sidebar, a popup list, the keys help or the tab strip. The only motion left is the working spinner, and every spinner on screen now points the same way at the same moment, as in Herdr app.

- [#58](https://github.com/eli0shin/herdr-frontend/pull/58) [`dc76e5e`](https://github.com/eli0shin/herdr-frontend/commit/dc76e5e5605c2c753a772f5a214ba98f854ad80f) Thanks [@eli0shin](https://github.com/eli0shin)! - In the Agents list, an orchestrator's colored left border follows the section it sits in: an idle orchestrator lifted to Working by a working worker gets the working border, and the same holds for Needs you and Done. Workers nested under an orchestrator have no border; their spinner or dot stays. Other rows are unchanged.

- [#56](https://github.com/eli0shin/herdr-frontend/pull/56) [`3730fa8`](https://github.com/eli0shin/herdr-frontend/commit/3730fa867eb3da95161cf5b95639812241591fad) Thanks [@eli0shin](https://github.com/eli0shin)! - The sidebar and chrome text draws in Operator Mono Medium, which gives it the weight of Herdr app's labels (Herdr app thickens its Book face with font smoothing). Terminals stay in Book. Tab pills and Agents rows are now as wide and tall as Herdr app's at the same zoom. Program icons in the Agents list, the PR finder and the peek take the program's color, as the tab bar's do, so Pi's is purple.

- [#60](https://github.com/eli0shin/herdr-frontend/pull/60) [`dc31c26`](https://github.com/eli0shin/herdr-frontend/commit/dc31c261355ad9d1ac9baa9d2fc8a0efb4ad53e3) Thanks [@eli0shin](https://github.com/eli0shin)! - Every pane shown in the window in front now keeps its terminal at the pane's size, not just the focused one. After a split, a close, a divider drag, a sidebar toggle, a window resize or a zoom, each pane redraws at its new size at once, without a click. Split panes are sized in whole terminal cells, so each terminal's grid reaches the divider. Divider drags snap to cell boundaries, and the resize keys (`alt-shift-h/j/k/l`) move a divider 5 columns across or 2 rows down per press. A grid that doesn't fill its pane's height sits at the pane's bottom, with the leftover above it. Space a pane hasn't filled yet shows the terminal's background, not the grey split-gap color.

- [#55](https://github.com/eli0shin/herdr-frontend/pull/55) [`a647043`](https://github.com/eli0shin/herdr-frontend/commit/a6470430cbecb1c75f00351811f7da4b7a3c8f7f) Thanks [@eli0shin](https://github.com/eli0shin)! - Popup lists (the command palette, the pickers, the settings and machine dialogs) are one flat list that the mouse wheel and trackpad scroll, leaving the selection where it is. A list that fits doesn't scroll, and the palette keeps its height as you move through it. Key hints in the palette, menus and keys help show your prefix key when a command has one (`ctrl-g t` for New tab, `ctrl-g shift-q` for Close tab), and another key only when it has none. The palette no longer offers "Reset to the default keys", and the tab strip no longer shows a `ctrl-g …` indicator while a prefix is pending.

- [#64](https://github.com/eli0shin/herdr-frontend/pull/64) [`b5b7860`](https://github.com/eli0shin/herdr-frontend/commit/b5b7860044777ccdfd8250ab5e758008cdfa6a3d) Thanks [@eli0shin](https://github.com/eli0shin)! - A program that redraws when its pane changes size (Pi, Neovim without in-band size reports, any full-screen program) no longer ends up torn, wrapped or shifted after the sidebar closes, a zoom, a window resize or a new pane taking its size. A shown pane now resizes its terminal as it sends its new size, so the program's redraw is read at the right grid.

- [#65](https://github.com/eli0shin/herdr-frontend/pull/65) [`a7b735b`](https://github.com/eli0shin/herdr-frontend/commit/a7b735b9a8e4463364400a44686b6c568e6f2bd6) Thanks [@eli0shin](https://github.com/eli0shin)! - A trackpad (and its momentum) or a free-spinning wheel scrolls a terminal's scrollback smoothly, by the pixel, instead of a line at a time. Distances are the same as before and the same as Herdr app's: a line per cell height of travel, times `terminal_scroll_speed`. The screen moves in the frame the scroll arrives, rather than after the terminal's worker answers. A notched mouse wheel still moves three whole lines a notch, and programs that track the mouse still get whole wheel events.

- [#57](https://github.com/eli0shin/herdr-frontend/pull/57) [`9242760`](https://github.com/eli0shin/herdr-frontend/commit/924276092be1cd69a2a7e794231f7acbc8ef9edb) Thanks [@eli0shin](https://github.com/eli0shin)! - The window no longer fights a tiling window manager. It saves its size and position only when it closes or quits, not on every resize, so it no longer records the corner AeroSpace parks hidden windows in or a frame AeroSpace gave it, and a saved place that's mostly off every display reopens centered. It never reopens zoomed or full screen. A double click on the tab strip or the sidebar's top row no longer zooms the window over the whole display and under AeroSpace's bar. Resizing no longer briefly gives the borderless window a title bar on every size change, which used up about half the UI thread while AeroSpace resized it.

## 0.1.1

### Patch Changes

- [#52](https://github.com/eli0shin/herdr-frontend/pull/52) [`af9a6cf`](https://github.com/eli0shin/herdr-frontend/commit/af9a6cff185006e92ec4412aa71114d8f77f3b9c) Thanks [@eli0shin](https://github.com/eli0shin)! - The macOS download is for Apple silicon only: the app is arm64, with no Intel build. Notarized releases now staple the notary ticket to the app rather than its zip, so the release job no longer fails after notarization.

## 0.1.0

### Minor Changes

- [#51](https://github.com/eli0shin/herdr-frontend/pull/51) [`378f17c`](https://github.com/eli0shin/herdr-frontend/commit/378f17c88a02cb7ad0e2b6c4002c3bb58c295fb4) Thanks [@eli0shin](https://github.com/eli0shin)! - Each release has a herdr-frontend .dmg for Apple silicon and Intel with its SHA-256, signed and notarized once the release secrets are set, and the app carries its license and third-party notices.

- [#49](https://github.com/eli0shin/herdr-frontend/pull/49) [`cbc2e1d`](https://github.com/eli0shin/herdr-frontend/commit/cbc2e1dcccf23b19e68eb024ca1de33739de41f5) Thanks [@eli0shin](https://github.com/eli0shin)! - Versioned releases: each release is tagged and published as a GitHub Release with its changelog, and `herdr-frontend --version` and the app bundle show the released version.

# iOS and iPadOS: research and UI prototype

Ticket 073. What an iPhone and iPad herdr-frontend would take, and how the desktop layout
adapts to an iPad mini and an iPhone. Nothing here is built: `prototypes/ios/` holds a throwaway
HTML prototype (§5), and Eli decides what happens next from §7.

Scope as Eli set it: the iPad layouts are designed for his **iPad mini (A17 Pro), 744 × 1133
pt**, full screen, landscape and portrait. A full-size iPad is secondary: the layouts only have
to scale up to it. The iPhone is portrait, plus landscape mainly with a hardware keyboard. Split
View and Stage Manager are out of scope.

## Sources

| Source | Version |
|---|---|
| herdr-core (`core:`), github.com/herdrdev/herdr-core | tag `v0.1.22` (`6e29846`), the installed `hc`, and `master` at `779b863` (2026-11-29) for the viewer code |
| Rune (`rune:`), github.com/anomalyco/rune | `15041b2`, the rev `Cargo.toml` pins |
| libghostty-vt | the 1.0.2 xcframework `ghostty-vt-sys` downloads, unzipped and checked with `lipo -info` |
| This repo | `main` at `387d5cb` |
| Herdr's phone app | [herdr.dev/mobile](https://herdr.dev/mobile/) and its [App Store listing](https://apps.apple.com/us/app/herdr/id6828898364). The app's source isn't public, so what it does on the wire is inferred from them and from the protocol, and marked as inferred. |
| Apple | the developer documentation pages linked where they're used |
| Builds | `cargo check --target aarch64-apple-ios` on this repo's crates and on Rune, Rust 1.99.1, Xcode 27.2, run for this doc and not committed (§2) |

## Summary

- **Reaching the core.** herdr-core listens only on a local Unix socket, and "`ssh box hc
  connect` is a remote core" (`core:schema/README.md` "Connecting"). Herdr's own phone app
  connects over SSH, with a key it makes on the phone or with Tailscale SSH, and no relay or
  account. An iOS herdr-frontend would do the same: an SSH client in the app runs `hc connect` on
  the Mac and speaks the same framed protocol over that channel. herdr-client already reads and
  writes a transport as plain byte streams, so SSH becomes one more transport.
- **Where terminals live.** On the cores, as now. iOS can't start processes, so the app only
  holds a copy of each shown terminal's screen (libghostty-vt), fed by the attach stream.
- **Stack reuse.** Every crate in the workspace passes `cargo check` for `aarch64-apple-ios` once
  `ghostty-vt-sys` links the xcframework's iOS slice, which is a few lines in its build script.
  Rune builds for iOS too and has an iOS host: `LayerHost` draws a `Runtime` into a
  `CAMetalLayer` that a UIKit view owns. What iOS lacks is the shell around it: a UIKit app that
  owns the view, the display link, touch, the hardware and on-screen keyboards
  (`UITextInput`), the clipboard and the safe areas. Rune hasn't built that shell yet; it's its
  M6 milestone.
- **Size and Neovim.** Ticket 059's corruption comes from a viewer that answers Neovim's mode
  2048 size query at a grid that isn't the pty's. An iOS herdr-frontend avoids it by keeping the
  desktop's rules: draw at the core's grid, answer at the core's grid, take the size only for
  panes shown in the foreground, and re-assert it on focus. Then every viewer's answer agrees.
  §4 walks through it.
- **Layout.** The prototype has three variants. A is the desktop shell, folded into a drawer on
  the iPhone. B is an inbox: a list that pushes the terminal. C is terminal first, with a dock of
  agents and a "Go to…" palette. I recommend A on the iPad mini, where the desktop's sidebar, tab
  bar and splits fit in landscape. On the iPhone I also recommend A: a single pane with a tab
  strip, the Agents list in a drawer, and a "! N" button that jumps to whoever needs you. §5 has
  the screenshots and the reasons.

## 1. Reaching herdr-core from iOS

### What Herdr's phone app does

Herdr's phone app ("Herdr", Herdr, Inc., iPhone and iPad, iOS 26 or later) says this about
itself:

- "Your phone talks to herdr-core on each machine over SSH. There's no Herdr account and no
  server of ours in between." It "makes its own SSH key on the phone; add it to the machine once,
  or use Tailscale SSH and skip that step." Away from home, "Tailscale or any VPN gets you
  there."
- "Connect one machine, and Herdr offers the others it knows about: the machines Herdr there
  already uses, the hosts in your SSH config and your Tailscale devices."
- "Watching from the phone never resizes anything on your computer." Opening a terminal lets
  you type straight in.
- Spaces come from the Herdr desktop app's layout ("spaces show up when the Herdr app runs
  there too"), with each tab drawn as a small map of its panes.
- Photos are "uploaded to your machine and the path is typed for the agent". While the app is
  open, an in-app banner says when an agent needs you or is done.

(herdr.dev/mobile; the App Store listing.) Several independent apps (Herdie, Corral, Bleat,
Dogr, Herdi) reach herdr the same way, over SSH or Tailscale, and some add their own relays.
None of that is needed here.

**Inferred from the protocol:** that app most likely runs `hc connect` over SSH on each machine,
reads the `herdr-app` documents for spaces, and attaches to watch as an `observe` viewer (which
never takes the size, `core:crates/herdr-core/src/viewers.rs` `touch`) or with `resumed: true`.
An observer's keys and replies are dropped (`viewer_input`), so when you type it has to attach as
an active viewer or send input another way. Its source isn't public, so this can't be checked.

### What herdr-core offers a remote viewer

- **No network listener.** "On Unix, core listens on a local Unix socket, not a public TCP
  port." "SSH handles login, host keys, and encryption. Core carries its protocol through that
  connection. Core does not add another encryption layer or authenticate a remote user itself"
  (`core:docs/security.md`). "Do not expose the socket or forward the raw API to people you would
  not trust with a shell on that machine."
- **The same protocol over SSH.** `hc connect` speaks the socket's protocol on stdin and stdout,
  "so `ssh box hc connect` is a remote core" (`core:schema/README.md`). That covers everything in
  `herdr-core-protocol.md`: the framed connection, events, attach streams with credit, `doc.*`,
  `machine.*`, `file.*` (read, write and edit a text file on a machine) and `terminal.put*`
  (upload a file, for a pasted photo).
- **Machines relay.** A machine added to a core shows its terminals in that core's snapshot as
  `machine/tN`, and its documents through `doc.get {on}` (`docs/machines.md`). One connection to
  the Mac therefore reaches devbox and the others, as on the desktop.
- **Viewer kinds** (`core:schema/README.md` "Attach streams", `viewers.rs`):
  - An *active* viewer (the default) takes the size when it attaches, types, resizes or gains
    focus. The most recently active one holds it.
  - `resumed: true` attaches without taking anything; that's how herdr-frontend attaches every
    pane (`docs/interop.md`).
  - `observe: true` never takes the size, and its keys, focus and automatic replies are dropped.
    With `resize_notifications` it gets RESIZE plus a fresh paint whenever the grid changes.
  - When a viewer leaves (a closed channel or a dropped connection), the size goes back to the
    next most recently active viewer (`viewers.rs` `detach`, then `apply_size`).

### Recommended transport

An SSH client inside the app, opening one exec channel that runs `hc connect` on the Mac.
herdr-client already gets a connection's input and output as boxed `Read` and `Write`
(`crates/herdr-client/src/transport.rs`, `Opened`), so an SSH channel is a new `Transport`
variant next to `Hc` and `Socket`. Reconnects, the supervisor, flow control and everything above
it stay as they are.

- **SSH library.** A pure-Rust client (russh is the usual one) keeps the whole client in Rust.
  iOS has no `ssh` binary, and an app can't spawn one.
- **Keys.** The app makes its own key and keeps it in the Keychain. A Secure Enclave key would
  never leave the phone, but it can only be P-256 (`ecdsa-sha2-nistp256`), not Ed25519. Eli adds
  the public key to the Mac's `authorized_keys` once. Tailscale SSH works without one.
- **Network.** At home, the Mac's address; away, Tailscale. Remote Login must be on.
- **Finding `hc`.** A non-interactive SSH command doesn't load the login shell's `PATH`. Run it
  through the login shell (`$SHELL -lc 'exec hc connect'`), or use the path saved when the
  machine was first added. This is the same problem `find_hc` solves on the desktop.
- **One connection or one per machine.** Through the Mac, as the desktop does, devbox's agents
  disappear whenever the Mac sleeps or is off the network. Connecting to each machine directly,
  as Herdr's phone app does, keeps them, but each one needs its own key and route. Decision 2 in
  §7.

### Where the iOS app's terminals live

On the cores: the Mac's, and each machine's. An iOS app can't start processes, so nothing runs
on the phone. The app holds one libghostty-vt terminal per attached pane, fed by the attach
stream's first paint (screen, history, title), and draws it at the core's grid. A new tab, a
split or a command is a `terminal.run` on the space's machine, as on the desktop.

iOS suspends an app soon after it leaves the screen, and "while the app is suspended the system
may choose to reclaim resources out from underneath a network socket" ([TN2277](https://developer.apple.com/library/archive/technotes/tn2277/_index.html)). *May*: a
suspended app's connection can also linger, and a phone that drops off Wi-Fi sends nothing. So
the app doesn't rely on iOS to close it. When its scene goes to the background, it detaches every
pane and closes the SSH channel itself, inside a
[`beginBackgroundTask`](https://developer.apple.com/documentation/uikit/uiapplication/beginbackgroundtask(withname:expirationhandler:)),
which gives it a short while to finish. It reconnects when it comes back, as after any dropped
connection (`herdr-core-protocol.md` §1 "Reconnect"): a fresh snapshot, documents read again, and
every shown pane reattached with `resumed: true`. If the network vanishes before the app can
close (a tunnel, flight mode), the core keeps the phone's viewers until the Mac's end of the SSH
session ends: sshd's `ClientAliveInterval` (off by default; setting it on the Mac shortens the
wait) or TCP's own timeouts. The desktop's next real use takes the size back sooner.

### Shared state, config and the rule about Herdr app's files

- **Shared through herdr-core, so it carries over:** terminals, status, labels (`herdr.seen`,
  `herdr.pinned`, …) and each machine's `herdr-app` layout document. The iOS app reads and writes
  them as the desktop does, under the same compare-and-set rules (`herdr-core-protocol.md` §3).
- **herdr-frontend's own files on the Mac:** `~/.config/herdr-frontend` (settings, keys, theme,
  programs) and `~/.local/state/herdr-frontend` (view, space colors, sort, machine filter). An
  iOS app can't read the Mac's disk, but the core's `file.read` on the Mac can. That reads
  herdr-frontend's own config, which the rule allows. Herdr app's files stay off limits.
- **State that should agree across devices**, such as space colors, the sort and the hidden
  machines, could move from `shared.json` into a herdr-core document of herdr-frontend's own
  (`doc.set` takes any name). Each device's own view (focus, zoom, active tab) stays per device,
  as it is per window now. Decision 4.
- **Never** Herdr app's `~/.config/herdr-app`, its `shared.json`, fonts or sockets, from the
  phone as from the desktop.

## 2. Stack reuse

### Rune on iOS

- **`LayerHost`** (`rune:crates/rune/src/platform/embed.rs`). It "attaches a new Rune runtime
  and Metal surface to `layer` (`CAMetalLayer *`)" for "UIKit / SwiftUI / AppKit [views] driven
  by `CADisplayLink`". The host calls `resize(viewport, scale)` and `frame()`, and pauses frames
  while backgrounded ("Metal forbids drawable acquisition after `didEnterBackground`"). The
  changelog records "`target_os = "ios"` builds" for `aarch64-apple-ios` and the simulator, and
  Rune's native Metal backend running on iOS (`rune:changelog/unreleased/2026-10-30-ios-embed.md`,
  `2026-10-31-metal-ios.md`). On iOS, `from_core_animation_layer` turns on touch controls and
  follows the system text size.
- **Input goes in through the runtime.** The host feeds `Runtime::touch(id, phase, x, y, time)`,
  `pointer_*`, `key`, `key_with` and `physical_key_input`, and `ime(Ime)`
  (`rune:crates/rune/src/runtime/input/api.rs`). Taps, long presses, pans, pinches and drags are
  recognized from touches (the `touch-*` entries in `rune:changelog/unreleased/`).
  `chord::press` names a key by `tx.key_base()`, the character it types with no modifiers.
  Rune's winit path has no base on iOS (`rune:crates/rune/src/window/keys.rs`), but under
  `LayerHost` the host supplies it: `key_with` and `physical_key_input` take a `base`, which the
  UIKit host fills from `UIKey.charactersIgnoringModifiers`.
- **Safe areas and the keyboard.** `Runtime::set_safe_area` and `set_keyboard_inset`, read in
  views as `Cx::safe_area()` and `Cx::keyboard_inset()` (`runtime/cx.rs`). The host sets them from
  UIKit.
- **What isn't there yet.** Rune has no UIKit shell: its plan lists "**M6 — iOS.** iOS shell,
  `UITextInput`, `RuneView` for embedding in SwiftUI" (`rune:PLAN.md` §10). The clipboard has no
  iOS backend (`clipboard/native.rs` returns no board on iOS), and links are "not wired yet
  (winit owns the scene delegate)" (`rune:crates/rune/README.md`). So the app needs a thin UIKit
  host: a view whose layer is a `CAMetalLayer`, a `CADisplayLink`, `UITextInput` for the
  on-screen keyboard and dictation, `pressesBegan` and `UIKeyCommand` for hardware keys,
  `UIPasteboard`, `UIPointerInteraction`, and the safe-area and keyboard-frame callbacks. This
  can be written in Swift or in Rust with objc2. Either way it should be shared with Rune
  upstream rather than kept here.
- **Multitasking.** Split View and Stage Manager are out of scope. Full screen still resizes
  (rotation, the keyboard), which `LayerHost::resize` covers.
- **Verified for this doc:** `cargo check -p rune --target aarch64-apple-ios` passes at the
  pinned rev, with warnings only.

### libghostty-vt's iOS slices

The 1.0.2 xcframework `ghostty-vt-sys` already downloads holds `ios-arm64/libghostty-vt-fat.a`
and `ios-arm64-simulator/libghostty-vt-fat.a`, each arm64 (`lipo -info`), with their headers
(`terminal-rendering.md` "Building and linking from Rust"). `crates/ghostty-vt-sys/build.rs`
panics on any OS but macOS and Linux. Linking iOS means picking the slice for `ios` and
`ios-sim` and copying its archive, with no `lipo -thin`.

### Our crates

`cargo check --target aarch64-apple-ios`, run for this doc:

| Crate | Builds for iOS | What iOS needs |
|---|---|---|
| herdr-proto, herdr-shared, copy-mode, font-shift, model | Yes, as they are | Nothing. They are pure Rust. |
| herdr-client | Yes | `Transport::Hc` spawns `hc connect` and `find_hc` runs a login shell. Both compile but can't run on iOS. Add an SSH transport (§1). `Socket` goes unused. |
| ghostty-vt-sys | No: `build.rs` panics on `ios` | Link the iOS slice. With that change made locally, everything below passed `cargo check`. |
| terminal | Yes, given ghostty-vt-sys | `face::DEFAULT_DPI` is 72 only under `target_os = "macos"`; on iOS it would be 96. Use `target_vendor = "apple"`. |
| app (herdr-frontend) | Yes, lib and bins, given ghostty-vt-sys | It runs as a winit window (`App::run`). iOS needs `LayerHost` under the UIKit host, and the macOS-only parts below. |

Compiling isn't running. These parts of `crates/app` are macOS-only or desktop-only:

- **The glyph atlas.** Terminal glyphs are rasterized with CoreText under
  `#[cfg(target_os = "macos")]`, and elsewhere `rasterize` returns `None`
  (`view/terminal/glyph/mod.rs`, `coretext.rs`), so an iOS build would draw no terminal text.
  CoreText is on iOS too, so this is mostly widening the `cfg` to `target_vendor = "apple"` and
  checking that the `objc2-core-text` and `objc2-core-graphics` features build there.
- **Fonts.** Discovery goes through `CTFontCollection` (`config/fonts.rs`, `glyph/discovery.rs`).
  On iOS that sees only system fonts and fonts the app registers, so Operator Mono would have to
  ship in the app bundle. It's a commercial font, so whether its license allows embedding in an
  app is Eli's call (decision 6). SF Mono and Menlo are on every iPhone.
- **The window.** Borderless, its frame saved, no double-click zoom, AeroSpace (`window.rs`,
  `macos_window`). None of this applies on iOS. Native spinners put `CALayer`s on the window's
  AppKit view (`spinners.rs`, `RawWindowHandle::AppKit`); off macOS `native_spinners` is already false (`lib.rs`), so Rune
  draws the rings itself.
- **The control socket and CLI** (`control.rs`, a Unix socket in the state folder;
  `herdr-frontend ls | do | status`). There's no shell on the phone to run them, so drop them.
  Pi names tabs through the Mac's CLI, and the phone sees the new name in the layout document.
- **Auto-update and install** (`update.rs`, `install.sh`, `just install`). On iOS the App Store
  or TestFlight updates the app. Drop them.
- **`reveal` and opening things.** `open` in Finder (`lib.rs` `reveal`) doesn't exist on iOS;
  links open in Safari through the host.
- **Paths.** `home.rs` resolves XDG folders under the home directory. On iOS they move into the
  app's container.

### Distribution

- The release workflow signs with a **Developer ID Application** certificate
  (`docs/release.md` "Signing"), which "Sign[s] a Mac app before distributing it outside the Mac
  App Store" only. An iOS build needs an **Apple Distribution** certificate and an App Store
  provisioning profile from the same team
  ([certificates overview](https://developer.apple.com/help/account/certificates/certificates-overview/)).
  `APPLE_TEAM_ID` in the `signed-release` environment shows the paid membership is already
  there.
- **TestFlight** is the simplest way onto Eli's iPad mini and iPhone: upload a build to App Store
  Connect, then add internal testers, up to 100 team members with no review
  ([TestFlight](https://developer.apple.com/testflight/)). External testers and the public App
  Store both need App Review.
- An iOS build needs Xcode and the iOS SDK, so it runs on a macOS runner. PR CI stays on Linux,
  where `cargo check --target aarch64-apple-ios` can't link. Releases could add an iOS job next to
  the macOS one, uploading with an App Store Connect API key.

## 3. Input on touch

### Hardware keyboard (iPad mini, iPhone in landscape)

- Keys arrive as `UIPress` events with a `UIKey` (key code, modifiers, characters). By default
  iOS 15 and later "delivers physical keyboard events to the text input or focus systems first";
  setting
  [`wantsPriorityOverSystemBehavior`](https://developer.apple.com/documentation/uikit/uikeycommand/wantspriorityoversystembehavior)
  on a key command reverses that. The terminal view should take raw presses (`pressesBegan`) so
  that every key, Ctrl-G included, reaches `chord::press` and the keymap, as on the desktop.
  The host builds each key's `Mods` itself: ⌘ as `cmd` and Control as `ctrl`, as on macOS. Off
  macOS Rune's winit path reports Ctrl as `cmd`, which breaks every Ctrl chord in `chord.rs`
  (`linux.md` "Keys"); under `LayerHost` that path isn't used.
- **⌘ shortcuts.** The desktop's ⌘ bindings (⌘T, ⌘W, ⌘D, ⌘P, ⌘[ and ⌘]) work as key commands.
  iPadOS keeps a few for itself (⌘Tab, ⌘Space, ⌘H and the Globe key's shortcuts), so the keymap
  can't use those. Holding ⌘ shows the app's key commands, which is a free keys help.
- **Escape.** Apple's iPad keyboards have no Escape key. iPadOS can map Caps Lock to Escape
  (Settings › General › Keyboard › Hardware Keyboard › Modifier Keys), and ⌘. is the usual
  stand-in in iOS terminals. Decision 7.
- **The prefix.** Ctrl-G followed by a key works unchanged. A hardware keyboard hides the key bar,
  as Herdi and the Herdr app do.
- **Option as Alt.** The desktop's `option_as_alt` and the Alt word-motion bytes
  (`docs/settings.md`, `keys.md`) carry over unchanged, as long as the host passes each key's
  base character (§2).

### On-screen keyboard

- The terminal view takes text through `UITextInput`, with autocorrect, smart quotes and dashes,
  capitalization and spell checking off. Dictation and pasting through the keyboard come with it.
- **Key bar** (an
  [`inputAccessoryView`](https://developer.apple.com/documentation/uikit/uiresponder/inputaccessoryview)
  above the keyboard): esc, ctrl (sticky for the next key), tab, ⌃G (the prefix: a row then lists
  what the next key does), the arrows, `| ~ / -`, paste, and ⌄ to hide the keyboard. Herdr's app
  lets you choose the keys; that can come later from `keys.json`. The prototype has this bar.
- **The keyboard doesn't resize the terminal.** When it comes up, the pane keeps its grid and the
  view moves up so the bottom rows stay visible, where agents keep their input box and the
  cursor. Resizing on every show and hide would have every program on that pane, and the
  desktop's copy of it, redraw twice each time. Decision 8.
- **iPhone landscape with the on-screen keyboard.** The keyboard and key bar take more than half
  of the 402 pt height, so only about 10 to 13 rows show (screenshots in §5). It works for a
  quick answer. All chrome but the key bar hides, and the pane shows its bottom rows. Landscape is
  meant for a hardware keyboard.

### Selection, scrolling, copy mode and links

- **Scrolling.** A finger drag scrolls history pixel by pixel. That's the same path as the
  desktop's pixel-smooth scrolling from ticket 051 (`terminal-rendering.md` "Smooth scrollback"),
  with touch deltas in place of trackpad deltas. "↓ Latest" goes back to the bottom. When a
  program takes the mouse (an alternate-screen app), a drag in the pane scrolls the program
  instead, as on the desktop. Whether a flick coasts is decision 9.
- **Selection.** A long press selects the line under the finger. Taps extend it, and a callout
  offers Copy, Select all and more lines up. Copying puts the text on `UIPasteboard`. A
  character-precise selection with drag handles (`UITextInteraction`) is possible, but line
  selection covers copying a command or an error.
- **Copy mode.** ⌃G [ works as on the desktop, from the key bar or a hardware keyboard, with the
  whole Vim grammar of `crates/copy-mode` over the terminal's buffer.
- **Links.** A tap on a URL or a file link opens a small menu: Open (Safari, or the peek for a
  terminal address) and Copy. A file path can open in Neovim on that machine, as the desktop's
  link handler does (`feature-inventory.md` §17).

### Mouse and trackpad on iPad

- The pointer works as on the Mac: hover through `UIHoverGestureRecognizer`, and the pointer
  shape over dividers and links through `UIPointerInteraction`. A secondary click opens the
  terminal and tab menus.
- A two-finger trackpad scroll comes as a pan with continuous deltas when
  [`allowedScrollTypesMask`](https://developer.apple.com/documentation/uikit/uipangesturerecognizer/allowedscrolltypesmask)
  allows it, which feeds the same pixel-smooth scrolling.
- Mouse reporting to programs (clicks and the wheel in Neovim or an agent's TUI), drag-select and
  divider drags work as on the desktop, since Rune gets pointer events either way.

## 4. Eli's known pain: Neovim next to the desktop app

### What ticket 059 was

Neovim's first frame came out corrupted: windows cut up, rows starting mid-word, statuslines
missing. "The Herdr iOS app shows the same corruption." The cause (`docs/interop.md` "Two
viewers and in-band size reports"): Neovim turns on mode 2048 and from then on lays out by the
last in-band size report it hears, ignoring SIGWINCH. herdr-core passes every non-observe
viewer's AUTOMATIC_INPUT to the program. So every viewer's terminal answers Neovim's enable at
its own grid, and the last answer wins. herdr-frontend's terminal is always at the core's grid,
so its answer matches the pty. Herdr app's terminal sits at its own pane's grid, which for an
unshown tab is whatever it attached at, so when its answer lands last Neovim lays out for a grid
that is neither. #70 and #71 fixed it on the desktop: a terminal starts at its pane's grid,
focusing a pane re-asserts the size with the in-band report again, and the pane in use
re-asserts 100 ms and 1 s after an enable.

**Why Herdr's phone app corrupts too (inferred):** its answers come from a terminal that isn't
at the pty's grid, and over a network they tend to arrive last. Its source isn't public, so this
can't be confirmed.

### How an iOS herdr-frontend would behave

It keeps the desktop's rules (`docs/interop.md` "The size of a shared terminal"), all of which
are in `crates/app/src/state.rs` and carry over unchanged:

1. **Draw at the core's grid and answer at it.** Each pane's terminal follows the record's
   `size` events, so its mode 2048 answers (sent as AUTOMATIC_INPUT, `State::send_reply`) always
   match the pty, whoever holds the size. Two herdr-frontends, desktop and phone, always agree,
   which is what ends the 059 race. Only Herdr app's stale answers can still disagree, as today.
2. **Take the size only for panes shown in the foreground.** A pane the phone shows takes the
   size (RESIZE with its grid), as a pane shown in the desktop's front window does. Then the
   phone's own resize sends Neovim the report at that grid, and the desktop's terminal, which
   follows the `size` event, sends the same report. The desktop pane shows the smaller grid with
   background around it until it is used again.
3. **Give it back by leaving.** When the phone goes to the background, the app detaches its
   panes and closes the connection itself (§1), the core drops its viewers, and the size returns
   to the desktop, the next most recently active viewer (`viewers.rs` `detach`). The desktop's
   terminal resizes on the `size` event, and that resize sends Neovim the report at the desktop's
   grid. Nothing has to be clicked. If the network died first, the size stays with the phone
   until sshd ends the session on the Mac or the desktop pane is used.
4. **Real use takes it back, on either side.** The desktop takes it back on focus, a click,
   typing or coming to the front, and the phone takes it back on showing or focusing a pane, each
   with RESIZE then FOCUS(1) and, under mode 2048, its in-band report again.
5. **The re-assert after an enable keeps its 100 ms and 1 s.** Since both herdr-frontends answer
   at the same grid, the re-assert only matters against Herdr app.
6. **Mode 2048 and the on-screen keyboard.** Because the keyboard pans the view rather than
   resizing (§3), showing it sends no RESIZE and no new report, and Neovim doesn't redraw.

| Moment | Who holds the size | Neovim lays out at |
|---|---|---|
| Eli at the desk, phone in his pocket (app in the background, disconnected) | the desktop | the desktop's grid |
| He opens the agent on the phone | the phone (its shown pane takes it) | the phone's grid, from both viewers' matching reports |
| He brings up the keyboard and answers | the phone; the grid doesn't change | unchanged |
| He locks the phone | the desktop again: the app detached as it went to the background | the desktop's grid, from the desktop's resize report |
| He sits down and clicks the pane while the phone is still open | the desktop (real use) | the desktop's grid; the phone's copy follows and agrees |

Whether merely looking on the phone should take the size, or only typing (as in Herdr's app,
where "watching never resizes"), is decision 1. On the iPhone, reading a terminal at the
desktop's 200-column grid isn't practical, which is why I recommend that showing a pane takes
the size there.

## 5. Layout: the prototype

### Running it

`prototypes/ios/` is a self-contained static folder: `index.html`, `app.js` and a web manifest,
with no build step and nothing fetched from the network. It's throwaway: nothing in `crates/`
uses it.

- **On the Mac:** `just prototype-ios` serves it at `http://localhost:8073/`, or open
  `prototypes/ios/index.html` directly. A desktop browser shows a device frame, a panel with the
  variant, the device (iPad mini landscape and portrait first, an 11-inch iPad, iPhone portrait and
  landscape), the keyboard (on-screen or hardware), the key flows as one-click steps, and the
  state.
- **On the iPhone or iPad mini:** with the Mac and the device on the same Wi-Fi, open the second
  URL `just prototype-ios` prints (`http://<the Mac's LAN address>:8073/`). On a touch screen it
  fills the screen, picks iPhone or iPad by width and the orientation by the screen, and raises
  the real keyboard with the key bar above it. Add it to the Home Screen for full screen without
  Safari's bars. The pill at the top switches variants; ☰ there has the key flows, the keyboard
  mode and the state.
- Keys: tap a terminal to type (on the Mac, your keyboard works). Long-press a line to select.
  ⌃G is the prefix: t new tab, v split, s spaces, g go to (new: the desktop opens the picker
  with ⌘P, and ⌃G p is its previous tab), [ copy, j and k for the next and
  previous agent, b agents. ← and → switch variants on the Mac when you aren't typing.
- `prototypes/ios/shots.sh` renders every screenshot below with headless Chrome into
  `docs/images/ios/`. It needs Google Chrome, ImageMagick and bash 4 or later (Homebrew's).
- Look: arctic colors, and Operator Mono Book where it's installed, as on the Mac. On a phone,
  SF Mono stands in. Every change lands in one frame: there are no transitions, and the only
  motion is the working spinner.

### The three variants

- **A · Desktop shell.** The desktop's regions, folded as the width shrinks. iPad mini landscape:
  the Agents sidebar, the tab bar (space chip, tabs, ＋, "! N", the machine) and splits, as on the
  Mac. Portrait: the sidebar becomes an overlay (☰ or ⌘B) and splits stay. iPhone: one pane at a
  time, under a top bar (☰, the space or agent, "! N") and a strip of the space's tabs. The
  Agents list is a drawer, and a split tab shows its panes one at a time with a pane map.
- **B · Inbox.** iPhone: a navigation stack. The root is a large-title Agents list (with search),
  next to Spaces (each tab drawn as a map of its panes) and Machines, under a bottom tab bar.
  Opening an agent or tab pushes its terminal, with "‹ Agents" to go back. iPad: a list column
  (Agents, Spaces, Machines) beside the terminal, with no tab bar.
- **C · Terminal first.** The terminal always fills the screen. A dock of agents with their jump
  labels (iPhone portrait, along the bottom) or a rail (iPhone landscape on the left, iPad on the
  right) switches agents in one tap. The title pill opens "Go to…", a palette over agents, spaces
  and tabs, and commands, and replaces the tab bar. On the iPhone a swipe on the title goes to the
  next agent.

### iPad mini (744 × 1133 pt)

Landscape and portrait, home screen of each variant:

| | Landscape | Portrait |
|---|---|---|
| A | <img src="../images/ios/A-ipad-l.png" width="420"> | <img src="../images/ios/A-ipad-p.png" width="200"> |
| B | <img src="../images/ios/B-ipad-l.png" width="420"> | <img src="../images/ios/B-ipad-p.png" width="200"> |
| C | <img src="../images/ios/C-ipad-l.png" width="420"> | <img src="../images/ios/C-ipad-p.png" width="200"> |

With the on-screen keyboard up, and the popups:

| A, landscape, answering | A, portrait, answering | A, portrait, Agents overlay | B, Spaces | C, Go to… |
|---|---|---|---|---|
| <img src="../images/ios/A-ipad-l-answer.png" width="300"> | <img src="../images/ios/A-ipad-p-answer.png" width="150"> | <img src="../images/ios/A-ipad-p-agents.png" width="150"> | <img src="../images/ios/B-ipad-l-spaces.png" width="300"> | <img src="../images/ios/C-ipad-l-palette.png" width="300"> |

| B, portrait, answering | C, portrait, answering | A on an 11-inch iPad |
|---|---|---|
| <img src="../images/ios/B-ipad-p-answer.png" width="150"> | <img src="../images/ios/C-ipad-p-answer.png" width="150"> | <img src="../images/ios/A-ipad11-l.png" width="320"> |

What the mini's size means:

- Its points are about as small as an iPhone's (163 pt per inch, against about 153 on the
  6.3-inch iPhone the prototype models and 132 on an 11-inch iPad), so text at the same point
  size is physically smaller than on a big iPad. The prototype draws the
  terminal at 13 pt on the mini, 14 pt on an 11-inch iPad and 12.5 pt on the iPhone. The desktop
  uses Operator Mono at 18.7 pt. The phone's font size is decision 5.
- In landscape, a 300 pt sidebar leaves 833 pt: a two-pane split gets about 57 columns a pane at
  13 pt in Operator Mono. In portrait, a split gets about 50 a pane, and 744 pt is too narrow for
  a pinned sidebar beside them, so it overlays the terminal.
- The keyboard takes about a third of the height in landscape, leaving about 20 rows above it.

### iPhone portrait

| | Home | Pick who needs you | Answering | Copy | Another agent needs you |
|---|---|---|---|---|---|
| A | <img src="../images/ios/A-iphone-p.png" width="150"> | <img src="../images/ios/A-iphone-p-pick.png" width="150"> | <img src="../images/ios/A-iphone-p-answer.png" width="150"> | <img src="../images/ios/A-iphone-p-copy.png" width="150"> | <img src="../images/ios/A-iphone-p-attn.png" width="150"> |
| B | <img src="../images/ios/B-iphone-p.png" width="150"> | (the home screen is the list) | <img src="../images/ios/B-iphone-p-answer.png" width="150"> | <img src="../images/ios/B-iphone-p-copy.png" width="150"> | <img src="../images/ios/B-iphone-p-attn.png" width="150"> |
| C | <img src="../images/ios/C-iphone-p.png" width="150"> | (the dock is always there) | <img src="../images/ios/C-iphone-p-answer.png" width="150"> | <img src="../images/ios/C-iphone-p-copy.png" width="150"> | <img src="../images/ios/C-iphone-p-attn.png" width="150"> |

The rest of the key flows, in A (B and C differ only in how you get there: B's Spaces tab and
"＋", C's "Go to…"):

| Answered: it works | New tab, command run | Scrolled back | Spaces | A split tab's panes | ⌃G prefix |
|---|---|---|---|---|---|
| <img src="../images/ios/A-iphone-p-answered.png" width="150"> | <img src="../images/ios/A-iphone-p-run.png" width="150"> | <img src="../images/ios/A-iphone-p-scroll.png" width="150"> | <img src="../images/ios/A-iphone-p-spaces.png" width="150"> | <img src="../images/ios/A-iphone-p-panes.png" width="150"> | <img src="../images/ios/A-iphone-p-prefix.png" width="150"> |

| B, Spaces | C, Go to… |
|---|---|
| <img src="../images/ios/B-iphone-p-spaces.png" width="150"> | <img src="../images/ios/C-iphone-p-palette.png" width="150"> |

How each question in the ticket is answered there:

- **One pane at a time.** A split tab shows its focused pane, with "pane 1 of 2" above it. A tap
  there opens the pane map, which is also where you split. Splits stay in the shared layout, so
  the desktop keeps its panes.
- **Switching agents, spaces and tabs.** A: the drawer (the Agents list, then Spaces and
  Machines), the space title (the space picker) and the tab strip. B: back to the list, or the
  Spaces tab. C: one tap on the dock, a swipe on the title, or Go to…. In all three, ⌃G j and k
  step through the Agents order, as `agent.next/prev` do on the desktop.
- **Where attention shows.** The "! N" button (A, C) or the Agents badge (B) counts agents that
  need you, and a tap opens the most urgent one. A banner drops from the top when an agent
  needs you while you're in another terminal: it's the desktop's toast, moved to the top so the
  keyboard can't cover it. The Agents list keeps the desktop's sections, edges, spinners and
  unseen dots. No notifications outside the app (decision 3).
- **The key bar** sits on top of the keyboard in every variant. C adds "go to".

### iPhone landscape

Landscape is for a hardware keyboard: the key bar hides, and the chrome shrinks to one row (A),
a list column (B) or a rail (C).

| | Hardware keyboard | On-screen keyboard |
|---|---|---|
| A | <img src="../images/ios/A-iphone-l-hw.png" width="360"> | <img src="../images/ios/A-iphone-l-soft.png" width="360"> |
| B | <img src="../images/ios/B-iphone-l-hw.png" width="360"> | <img src="../images/ios/B-iphone-l-soft.png" width="360"> |
| C | <img src="../images/ios/C-iphone-l-hw.png" width="360"> | <img src="../images/ios/C-iphone-l-soft.png" width="360"> |

With the on-screen keyboard, every variant hides its chrome: no tab row, list or rail. What's
left is the bottom rows of the pane above the key bar, enough to answer a prompt. This isn't
designed beyond that. Rotating to portrait gives the full view back.

### Recommendation

- **iPad mini: A.** The desktop's regions fit the mini in landscape, so Eli's habits carry over
  unchanged: the Agents list on the left, tabs on top, splits, the same keys on a hardware
  keyboard. Portrait keeps all of it with the sidebar as an overlay. B gives up the tab bar for a
  list column, which wastes width on the mini. C hides tabs behind a palette, which suits a
  phone more than a 1133 pt screen.
- **iPhone: A as well, with C's one-tap switching as an option.** A keeps the desktop's model
  (spaces, tabs, the Agents list) and gets to the urgent agent in one tap ("! N"), to any agent in
  two (☰, then the row), and to a tab in one. B is the most familiar iOS pattern, but every
  switch goes back through the list. C is the fastest for hopping between agents, but it
  replaces tabs with a palette. If Eli mostly answers agents on the phone and rarely uses tabs
  there, C's dock under A's terminal is the variant to try next.

## 6. Feature matrix

Every desktop feature from `feature-inventory.md`, `parity.md` and `docs/*.md`, for the iPad
mini and the iPhone. **Keep** means as on the desktop, **adapt** says how, **drop** means not on
that device.

| Feature (desktop doc) | iPad mini | iPhone |
|---|---|---|
| **Agents sidebar** (`sidebar.md`): sections, rank, rows, spinners, edges, pins, workers, times, jump labels, sort menu, machine filter | Keep in landscape at 300 pt; adapt in portrait to an overlay (☰, ⌘B) | Adapt: a full-height drawer (A), the root list (B) or a dock (C). Rows bigger (44 pt targets), the same content. Swipe a row to pin, mark read or send Esc. |
| **Agent navigation and jump** (`agent.next/prev`, ⌃; jump bar) | Keep with a keyboard; jump labels show on rows | Adapt: ⌃G j/k from the key bar; the jump bar works with a hardware keyboard; C's dock shows the labels |
| **Spaces** (picker, numbers, colors, rename, close, next/prev) | Keep: the space chip opens the picker; ⌃1–9 with a keyboard | Adapt: the picker as a bottom sheet (A), the Spaces tab with tab maps (B), Go to… (C) |
| **New space in a picked folder** (`popups.md`, folders from zoxide and repos over `machine.exec`) | Keep (popup) | Adapt: full-screen sheet; same folder list from the machine |
| **Tabs** (bar, numbering that skips agents' tabs, names from Pi, close focus, jump list, drag to reorder) | Keep: tab bar as on desktop; drag to reorder with a finger or pointer | Adapt: a scrolling tab strip under the title (A), tab maps (B), Go to… (C); reorder from a long-press menu |
| **Splits** (split, close, zoom, focus by direction, swap, resize, drag dividers) | Keep in landscape; portrait too (each pane gets about 50 columns); divider drag by touch | Adapt: one pane at a time with a pane map and "pane 1 of 2"; split from the map; zoom is implicit; no divider drags |
| **Palette** (`cmd-shift-p`) and **tab/agent picker** (`cmd-p`) | Keep as popups; ⌘P, ⌘⇧P with a keyboard | Adapt: full-screen sheet with search (C makes it the main navigation) |
| **Popups** (prompt, confirm, menus, keys help, PR finder) | Keep | Adapt: sheets; context menus from a long press; keys help is also the ⌘-hold overlay |
| **Peek** (`review-and-peek.md`) | Keep (80% dialog) | Adapt: full-screen with a close button; "go to" and "keep" stay |
| **Review view** (`cmd-r`) | Keep (it's a terminal tab) | Keep, but the review TUI is wide, so it's mainly useful in landscape |
| **Toasts and attention** (`attention.md`: alert rule, toasts, `herdr.seen`) | Adapt: toasts at the top right, above the keyboard | Adapt: a banner at the top; "! N" and badges; seen state shared through `herdr.seen` as now |
| **Copy mode and visual mode** (⌃G [, Vim grammar) | Keep | Keep, from the key bar's ⌃G; plus long-press line selection and Copy (net new) |
| **Search** (⌘F in a terminal) | Keep | Adapt: a find bar above the keyboard |
| **Mouse in terminals** (select, wheel, right-click menu or pass-through) | Keep with a pointer; touch maps to drag-select and scroll | Adapt: touch scroll and long-press select; programs that take the mouse get taps as clicks |
| **Links** (⌘-click URLs, files into Neovim, addresses to peek) | Adapt: a tap (or ⌘-click with a pointer) opens a small menu | Adapt: a tap opens the menu |
| **Pasting images and files** (drop, ⌘V, `terminal.put`) | Adapt: paste or the photo picker uploads with `terminal.put` and types the path, as the desktop does for remote panes | Same |
| **Settings, keys and theme** (`settings.md`, `keys.md`; files under `~/.config/herdr-frontend`, live reload) | Adapt: read the Mac's files through the core's `file.read`, plus per-device overrides (font size) in the app | Same |
| **Zoom keys** (⌘+, ⌘−, ⌘0) | Keep with a keyboard; pinch to zoom the terminal font | Adapt: pinch |
| **Machines** (`machines.md`: list, status, filter, add, rename, remove) | Keep the list and filter; adding a machine stays on the Mac (it needs ssh there); "Connect now" stays | Same |
| **Dead spaces** (`dead-spaces.md`: closing spaces whose folder is gone) | Drop: the Mac's herdr-frontend does it; two clients sweeping would race | Drop |
| **The CLI and control socket** (`cli.md`) | Drop: no shell on the device | Drop |
| **Auto-update and install.sh** (`release.md`) | Drop: TestFlight or the App Store | Drop |
| **Window chrome** (borderless, saved frame, AeroSpace, ⌘B sidebar, 38 pt rows) | Adapt: full screen with safe areas; ⌘B kept | Adapt: safe areas, Dynamic Island |
| **Native spinners in CALayers** (`latency.md` "At rest") | Adapt: Rune draws them (iOS has no AppKit view to host the layers) | Same |
| **Neovim-aware Ctrl+H/J/K/L** (`dotfiles.navigator` labels) | Keep with a keyboard (it's core labels and `machine.exec`) | Keep with a keyboard |
| **Interop with Herdr app** (`interop.md`) | Keep every rule (§4) | Keep |

### Net new for touch and small screens

- **The key bar** above the on-screen keyboard: esc, sticky ctrl, tab, ⌃G with a hint row,
  arrows, symbols, paste, hide.
- **A connection screen.** Add the Mac by host name or Tailscale name, show the app's public key
  to copy, trust the host key, and reconnect on return. The machines the Mac's core already has
  appear on their own.
- **"! N" and a jump to the most urgent agent**, and the top banner.
- **The pane map** for split tabs on the iPhone (Herdr's app has the same idea).
- **Long-press line selection** with a Copy callout; "↓ Latest" after scrolling back.
- **Swipe actions on agent rows**: pin, mark read, send Esc (as in Herdr's app).
- **Compose for longer answers**: a text sheet that sends one paste, then Enter, with dictation
  and photos (uploaded with `terminal.put`, the path typed). Herdr's app has this, and it's the
  easiest way to write more than a line on a phone.
- **Pinch to change the terminal font size**, per device.
- **Reconnect on foreground**, with the reconnect state shown in place of a stale screen.
- **A demo mode** with a pretend core, the prototype's data, for screenshots and App Review.

## 7. Decisions that are Eli's call

Each with my recommendation.

1. **Does looking at a terminal on the phone take its size, or only typing?** Recommendation:
   on the iPhone, showing a pane takes it, because the desktop's grid can't be read on a phone.
   Nothing changes on the desktop while the phone is in a pocket, since the app detaches as it
   goes to the background (§1, §4). On the iPad mini, the same rule as the desktop's window in front: shown panes
   take it.
2. **Connect through the Mac, or to every machine directly?** Recommendation: through the Mac's
   core first, as the desktop does. It's one key, one route, and no new code paths for machines.
   Add direct connections later if devbox agents going dark while the Mac sleeps turns out to
   matter.
3. **Notifications.** `AGENTS.md` says no native OS notifications, ever. On a phone, push
   notifications are the main reason to have the app, but they would need a server or a helper on
   the Mac talking to Apple's push service. Recommendation: keep the rule. Attention shows only
   while the app is open (banner, badges, "! N"), as in Herdr's own phone app: "While the app is
   open, a banner tells you when an agent needs you or is done."
4. **Cross-device herdr-frontend state** (space colors, sort, hidden machines, sidebar width):
   per device, or shared? Recommendation: space colors shared (the same space should be the same
   color on every screen), through a herdr-core document of herdr-frontend's own. The rest stays
   per device.
5. **Terminal font size on the phone.** Recommendation: 12.5 pt on the iPhone (about 57 columns
   in portrait in Operator Mono, 52 in SF Mono) and 13 pt on the mini, in Operator Mono if it can ship (decision 6), each with
   pinch to change and remembered per device.
6. **Operator Mono in the app bundle.** iOS can't use the Mac's installed fonts, so it would have
   to ship in the app. Whether Hoefler&Co.'s license allows that for an app on Eli's own devices
   (TestFlight, not the public App Store) is his to check. Recommendation: SF Mono until that's
   settled.
7. **Escape on a hardware keyboard without an Esc key.** Recommendation: rely on iPadOS's Caps
   Lock → Escape setting, and also bind ⌘. to Escape in the default keys.
8. **Does the on-screen keyboard resize the terminal?** Recommendation: no. Pan the view so the
   bottom rows stay visible (§3). Resizing makes every program on the pane redraw each time the
   keyboard comes or goes, and moves the desktop's grid.
9. **Scroll inertia and the no-animations rule.** A flick that keeps scrolling after the finger
   lifts is motion. On the desktop, macOS's trackpad momentum already does this through ticket
   051's scrolling. Recommendation: allow coasting on a flick, as on the Mac trackpad, since the
   finger causes it. Nothing else moves: no sheet slides, no fades.
10. **Layout.** Recommendation: variant A on the iPad mini and on the iPhone (§5), with C's dock
    as the iPhone variant to try next.
11. **Distribution.** Recommendation: TestFlight with internal testers only, under the team that
    already signs the Mac app, uploaded by a macOS job in the release workflow. No public App
    Store listing until it's worth the review.
12. **The UIKit host's language.** Recommendation: Rust with objc2, like the macOS-only code
    already here, contributed to Rune as its iOS shell (its M6) rather than kept in this repo.
    Swift is quicker to write but adds a second language and build system.
13. **Whether to build it at all.** Herdr's own phone app already does much of this (inbox, real terminals,
    compose, spaces). What a herdr-frontend app adds is Eli's own layout and keys, the
    Agents list's rules, his theme and font, and §4's size rules, which fix the Neovim corruption
    he hits in Herdr's app. Recommendation: build it only if that's worth an app of its own; the
    first step is the iOS spike `terminal-rendering.md` already lists (libghostty-vt's iOS slice
    plus Rune's `LayerHost`), now with the SSH transport.

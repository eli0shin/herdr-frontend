# iPhone and iPad

herdr-frontend on iOS and iPadOS: the same app and Rune views as the desktop, in a UIKit app of
this repo's own, connected to herdr-core on a machine over SSH. Ticket 075 builds it on Eli's
decisions from ticket 073 (`docs/research/ios.md`, `prototypes/ios/`).

## Code

| Where | What |
|---|---|
| `crates/ios` (`herdr-frontend-ios`) | The UIKit host, in Rust with objc2: the app and scene delegates, a view whose layer is a `CAMetalLayer` that the app's Rune runtime draws into through `rune::embed::LayerHost` (as pinned), the `CADisplayLink`, touches, hardware and on-screen keys, the clipboard, the Files picker. Off iOS the binary only says it runs on iOS, so every target builds. `src/keys.rs` (UIKit keys as Rune's) is plain Rust and tested everywhere. |
| `crates/app/src/ios/` | What the iOS app adds to the app, as plain Rust and Rune views that every target builds and the headless scenes draw: the layout, the machines (`machines.rs`), the key bar (`keybar.rs`) and the screens (`view.rs`). `State::ios` is `None` on the desktop. |
| `crates/app/src/state/ios.rs` | What the screens and the host do to the state. |
| `crates/herdr-client/src/ssh.rs` | `Transport::Ssh` (feature `ssh`): `hc connect` on a machine through a pure-Rust SSH client (russh). |
| `crates/app/src/config/fonts/files.rs` | Font files read by name table: the ones picked in Files, and SF Mono on iOS. |
| `crates/ghostty-vt-sys/build.rs` | Links the libghostty-vt xcframework's `ios-arm64` slice for a device and `ios-arm64-simulator` for the simulator. |

The host feeds the runtime what Rune's `App` gets from a window on the desktop: its size, scale
and safe area, focus (the scene becoming active), keys, touches and the keyboard's height. It
calls `State::on_focus` and `State::on_modifiers` itself. After each frame it carries out what
the app asked (`ios::Request`): connect to a machine, copy, paste, pick fonts, type keys from the
key bar. The display link runs only while Rune has something to draw; news from the core or a
timer wakes it.

## Layout

- **iPad**: the desktop's shell, sidebar and all, as close to the desktop app as it fits.
  ctrl-b shows and hides the sidebar, as on the desktop; "Agents" at the tab strip's start does
  the same by touch. The tab strip's end names the machine connected to (which opens the
  machines) and has Settings.
- **iPhone**: the Agents list is a page of its own, with the machine and Settings in its title
  row. Opening an agent (a row, a jump key) shows its tab on the terminal page, with "‹ Agents"
  to go back.
- Everything sits inside the safe area and above the on-screen keyboard. **The keyboard resizes
  the terminal**, as in any app: the panes get the rows above it.
- No toolbar for splits or new tabs: the keys do that, as on the desktop.
- Every change lands in one frame: no screen slides or fades in (`AGENTS.md`).
- It never shows "This computer": nothing runs on the device, so the core's own machine goes by
  the name it was added under (`Model::set_local_name`), and the machines that core relays say
  so ("devbox, relayed by MacBook").
- It draws only the desktop's icons (`crates/app/src/view/icons.rs`, `assets/icons`,
  `assets/program-icons`); a button with no desktop icon is a word.

Scenes: `ios-pad`, `ios-pad-no-machine`, `ios-phone`, `ios-phone-terminal`, `ios-machines`,
`ios-settings`. Snap them at a device's size: `just snap ios-pad --size 1133x744` (iPad mini,
landscape), `just snap ios-phone --size 402x874`.

## Keys

- **A hardware keyboard is the desktop's keymap, unchanged.** The host turns each `UIKey` into
  the Rune key event macOS would give: ⌘ as `cmd` (with `logo`), Control as `ctrl`, Option as
  `alt`, the character the key types unmodified as the key's base (`Tx::key_base`), and where the
  key sits for the kitty protocol. So ctrl-b, ctrl-; and the jump keys, the ctrl-g prefix and its
  keys (t, v, h, q, …) and the ⌘ keys work as on the Mac. The view stays first responder, so keys
  reach it with or without the on-screen keyboard.
- **Escape is the key bar's**, and a hardware keyboard's Esc key. Nothing else stands in for it.
- **The on-screen keyboard** comes up when a terminal is tapped or a text field is focused, and
  types with nothing corrected, capitalized or made smart. Return, Backspace and Tab type their
  keys.
- **The key bar** sits on top of the on-screen keyboard while it's up for a terminal: esc, ctrl,
  opt, cmd, the prefix (⌃G), tab, the arrows, and hide. A single tap on a modifier applies it to
  the next key; a double tap latches it, lit and filled, until it's tapped again (double-tap ctrl,
  then type `a s t` for ctrl-a ctrl-s ctrl-t). The prefix sends ctrl-g before its key. Esc, Tab
  and the arrows take the modifiers too.

## Touch

- A tap presses (a row, a button, a pane, which it focuses); a long press is a right click.
- **Scrolling is the desktop's**: a finger dragging on a terminal scrolls it as the trackpad does,
  pixel by pixel into its history, or the program's when it takes the wheel. Two fingers do the
  same. Lists scroll under the finger. A tap on a terminal that doesn't move brings up the
  keyboard.
- The iPad's pointer (trackpad or mouse) is a mouse, as on the desktop: a drag on a terminal
  selects.
- A pinch changes the terminal font size.

## Machines and connections

- The app starts with no machines; nothing about Eli's machines is in the source. "Add machine"
  takes a name (it defaults to the host's first label) and `user@host` or `user@host:port`, and
  the list is the state folder's `machines.json`.
- The app makes its own SSH key (Ed25519, from the system's random source) on first launch and
  keeps it in its container. The machines screen shows a command to copy and run once on the
  machine, which adds the app's public key to `~/.ssh/authorized_keys`, as Herdr app does.
  Settings shows the public key too.
- Tapping a machine connects to its core: SSH runs `hc connect` there, found where herdr-core's
  installers put it, else through the login shell (`ssh::HC_CONNECT`), and the protocol runs
  over that channel as it does over the socket (`core:schema/README.md` "Connecting"). A machine
  in `machines.json` may set `"command"` to run something else (an `hc` elsewhere, an isolated
  core for testing). Terminals stay on the cores.
- The machine's host key is trusted on the first connect and pinned in `machines.json`; a
  changed key fails the connect with a message saying so.
- **Relayed or direct.** The core connected to shows the machines it has added (devbox relayed
  by MacBook), as on the desktop. A machine added here is reached directly, so it stays
  reachable while the machine that relays it sleeps: tap it to connect to its core instead. The
  app is connected to one core at a time, the last one tapped, and reconnects to it at launch.
- **Durable.** herdr-client's supervisor reconnects with backoff after any drop, and SSH
  keepalives (every 15 s, gone after 3 unanswered) find a connection that went quiet, such as a
  phone that left Wi-Fi.
- **In the background** the app lets the core go (the SSH session ends), so the size goes back
  to the desktop at once and nothing hangs on a suspended app. Back in the foreground it connects
  again and every shown pane reattaches, as after any dropped connection
  (`docs/research/ios.md` §1, §4).
- No notifications, no sounds: attention shows in the app only.

## Fonts and settings

- The terminals draw in **SF Mono** until a font is picked: the system's own files
  (`/System/Library/Fonts/Core/SFUIMono*.ttf`), which CoreText doesn't list by family, read by
  `config::fonts::files`. Operator Mono is never in the bundle.
- **Settings › Choose font files…** opens Files (`UIDocumentPickerViewController`); the picked
  files are copied into the container's `config/fonts/`, and the first one's family becomes the
  terminal font. Each style takes the face whose bold and italic match, nearest a regular or a
  bold weight. "Use SF Mono" goes back.
- **The terminal font size**: − and + in Settings (half points, 8 to 32), or a pinch.
- These are the container's `config/settings.json`, which the settings screen writes and
  applies at once. The first launch writes SF Mono, 13 pt on iPad and 12.5 on iPhone, and no
  zoom.
- The glyph atlas (fallback faces, emoji) rasterizes with CoreText on iOS as on macOS, at
  Ghostty's Apple DPI.

## Building and installing

Both recipes need macOS with Xcode and its iOS SDK, and the Rust targets `aarch64-apple-ios` and
`aarch64-apple-ios-sim` (`rustup target add`).

- `just ios-sim [simulator]` builds a debug app for the simulator (`scripts/bundle-ios sim`),
  boots the simulator (the iPad mini unless named) and opens the app there.
- `just ios-install [device]` builds the release app (`scripts/bundle-ios device --release`),
  signs it for development, and installs and opens it on each paired iPhone and iPad this Mac
  can reach now (over the network or USB, `xcrun devicectl`), or the one named. Signing uses a
  development profile of the team (`GY6L5GL2Z7`, or `HERDR_IOS_TEAM`) that `scripts/ios-profile`
  finds, or asks Xcode to make (`xcodebuild -allowProvisioningUpdates`, with the Apple ID in
  Xcode's Settings › Accounts) from a stub project in `target/ios/provision/`. A device that isn't
  in the profile yet gets in once it's connected and the recipe runs again. No TestFlight yet.

The app is `dev.herdr.frontend`, one window scene, full screen, every orientation, iOS 18 and
later. `NSLocalNetworkUsageDescription` explains the local network prompt the first SSH
connection on Wi-Fi brings.

## Testing

- `cargo test` covers the plain parts everywhere: the key mapping (`crates/ios/src/keys.rs`),
  the key bar, the machines and the state hooks (`crates/app/src/ios/`, `state/ios.rs`), the
  font files, and the SSH transport against an SSH server in the test that bridges to a fake
  core (`crates/herdr-client/src/ssh.rs`): `hc connect` runs, hello comes back, an unknown key
  and a changed host key are refused.
- By hand in the simulator, against an isolated core, never Eli's: run a private sshd on a
  local port (its own host key and `AuthorizedKeysFile` in a scratch folder, `UsePAM no`), put
  the app's public key there, and give the machine in the simulator's `machines.json` a
  `"command"` that starts an isolated core, such as
  `env HC_SESSION=test-ios XDG_STATE_HOME=/tmp/x/state XDG_CONFIG_HOME=/tmp/x/config hc connect`.

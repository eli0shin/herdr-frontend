# iPhone and iPad

Horde on iOS and iPadOS: the same app and Rune views as the desktop, in a UIKit app of
this repo's own, connected to herdr-core on a machine over SSH. Ticket 075 builds it on Eli's
decisions from ticket 073 (`docs/research/ios.md`, `prototypes/ios/`).

## Code

| Where | What |
|---|---|
| `crates/ios` (`herdr-frontend-ios`) | The UIKit host, in Rust with objc2: the app and scene delegates, a view whose layer is a `CAMetalLayer` that the app's Rune runtime draws into through `rune::embed::LayerHost` (as pinned), the `CADisplayLink`, touches, hardware and on-screen keys, the clipboard, opening links, the Files picker. Off iOS the binary only says it runs on iOS, so every target builds. `src/keys.rs` (UIKit keys as Rune's) is plain Rust and tested everywhere. |
| `crates/app/src/ios/` | The iOS app's state and rules, as plain Rust that every target builds and tests: the machines (`machines.rs`), the key bar's modifiers (`keybar.rs`), and what it draws until the screens are specified (`view.rs`). `State::ios` is `None` on the desktop. |
| `crates/app/src/state/ios.rs` | What the host does to the state: connecting, the settings it writes, touch on terminals, the on-screen keyboard. |
| `crates/herdr-client/src/ssh.rs` | `Transport::Ssh` (feature `ssh`): `hc connect` on a machine through a pure-Rust SSH client (russh). |
| `crates/app/src/config/fonts/files.rs` | Font files read by name table: the ones picked in Files, and SF Mono on iOS. |
| `crates/ghostty-vt-sys/build.rs` | Links the libghostty-vt xcframework's `ios-arm64` slice for a device and `ios-arm64-simulator` for the simulator. |

The host feeds the runtime what Rune's `App` gets from a window on the desktop: its size, scale
and safe area, focus (the scene becoming active), keys, touches and the keyboard's height. It
calls `State::on_focus` and `State::on_modifiers` itself. After each frame it carries out what
the app asked (`ios::Request`): connect to a machine, copy, paste, pick fonts, type keys from the
key bar. The display link runs only while Rune has something to draw; news from the core or a
timer wakes it.

## Screens

The terminal and the Agents list look as on the desktop; the rest follows in later PRs from
Eli's design decision (ticket 075, "Eli's design decision after reviewing PR #113's
prototype"). The app draws the desktop's shell inside the safe area and above the on-screen
keyboard, and **the keyboard resizes the terminal**, as in any app. With the keyboard down the
terminal runs into the bottom inset, to the screen's rounded corners. It never shows "This
computer": nothing runs on the device, so the core's own machine goes by the name it was added
under (`Model::set_local_name`).

**The Agents sidebar's header** (`ios::view::sidebar_header`) has no "Agents" title: the
desktop's machine filter and sort buttons, then Spaces and Settings, each a finger's target, in
the desktop's terminal icon style. Spaces is the desktop's space picker, floating in the middle
on iPad, and on iPhone across the screen inside the safe area, never behind the keyboard, with
a Done button (`ios::view::window_place`).

**Settings** (`crates/ios/src/host/settings.rs`, pages built by `crates/ios/src/settings.rs`)
are native UIKit, dark, a floating window in the middle of the screen on iPad (a form sheet) and
full screen on iPhone. They're the one place UIKit's own transitions run (the sheet's slide, a
page's push), as Eli asked for standard iOS navigation there; everything Rune draws still
changes in one frame. The palette's and cmd-,'s Settings and Machines open them too, in place of
the desktop's popups:
- **Settings**: Font (the family in use, a page of its own), Font Size (a stepper, half points
  from 8 to 32; a pinch on a terminal too), and Machines.
- **Font**: the families to pick from, SF Mono's and those of the files picked in Files, the one
  in use checked, and Add from Files… (`UIDocumentPickerViewController`).
- **Machines**: the saved machines, each with its status dot, address and connection's status;
  a tap connects (or reconnects), the info button edits it, a swipe deletes it. Add Machine.
  The machines the connected core relays, listed under "Through MacBook" (they're added on that
  machine, never here). This device's setup command and public key, to copy.
- **A machine's form**: Name, User, Host and Port, with Cancel and Add, or Save and Delete
  Machine when editing. A machine moved to another host or port forgets its pinned host key.
  The machine connected to reconnects when its user, host or port changes (a rename keeps the
  session), and deleting it disconnects.
- `HORDE_IOS_OPEN=settings|font|machines|add-machine` (in the simulator,
  `SIMCTL_CHILD_HORDE_IOS_OPEN`) opens that page at launch, for screenshots.

**The Agents sidebar** (`ios::view::sidebar_button`, `ios::view::drawer`):
- **The sidebar button**, at the tab strip's start, opens and closes it, as ctrl-b does: a
  terminal-style button in the theme's blue, three lines, the top one longest. It stays put
  while the pills beside it scroll.
- **A swipe in from the screen's left edge** opens it (`El::on_edge_drag`, only while it's
  closed and no touch selection is up, so a selection's handle at the edge still drags).
- **A swipe to the left across it** closes it, in every layout (a `UISwipeGestureRecognizer`,
  as the list takes the finger's drags for scrolling).
- **iPad landscape** keeps the desktop's layout: the sidebar pushes the terminal aside.
- **iPhone, in every orientation, and iPad portrait**: the sidebar is a drawer over the
  terminal, which keeps its size (`ios::drawer`). A tap or a swipe to the left beside it closes
  it too, and so does opening an agent from it: a row, a sub-agent's row (its peek), or any
  jump key's pick, the agent already focused included. It opens and closes in one
  frame.

**The tab strip** (`view::tabs`): tabs that don't fit keep their width, and a finger's swipe
across them, from a pill or between two, scrolls them and flings them on with Rune's touch
momentum, the same wherever it starts; a finger landing on the strip stops it. A tap shows a
tab and a double tap renames it. A press held half a second holds the tab (`ios::TabTouch`):
moved, it drags the tab, let go over another pill to move it to that one's place; let go where
it landed, it opens the tab's menu there. The iPad's pointer drags and right-clicks as on the
desktop. The tab shown scrolls into view in the frame it shows.

## Keys

- **A hardware keyboard is the desktop's keymap, unchanged.** The host turns each `UIKey` into
  the Rune key event macOS would give: ⌘ as `cmd` (with `logo`), Control as `ctrl`, Option as
  `alt`, the character the key types unmodified as the key's base (`Tx::key_base`), and where the
  key sits for the kitty protocol. So ctrl-b, ctrl-; and the jump keys, the ctrl-g prefix and its
  keys (t, v, h, q, …) and the ⌘ keys work as on the Mac, and the default `keys.json` is the
  Mac's (`model::ELI_KEYS`). The view stays first responder, so keys reach it with or without the
  on-screen keyboard.
- **Escape is the key bar's**, and a hardware keyboard's Esc key. Nothing else stands in for it.
- **The on-screen keyboard** comes up when a terminal is tapped or a text field is focused, and
  types with nothing corrected, capitalized or made smart. Return, Backspace and Tab type their
  keys. Its Shift is a case key: UIKit hands over the capital it typed with no modifier flags
  (`UIKeyInput` has none), so a capital or a shifted US symbol (`:`, `!`) goes as Shift with the
  key it's on, as a hardware keyboard's does (under the kitty protocol, `A` is Shift+A, not a);
  Shift on Return, Tab, the arrows and End is the key bar's.
- **A held hardware key repeats** after macOS's delay and at its rate (UIKit sends one press and
  no repeats), as on the desktop.
- **The key bar** (`ios::keybar`, `ios::view::keybar`) stays under a terminal, on the on-screen
  keyboard while it's up, in the keyboard's own dark look: esc, ctrl, opt, cmd, the prefix (⌃G),
  tab, shift, end, the arrows (← ↑ ↓ →), paste and share (paste and share are Lucide icons: a
  clipboard, a box with an arrow out of it). A single tap on a modifier applies it to the next key, and the
  key stays lit in system blue until that key is sent; a double tap latches it, filled blue,
  until it's tapped again (double-tap ctrl, then type `a s t` for ctrl-a ctrl-s ctrl-t). The
  prefix sends ctrl-g before its key. Shift is one of them, the desktop's Shift: a letter or
  symbol the keyboard types becomes what it types with Shift on a US layout (`A`, `!`), and
  Shift+Tab, Shift+Return, Shift+End and Shift with the arrows encode as the program's keyboard
  modes ask. End sends the End key. Esc, tab, end, the arrows and what the keyboard types carry
  them. Paste pastes the clipboard into the terminal: its text, else its images and files, sent
  to the terminal's machine and their paths there pasted (`docs/send-files.md` "On iOS"). Share
  opens a menu of Photos or Files, then that picker; what's picked is sent the same way.
  A lit or latched modifier shows the which-key popup at once, in the top right corner clear of
  the safe area: ⌃G lists `ctrl-g`'s next keys (with ctrl, opt, cmd or shift lit too, the
  ones that modifier sends), ctrl, opt or cmd their keys; the key that spends
  it, or the tap that turns it off, closes it (`docs/keys.md` "Which key"). A hardware keyboard's
  held modifiers show it as on the desktop.
- **The bar is the same on iPhone and iPad.** Its keys, paste and share scroll sideways under a
  swipe where they don't fit (a swipe presses nothing), and a keyboard button pinned on the
  right, outside the scroll, puts the keyboard away (a down arrow) or brings it up (a keyboard),
  giving the terminal the keyboard's rows back or taking them. The bar stays under a terminal
  either way, its keys working without the keyboard, and with the keyboard down its tray runs
  into the bottom inset, its keys above the home indicator. Toasts stand above the key bar, the
  keyboard and the safe area (`ios::view::toast_lift`), so they never cover a key.
- **A hardware keyboard hides the key bar**, on iPhone and iPad alike, and the terminal gets its
  rows: the keyboard's own keys do what the bar's would. The host knows one is there from
  GameController (`GCKeyboard.coalescedKeyboard`, checked at launch, and its connect and
  disconnect notifications). When the last one goes away the bar comes back as it was, the
  on-screen keyboard up if it was wanted: the system putting it away for a hardware keyboard
  isn't the person putting it away.
- **The keyboard's own dismiss key** puts it away for good: the app stops asking for it until a
  terminal is tapped again, and a text field that had the focus keeps it away until the next
  tap or another focus (scrolling the list behind it leaves it away).

## Touch

- A tap presses (a row, a button, a pane, which it focuses). A short tap on a terminal brings
  up the keyboard, and a program tracking the mouse hears it as a left click at that cell (Pi's
  message groups open on a tap). The app keeps only long presses (the touch selection), drags
  (scrolling) and taps on links for itself.
- **A tap on a link opens it on the iPhone or iPad**, never on the machine the terminal runs on
  (`docs/research/open-links-where-clicked.md`). The URLs it takes are the ones the device
  opens: `http:`, `https:` and `mailto:` (`links::device_opens`). On an OSC 8 link to one (Pi's
  links) the program never hears the tap, whatever it does with the mouse, so Pi can't open it
  on the Mac.
  On a URL in the text, the same, but only when the program leaves the mouse: in Pi or Neovim a
  tap on plain text stays the program's click. The keyboard stays as it was, and the second tap
  of a double tap opens nothing more. Paths and `file:` links name files on the machine, and the
  device opens no other scheme (`ssh:`, `tel:`), so a tap there is a tap as anywhere else: the
  keyboard comes up once the terminal's worker says the link isn't one it takes
  (`Output::NoLink`). A long press on a link selects, as anywhere, which is how to reach the
  text under it.
- **Opening a link** goes through Rune's `Tx::open_url`, which queues it for the host off
  Rune's own windows: the host takes the queue every frame (`Runtime::take_url_requests`) and
  opens each with `UIApplication openURL:options:completionHandler:`. So Cmd-click from an iPad's
  keyboard and pointer opens too. The core is always another machine's here
  (`Model::runs_here`): a path found there never goes to the device's opener.
- **Scrolling is the desktop's**: a finger dragging on a terminal scrolls it as the trackpad does,
  pixel by pixel into its history, or the program's when it takes the wheel, and a flick coasts
  on with iOS's momentum (UIScrollView's normal deceleration, 0.998 a millisecond); a flick that
  catches a coasting one goes faster, so long scrollback is quick to cross. Two fingers do the
  same. Lists scroll under the finger.
- **A long press on a terminal selects** the word under the finger, with iOS's blue handles at
  its ends to drag, and the edit menu over it: Copy (to the clipboard), Paste, Select All, and
  More…, which opens the terminal's own menu (rename, split, zoom). A tap puts it away. The
  keyboard stays as it was: putting it away would move the terminal and the selection with it,
  so only the key bar's keyboard button does.
- The iPad's pointer (trackpad or mouse) is a mouse, as on the desktop: a drag on a terminal
  selects, a right-click opens the terminal's menu, and the trackpad's two fingers and a mouse
  wheel scroll (a pan recognizer with scroll types, as those come with no touches). A plain
  click on an OSC 8 link in a program tracking the mouse opens it on the device, as a desktop
  does for a terminal on another machine.
- A pinch changes the terminal font size.
- On iOS the Agents list's machine filter and sort buttons are 44 points wide, a finger's
  target.

## Machines and connections

- The app starts with no machines; nothing about Eli's machines is in the source. A machine has
  a name (it defaults to the host's first label) and `user@host` or `user@host:port`
  (`State::ios_add_machine`), and the list is the state folder's `machines.json`.
- The app makes its own SSH key (Ed25519, from the system's random source) on first launch and
  keeps it in its container. `ios::AppKey` has the public key and the command that adds it to a
  machine's `~/.ssh/authorized_keys`, run there once, as Herdr app does.
- Connecting to a machine (`Ios::connect`) connects to its core: SSH runs `hc connect` there, found where herdr-core's
  installers put it, else through the login shell (`ssh::HC_CONNECT`), and the protocol runs
  over that channel as it does over the socket (`core:schema/README.md` "Connecting"). A machine
  in `machines.json` may set `"command"` to run something else (an `hc` elsewhere, an isolated
  core for testing). Terminals stay on the cores.
- The machine's host key is trusted on the first connect and pinned in `machines.json`; a
  changed key fails the connect with a message saying so.
- **Relayed or direct.** The core connected to shows the machines it has added (devbox relayed
  by MacBook), as on the desktop. A machine added here is reached directly, so it stays
  reachable while the machine that relays it sleeps: connect to its core instead. The app is
  connected to one core at a time, the last one picked, and reconnects to it at launch.
- **Durable.** herdr-client's supervisor reconnects with backoff after any drop, and SSH
  keepalives (every 15 s, gone after 3 unanswered) find a connection that went quiet.
  `docs/research/durable-transport.md` measures what a reconnect costs and weighs mosh, QUIC and
  other transports against tuning this one; the app has that doc's three in-app changes:
  - **Compressed.** The SSH session asks for `zlib@openssh.com`, then `zlib`, then none
    (`ssh::COMPRESSION`), and OpenSSH's sshd compresses after login by default. The snapshot
    and scrollback a reconnect downloads shrink several times over, which is most of a
    reconnect on a slow link.
  - **The network changing.** The host follows the device's network path with
    Network.framework's path monitor (`host/path.rs`, the C API under `NWPathMonitor`). When
    it goes over other interfaces (Wi-Fi to cellular, another Wi-Fi) or comes back after none
    (`network::matters`), the connection is replaced at once if the device no longer has the
    address it left from, and otherwise tested with a `server.status` call and replaced if that
    doesn't answer within 5 s (`SupervisorHandle::network_changed`). Over Tailscale the session
    doesn't survive a handoff on iOS: moving to Wi-Fi, Tailscale rebuilds its tunnel and the
    phone's tailnet address goes for a moment, and moving to cellular, the connection stops
    answering. The app is back in about 2 s and 6 s, against 45 to 60 s of keepalives
    (`docs/research/durable-transport.md` §10). A connect under way, or waiting out its
    backoff, starts again over the new network. A path turning
    expensive or constrained, or going away, changes nothing. It shows in the app only, as the
    connection's status.
- **In the background** every pane detaches at once, telling the core first it lost focus, so
  the size goes back to the desktop at once (`State::pause`). The SSH session and the
  subscription stay, under a `beginBackgroundTask` (Apple's TN2277: keep a costly socket through
  a quick switch to another app and back). Back within the task's time, the panes reattach over
  the same connection, with no handshake, snapshot or documents (`State::resume`). When the
  task's time is up, its handler lets the core go (`Host::let_go`, `State::disconnect`): the SSH
  session ends, and back in the foreground the app connects again and every shown pane
  reattaches, as after any dropped connection. It never waits on the UI thread: the old
  connection closes on a thread of its own (`Link::close_in_background`), and an SSH dial under
  way gives up within 50 ms of being stopped, rather than waiting out its 15 s timeout on a
  machine that sleeps (iOS ends an app that takes seconds to go to the background). If iOS
  takes the socket while the app is suspended, the first read or write fails and the
  supervisor reconnects, as after any drop. The task lasts about 26 s on Eli's iPhone and iPad:
  back within it, the panes are there in about 0.1 to 0.3 s on Wi-Fi and 0.3 s on cellular;
  after it, a reconnect takes 0.5 to 1 s on Wi-Fi and 1 to 3 s on cellular
  (`docs/research/durable-transport.md` §10). While it's away the app opens no link a
  program asks for (`herdr.open_url`, [`cli.md`](cli.md#opening-a-link-where-you-are)), even
  for a pane it still owns, so `horde-open` says nothing opened it.
- No notifications, no sounds: attention shows in the app only.

## Fonts and settings

- The terminals draw in **SF Mono** until a font is picked: the system's own files
  (`/System/Library/Fonts/Core/SFUIMono*.ttf`), which CoreText doesn't list by family, read by
  `config::fonts::files`. Operator Mono is never in the bundle.
- **A font from Files** (`Request::ImportFont`) opens `UIDocumentPickerViewController`; the
  picked files are copied into the container's `config/fonts/`, and the first one's family
  becomes the terminal font (`State::ios_font`). Each style takes the face whose bold and italic
  match, nearest a regular or a bold weight. `ios_font(None)` goes back to SF Mono.
- **The terminal font size** (`State::ios_font_size`, half points, 8 to 32), and a pinch.
- These are the container's `config/settings.json`, which the app writes and applies at once.
- The default `keys.json` is the Mac's. The first iOS builds wrote the Linux one; at launch the
  app replaces a key file that is exactly that with the Mac's (`ios::fix_default_keys`), and
  leaves an edited one alone. The first launch writes SF Mono, 13 pt on iPad and 12.5 on iPhone, and no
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
  in the profile yet gets in once it's connected and the recipe runs again.
- `just testflight` builds the same release app, signs it for the App Store and uploads it to
  App Store Connect as a TestFlight build ([TestFlight](#testflight)). `just testflight --export`
  signs it into `target/ios/testflight/export/Horde.ipa` and uploads nothing.

The app's icon is the desktop's (`assets/icon/herdr-frontend.icon`), compiled by `actool` for
iPhone and iPad into the bundle's `Assets.car`, with `CFBundleIconName` and `CFBundleIcons`.
The app is `com.eli0shin.horde`, one window scene, full screen, every orientation, iOS 18 and
later. `NSLocalNetworkUsageDescription` explains the local network prompt the first SSH
connection on Wi-Fi brings.

## TestFlight

Eli's iPhone and iPad get the app from TestFlight, as an internal tester of the team
(`GY6L5GL2Z7`): App Store Connect's app record for `com.eli0shin.horde`, internal testing only,
with no App Review. Every release uploads a build (`docs/release.md` "TestFlight"), and
`just testflight` uploads one from this Mac.

`scripts/ios-testflight` signs and uploads the way Xcode's Organizer does (Product › Archive, then
Distribute App › App Store Connect), which is how Eli's MyGoLinks app reached TestFlight. With no
Xcode project, it writes the archive itself around the bundle `scripts/bundle-ios device --release`
makes: `target/ios/testflight/Horde.xcarchive`, holding the app (signed ad hoc, so it has
a signature to replace) under `Products/Applications/` and the `Info.plist` the Organizer reads.
Then `xcodebuild -exportArchive -allowProvisioningUpdates` with automatic signing:

- registers the App ID `com.eli0shin.horde` if it's missing, and makes or reuses the App Store
  profile "iOS Team Store Provisioning Profile: com.eli0shin.horde";
- signs with the team's **cloud-managed** Apple Distribution certificate, whose private key stays
  with Apple. No distribution certificate or profile lives on the Mac or in CI, and Apple renews
  the certificate itself;
- uploads to App Store Connect (`destination` `upload`), internal testing only
  (`testFlightInternalTestingOnly`), so a build can't reach external testers or the App Store
  by accident. It keeps the bundle's version and build number (`manageAppVersionAndBuildNumber`
  off).

Xcode signs in with the Apple ID in its Settings › Accounts, or with an App Store Connect API key
when `APP_STORE_CONNECT_API_KEY_ID`, `APP_STORE_CONNECT_API_ISSUER_ID` and
`APP_STORE_CONNECT_API_KEY_P8` (the `.p8` file's contents) are all set, as the release job sets
them. The script writes the key to a file of its own in a private temporary folder for
`xcodebuild -authenticationKeyPath`, and removes it on exit. Cloud signing with an API key needs
the key's **Admin** access: App Manager or Developer fails with "Cloud signing permission error".

Xcode copies the payload with `/usr/bin/rsync` (openrsync), which runs the `rsync` on `PATH` as
its other end; Homebrew's rsync rejects its options ("Copy failed"), so the script puts
`/usr/bin` first for `xcodebuild`. `target/ios/testflight/xcodebuild.log` has its output, and the
`.xcdistributionlogs` folder it names has the details.

- **Version and build number.** `CFBundleShortVersionString` is the release version from
  `Cargo.toml`. `CFBundleVersion` is the build's UTC time, `YYYYMMDD.HHMMSS`
  (`scripts/bundle-ios`), so every upload's is higher than the last, from any Mac or runner.
- **Export compliance.** The app's only encryption is SSH to Eli's machines (russh on `ring`:
  standard algorithms), and `Info.plist` declares `ITSAppUsesNonExemptEncryption` false, so App
  Store Connect asks no encryption questions per build.
- **No symbols.** The release build has no debug info, so the archive has no dSYM and nothing is
  uploaded for crash reports (`uploadSymbols` off).
- **Fonts.** The bundle is the same as `just ios-install`'s: SF Mono, no Operator Mono. A font
  Eli picks in the app's settings is copied into the app's container on the device, never into
  the bundle.

Once App Store Connect has processed a build (a few minutes to an hour), TestFlight offers it to
the internal testers: install TestFlight on the iPhone or iPad, signed in with an Apple ID that is
an internal tester (App Store Connect › the app › TestFlight › Internal Testing), and install
Horde there. Later builds update it from TestFlight. Internal builds expire after 90 days.

The one-time setup in App Store Connect, done once by the account holder:

1. The app record: Apps › + › New App, iOS, name **Horde**, bundle ID `com.eli0shin.horde`
   (Xcode registered it on the first `just testflight --export`), SKU `horde`. App Store Connect
   names are unique across the store: if "Horde" is taken, pick a close variant ("Horde
   Terminal", say). That name is only the store's; the home screen shows the bundle's
   `CFBundleDisplayName`, Horde, either way. The bundle ID is new with the rename (it was
   `dev.herdr.frontend`), so this is a new app record, with its own TestFlight builds and testers.
2. An internal testing group with Eli's Apple ID, under the app's TestFlight tab.
3. For the release job: the App Store Connect API team key, with Admin access, in the
   `signed-release` environment (`docs/release.md` "TestFlight").

## Testing

- CI's `macos` job (macOS 27, Xcode 27) runs `just ios-check` after `just test`: clippy on the
  app for an iPhone and the simulator, the host included, and builds the simulator's bundle with
  its icon.

- `cargo test` covers the plain parts everywhere: the key mapping (`crates/ios/src/keys.rs`),
  the key bar, the machines and the state hooks (`crates/app/src/ios/`, `state/ios.rs`), the
  font files, input through Rune's runtime as the host drives it
  (`crates/app/tests/suite/ios_input.rs`: a finger on a terminal, the keyboard's height, a pinch,
  the font size, a quick switch to another app and back, an upload through one, the background
  task running out), which network changes matter (`crates/ios/src/network.rs`), the
  supervisor's answer to a network change
  (`crates/herdr-client/src/supervisor.rs`), and the SSH transport against an SSH server in the
  test that bridges to a fake core (`crates/herdr-client/src/ssh.rs`): `hc connect` runs, hello
  comes back, the session is compressed wherever the server offers it, an unknown key and a
  changed host key are refused.
- `HORDE_IOS_TRACE=1` in the app's environment (`xcrun devicectl device process launch
  --console --environment-variables '{"HORDE_IOS_TRACE":"1"}' com.eli0shin.horde`)
  prints, on stderr, the times from a return to the app or a network change to the core
  connecting, every shown pane attaching and each repaint, and every report of the network
  path and change of the connection's status (`host/trace.rs`).
- `HORDE_LATENCY=tmp/latency.jsonl` times keys from the handler to the program's echo
  (`docs/latency.md`). On iOS a relative path is in the app's container, whose path changes
  with each install; `xcrun devicectl device copy from --domain-type appDataContainer
  --domain-identifier com.eli0shin.horde --source tmp/latency.jsonl` brings it back. Its lines
  stop at `built`: `drawn` and `presented` come from Rune's frame hooks, which the UIKit host
  doesn't run, so each key's line is written when the next key comes.
- By hand in the simulator, against an isolated core, never Eli's: run a private sshd on a
  local port (its own host key and `AuthorizedKeysFile` in a scratch folder, `UsePAM no`), put
  the app's public key there, and give the machine in the simulator's `machines.json` a
  `"command"` that starts an isolated core, such as
  `env HC_SESSION=test-ios XDG_STATE_HOME=/tmp/x/state XDG_CONFIG_HOME=/tmp/x/config hc connect`.

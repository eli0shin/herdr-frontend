# Reaching a remote machine's localhost servers

Ticket 079, researched 2026-11-30 from live sources. Eli's question: from the iPad or iPhone, open
the web servers that run on localhost on the machine he's connected to (the MacBook, devbox, …),
over the SSH connection the app already holds. His own browser would be best, but that depends on
what the platform allows. This doc lays out the options and their trade-offs before anything is
built. No app code changes.

## Sources

| Source | Version |
|---|---|
| This repo (`repo:`) | `main` at `7057c0b` |
| russh | 0.65.4, the version `crates/herdr-client/Cargo.toml` pins (`~/.cargo/registry/src/*/russh-0.65.4`) |
| herdr-core (`core:`), github.com/herdrdev/herdr-core | `hc schema` from the installed hc 0.1.22, and `master` at `9b1208b` (2026-11-30) for the source |
| OpenSSH | `openssh-portable` `master` at `7eb0ba1` (`channels.c`); `sshd_config(5)` on this Mac (OpenSSH 10.3p1) |
| Apple | the developer documentation, technotes, App Review Guidelines and DTS forum posts linked where they're used |
| W3C | [Secure Contexts](https://w3c.github.io/webappsec-secure-contexts/), editor's draft |
| VS Code (`vscode:`), github.com/microsoft/vscode | `main` at `9e48095` (2026-12-01), as precedent for port discovery |
| Vite | `docs/config/server-options.md` on `main` |
| Tailscale | [Tailscale Serve](https://tailscale.com/kb/1312/serve) KB; `tailscale serve --help` from tailscale 1.104.7 on this Mac |

## Answer

- **Forwarding over the SSH connection the app already holds is cheap.** russh, the app's SSH
  client, opens `direct-tcpip` channels on the session it already has. The machine's sshd connects
  to `localhost:<port>` there, and OpenSSH allows that by default. The app listens on its own
  `127.0.0.1:<port>` and joins each accepted connection to a new channel, the same way `ssh -L`
  works. That's a few hundred lines in `herdr-client` (§1).
- **iOS suspends the app within seconds of leaving the screen.** Its listener and its SSH session
  stop with it, and no background mode legitimately covers "keep a tunnel open" (§2). So:
  - **iPad: Safari works** while the app stays on screen beside it (Split View, Slide Over,
    Stage Manager, windowed apps). A visible app is in the foreground, so it keeps running.
  - **iPhone: Safari can't use it.** Switching to Safari suspends the app. A browser shown inside
    the app (SFSafariViewController or WKWebView) is the option that always works, on both
    devices (§3).
- **A Network Extension (packet tunnel) is the only way the app itself can make Safari work on the
  iPhone, and I don't recommend it.** iOS allows one such VPN at a time, so turning it on knocks Tailscale off,
  which is how Eli reaches his machines away from home. Its process is held to about 50 MB. It
  needs a second target and a second SSH login. Its pages can't be `localhost`, so they lose the
  secure-context status that service workers and other web APIs need. Apple's own technote says not to use one to host a
  proxy, which is what this would be (§2.4).
- **Relayed machines** (devbox reached through the MacBook's core) have no TCP path through
  herdr-core today: `hc schema` has no stream method for it. Three ways around that:
  - connect to devbox directly, which the app already supports, and forward over that session;
  - run `ssh -W` on the relaying machine;
  - ask herdr-core for a relayed TCP stream, which is the right long-term answer (§1.3).
- **Discovery**: list the listening ports through `machine.exec` (`lsof` on macOS, `ss` on Linux)
  and match their processes to the terminals that started them. Also treat the
  `http://localhost:…` links the app already finds on screen as forwardable (§4).
- **Desktop**: the same idea fixes a real bug today. Cmd-clicking `http://localhost:5173` in a
  devbox terminal opens the MacBook's own port 5173. A forward started from `machine.list`'s ssh
  target (`ssh -N -L`) would open devbox's (§5).
- **Recommendation** (§6): start with in-app forwarding over the current SSH session. Open pages in
  SFSafariViewController, and on iPad also in real Safari beside the app. Find ports with
  `machine.exec`, and let a tapped localhost link open through the forward. Fix the desktop's
  remote links next. Ask herdr-core upstream for relayed TCP streams. Skip the Network Extension.
  `tailscale serve` is a separate option that needs no app code and works in Safari on the iPhone,
  if Eli is happy to rely on Tailscale for it.

## 1. SSH local port forwarding from the app's client

### 1.1 What the app has now

`crates/herdr-client/src/ssh.rs` dials a machine with russh, opens one session channel, runs
`hc connect` there (`Target::connect`), and hands the session to `bridge` (`ssh.rs:213`, `:232`),
which copies bytes until either side ends and then disconnects. The session has keepalives
(15 s, 3 missed) and pins the host key. Only `bridge` holds the session handle.

### 1.2 Forwarding over it

- russh's `client::Handle::channel_open_direct_tcpip(host, port, originator_address,
  originator_port)` opens an RFC 4254 §7.2 `direct-tcpip` channel
  (`russh-0.65.4/src/client/mod.rs:888`). It takes `&self`, so one session can carry the
  `hc connect` channel and any number of forwards. `Channel::into_stream` turns a channel into
  `AsyncRead + AsyncWrite` (`src/channels/mod.rs:663`), so each forward is one
  `tokio::io::copy_bidirectional` between the accepted socket and the channel.
- What changes in `ssh.rs`: the session handle goes into an `Arc` that `bridge` and a forwarder
  share. A forwarder owns a `127.0.0.1` listener per forwarded port and a task per connection.
  Forwards end with the session, so when the app goes to the background (`State::disconnect`,
  `crates/app/src/state/ios.rs:669`) they go too, and come back with the reconnect.
- **The server side.** sshd's `AllowTcpForwarding` defaults to `yes` (`sshd_config(5)`). This Mac's
  `/etc/ssh/sshd_config` and `sshd_config.d` don't change it, and macOS Remote Login is that
  sshd. A machine that sets `AllowTcpForwarding no`, `DisableForwarding` or a narrow `PermitOpen`
  refuses the channel, and the app should say so.
- **Ask for `localhost`, not `127.0.0.1`.** sshd resolves the name and tries each address in turn
  (`channels.c` `connect_next`, `:5099`, looping over `ai_next`). A dev server that listens only on
  `::1`, as Node sometimes does for `localhost`, is still reached.
- **Same port on both ends.** Listen on the device at the remote's port number when it's free, so
  the page's own URL is `http://localhost:5173`, exactly as on the machine. Absolute URLs, OAuth
  redirect URIs, CORS origins, cookies and HMR websockets all assume that origin. When that port is
  already taken on the device (another forward, another app), take another port and show it.
- WebSockets, HTTP/2 and TLS dev servers pass through unchanged: it's plain TCP.

### 1.3 Relayed machines

A machine shown "Through MacBook" is reached by the MacBook's core over the MacBook's own `ssh`
(`core:crates/herdr-core/src/machines.rs` `ssh`, `:180`). The app has no session to devbox, and
devbox's localhost isn't reachable from the MacBook's sshd. `machine.list[].target` is how the
MacBook's ssh reaches it (a host alias in the MacBook's `~/.ssh/config`, `user@host`, or a
`via` command).

| Way | How | Cost |
|---|---|---|
| **Connect to devbox directly** | Already supported: add devbox in the app and connect to it (`docs/ios.md` "Relayed or direct"). Forwards then go over that session. | Nothing new. The app is connected to one core at a time, so it can't show the MacBook's terminals and forward devbox's port at once. A second session only for forwards would fix that. |
| **SSH jump through the MacBook** | A `direct-tcpip` channel on the MacBook's session to devbox's sshd, then a second russh session over it (`client::connect_stream`, `src/client/mod.rs:1209`). | The app's key must be in devbox's `authorized_keys`. The app must resolve the MacBook's alias (`machine.exec` of `ssh -G <target>` there gives host, port and user), and a `ProxyJump` in the MacBook's config isn't followed. |
| **`ssh -W` on the MacBook** | Per connection, an exec channel on the MacBook running `ssh -o BatchMode=yes -W localhost:<port> <target>`, with the channel as the stream. Or one exec running `ssh -N -L 127.0.0.1:<p2>:localhost:<port> <target>`, with forwards to the MacBook's `127.0.0.1:<p2>`. | Uses the MacBook's ssh config and keys as herdr-core does, `ProxyJump` included. `-W` costs a handshake per TCP connection, and a browser opens several. `-L` is one session but leaves a listener on the MacBook's loopback, which must end when the channel does. Neither works for a `via` machine. |
| **A relayed TCP stream in herdr-core** | A new method such as `net.connect {on?, host, port}` returning a stream channel on the framed connection, relayed core to core the way `terminal.attach` already is, with its credit flow control. | herdr-core is upstream (herdrdev), so the frontend can't add it. It is the cleanest: any machine the core reaches, through any relay, with no extra keys, and the desktop gets it too. |

## 2. What iOS allows

### 2.1 Can Safari reach a port the app listens on?

- Loopback is device-wide. Another app's `127.0.0.1:<port>` is reachable from Safari, and
  listening and accepting TCP don't need the Local Network permission
  ([TN3179](https://developer.apple.com/documentation/technotes/tn3179-understanding-local-network-privacy):
  "Listening for and accepting incoming TCP connections: no"). Loopback isn't a "local network"
  there, which TN3179 defines as an IP network on a broadcast-capable interface. Traffic from
  WKWebView, SFSafariViewController and Safari is exempt anyway.
- So the address works. What breaks it is the app not running.

### 2.2 When the app goes to the background

- A backgrounded app is suspended shortly after, and "no code within the app's process executes".
  The kernel still accepts connections on a listener that's left open, "but your app won't
  communicate over it", and the system may reclaim the socket outright. Apple's advice is to close
  listeners in the background and reopen them in the foreground
  ([TN2277](https://developer.apple.com/library/archive/technotes/tn2277/_index.html) "Listening
  Socket"). The app already lets its SSH session go when it enters the background (`docs/ios.md`
  "In the background").
- `beginBackgroundTask` delays suspension by "about 30 seconds" on current systems, with no
  guarantee, and that time belongs to the app, not to each task
  ([Quinn, DTS](https://developer.apple.com/forums/thread/85066)). A page might load in that window
  and then hang. That isn't a feature.
- **On iPad, an app on screen next to Safari isn't backgrounded.** UIKit moves a scene to the
  background "when someone dismisses your app's UI"
  ([Managing your app's life cycle](https://developer.apple.com/documentation/uikit/managing-your-app-s-life-cycle)).
  A scene still on screen (Split View, Slide Over, Stage Manager or iPadOS's windows) stays in the
  foreground and keeps running. Its listener and session work while Eli uses Safari beside it.
  This has to be checked on the iPad mini: the docs only say what happens once the UI is
  dismissed.

### 2.3 Background modes

The modes iOS offers are audio/AirPlay/PiP, location, VoIP, external accessory, Bluetooth LE
(central, peripheral), screen capture, background fetch, remote notifications, background
processing, Nearby Interaction and Push to Talk
([Configuring background execution modes](https://developer.apple.com/documentation/xcode/configuring-background-execution-modes)).
None of them is "keep a network tunnel open". App Review Guideline 2.5.4: "Multitasking apps may
only use background services for their intended purposes"
([guidelines](https://developer.apple.com/app-store/review/guidelines/)). Playing silent audio to
stay awake is exactly what it rejects.

iOS 26's `BGContinuedProcessingTask` runs a user-started job in the background with a Live
Activity showing its progress, which the person can cancel. The job must report progress, and the
system ends jobs that show little progress first
([docs](https://developer.apple.com/documentation/backgroundtasks/bgcontinuedprocessingtask),
[guide](https://developer.apple.com/documentation/backgroundtasks/performing-long-running-tasks-on-ios-and-ipados)).
It's meant for an export, not an open-ended tunnel. A forward has no progress to report, so it
would be a misuse, and it shows a Live Activity besides.

### 2.4 A Network Extension packet tunnel

A packet tunnel provider runs in its own extension process, which the system keeps while the VPN
is connected, whatever the app does. It routes chosen IP destinations into the provider
([NEPacketTunnelProvider](https://developer.apple.com/documentation/networkextension/nepackettunnelprovider)).
For this feature it would claim a small private subnet, or a DNS domain through `NEDNSSettings`,
per machine. It would end TCP from those packets in a user-space TCP/IP stack and open a
`direct-tcpip` channel for each connection. Safari could then open `http://<that address>:5173`
with the app suspended.

What it costs:

- **One VPN at a time.** Tunnel providers are "enterprise" VPN configurations, and "only one
  enterprise VPN configuration can be enabled on the system at a time"
  ([NETunnelProviderManager](https://developer.apple.com/documentation/networkextension/netunnelprovidermanager)).
  Tailscale's iOS app is one. Eli reaches his machines over Tailscale (`docs/research/linux.md`
  reads omarchy "over SSH … Tailscale"). Turning our tunnel on turns Tailscale off, and with it,
  away from home, the SSH path the tunnel itself needs. This alone rules it out unless the app
  embedded Tailscale itself.
- **Per-app VPN needs MDM.** A "per-app VPN for the remote's localhost" isn't available to a
  consumer app: per-app mode "requires managed device"
  ([TN3134](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment)),
  and it's configured only through an MDM profile (NETunnelProviderManager, "Per-App VPN"). Without
  MDM it routes by destination IP for the whole device.
- **Apple calls this an unsupported use.** "Do not use a packet tunnel provider to host a network
  listener or proxy server"
  ([TN3120](https://developer.apple.com/documentation/technotes/tn3120-expected-use-cases-for-network-extension-packet-tunnel-providers)).
  Ending TCP in the provider and relaying it over SSH is a proxy in all but name. The supported use
  is shipping packets to a tunnel server, and sshd isn't one.
- **Memory.** The provider is held to 50 MiB on iOS 15 and later. That isn't documented and has
  changed before ([Quinn, DTS, thread 73148](https://developer.apple.com/forums/thread/73148)).
  VPN apps report jetsam kills at that limit under browser traffic. The app's Rust stack (russh,
  tokio, a TCP stack) would have to fit, without the UI.
- **A second target and a second login.** A separate app extension target with its own bundle ID,
  provisioning profile and entitlement (Network Extensions capability, enabled in Xcode for a paid
  team: [entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.networking.networkextension)),
  an App Group so it can read the app's key and pinned host keys, and an Objective-C principal
  class (objc2 can define one). It holds its own SSH session to the machine, separate from the
  app's. `scripts/bundle-ios` and `scripts/ios-profile` would sign two bundles.
- **Not localhost.** Pages would be at a made-up address, not `localhost`, so they aren't secure
  contexts. The W3C rules treat only `127.0.0.0/8`, `::1` and `localhost`/`*.localhost` as
  potentially trustworthy over plain HTTP
  ([Secure Contexts §3.1](https://w3c.github.io/webappsec-secure-contexts/)). Service workers,
  `crypto.subtle` and the clipboard API stop working, and the origin no longer matches what the
  project's config and OAuth redirects expect. (Vite still answers: `localhost`, `*.localhost` and
  IP addresses are in its default `server.allowedHosts`.)
- **Review.** Guideline 5.4: "Apps offering VPN services must utilize the NEVPNManager API and may
  only be offered by developers enrolled as an organization." Whether App Review would call a
  developer tool's private tunnel a "VPN service" is a judgment call. **TestFlight allows it**:
  internal testers (up to 100 team members) get builds without review, and only external testers
  need Beta App Review
  ([TestFlight overview](https://developer.apple.com/help/app-store-connect/test-a-beta-version/testflight-overview)).
  So it would work for Eli's own devices, and the App Store question only matters for a public
  release.
- The VPN icon shows in the status bar, and the person approves the VPN configuration once.

## 3. A browser inside the app

While the app is in front, its listener and session run, so a browser it shows always works, on
iPhone and iPad. Two ways:

- **SFSafariViewController.** Safari's own engine and UI: address field, back and forward, Reader,
  share, and Done. It's presented modally over the app
  ([docs](https://developer.apple.com/documentation/safariservices/sfsafariviewcontroller)). It
  loads `http://localhost:<port>` from the app's listener, since loopback is shared (§2.1). It's
  the least to build and the nearest to "his browser". Cookies and website data are its own, not
  Safari's. Its "open in Safari" button switches to Safari, which suspends the app unless it stays
  on screen (§2.2), so on an iPhone the page stops loading there.
- **WKWebView.** A web view the app lays out itself: beside a terminal on the iPad, in a pane, or
  full screen, with chrome the app draws. More work (back, reload, address, errors, downloads), but
  it fits the app's own look and the no-animation rule, and the app controls it. iOS 17 also lets a
  `WKWebsiteDataStore` route through a SOCKS5 or HTTP CONNECT proxy
  (`proxyConfigurations`, [Network `ProxyConfiguration`](https://developer.apple.com/documentation/network/proxyconfiguration)).
  With one, a single in-app proxy could serve every port and machine without a listener per port.
  Whether WebKit sends `localhost` through such a proxy is unverified, and a prototype would have
  to try it.

Both are native UIKit views over the Rune layer, like Settings. `AGENTS.md` exempts only the
settings screens from the no-animation rule. A browser would either be presented without the
system's slide (`present(_:animated: false)`) or need Eli to extend the exception. ATS: since iOS
17, ATS blocks bare IP addresses by default, so load `localhost`, not `127.0.0.1`, and add
`NSAllowsLocalNetworking` as Apple suggests "as a declaration of intent"
([docs](https://developer.apple.com/documentation/bundleresources/information-property-list/nsapptransportsecurity/nsallowslocalnetworking)).

**Exposure.** A loopback listener is open to every app on the device and to any page in Safari,
the same as `ssh -L` on a laptop. A malicious page could send requests to the forwarded dev
server. Keep listeners up only while a forward is in use and the app is in front, which TN2277
asks for anyway.

## 4. Finding the ports

Two sources, as VS Code uses
(`vscode:src/vs/workbench/contrib/remote/common/remote.contribution.ts`,
`remote.autoForwardPortsSource`: `process`, `output`, `hybrid`; its `process` source works only on
Linux remotes):

- **Listening ports on the machine**, via `machine.exec` (`hc schema`: "Run one program here or on
  a machine (`on`) without a terminal; return its exit code and exactly what it wrote"). Through
  the core, this works the same for direct and relayed machines.
  - macOS: `lsof -nP -iTCP -sTCP:LISTEN -Fpcn` gives pid, command and address per listener, about
    60 ms here. It lists only the user's own processes unless run as root, which is what's wanted.
    It also lists system agents (`rapportd`, `ControlCenter` on :7000), so filter them.
  - Linux: `ss -Htlnp` (no header, TCP, listening, numeric, processes: `ss(8)`), else
    `/proc/net/tcp{,6}`.
  - **Match listeners to terminals.** A Terminal record has `pid` and `foreground.pid` ("the
    foreground process group's leader"). With `ps -A -o pid=,ppid=` from the same exec, each
    listener can be traced up to the terminal that started it. Then the app can show "5173 · vite"
    on devbox/t4's tab or row instead of a bare list, and leave out daemons that no terminal
    started.
  - Poll it only while the ports list is open, or when a terminal's foreground changes, not on a
    timer.
- **URLs printed in the terminal.** The app already finds links on screen: OSC 8 hyperlinks, and
  URLs by Ghostty's pattern (`crates/terminal/src/vt/link.rs`). A link whose host is `localhost`,
  `127.0.0.1`, `0.0.0.0` or `[::1]` in a terminal on another machine opens through a forward to
  that machine. VS Code matches the same hosts (`vscode:src/vs/workbench/contrib/remote/browser/urlFinder.ts`,
  `localUrlRegex`).

## 5. Desktop

- The desktop app doesn't hold SSH. Machines are dialed by herdr-core with the system's `ssh`
  (`docs/machines.md`). So the desktop forwards with `ssh` too:
  `ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -N -L 127.0.0.1:<port>:localhost:<port>
  <target>`, with `target` from `machine.list`. That's the same ssh config and keys herdr-core
  uses, so it works where the machine is connected. A `via` machine can't be forwarded this way.
  The relayed TCP stream from §1.3 would replace it.
- **A bug it fixes now.** Cmd-click on a link opens it with the system's opener
  (`State::open_externally`, `crates/app/src/state.rs:1869`), whichever machine the terminal is on.
  `http://localhost:5173` printed by a dev server on devbox opens the MacBook's port 5173: nothing,
  or the wrong app. With a forward, the same click opens devbox's server in the default browser.
  Unlike iOS, the desktop process keeps running, so the browser is the real one.
- Eli can already run `ssh -L` himself. The gain is that a click does it, the port is known from
  §4, and the forward ends when it's no longer needed.

## 6. Options side by side

| Option | Browser | iPhone in Safari | Relayed machines | Build cost | Constraints |
|---|---|---|---|---|---|
| **A. Forward over the app's SSH session + in-app browser** (SFSafariViewController, later WKWebView) | in the app; real Safari beside it on iPad | no, in the app only | connect directly, or `ssh -W` | small: `herdr-client` forwarder, a ports list, a native view | only while the app is in front; listener open to the device while up |
| **B. A + Safari on iPad beside the app** | Safari | no | as A | none beyond A | app must stay on screen; verify on the iPad mini |
| **C. Network Extension packet tunnel** | Safari | yes | own SSH sessions | large: extension target, user-space TCP stack, App Group, signing | Tailscale goes off while it's on; 50 MiB; TN3120 calls it unsupported; not `localhost` (no secure context); org account for the App Store |
| **D. Background mode / `BGContinuedProcessingTask`** | Safari | ~seconds | as A | small | Guideline 2.5.4 rejection; not reliable |
| **E. `tailscale serve` on the machine** (the app could run it through `machine.exec`) | Safari, any device on the tailnet | yes | yes, via `machine.exec on` | small: a command and a URL | needs Tailscale on both ends and HTTPS certificates in the tailnet; `https://<machine>.<tailnet>.ts.net` instead of `localhost`; open to the whole tailnet under its ACLs; Serve has to be turned off again |
| **F. Relayed TCP stream in herdr-core** | as A, plus desktop | no (same iOS limits) | yes, any depth | upstream change, then small here | not ours to ship |

## Recommendation

1. **Build A on iOS first.** Share the session handle in `ssh.rs` and add a forwarder that listens
   on `127.0.0.1` at the remote's port. Open the page in SFSafariViewController, presented without
   animation. List the machine's listening ports through `machine.exec`, matched to terminals, and
   make tapping a localhost link in a remote terminal open through the forward. On the iPad the
   same forward also serves Safari beside the app (B), at no extra cost. For a relayed machine,
   start with "connect to it directly". Add `ssh -W` through the relaying machine only if Eli
   wants both at once.
2. **Fix the desktop's remote links** with an `ssh -L` forward from `machine.list`'s target. It's
   the same discovery code, and it fixes a link that opens the wrong machine today.
3. **Ask herdr-core upstream for a relayed TCP stream** (F). It removes the relayed-machine and
   desktop special cases at once.
4. **Don't build the Network Extension** (C) while Eli relies on Tailscale on the phone. If Safari
   on the iPhone with the app in the background is a must, `tailscale serve` (E) gets there without
   a second target. The app could offer to start and stop it.

## Decisions that are Eli's call

- In-app browser on the iPhone (A) instead of Safari: acceptable?
- SFSafariViewController (Safari's UI, modal, fastest to build) or a WKWebView the app lays out
  (beside a terminal, in a pane)?
- May the browser use the system's present/dismiss transition, like Settings, or must it appear in
  one frame?
- Relayed machines: is "connect to devbox directly" enough for now?
- Is `tailscale serve` (E) welcome as a separate path, given it opens the server to the tailnet?
- Should the desktop fix (§5) be its own ticket now?

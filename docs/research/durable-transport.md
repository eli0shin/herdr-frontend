# A durable transport for the iOS app's core connection

Ticket 080, researched 2026-12-01 from live sources and measured against an isolated core. Eli's
question: could the iOS app use mosh instead of SSH for its herdr-core connection, so it holds up
better on mobile networks (Wi-Fi to cellular handoffs, IP changes, sleep, lossy or high-latency
links)? This doc covers what mosh is, the alternatives, what a reconnect costs today, and a
recommendation, for discussion before anything is built. No app code changes.

**Since then:** ticket 081 built §4.1's three in-app changes (compression, keeping the connection
through a quick switch, `NWPathMonitor`), and checked Tailscale names on the devices. §10 has
what was built and the numbers measured with it, on the Mac, in the simulator and on Eli's
iPhone and iPad. A session doesn't ride out a Wi-Fi to cellular handoff over Tailscale on iOS;
the app replaces it within seconds instead (§10). §1 to §9 describe the app as it was before.

## Sources

| Source | Version |
|---|---|
| This repo (`repo:`) | `main` at `bed104c` |
| herdr-core (`core:`), github.com/herdrdev/herdr-core | `master` at `9b1208b` (`v0.1.22-17`), and the installed hc 0.1.22 |
| mosh (`mosh:`), github.com/mobile-shell/mosh | `master` at `decd9b7` (2026-03-22). The latest release is still 1.4.0, which Homebrew installs here |
| The mosh paper | Winstein and Balakrishnan, [*Mosh: An Interactive Remote Shell for Mobile Clients*](https://www.usenix.org/system/files/conference/atc12/atc12-final32.pdf), USENIX ATC 2012 |
| Eternal Terminal (`et:`), github.com/MisterTea/EternalTerminal | `master` at `4b2d3c9` (2026-12-01): `README.md`, `docs/protocol.md`, `src/base/BackedWriter.hpp` |
| Blink Shell | [blink.sh](https://blink.sh/), github.com/blinksh/blink (GPL-3.0), issues [#59](https://github.com/blinksh/blink/issues/59) and [#794](https://github.com/blinksh/blink/issues/794), its [App Store notes](https://apps.apple.com/us/app/blink-shell-build-code/id1594898306) |
| Rust mosh clients | [mosh-rs](https://github.com/Arunjay4213/mosh-rs), [wilsonglasser/mosh-rs](https://github.com/wilsonglasser/mosh-rs), [at-least/mosh](https://github.com/at-least/mosh), [wandcs/mosh-client-rs](https://github.com/wandcs/mosh-client-rs); licenses from the GitHub API |
| quinn | 0.11.12 on crates.io (MIT OR Apache-2.0); [`Endpoint::rebind`](https://docs.rs/quinn/latest/quinn/struct.Endpoint.html), [quinn#1160](https://github.com/quinn-rs/quinn/issues/1160) |
| QUIC | [RFC 9000](https://www.rfc-editor.org/rfc/rfc9000) §9 (connection migration) and §10.1 (idle timeout) |
| WireGuard | [Donenfeld, NDSS 2017](https://www.ndss-symposium.org/wp-content/uploads/2017/09/ndss2017_04A-3_Donenfeld_paper.pdf) §II-A (endpoints and roaming); Tailscale's [About WireGuard](https://tailscale.com/docs/concepts/wireguard) |
| Apple | [TN2277 Networking and Multitasking](https://developer.apple.com/library/archive/technotes/tn2277/_index.html), [Improving network reliability using Multipath TCP](https://developer.apple.com/documentation/foundation/improving-network-reliability-using-multipath-tcp), WWDC21 [10094](https://developer.apple.com/videos/play/wwdc2021/10094/) (QUIC in Network.framework) |
| russh | 0.65.4, the version `crates/herdr-client/Cargo.toml` pins, from `~/.cargo/registry` |
| OpenSSH | 10.3p1 on this Mac, `sshd_config(5)` |
| Measurements | A throwaway probe and shaper, not committed ([Appendix](#appendix-reproducing-the-measurements)). Apple M1 Pro, macOS 27.0.1 |

## Answer

- **mosh can't carry herdr-core's protocol.** mosh-server runs a program in a pty, keeps a
  terminal emulator of its screen, and sends the client screen diffs, not bytes (§2). `hc connect`
  speaks framed binary over stdin and stdout; through a pty and a screen model it would arrive
  mangled. Using mosh would mean the app runs a shell, not a herdr client. Its transport layer,
  SSP, is generic over state objects, but herdr-core's protocol is requests and streams, not an
  object to sync. What carries over is mosh's ideas: start over SSH, then hold the session on the
  machine across any gap and resume with one packet. herdr-core already does mosh's "skip to the
  current screen" for a viewer that falls behind.
- **On a bad network, a reconnect today is mostly bytes, not handshakes** (§1). On an LTE-like
  link over Tailscale (60 ms, 20 Mbit/s) a reconnect to a first paint takes about 1.1 s for one
  pane. On a 3G-like link (200 ms, 780 kbit/s) it takes 7.3 s for one pane and 16 s for four.
  Each reconnect downloads the whole terminal snapshot again (176 KB on Eli's core, 99 of its 149
  records finished terminals) and 2000 lines of scrollback per pane (272 KB here). The SSH
  handshake and session cost about 9 round trips plus 100 to 150 ms on the Mac.
- **iOS suspension beats every transport** (§5). When the app is suspended no code runs, UDP or
  not. What mosh and QUIC buy on a phone is that the session waits on the machine, so coming back
  costs a packet rather than a reconnect. An SSH session can't wait like that: on the Mac it ends
  with its TCP connection.
- **Recommendation: tune the SSH connection first, then decide on QUIC with numbers from the
  device** (§8). Four in-app changes, nothing installed on any machine:
  1. **SSH compression.** It's off today (russh is built without `flate2` and prefers `none`).
     Measured, it cuts the 3G-like reconnect from 7.3 to 3.0 s for one pane and from 16 to 3.1 s
     for four.
  2. **Keep the connection through a quick app switch** (TN2277's advice for a connection that's
     costly to reopen). In the background, detach every pane so the size goes back to the desktop
     at once, as now, but keep the SSH session and the subscription for the background task's
     time. Back within it, only the panes reattach: 0.2 s instead of 1.1 s on LTE, and 0.6 s
     instead of 16 s on the 3G-like link for four panes, with compression.
  3. **Reconnect when the network changes** (`NWPathMonitor`), instead of waiting up to a minute
     for keepalives to fail.
  4. **Reach machines by their Tailscale name.** One address works at home and away, and a TCP
     connection inside WireGuard should ride out a Wi-Fi to cellular handoff, because the
     tunnel's address doesn't change. That still needs checking on the device.

  If that still falls short, the next step is a session that lives on each machine (§4.2), then
  QUIC to it (§4.4).

## 1. What a reconnect costs today

### The path

After `Ios::connect` asks it to, the host dials the machine with russh, authenticates with the
app's key, opens a session channel and runs `hc connect` there
(`repo:crates/herdr-client/src/ssh.rs`). Then the same steps as on the desktop
(`repo:docs/research/herdr-core-protocol.md` §1 "Reconnect"): `hello`, `events.subscribe` for a fresh snapshot of every terminal, `doc.get herdr-app` for each machine,
then `terminal.attach` with `history: 2000` and `resumed: true` for every pane on screen
(`repo:crates/app/src/state.rs`, `HISTORY`). In the background the app ends the session
(`repo:crates/ios/src/host/view.rs` `background`, `State::disconnect`), and in the foreground it
runs all of this again.

herdr-core keeps nothing for a client that left. `seq` restarts with each core process, so a
client takes a fresh snapshot after reconnecting. Snapshots hold terminals, not documents, and
"changes while disconnected are not replayed" (`core:schema/README.md` "Events", "Documents").
`resumed: true` only means "back after a dropped line: sets the size only once active again"
(`core:schema/hc.openrpc.json`, `terminal.attach`). There's no resume token and no replay. A
viewer more than 4 MiB behind gets a fresh repaint instead of its backlog, and an events
subscriber that falls behind gets `missed` with a fresh snapshot (`core:schema/README.md` "Attach
streams"). That's mosh's "jump to the current state" idea at the protocol level, within one
connection.

### Measured

**Setup.** An isolated core (`HC_SESSION=test-080`, its own state and config folders), a private
sshd on `127.0.0.1:22080` with its own host key and `authorized_keys`, and a probe that runs the
app's own code: `Connection::open` over `Transport::Ssh`, with russh configured as `ssh.rs`
configures it. The core held 44 live terminals (four of them panes with 3000 lines of colored
output each) and 240 finished ones, a 158 KB snapshot (Eli's is 176 KB), and a 9 KB `herdr-app`
document. The
probe attaches at 120×40 with 2000 lines of history and stops at the first paint's last byte.
Network conditions come from a userspace shaper between the probe and sshd that adds one-way
delay and caps bandwidth in each direction, with no loss. The profiles are modeled on Network
Link Conditioner's but aren't NLC itself (NLC isn't installed here, and it needs a device or an
admin change to the whole Mac). Each figure is the median of 5 runs (3 for four panes, and for the
two slowest links). One round trip for the TCP connect is added to the totals, as the shaper
hides it.

**Reconnect to a first paint**, today (no compression):

| Link | RTT, bandwidth (down/up) | 1 pane | 4 panes |
|---|---|---|---|
| Loopback | 0 | 0.20 s | 0.22 s |
| Wi-Fi, at home | 5 ms, 100 Mbit/s | 0.31 s | 0.37 s |
| LTE over Tailscale | 60 ms, 20/5 Mbit/s | 1.1 s | 1.5 s |
| 3G-like | 200 ms, 780/330 kbit/s | 7.3 s | 16.0 s |
| Very bad | 500 ms, 1 Mbit/s | 9.8 s | 16.6 s |

**Where the time goes**, one pane, in ms per phase (the TCP connect not included):

| Link | SSH + `hc connect` + `hello` | subscribe (158 KB) | `doc.get` | attach | first paint (272 KB) |
|---|---|---|---|---|---|
| Loopback | 166 | 18 | 1 | 10 | 3 |
| Wi-Fi | 217 | 37 | 9 | 14 | 23 |
| LTE over Tailscale | 637 | 153 | 75 | 87 | 106 |
| 3G-like | 1790 | 1898 | 316 | 400 | 2702 |
| Very bad | 4136 | 1828 | 583 | 660 | 2107 |

The SSH phases alone, on LTE: key exchange done at 136 ms, authenticated at 370, channel open at
437, `hello` answered at 661. So about 2 round trips for key exchange, 4 for authentication, 1 for
the channel and 1 for `exec` plus `hello`. On loopback, `exec` to `hello` takes 100 to 120 ms, and
a plain `echo` takes 80 to 100: that's sshd starting a session on macOS plus the login shell (fish
here). `hc connect` to `hello` without SSH takes 21 ms.

What this says:

- **On a fast link the floor is the Mac**: about 0.15 s of SSH session start, whatever the
  transport over it.
- **On a slow link it's bytes.** The snapshot and the scrollback are about two thirds of the
  3G-like time for one pane, and over 80% for four. The snapshot is mostly finished terminals: 99 of the 149 records on
  Eli's core (`hc events --json`, read-only). Of a pane's 272 KB first paint, the screen is 5.5 KB
  and the rest is scrollback (32 KB at `history: 200`). The app already holds that scrollback,
  but a reattach can't ask for only what's new.
- **A first paint here means the last byte arrived**, not pixels on the device. libghostty-vt
  parsing 272 KB and Rune's frame on an iPhone aren't measured.
- **Loss isn't modeled.** On a lossy link TCP stalls every stream behind a lost packet (§4.4),
  so real numbers would be worse than these.

### SSH compression

russh 0.65.4 offers `zlib@openssh.com` only with its `flate2` feature, which the app turns off
(`default-features = false`), and even with it, both of its presets list `none` first
(`russh/src/negotiation.rs`, `COMPRESSION_ORDER`), and the client's order decides. OpenSSH's sshd
compresses after authentication by default (`sshd_config(5)` "Compression: … The default is
yes"). Compression was measured by turning on `flate2` and listing `zlib@openssh.com` first in
`ssh.rs`, temporarily (not committed):

| Link | 1 pane, today | 1 pane, compressed | 4 panes, today | 4 panes, compressed |
|---|---|---|---|---|
| Loopback | 0.20 s | 0.22 s | 0.22 s | 0.23 s |
| Wi-Fi | 0.31 s | 0.28 s | 0.37 s | 0.30 s |
| LTE over Tailscale | 1.1 s | 1.0 s | 1.5 s | 1.1 s |
| 3G-like | 7.3 s | 3.0 s | 16.0 s | 3.1 s |
| Very bad | 9.8 s | 6.8 s | 16.6 s | 6.8 s |

Eli's real snapshot gzips 7.2× (176 KB to 24 KB). The probe's scrollback is repetitive and gzips
13.6×, so the compressed paint figures are optimistic; real agent output will compress less.
Compression costs CPU on both ends and buffers a little; on loopback it added about 20 ms, within
the noise. Keystroke latency with compression on wasn't measured.

## 2. mosh

### What it is

mosh starts like SSH and then leaves it. `mosh` logs in with SSH and runs `mosh-server`, which
"listens on a high UDP port and prints out a random shared encryption key. The system then shuts
down the SSH connection and talks directly to the server over UDP" (paper §2.1). From then on:

- **SSP**, the State Synchronization Protocol, carries the session over UDP. Each datagram is
  AES-128-OCB and an idempotent diff from a numbered state the peer has to the newest one, so a
  lost packet is never resent: the next diff replaces it (paper §2.2, §2.3).
- **Roaming.** "Every time the server receives an authentic datagram from the client with a
  sequence number greater than any before, it sets the packet's source IP address and UDP port
  number as its new target" (paper §2.2). There's no reconnect and no timeout.
- **Screen state, not bytes.** The server keeps the program in a pty
  (`mosh:src/frontend/mosh-server.cc`, `forkpty`) and a terminal emulator of its screen, and sends
  frames at most every half RTT, so a flood never fills network buffers and Ctrl-C still gets
  through. The cost is scrollback: "it causes trouble for a task like 'cat'ing a large file to
  the screen" (paper §2).
- **Predictive local echo.** The client guesses each keystroke's effect and confirms it against
  the server's screen. In the paper's traces it showed 70% of keystrokes at once, and over 3G the
  median keystroke response was under 5 ms against SSH's 503 ms (paper abstract, §3.2, §4).
- **The session waits.** mosh-server waits for its client indefinitely unless
  `MOSH_SERVER_NETWORK_TMOUT` is set (`mosh:man/mosh-server.1`). A laptop that slept all night
  carries on in the morning.

### Does it fit herdr-core's protocol?

No. herdr-core's connection is binary frames carrying JSON-RPC, attach streams, credit, resize
and focus (`repo:docs/research/herdr-core-protocol.md` §1). mosh-server only knows a pty and a
screen: `hc connect`'s output would go through the pty's line discipline into a terminal emulator,
and the client would get a picture of it. The app would end up running a shell, not a herdr
client. Running each pane's terminal under mosh instead would drop herdr-core altogether: no
agents, labels, layout or attention.

**Could SSP be reused?** Its transport layer "is agnostic to the type of objects sent and
received" (paper §2.3), and in the code it's a template over the two state types
(`mosh:src/frontend/stmclient.h`, `Network::Transport<Network::UserStream, Terminal::Complete>`).
A herdr client would have to model the whole connection as an object with diffs: the terminal
list, documents, every pane's screen and the RPC calls in flight. That's a new protocol on both
ends, in place of the one herdr-core already has. herdr-core already does the part that matters
for slow links within one connection: a slow viewer gets a fresh screen, not the backlog (§1).

**What carries over is the shape:** authenticate over SSH, hand the client a session key over
that channel, keep the session on the machine across any gap, and let the client's next
authenticated packet resume it from wherever it is now. §4.2 and §4.4 apply that to herdr.

### What it would need

- `mosh-server` on every machine, and UDP to it: ports 60000 to 61000 by default
  (`mosh:man/mosh.1`). Tailscale makes that easy, as every tailnet device reaches the others'
  ports.
- **iOS libraries.** Blink Shell embeds mosh's C++ client and is GPL-3.0. It stores a mosh
  session's state so a session survives the app being suspended, a reboot or an iOS update, but
  not the app being killed from the app switcher (Blink #59, #794). Rust clients have appeared in
  2026, all client-only and none past 0.1: Arunjay4213/mosh-rs (GPL-3.0, a port of mosh `master`),
  wilsonglasser/mosh-rs (GPL-3.0), at-least/mosh (GPL-3.0, archived into another project), and
  wandcs/mosh-client-rs (Apache-2.0, written without mosh's source, for stock mosh-server 1.4.0).
- **License.** mosh is GPL-3.0-or-later with an OpenSSL exception. `mosh:COPYING.iOS` promises the
  copyright holders won't pursue a violation that comes "solely from the conflict between the
  GPLv3 and the Apple App Store terms of service", so long as everything else in the GPL is met,
  including offering the source. A GPL client in the app makes the app GPL-3.0; this repo is MIT.

## 3. What the app does today

- **Durable within limits.** The supervisor reconnects with backoff (250 ms doubling to 1 s,
  `repo:crates/herdr-client/src/supervisor.rs` `Backoff`), and SSH keepalives every 15 s, given up
  after 3 unanswered (`ssh.rs`), find a connection that went quiet. A connection that dies
  silently is noticed when a write fails or, on a quiet one, after 45 to 60 s of keepalives.
- **In the background it lets go.** The session ends the moment the scene goes to the
  background, so the size goes back to the desktop at once and the core never holds a suspended
  viewer (`repo:docs/ios.md` "Machines and connections"). The cost: every return to the app is a
  full reconnect (§1). The app doesn't use `beginBackgroundTask` or `NWPathMonitor` today.
- **What a drop loses.** Terminals live on the cores, so nothing durable is lost. Pending calls
  fail, files being sent fail, keystrokes still in the socket buffer are gone, and every pane on
  screen repaints from the core's copy with 2000 lines of history.

## 4. The alternatives

### 4.1 SSH, tuned

Four changes, all in the app, nothing installed on any machine:

- **Compression** (§1): turn on russh's `flate2` and list `zlib@openssh.com` first. A Cargo
  feature and a few lines of config, measured above.
- **Keep the connection through a quick app switch.** TN2277: "If reopening your data socket is
  slow, expensive, or something that the user might notice, you probably want to keep the socket
  open when you go into the background … the common case where the user switches from your app to
  some other app, and then quickly switches back", and "if the protocol you're speaking … supports a
  quiescent mode, you should enable it when going into the background." For herdr the quiet mode
  is: send FOCUS lost and CLOSE every attach channel, which only queues frames and never waits on
  the network. The size goes back to the desktop at once, as now (when a viewer leaves, the core
  hands the size to the most recently active one left, `core:crates/herdr-core/src/viewers.rs`
  `detach`, `apply_size`). The
  subscription and the SSH session stay up under a `beginBackgroundTask`. When the task expires,
  its handler closes the socket without waiting, as TN2277 says it must. Back in time, only the
  panes reattach. If iOS reclaimed the socket meanwhile, the first read or write fails (often
  `EBADF`, TN2277) and the supervisor reconnects as today. Measured, a reattach without the
  handshake, snapshot and documents:

  | Link | 1 pane, full reconnect | 1 pane, reattach | 4 panes, full reconnect | 4 panes, reattach |
  |---|---|---|---|---|
  | LTE over Tailscale | 1.1 s | 0.19 s | 1.5 s | 0.55 s |
  | 3G-like | 7.3 s | 3.1 s | 16.0 s | 11.8 s |
  | 3G-like, compressed | 3.0 s | 0.51 s | 3.1 s | 0.60 s |

  A reattach could also ask for less history when the gap was short (5.5 KB of screen instead of
  272 KB), at the price of losing scrollback for lines that scrolled past while the app was away.
  herdr-core can't send "history since", so that would be a guess.
- **React to network changes.** `NWPathMonitor` reports a new path at once. When the path changes
  and the connection isn't inside a VPN, reconnect straight away instead of waiting out 45 to 60 s
  of keepalives. Inside Tailscale, keep the connection and let a keepalive confirm it.
- **Reach machines by their Tailscale name.** WireGuard learns a peer's endpoint "from the outer
  external source IP header field of the most recent correctly-authenticated packet received",
  "enabling peers to roam freely between different external IPs, between mobile networks for
  example, similar to what is allowed by Mosh" (WireGuard paper §II-A). The phone's tailnet
  address stays the same when it moves from Wi-Fi to cellular, so the app's TCP connection has the
  same four-tuple inside the tunnel and only stalls until the tunnel finds the new path. That
  works only if the stall ends before the app's keepalives give up (45 to 60 s) and before the
  Mac's TCP gives up retransmitting. Not verified here: it needs the iPhone, Tailscale and a walk
  out of Wi-Fi range. It also needs Tailscale running on the phone at home, which is Eli's call
  (§9). The app takes any host today (`user@host`), so this is a setup choice, not code.

**Fixes:** most of the cost of returning to the app, slow links, and silent drops. **Doesn't
fix:** a gap longer than the background task's time, which still pays a full reconnect, and TCP's
stalls under loss.

### 4.2 A resumable session on each machine, over SSH

Eternal Terminal's design, applied to `hc connect`. ET keeps a connection on the server and
buffers what it sent: "BackedWriter … maintaining an in-memory backup for recovery", up to 64 MB
(`et:src/base/BackedWriter.hpp`). On reconnect the client sends a new `ConnectRequest` with "the
same client-id", the two sides exchange "the last received sequence number for each side", then
"CatchupBuffer protobufs are swapped, containing the missing encrypted packets"
(`et:docs/protocol.md` "Reconnection").

For herdr: a small program on each machine the app connects to directly holds `hc connect` open
for the app and outlives the SSH session. The app connects as now, runs that program instead of
`hc connect`, and gets a session id and secret over the authenticated channel. Both directions
are numbered. After a drop the app connects over SSH again, runs it with the id, both sides
replay what the other missed, and the herdr connection carries on: no `hello`, no snapshot, no
document reads, no repaint, no lost keystrokes. The program ends the session after a time limit,
or when its buffer passes a cap, after which the app connects afresh.

- **Fixes:** network drops in the foreground (roaming without Tailscale, a tunnel, a lift),
  because the panes stay attached on the machine and nothing repaints. Returns after the
  background task has expired save the snapshot and documents.
- **Doesn't fix:** the SSH handshake and session start on every resume (0.7 s on LTE, 2.0 s on the
  3G-like link). Panes must still be detached in the background for the size rule, so returning
  to the app still reattaches them.
- **Needs on each machine:** our own binary, installed and kept in step with the app, beside
  `hc`. Machines the app reaches through another core's relay (devbox through the MacBook) don't
  need it.
- **Risk:** a second protocol to keep right (sequence numbers, buffer caps, and holding off the
  core's credit while the phone is away), and a held `hc connect` per device for as long as the
  session lives.

### 4.3 Eternal Terminal itself

ET needs `etserver` running "permanently on the server (usually as root/system service)" and
listening on TCP 2022, plus `etterminal` for each user (`et:README.md` "Server/Client
Overview"). It reconnects over a new TCP connection with a challenge exchange and catch-up, so it
survives an IP change by reconnecting, not by roaming. It carries a terminal session, and its
port forwarding carries TCP ports, while herdr-core listens only on a Unix socket. Its client is
C++ (libsodium, protobuf), with no iOS library. It's Apache-2.0. Not a fit; §4.2 borrows its
design.

### 4.4 QUIC with connection migration

QUIC (RFC 9000) runs over UDP, identifies a connection by connection IDs rather than addresses,
and lets the client move to a new address mid-connection after a one-round-trip path check (§8.2,
§9).
An idle connection lives until its `max_idle_timeout` (§10.1). In Rust, quinn (MIT OR Apache-2.0)
is the usual implementation: "a client implicitly migrates to whatever address it sends packets
from" (quinn maintainer, quinn#1160), and `Endpoint::rebind` switches the socket live. Apple's
Network.framework has QUIC too (iOS 15, WWDC21 10094), but the app's networking is Rust.

For herdr this is §4.2 with QUIC in place of the SSH reconnect. The app starts the program on the
machine over SSH as mosh starts mosh-server. The program opens a UDP port, makes a fresh
certificate and session secret, and prints the port, the certificate's fingerprint and the secret
over the SSH channel. The app dials QUIC, pins that fingerprint, proves the secret, and carries
`hc connect`'s bytes, ideally one QUIC stream per herdr channel.

- **Fixes:** an IP change without a reconnect. A return after suspension resumes in one round
  trip with no handshake, as long as the machine still holds the session and the app wasn't
  terminated. Head-of-line blocking also goes: today every pane, the events and the RPC share one
  TCP stream, so one lost packet stalls them all. QUIC streams lose and recover independently.
- **Costs:** a QUIC stack on both ends (quinn, rustls on ring), our server program on every
  directly connected machine, and the bootstrap and pinning above. The background size rule still
  applies, so panes still reattach when the app comes back.
- **Needs on each machine:** our binary, and a reachable UDP port, which is easy on the tailnet.
  macOS's application firewall may ask about an unsigned program that listens.
- **Risk:** the most code of any option, a new network listener on each machine (§6), and the
  export compliance answer in `docs/ios.md` "TestFlight" ("the app's only encryption is SSH")
  would need revisiting, though QUIC's TLS is standard cryptography.

### 4.5 Multipath TCP

iOS lets an app's TCP connection hand over between Wi-Fi and cellular (`multipathServiceType`
on `NWParameters`, with the Multipath entitlement), but "Multipath TCP requires the destination
server to have Multipath TCP enabled" (Apple, *Improving network reliability using Multipath
TCP*). macOS supports it only as a client ([mptcp.dev](https://www.mptcp.dev/macOS.html)), so the
Mac couldn't accept one. It would also mean moving the app's TCP off tokio onto Network.framework.
Not a fit.

### 4.6 What herdr-core could add

Not filed anywhere (the ticket rules that out). Each would help any herdr client on a phone, and
each is herdr-core's to decide:

- An `events.subscribe` that leaves out finished terminals. They're two thirds of Eli's snapshot.
- Attach history "since" a point the client already has, so a reattach sends only new lines.
- A resumable connection: `hello` with a resume token, with the core holding a dropped
  connection's subscriptions and buffering its output for a while. That's §4.2 inside the core,
  with no program of ours on each machine.

## 5. iOS: in front and suspended

- **In front.** The app's code runs, so a transport can keep a session alive and react to the
  network. TCP can't change its four-tuple, so an IP change outside a VPN kills the connection
  and a new one pays §1's handshake. Over Tailscale the four-tuple inside the tunnel doesn't
  change (§4.1). UDP transports (mosh, QUIC) move to the new address with the next packet. Under
  loss, QUIC and SSP recover per stream or per state, where TCP stalls everything behind one
  packet.
- **Suspended.** "When the app is suspended, no code within the app's process executes … the
  system may choose to reclaim resources out from underneath a network socket used by the app"
  (TN2277). That applies to UDP and TCP alike: no transport keeps receiving. What can survive is
  state. On the machine, a session can wait for the client (mosh-server, §4.2's program, a QUIC
  connection until its idle timeout). On the phone, the app's memory survives until iOS
  terminates the app, which it may do at any time while it's suspended; Blink stores mosh state
  on disk to survive even that (§2). So the gain from mosh or QUIC on a phone is that coming back
  costs a packet instead of a reconnect, not that the connection runs while suspended.
- **The background task** (`beginBackgroundTask`) gives the app a short time after leaving the
  screen. Its expiry handler must not wait on the network (TN2277). §4.1 uses that time; nothing
  makes it longer.
- **Size.** Whatever the transport, a suspended app must not hold the size of the desktop's
  terminals. Every option here detaches the panes when the app goes to the background, so every
  option repaints them when it comes back. The repaint can be small (§4.1).

## 6. Security and authentication

The app's own SSH key stays the trust root in every option. Today that's all there is: SSH does
login, host keys and encryption, and herdr-core adds nothing of its own. Its guidance is "do not
expose the socket or forward the raw API to people you would not trust with a shell on that
machine" (`core:docs/security.md`).

- **§4.1 (SSH, tuned):** nothing changes. Compression is negotiated inside the encrypted session.
- **§4.2 (a resumable session over SSH):** the session secret travels only over SSH, and resuming
  needs an SSH login with the app's key first. Nothing new listens on the network. The program
  must run as the user and keep its sessions to that user.
- **§4.4 (QUIC) and mosh:** a new listener on the network, carrying the raw herdr API, the thing
  herdr-core's guidance warns about. It's safe only if every connection proves something handed
  out over the SSH login: mosh's printed key, or for QUIC a pinned certificate fingerprint plus a
  per-session secret, with sessions ending after a time limit. Bind it to the tailnet address
  only, where possible. Anyone who can reach the port can still send it packets, so it has to
  reject unauthenticated packets cheaply.

## 7. Side by side

| Option | What it fixes | Cost to build | On each machine | Risk |
|---|---|---|---|---|
| SSH compression | Slow links: 3G-like reconnect 7.3 → 3.0 s (1 pane), 16 → 3.1 s (4) | A Cargo feature and config | Nothing (sshd compresses by default) | Low: CPU, keystroke latency unmeasured |
| Keep through a quick switch | Returning within the background task: LTE 1.1 → 0.19 s | Small: the host's background hooks, a background task, detaching panes | Nothing | Low: a reclaimed socket falls back to today's reconnect |
| `NWPathMonitor` | Silent drops noticed at once instead of after 45 to 60 s | Small | Nothing | Low |
| Tailscale names | Wi-Fi ↔ cellular handoffs without a reconnect (to verify) | None (setup) | Tailscale, which Eli has | Tailscale has to run on the phone at home too |
| Resumable session over SSH (§4.2) | Foreground drops without repaint or lost keys | Medium: a server program and a resume protocol | Our binary | Medium: a second protocol, deployment |
| QUIC with migration (§4.4) | Roaming and returns in 1 RTT, no head-of-line blocking | Large | Our binary and a UDP port | Medium-high: new listener, most code |
| mosh | Not applicable: carries a screen, not herdr's protocol | n/a | mosh-server, UDP 60000–61000 | GPL in the app |
| Eternal Terminal | Not applicable: carries a terminal, TCP ports only | n/a | `etserver` as root, TCP 2022 | — |
| Multipath TCP | Not applicable: macOS can't accept it | n/a | A Linux kernel with MPTCP | — |

## 8. Recommendation

1. **Now: tune SSH (§4.1).** Compression, keeping the connection through a quick app switch,
   `NWPathMonitor`, and Tailscale names. All in the app, nothing installed anywhere, the trust
   model unchanged. Measured, it brings the common case (back to the app within the background
   task's time, on LTE) from 1.1 s to about 0.2 s, and four panes on the 3G-like link from 16 s to
   about 0.6 s on a quick return or 3.1 s on a full reconnect. The very bad link stays slow on a
   full reconnect (16.6 s to 6.8 s for four panes), as round trips dominate there.
2. **Then measure on the device** (§9): reconnect and reattach times on Wi-Fi and under Network
   Link Conditioner, how long iOS keeps the socket after the background task, and whether a
   handoff over Tailscale survives without a reconnect.
3. **Only if those numbers still hurt:** build §4.2's resumable session over SSH, and QUIC (§4.4)
   on top of it if handshakes still dominate. §4.2 is the larger half of the work either way: the
   server program, the session and the replay. QUIC then replaces only the reconnect beneath it.
4. **Not mosh, Eternal Terminal or Multipath TCP.** None of them can carry herdr-core's
   protocol to a Mac.

Separately from transport, mosh's predictive local echo could be built in the app, which already
emulates each terminal with libghostty-vt. It would help typing on slow links whatever carries
the bytes. That's a feature of its own, not part of this question.

## 9. Open questions

- Does Eli run Tailscale on the iPhone and iPad all the time, at home too? Tailscale names (§4.1)
  only help if they do.
- How long does iOS keep the app's socket after the background task ends, and how long does that
  task last on his devices? That sets how much "keep through a quick switch" is worth.
- Is losing scrollback that scrolled past while the app was away acceptable, in exchange for a
  smaller repaint (§4.1)?
- Is installing a program of ours on each directly connected machine acceptable, should §4.2 or
  §4.4 be needed?
- Device measurements this doc couldn't make: the real Wi-Fi and cellular reconnect, the app's
  own time to parse and draw a first paint on the iPhone, and keystroke latency with compression.

§10 answers the measurable ones: the background task lasts about 26 s, the devices' reconnect
and quick-switch times, typing with compression, and a handoff over Tailscale.

## 10. Built and measured (ticket 081)

### What the app does now

- **Compression.** russh is built with `flate2`, and the client asks for `zlib@openssh.com`,
  then `zlib`, then none (`repo:crates/herdr-client/src/ssh.rs` `COMPRESSION`).
- **Kept through a quick switch.** In the background every pane detaches at once (FOCUS lost,
  CLOSE), and the SSH session and the subscription stay under a `beginBackgroundTask`. Back
  within its time, the panes reattach over the same connection. When it runs out, the
  expiry handler lets the core go as before (`repo:crates/ios/src/host/view.rs` `keep_core`,
  `let_go`; `State::pause`, `State::resume`).
- **The network changing.** The path monitor's changes that matter (other interfaces, or back
  after none: `repo:crates/ios/src/network.rs`) reach the supervisor. It replaces a connection
  whose local address the device no longer has, and tests any other with `server.status`,
  replacing it if no answer comes within 5 s (`SupervisorHandle::network_changed`).

### On the Mac

The appendix's setup, with the shipped build: an isolated core (`HC_SESSION=test-081`: 45 live
terminals, four of them panes with 3000 colored lines, and 240 finished, a 285-terminal
snapshot), private sshds on `:22081` (`Compression yes`, sshd's default) and `:22082`
(`Compression no`) as the switch, and the throwaway probe over `Transport::Ssh`. The probe
attaches at 120×40 with 2000 lines of history and stops at the first paint's last byte (264 KB
a pane).

**Reconnect to a first paint**, median of 3:

| Link | 1 pane, no compression | 1 pane, compressed | 4 panes, no compression | 4 panes, compressed |
|---|---|---|---|---|
| LTE-like (60 ms, 20/5 Mbit/s) | 1.01 s | 0.90 s | 1.35 s | 0.98 s |
| 3G-like (200 ms, 780/330 kbit/s) | 6.89 s | 2.52 s | 15.29 s | 2.58 s |

**Typing**: one key every 40 ms to a `cat` in a raw-mode pty, from the probe's write to the
echo's arrival, 200 keys a run, three runs each, alternating:

| Link | p50, no compression | p50, compressed | p90, no compression | p90, compressed |
|---|---|---|---|---|
| Loopback | 1.95 to 2.32 ms | 2.14 to 3.10 ms | 9.9 to 11.8 ms | 12.4 to 12.5 ms |
| Wi-Fi-like (5 ms) | 10.49 to 10.59 ms | 10.12 to 10.78 ms | 20.9 to 22.1 ms | 19.5 to 21.0 ms |
| LTE-like (60 ms) | 64.59 to 64.83 ms | 64.59 to 64.93 ms | 65.5 to 65.9 ms | 65.6 to 65.9 ms |

On loopback, where nothing else hides it, compression costs under a millisecond a key at the
median and one or two at p90; once there's a network it's lost in the noise. sshd compresses at zlib level 6, russh at its fast
level.

### In the simulator

The iPhone 17 simulator on the Mac, connected to the same isolated core over Tailscale
(`macbookpro:22081`), one pane, `HORDE_IOS_TRACE=1` (`docs/ios.md` "Testing"), with
Settings brought to the front and the app brought back by `simctl launch`:

- A quick switch (3 s away): back with the core kept, the pane attached at 296 ms and repainted
  at 303 ms.
- Away 45 s: the background task's expiry handler ran 26.5 s after the app left the screen and
  let the core go. Back, the core connected at 554 to 574 ms, the pane attached at 584 to 611 ms
  and repainted at 605 to 621 ms.

### On the devices

Eli's iPhone 17 Pro Max and iPad mini (A17 Pro), running the app from `main` (v0.3.6) with
`HORDE_IOS_TRACE=1` (`docs/ios.md` "Testing"), connected over Tailscale by name
(`macbookpro:22081`) to the same isolated core and private sshd on the MacBook, never Eli's own
core. The app was sent to the background by opening Settings with `xcrun devicectl` and brought
back the same way. Each time is from the app coming back to the pane's first repaint from the
core; 5 quick switches (3 s away) and 3 full reconnects (40 s away, past the background task)
per row. Home Wi-Fi reached the Mac directly on the LAN (Tailscale ping 8 to 17 ms); cellular was
the iPhone's carrier, also direct (ping 50 to 1069 ms, 230 ms on average), with the phone on
USB so `devicectl` still reached it.

| Device, link | Quick switch, 1 pane | Quick switch, 4 panes | Full reconnect, 1 pane | Full reconnect, 4 panes |
|---|---|---|---|---|
| iPhone, Wi-Fi | 79 to 443 ms, median 97 | 92 to 478 ms, median 97 | 564 to 686 ms, median 671 | 504 to 583 ms, median 538 |
| iPad, Wi-Fi | 142 to 292 ms, median 281 | 131 to 254 ms, median 187 | 850 to 1028 ms, median 969 | 957 to 1158 ms, median 980 |
| iPhone, cellular | 136 to 537 ms, median 262 | 123 to 465 ms, median 358 | 1.08 s (all three) | 1.0, 3.0 and 3.4 s |

- **A quick switch is a reattach.** The core's part is one round trip and the compressed first
  paint; most of the 100 to 300 ms is iOS bringing the scene back and the first frames. On
  cellular it lands where §4.1 predicted for LTE (0.19 s), and a full reconnect where §1 measured
  one with compression (1.0 s). The slow four-pane reconnects on cellular spent 2.7 to 3.3 s on
  the SSH connect alone: the carrier's latency swung that much.
- **How long iOS keeps the session:** the background task's expiry handler ran 25.4 to 26.4 s
  after the app left the screen on both devices (26.5 s in the simulator), then let the core go. A
  return within about 26 s is a quick switch; after that, a full reconnect.
- **Typing**, on the iPhone over home Wi-Fi, into a `cat` on the isolated core, with
  `HORDE_LATENCY` (`docs/latency.md`), from the key leaving the app to the program's
  echo arriving: with compression, 86 keys, p50 16.2 ms, p90 32.6 ms; without (the sshd on
  `:22082`), 43 keys, p50 15.7 ms, p90 49.4 ms. From the key's handler to its echo's snapshot
  being taken: p50 30.7 ms with, 29.9 ms without. Compression makes no difference on a fast link;
  the spread is Wi-Fi's.

### A handoff over Tailscale

§4.1 expected a TCP connection inside WireGuard to ride out a Wi-Fi to cellular move, since the
phone's tailnet address stays. On iOS it doesn't, either way, and the network-change test is what
brings the connection back. With Tailscale on, the path monitor lists the real interfaces and
the tunnel, most preferred first: `[en0, en0, pdp_ip0, utun5]` on Wi-Fi, `[pdp_ip0, pdp_ip0,
utun5]` on cellular. With the iPhone on USB, the app's trace showed:

- **Cellular to Wi-Fi** (Wi-Fi turned on): while the phone joined, the path flipped between
  cellular and Wi-Fi four times in about 10 s; each flip tested the connection, and each test was
  answered, so it stayed. Then Tailscale took its tunnel down for 170 ms to move it to Wi-Fi,
  and the phone's tailnet address went with it. The app saw its address was gone and replaced
  the connection 17 ms later; the dial started again when the tunnel came back, and the pane was
  back 1.77 s after the tunnel went.
- **Wi-Fi to cellular** (Wi-Fi turned off): the tunnel and its address stayed, so the
  connection was tested. No answer came in 5 s, though the tunnel was up, so the connection was
  replaced; the pane was back 6.2 s after Wi-Fi went. Earlier, before the trace could be
  followed over USB, the same move ended with the phone resetting the old connection, and a new
  one up straight away.

Without the test, each of these waits for SSH keepalives to give up: 45 to 60 s.

## Appendix: reproducing the measurements

The probe and shaper are throwaway code, not committed. In outline:

1. An isolated core: `HC_SESSION=test-080 XDG_STATE_HOME=… XDG_CONFIG_HOME=… hc run --bg …` for
   the panes (a script printing 3000 colored lines, then sleeping), 40 idle terminals and 240
   that exit at once.
2. A private sshd: `/usr/sbin/sshd -f <config>` with `Port 22080`, `ListenAddress 127.0.0.1`, its
   own `HostKey` and `AuthorizedKeysFile`, `UsePAM no`, holding the probe's key.
3. The probe, a Rust binary depending on this repo's `herdr-client` (feature `ssh`) and
   `herdr-proto`, with `Target.command` set to `env HC_SESSION=test-080 … ` followed by
   `ssh::HC_CONNECT`, so the remote side runs the app's own command line against the isolated
   core. It times `Connection::open`, `subscribe`, `doc.get`, `attach` and the first paint, and,
   separately, russh's key exchange, authentication, channel and `exec` up to `hello`.
4. The shaper, a Python asyncio proxy that delays each chunk by the one-way delay and spaces
   chunks by the bandwidth cap, in each direction, without loss.
5. For compression, the same runs with russh's `flate2` feature and
   `Preferred { compression: [ZLIB_LEGACY, NONE], ..DEFAULT }` in `ssh.rs`.

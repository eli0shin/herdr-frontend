# Input latency: from a key or click to the frame

Eli saw about a second between a mouse-down in a terminal and the cursor moving there, and some
typing lag (ticket 056, from his v0.1.1 recording, #2 at 3:58 and #5). He suspected his USB hub
or a monitor running at 30 FPS. This page is how herdr-frontend measures that path, what the
measurements show, and what was ours to fix.

## The path

A key or a click a program tracks goes through these stages. Each stage is a hop between
threads or processes:

| Stage | Thread | What happens |
| --- | --- | --- |
| `os` | macOS | the event's own time (`NSEvent` timestamp, Rune's `Tx::input_time`) |
| `handler` | UI | Rune runs the pane's handler, at the start of a frame |
| `encoded` | terminal worker | the key or mouse report is encoded for the program's modes |
| `sent` | UI | `poll` drains the worker's output and sends it to the core as DATA |
| `echo` | hc-streams | the program's first output after it arrives on the attach stream |
| `parsed` | terminal worker | libghostty-vt parses it |
| `published` | terminal worker | a snapshot with it goes into the one-slot handoff, and the waker runs |
| `taken` | UI | a frame's `poll` takes the snapshot: the frame that sent the key, if the echo came in time, else the next |
| `built` | UI | that frame's view builds the pane's rows from it |
| `drawn` | UI | the frame's layout and paint are encoded and submitted |
| `presented` | macOS | the frame reaches the screen (Metal's `presentedTime`) |

DATA goes through `hc connect`, a child process piping to the core's socket, and the echo
comes back the same way. `sent` to `echo` is herdr-core, the program and the pty: not ours.

## Measuring it

`HERDR_FRONTEND_LATENCY=<file>` turns on the tracer (`crates/terminal/src/latency.rs`). It
follows one interaction at a time through every stage. A stage counts only after the stage
before it, on the same terminal, so output from another terminal or a timer isn't taken for
the echo. It also writes every frame: when it started and was drawn, the display link's target
for it, when it was shown, its update and encode times, the display's refresh rate, and the
frames macOS skipped. With the variable unset, each stage costs an atomic load or two, and the
worker adds up the bytes it parses.

`just latency` builds the release app, opens it on an isolated, seeded core with an isolated
home (as `just e2e` does), raises its window, and types into the split tab's shell through the
control socket: 60 keys spaced like typing. Then it runs three floods, 10 more keys typed during
the first ([Under a flood](#under-a-flood)). It prints each stage's p50, p90 and max, the frame
pacing, and each flood's frames stage by stage. It sends no OS-level input, so its keys have no
`os` stage. `--idle <seconds>` measures the window at rest instead ([At rest](#at-rest)).
`--keys <n>` sets the keys typed, `--flood <yes|cat|tui>` (repeatable) picks the
floods, and `--no-flood` runs none. `--display <name>` opens the window on the display whose name
has `<name>` in it (as System Settings names it), through a saved place in the app's isolated
home, so the displays' arrangement and the main display stay as they are. The display must have
the main display's scale (both Retina, say); otherwise it says so and stops.

To time real keys and clicks, start the app with the variable set, use it, quit it, and read the
trace:

```sh
HERDR_FRONTEND_LATENCY=/tmp/hfe-latency.jsonl ~/Applications/herdr-frontend.app/Contents/MacOS/herdr-frontend
just latency --summarize /tmp/hfe-latency.jsonl
```

Real input carries the `os` stage, so that report also has "OS event to on screen". A hub or a
keyboard adds its delay before the OS stamps the event, so the trace leaves that out.

macOS draws nothing for a covered window or a locked screen. Those frames show up as skipped,
and nothing reaches the screen.

## What the recording shows

The recording logs each click's time, and the video shows when the nvim cursor moved. The two
clocks disagree by about 170 ms (fitting the logged pointer track to the pointer in the video
gives that), so a click-to-frame time read across them isn't reliable. Taken from the video
alone, the 14 clicks in the "laggy" part (1:02 to 1:22) moved nvim's cursor 17 to 300 ms after
the pointer came to rest, and most within 200 ms. That bound includes the person's own time
between stopping the pointer and pressing. None of the clicks took anything near a second on
screen.

The screen recording captured about 56 frames a second (91,177 frames in 26:55) and the display
reports 60 Hz, so nothing suggests the monitor was held at 30 FPS. That's the capture's rate, not
the window's own frames, which the tracer reports. The typing in #5 shows 278 updates of Pi's input line
in 95 s, a median of 67 ms apart, with 2 to 4 characters in about a quarter of them. That's fast
typing. Without each key's time it can't say more.

The keyboard (a Dactyl Manuform, 12 Mb/s) is four USB 2 hubs deep, behind the Dell dock and
two generic hubs, and the mouse's Logitech receiver is two deep. The dock carries only the
keyboard and the mouse, which may explain the lag Eli felt. Hubs add microseconds; a hub
dropping or retrying would show as the pointer itself lagging, which nothing here measures. The
main display (Samsung LS27D80) runs at 60 Hz on its own cable, from the Mac's Thunderbolt/USB-C
port to the monitor's DisplayPort input, not through the dock. DisplayLink drives only the small
Logitech panel ("FLARE"), not the main display.

## Where a key's time goes

`just latency` on this Mac (M1 Pro, release build, the window on screen on the 60 Hz Samsung
display), 73 keys typed into `sh` that reached the screen:

| keys, ms | p50 | p90 | max |
| --- | --- | --- | --- |
| handler to the worker's encoding | 0.0 | 0.0 | 1.3 |
| encoded to DATA on the connection | 0.1 | 0.6 | 1.7 |
| DATA to the echo arriving (core, `hc`, pty: not ours) | 0.5 | 3.3 | 28.8 |
| echo to parsed | 0.0 | 0.0 | 0.8 |
| parsed to the snapshot published | 0.0 | 0.0 | 16.0 |
| published to the UI taking it | 14.8 | 20.2 | 27.3 |
| taken to the pane's rows built | 0.2 | 0.6 | 3.1 |
| built to the frame encoded | 0.8 | 2.8 | 10.3 |
| frame encoded to on screen | 56.2 | 56.8 | 64.5 |
| **handler to on screen** | **72.8** | **81.6** | **107.3** |

Two runs earlier the same morning (100 keys each, 113 on screen) put handler to on screen at
57.5 ms p50 with Rune's default three drawables and 59.5 ms with two (`frame_latency(1)`, [Rune's
swap chain](#runes-swap-chain)): the presentation step moves by a refresh or so from run to run.

Almost all of the time is waiting for the display, not work:

- **Published to taken, about one refresh.** The waker asks for a frame, and Rune draws it on
  the display link's next tick. The worker's work before it and the UI's after it (rows, layout,
  paint, encode) are each about a millisecond.
- **Frame encoded to on screen, 2 to 3.5 refreshes.** Rune aims each frame at a refresh about
  19 ms out (p50; the display link's `target`), and macOS shows it 16.7 to 33.3 ms after that
  target. That second part is the window server's queue, after the frame is submitted.

The window draws at the display's 60 Hz: no timer, `ambient_fps` cap or render hold paces it,
and of the 2,500 frames in these runs macOS skipped none while the window was uncovered.
This page first said that under a flood (`yes | head -n 400000`) the window drew at 38 fps,
mostly 33.3 ms apart. That came from a 0.7 s flood read off the run-wide gap statistic, which
counts the sparse frames of typing too, not from the flood's own frames, and it doesn't reflect
the window's frame rate. Measured on the flood's own frames, on the same display and connection,
a flood paints every refresh ([Under a flood](#under-a-flood)).

### Rune's swap chain

`App::frame_latency(1)` gives a window two drawables instead of Rune's default three, so a
frame waits less behind the ones before it. One run each, same build:

| frames, ms | drawables | p50 | p90 |
| --- | --- | --- | --- |
| frame encoded to on screen | 3 (default) | 39.7 | 56.5 |
| | 2 | 31.5 | 38.3 |
| handler to on screen | 3 (default) | 57.5 | 73.3 |
| | 2 | 59.5 | 65.0 |

Two drawables cut the tail by about a refresh, but the median didn't move. The same setting
measured 39.7 and 56.2 ms p50 for the presentation step in two runs, a bigger spread than the
gain. So it isn't shipped: it needs repeated runs to show a real gain first.

### What the recording leaves for the hardware

On screen, a key in a quiet terminal takes about 60 to 80 ms from the app's handler to the
screen, about 1 ms of which is herdr-frontend's own work. The rest is the core's echo, the
display link and the window server. A second between a click and the cursor isn't anywhere on
this path; the recording itself shows clicks landing within about 200 ms. What the trace can't
see is before the OS stamps the event: the USB hubs, and the monitor's own processing after the
frame is shown. A trace of real clicks (`HERDR_FRONTEND_LATENCY`, above) adds the OS-event stage.

## What was ours, and the fix

Rune polls once before a frame's input handlers run and once right after them. The worker
encodes a key on its own thread a few microseconds after the handler hands it over, which races
that second poll. When the poll won, the bytes waited for the next frame's poll, a full refresh
later (16.7 ms at 60 Hz), before going out as DATA. Each key press, IME commit, and click
or release a program tracks now waits for the worker to encode it (`Terminal::handled`), for at
most 2 ms, so the poll right after the handler sends it in the same frame. An idle worker
answers in microseconds. Behind a flood of output the wait times out and the bytes go out a frame
later, as before.

Measured with the window on screen and visible part of the time, the same release binary with
the wait off and on, 100 keys each:

| encoded to DATA on the connection, ms | p50 | p90 | max |
| --- | --- | --- | --- |
| without the wait | 0.3 | 9.7 | 58.0 |
| with the wait | 0.1 | 0.6 | 5.8 |

Nothing else on a key's path into a quiet terminal waits, throttles or batches:

- The one-slot handoff waits only while the UI hasn't taken the last snapshot, and the UI takes
  one every frame.
- Synchronized output (mode 2026) holds a frame only while the program asks it to, for at most
  one second, as Ghostty does (`Vt::expire_hold`).
- No timer or `ambient_fps` cap paces the window. Rune draws on the display link's refresh, and
  the first frame after the window rests draws at once. A frame that sends a key waits a moment
  for its echo, and an echo that comes later draws in an urgent frame
  ([An urgent frame for the echo](#an-urgent-frame-for-the-echo)).

Scrolling the scrollback had the same shape: UI, then the worker, then the handoff, then the
next frame. The smooth-scrolling ticket (051) moved the screen in the frame the scroll arrives
and measures it with `just scroll-latency`. The tracer follows keys, text and clicks, not the
wheel.

## An urgent frame for the echo

Ticket 072. Before it, a key's echo reached the screen a refresh after the key's own frame. Rune
runs the key's handler at the start of a frame, and that frame sends the DATA. The echo comes
back about half a millisecond later, after the frame has taken its snapshots, so it waited for the
display link's next tick ("published to the UI taking it", 15 to 16.5 ms). Ticket 067's prototype,
whose layer drew a snapshot as soon as it was published, put a key on screen 15 ms sooner
([`native-panes.md`](research/native-panes.md) "Latency").

### What it does

- **The frame that sends the key waits for the echo.** The terminal worker marks a key press,
  an input method's commit, `send:` text, or a click or release the program tracks, before the
  bytes go out. When `poll` sends that DATA, it waits for the worker to publish the snapshot that
  answers it (`Terminal::await_answer`), then takes it, so the key's own frame draws the echo.
  The answer is output parsed after the input, or the screen the input changed itself (back to
  the bottom). Motion and the wheel reported to a program that tracks the mouse don't wait; the
  arrow keys the wheel sends on the alternate screen of a program that doesn't track it are keys,
  and do. All the waits in one frame share 4 ms (`ECHO_WAIT`), so a burst of keys in one
  frame doesn't hold it up key by key. The wait ends early when there's nothing to wait for, or
  a snapshot is ready anyway (output that was already coming).
- **A later echo draws in an urgent frame.** An echo that misses the wait, but comes within
  100 ms of its input (`ANSWER_WITHIN`), wakes the UI through Rune's `AppHandle::wake_urgent`
  instead of the plain waker. That frame skips the display link's wait. Each input gets one at
  most, and output with no input never gets one, so streams and floods keep the display's pace.

Each frame line in the trace has `"urgent":true` when Rune admitted it urgently
(`urgent_admitted`). `just latency` counts them in its first line, and `--idle` in each phase.

### Why the urgent frame alone wasn't enough

With only the urgent wake, the echo's frame drew 1.6 ms after the snapshot was published instead
of 16.5 ms, and reached the screen no sooner (`keys-main-1.txt`, `keys-pr-1.txt`, on the base
before #89):

| keys, ms | main p50 / p90 | urgent wake only p50 / p90 |
| --- | --- | --- |
| published to the UI taking it | 16.5 / 23.4 | 1.6 / 6.5 |
| frame encoded to on screen | 22.2 / 38.8 | 38.9 / 44.2 |
| **handler to on screen** | **43.7 / 52.4** | **45.2 / 53.0** |

The key's own frame changes nothing on screen, and Rune presents it anyway: with no damage it
redraws and presents one pixel (`window/surface/damage.rs`, "one pixel keeps the present").
Rune's frame log (`frame-profile`) shows that frame's damage as `[0, 0, 1, 1]`. macOS shows one
drawable per refresh, so the echo's frame, submitted a millisecond or two later, queued behind it
and reached the screen exactly one refresh after it, as the next tick's frame would have. Skipping
that present would take a change in Rune; with Rune as pinned, the key's own frame has to carry
the echo, which the wait does.

### What it measures

`just latency --keys 100` on this Mac (M1 Pro, release builds, the window on the Samsung at
60 Hz), main (`b309bd9`, with #89's spinner and pane changes) and this change on it, alternating
(`keys-n-main-{1,2}.txt`, `keys-n-pr-{1,2}.txt`). Other builds kept the Mac loaded (load average
15 to 36), which puts some frames on screen a refresh later in both:

| keys, ms | main p50 / p90 (two runs) | now p50 / p90 (two runs) |
| --- | --- | --- |
| DATA to the echo arriving | 0.7 / 4.7, 0.3 / 2.7 | 0.5 / 8.2, 0.3 / 1.2 |
| published to the UI taking it | 16.6 / 25.1, 13.9 / 24.0 | 0.1 / 3.0, 0.0 / 0.4 |
| frame encoded to on screen | 30.8 / 39.0, 22.2 / 37.7 | 28.7 / 41.2, 27.8 / 35.3 |
| **handler to on screen** | **53.9 / 68.2, 46.5 / 66.8** | **34.4 / 58.3, 31.2 / 40.8** |

On the base before #89, with the Mac less loaded (load average about 10), main and this
change back to back gave 43.9 / 55.5 against 28.9 / 39.1 and 27.8 / 40.5 (`keys-main-d.txt`,
`keys-pr-e.txt`, `keys-pr-f.txt`). About 15 ms off the median, as the prototype's layer did
(43.2 to 28.1). Of 520 interactions a run, 19 to 40 frames were urgent: echoes that missed the
wait. Every flood showed 98 to 100% of its refreshes.

One run of an earlier build of this change failed the flood check while the Mac was loaded
(`keys-pr-c.txt`, load average 15 rising to 54): its floods showed 86 to 89% of their refreshes
and parsed 3.8 to 6.4 MB/s, a fifth of the rate of every other run. main's run right after lost
its third flood's rate the same way (6.3 MB/s), and the next run of that build passed. The
floods' output comes with no key, so it never waits.

`just latency --idle 15 --fill --stream all`, the window full screen on the Samsung, main and this
change on `b309bd9` (`stream-n-main-1.txt`, `stream-n-pr-1.txt`):

| GPU busy | `yes` | `cat` | `tui` | `agent` | `cargo` |
| --- | --- | --- | --- | --- | --- |
| main | 21% | 25% | 26% | 11% | 4% |
| now | 21% | 21% | 31% | 15% | 13% |

Every phase drew the same frames a second, none of them urgent, and herdr-frontend's own GPU
time matched within the runs' spread (`agent` 56 and 54 ms/s, `cargo` 23 and 23). The higher
busy share in `agent` and `cargo` is WindowServer's (63 against 93 ms/s, 18 against 69): it counts
everything on screen. `tui` varies most from run to run; four more pairs of `--stream tui` alone,
alternating, gave main 33, 33, 26 and 31%, and this change 36, 31, 26 and 29%
(`stream-n-tui-*.txt`). Nothing this change adds runs while output streams with no input.

The reports and traces are kept outside the repo, in `~/.local/state/herdr-frontend-072-traces/`
on Eli's Mac, with a `README.md` saying which build each run measured.

## Under a flood

A terminal streaming output as fast as it can should show a new frame on every refresh of the
display: 60 fps at 60 Hz, 120 fps on a ProMotion panel. Ticket 061 measures that.

### The floods

`just latency` types three floods into the shell, one after another, each printing faster than
any display refreshes for about three seconds:

| flood | what it runs |
| --- | --- |
| `yes` | `yes … \| head -n 2000000`: about 75 MB of one line |
| `cat` | `cat` of a 14 MB file of numbered, colored lines, ten times over |
| `tui` | a Perl program on the alternate screen repainting every row with new text, each repaint inside synchronized output (mode 2026), for four seconds |

The harness waits for each flood to end by reading the trace, not by asking the window for its
element tree: that request takes UI time from the very frames being measured.

### What the trace adds

Besides the interactions and the frames, the trace has a line for every snapshot a terminal's
worker publishes: when, for which terminal, the bytes of output it folded in, and how long it
took to build. Each frame line counts the snapshots that frame took (`snapshots`). A flood, in
the report, is a run of snapshots of one terminal that each folded in at least 1 KiB of output,
at most a second apart, lasting at least 500 ms. The harness leaves more quiet than that between
floods, so a flood whose frames stall for less stays one flood, and the stall counts as missed
refreshes. Since the floods come from the trace alone, `just latency --summarize` finds them in a
trace recorded by hand too (`cat` a big file in the app with `HERDR_FRONTEND_LATENCY` set).

For each flood the report gives, at each stage (snapshots published, frames drawn with a
snapshot, frames shown), the frame rate, the count, and the refreshes it missed. It also gives
the gaps between them, the output per snapshot, the snapshot's build time, the frame's update
and encode, how long before its target refresh each frame started (after its drawable came),
and encoded to on screen.

### The regression check

The run fails if a flood showed a new frame on fewer than 90% of the refreshes between its
first and last frame shown, or if the trace has a different number of floods than it ran: a
covered window shows none, and frames that stall for over a second split a flood in two. A part
under 500 ms isn't a flood, so a stall that long within 500 ms of a flood's start or end goes
unnoticed.

### What it measures

On the built-in 120 Hz panel of this Mac (M1 Pro, release build, the panel the only display),
before any change. Of two runs, the first was incomplete: its `cat` lasted 0.28 s, too short to
count as a flood, so its check failed (2 floods found of 3). The table is the second, full-length
run:

| flood | parsed | snapshots published | frames shown | refreshes shown |
| --- | --- | --- | --- | --- |
| `yes` | 22 MB/s | 125.5 fps | 119.7 fps | 100% |
| `cat` | 50 MB/s | 119.7 fps | 119.7 fps | 100% |
| `tui` | 33 MB/s | 120.0 fps | 120.0 fps | 100% |

| per frame, ms (all three floods) | p50 | p90 |
| --- | --- | --- |
| snapshot build | 0.1 | 0.1 |
| update (poll, view, paint) | 0.8 to 1.4 | 0.9 to 1.5 |
| encode | 0.1 | 0.1 |
| frame start to its target refresh | 11.5 | 11.7 |
| encoded to on screen | 26.7 to 27.3 | 26.8 to 27.6 |

The worker published a snapshot every refresh, each frame took one, and macOS showed 100% of the
refreshes. A flood paints at 120 fps on this panel as it is.

On the Samsung LS27D80 at 60 Hz, the main display, over the same connection ticket 056 used: the
Mac's Thunderbolt/USB-C port to the monitor's DisplayPort input, no dock between. macOS shows
the link as DisplayPort on the Mac's USB-C port 1, 4 lanes at HBR2, straight to the monitor. Two
runs, the same build:

| flood | parsed | snapshots published | frames shown | refreshes shown |
| --- | --- | --- | --- | --- |
| `yes` | 21 MB/s | 65.3 / 65.6 fps | 59.4 / 59.7 fps | 99% / 100% |
| `cat` | 49 MB/s | 60.0 / 60.0 fps | 59.7 / 60.0 fps | 99% / 100% |
| `tui` | 31 to 33 MB/s | 60.1 / 60.0 fps | 60.0 / 59.7 fps | 100% / 99% |

Every stage kept up with the refresh, and macOS showed 99 to 100% of them: each run had a few
33.3 ms gaps. Snapshot build took 0.1 ms, update 0.9 to 1.4 ms and encode 0.1 ms. Each frame started 23.9 ms before its target refresh, about 1.4 refreshes, as
on the 120 Hz panel (11.5 ms): no frame started late for its drawable. Encoded to on screen
took 39 ms, and 56 ms in some floods.

These are each flood's own frames. The run's overall "frames shown in a run" figure mixes them
with the sparse frames of typing, whose gaps it counts too: here it says 598 of 1,796 gaps
missed a refresh while every flood showed 99% or more of its refreshes.

So it's confirmed: under a flood the window paints every refresh, 60 fps on the Samsung over
the same connection 056 used and 120 fps on the built-in panel, with nothing between the worker
and the screen holding it back. Nothing in herdr-frontend changed for it. 056's 38 fps came from
a 0.7 s flood read off the run-wide gap statistic above, not from a flood's own frames, and
doesn't reflect the window's frame rate. 056's trace wasn't kept.

The traces are kept outside the repo, in `~/.local/state/herdr-frontend-061-traces/` on Eli's
Mac, each a `.jsonl` trace with the report `just latency` printed for it:

| trace | report | display | check |
| --- | --- | --- | --- |
| `20261128-170400.jsonl` | `lat-base2.txt` | 120 Hz panel | failed: incomplete, 2 floods of 3 |
| `20261128-170513.jsonl` | `lat-base3.txt` | 120 Hz panel | passed |
| `20261128-172941.jsonl` | `lat-sam1.txt` | Samsung | passed |
| `20261128-173036.jsonl` | `lat-sam2.txt` | Samsung | passed |

`just latency --summarize <trace>` reports any of them again.

## Keys and floods on Linux

`just latency` runs on Linux as it does on macOS, with the same report. "On screen" is the
compositor's own presented time: Rune asks for `wp_presentation` feedback on each frame's commit
(`rune:crates/rune/src/platform/wayland/presentation.rs`), and the app records it as on macOS
(`App::on_frame_presented`).

On Eli's Omarchy machine (Intel Iris Xe, Hyprland), release build, the window tiled alone on the
4K HDMI monitor at 1.333 and 60 Hz, three runs (with the rings in subsurfaces,
[Rings in subsurfaces](#rings-in-subsurfaces)):

| keys, ms (p50 / p90) | run 1 | run 2 | run 3 | macOS (M1 Pro, the Samsung at 60 Hz) |
| --- | --- | --- | --- | --- |
| DATA to the echo arriving | 0.1 / 0.3 | 0.1 / 0.3 | 0.1 / 0.2 | 0.3 / 1.2 to 0.5 / 8.2 |
| built to the frame encoded | 0.9 / 3.9 | 0.9 / 4.0 | 0.9 / 3.9 | |
| frame encoded to on screen | 22.8 / 29.4 | 24.9 / 29.8 | 23.5 / 28.1 | 27.8 / 35.3 to 28.7 / 41.2 |
| **handler to on screen** | **24.8 / 37.3** | **27.3 / 45.2** | **25.4 / 44.2** | **31.2 / 40.8 to 34.4 / 58.3** |

A key reaches the screen a few milliseconds sooner than on the Mac, most of it in the frame's way
from encoded to on screen: about a refresh and a half on both. Between frames shown in a run,
p50 and p90 were one refresh (16.7 ms), and 2 to 5 of about 690 gaps missed a refresh.

| flood | parsed | refreshes shown |
| --- | --- | --- |
| `yes` | 29.6 to 31.0 MB/s | 99%, 99%, 99% |
| `cat` | 36.2 to 37.5 MB/s | 100% |
| `tui` | 65.4 to 67.6 MB/s | 100% |

Every run passed the regression check (90% of refreshes). With the rings Rune draws (#117's
build), `yes` showed 95 to 97%. With the rings' steps committed on their own between Rune's
frames, it showed 89 to 93% and one run failed the check; they now ride Rune's frames while it
draws ([Rings in subsurfaces](#rings-in-subsurfaces)).

## At rest

With nothing typed, the window should cost about what Ghostty costs: nearly nothing. And while
a program streams output it should cost about what Ghostty costs to show it. Ticket 062 found the
GPU 79% busy at its top clock with two agents working and the window full screen on the 5K
Samsung, and Eli saw 90 to 98% in real use. Quitting the app took it to 0%, so all of it, the
window server's share included, came from herdr-frontend.

### Measuring it

`just latency --idle <seconds>` opens the window on an isolated, seeded core as the key runs
do, and types nothing. `--fill` makes the window cover the display except the menu bar and the
Dock, as a tiled window does. `--run <command>` first types a command into the split tab's
shell, a program streaming output, say. `--popup` opens the command palette first and keeps it
open while the window is measured. The harness measures three phases, each for that many
seconds:

1. Before the window opens.
2. No agent working.
3. Two agents working: the seed's `pi` and its sub-agent, so two spinners turn.

For each phase the report gives:

- frames drawn and shown per second, and how many carried terminal output;
- herdr-frontend's GPU time and the compositor's (WindowServer on macOS), in ms per second;
- how busy the GPU was.

The counters are the system's own (`tests/latency/gpu.rs`). On Linux, see [On Linux](#on-linux).

GPU time is each process's `accumulatedGPUTime` from its Metal clients in the I/O Registry
(`ioreg -r -c AGXDeviceUserClient`), summed per process. Within each client's entry, the
`AppUsage` line comes before the `IOUserClientCreator` line that names the process. Reading
`ioreg -l` line by line therefore credits a client's time to the process listed above it.
The busy share is the accelerator's `Device Utilization %`, sampled every half second. Both are
system-wide, so anything else on screen counts in WindowServer's time and in the busy share.
The "before" phase is there to show that. On Eli's Mac it includes his own herdr-frontend
whenever that's visible, until the measured window covers it.

### What it costs

On this Mac (M1 Pro), release builds, the window full size on the Samsung (5120 × 2880, 60 Hz).
"main" is the build before ticket 062, "now" is with all of its changes. The "now" rows were
measured with Rune at `79a187d0`; on `15041b21`, the rev pinned, the same runs gave the same
numbers (10% and 24 to 26% busy; `idle-H.txt`, `idle-stream-H.txt`). With no agent working
and nothing streaming, every build drew one frame every 2.5 s and kept the GPU at 0 to 14%.

| two agents working, nothing streaming | herdr-frontend GPU, ms/s (per frame) | WindowServer GPU, ms/s | GPU busy |
| --- | --- | --- | --- |
| main | 311 (10.2) | 206 | 61% |
| Rune bumped | 39 (1.3) | 341 | 47% |
| background painted once | 184 (6.0) | 320 | 56% |
| both | 41 (1.3) | 335 | 45% |
| both, and no window shadow | 50 (1.6) | 77 | 10% |
| now | 48 (1.6) | 71 | 10% |

Each build drew 30.3 to 30.9 frames a second, every one a spinner step with no terminal output.

A line every 10 ms in one of the split tab's shells (`--run 'while :; do echo …; sleep 0.01;
done'`) makes the window draw about 46 frames a second, each with output, so each drawn whole:

| streaming, no agent working | herdr-frontend GPU, ms/s (per frame) | WindowServer GPU, ms/s | GPU busy |
| --- | --- | --- | --- |
| main | 382 (8.0) | 269 | 70% |
| now, but the tab area still filled | 345 (7.6) | 94 | 47% |
| now | 154 (3.3) | 105 | 25% |

And Eli's own setup: his herdr-frontend full screen on the Samsung with his real spaces, his
agents working (about 38 spinner frames a second, no output streaming at the time), 30 s each:

| Eli's setup | GPU busy | herdr-frontend GPU, ms/s | WindowServer GPU, ms/s |
| --- | --- | --- | --- |
| v0.1.3 (installed) | 67% | 306 | 265 |
| quit | 0% | – | 14 |
| now | 13% | 64 | 92 |

### Why

There are four causes:

- **Every spinner step drew the whole window.** At the Rune rev pinned before, Rune redrew only
  what changed on Windows and the web, and drew every macOS frame whole. Spinners turning 40
  steps a second redrew all 5K 30 to 40 times a second, about 10 ms of GPU each time. Rune's
  macOS damage redraw (rune#2597, [`rune.md`](research/rune.md) §1) redraws only the changed
  rectangle into the frame it keeps and copies that to the drawable: 1.3 ms a frame.
- **A fill as big as the window costs the GPU about 5 ms a frame at 5K.** Rune draws every fill
  through its general shader with blending, and at 5K one window-sized fill measured 4.4 to 5 ms
  on its own, where a plain Metal clear of the same drawable costs about 0.7 ms. The window
  painted its background two or three times over: the shell's root filled the whole window under
  the sidebar and the tab area, the tab area filled itself, and each terminal pane filled its
  area again in the same color. Now the window clears to the terminals' background: the root's
  fill is that color made transparent, which Rune clears each frame to and never paints
  (`clear_color`). The tab area draws no fill, and a pane fills its background only where a
  program set another (OSC 11). The tab area's fill had also been hiding the empty Agents list's
  message, which ran on past the sidebar; the sidebar clips it now. Every `--snap` scene draws
  byte-identical. A frame drawn whole went from 8.0 to 3.3 ms.
- **WindowServer re-renders the window's shadow for every frame presented.** Rune gives the
  borderless window AppKit's shadow (`hasShadow`), as Ghostty does by default
  (`macos-window-shadow`). A system-wide Metal System Trace shows WindowServer running an extra
  offscreen pass of about 7 to 8 ms for each frame the window presents. A bare Swift window
  presenting a clear color full size at 30 fps (`present.swift` below) reproduces it: about
  70 ms/s for WindowServer and 7% busy without a shadow, about 320 ms/s and 40% with one.
  Ghostty pays the same per frame, but it presents nothing at rest. The spinners present 30 to
  40 frames a second. Eli chose to drop the shadow (`window::mac`).
- **v0.1.3 drew whole frames at every refresh while output streamed.** That's each of the
  above at 60 frames a second: about 13 ms of herdr-frontend's GPU and 8 ms of WindowServer's
  per frame, which fills the GPU. That's Eli's 90 to 98%.

### What's left

- **A spinner step presented the whole window** until ticket 064, below: about 1.6 ms of
  herdr-frontend's GPU and 2.4 ms of WindowServer's per step. Now each ring is a layer of its
  own and a step presents nothing.
- **A frame drawn whole still costs about 3.3 ms.** That's text and the sidebar's fill through
  Rune's general shader. Streaming output into a terminal draws whole frames, since every row
  moves.

The reports and traces are kept outside the repo, in `~/.local/state/herdr-frontend-062-traces/`
on Eli's Mac, along with the Swift test window. `real-2.txt` is Eli's own setup, with its traces
in `real/`.

| report | trace | build |
| --- | --- | --- |
| `idle-A.txt` | `20261128-203942.jsonl` | main |
| `idle-B-rune-new.txt` | `20261128-204105.jsonl` | Rune bumped |
| `idle-C-main-fills.txt` | `20261128-204221.jsonl` | background painted once |
| `idle-D-rune-new-fills.txt` | `20261128-204337.jsonl` | both |
| `idle-E-noshadow.txt` | `20261128-210022.jsonl` | both, no window shadow |
| `idle-G.txt` | `20261128-215444.jsonl` | now |
| `idle-stream-A-main.txt` | `20261128-211621.jsonl` | main, streaming |
| `idle-stream-F-noshadow.txt` | `20261128-211736.jsonl` | now but the tab area filled, streaming |
| `idle-stream-G.txt` | `20261128-215331.jsonl` | now, streaming |
| `real-2.txt` | `real/v013.jsonl`, `real/pr.jsonl` | Eli's setup |
| `idle-H.txt` | `20261128-221145.jsonl` | now, on Rune `15041b21` |
| `idle-stream-H.txt` | `20261128-221259.jsonl` | now, on Rune `15041b21`, streaming |

### Spinners in their own layers (ticket 064)

A step of a working ring now redraws only that ring (`docs/sidebar.md` "Spinners",
`src/spinners.rs`). Each ring is a Core Animation layer about 12 points square over Rune's Metal
layer, turned by one timer, and Rune lays out an empty box where it goes. The Metal layer
presents nothing while nothing else changes, and WindowServer composites only the ring's rect.
The rings also turn in 12 steps a turn instead of 36, about 13 steps a second instead of 40.

The layers follow their rows in the same refresh. After each frame Rune draws, they move to
where that frame put their boxes, in the Core Animation transaction the Metal layer presents in
(`presentsWithTransaction`, which the window now keeps on: since ticket 071 it's set as each
frame takes its drawable, because Rune turns it off whenever its own reasons for it end).
`just latency` floods still show 100% of the refreshes at 60 Hz on the Samsung, encoded to on
screen in 38 to 39 ms, as before.

Eli's setup, back to back: his herdr-frontend quit and each build opened full screen on the
Samsung with his real spaces and core, 40 s each. "main" is the build before this ticket (062's
changes), "PR" is this one. Only one agent was working, this ticket's own worker: Eli was away,
so none could be started or stopped by hand, and the numbers for none and two working come from
the isolated runs below.

| Eli's setup, one agent working | GPU busy | herdr-frontend GPU, ms/s | WindowServer GPU, ms/s |
| --- | --- | --- | --- |
| closed | 0.0 to 0.6% | – | 14.1 to 17.2 |
| main, open | 12.5%, 13.5% | 62, 66 | 88, 93 |
| PR, open | 0.1%, 0.2% | 0.8, 0.9 | 11.8, 11.9 |

Open minus closed went from about 13 points to under one. WindowServer took less with the PR's
window open than with none: the full-screen window covers the desktop behind it.

`just latency --idle 20 --fill`, each build's bundle given as `--app`, the window full screen on
the Samsung on an isolated core, Eli's own herdr-frontend quit:

| isolated, full screen | frames drawn per s | herdr-frontend GPU, ms/s | WindowServer GPU, ms/s | GPU busy |
| --- | --- | --- | --- | --- |
| before the window opens | – | – | 14 | 0% |
| main, no agent working | 0.4 | 1 | 3 | 0% |
| main, two agents working | 30.8 | 50 | 68 | 9% |
| PR, no agent working | 0.4 | 1 | 3 | 0% |
| PR, two agents working | 0.4 | 1 | 11 | 0% |

A Metal System Trace (Instruments' template, all processes, 4 s, Eli's setup, one ring
turning) shows the change per step:

| 4 s, one ring turning | herdr-frontend presents | herdr-frontend GPU | WindowServer GPU |
| --- | --- | --- | --- |
| main | 175 | 524 intervals, 201 ms | 360 intervals, 294 ms (0.82 ms each) |
| PR | 2 | 6 intervals, 2.9 ms | 50 intervals, 1.3 ms (0.03 ms each) |

With the PR, herdr-frontend presented twice in 4 s: the window's 2.5 s refresh. WindowServer
ran one 0.03 ms composite per step, 50 in 4 s at 13 steps a second, where each step had cost a
full-window composite of about 0.8 ms on its GPU.

While a popup, a dialog, copy mode's bar or the peek is open, Rune drew the rings again, so
each step cost a frame until it closed. That's gone: see below.

The reports and traces are kept outside the repo, in `~/.local/state/herdr-frontend-064-traces/`
on Eli's Mac: `real.txt` (Eli's setup, from `real.sh` and `gpu.py`), `idle-main.txt` and
`idle-pr.txt` with their traces `20261129-000730.jsonl` and `20261129-000842.jsonl`,
`mst-before.trace` and `mst-after.trace` with `mst-summary.txt` (from `mst.py`), and
`latency.txt` with `20261129-001241.jsonl`.

### Popups over the rings

What's drawn over the shell (a popup, menu, dialog, copy mode's bar, the peek) now has a surface
of its own above the rings' layers (`src/over.rs`, `docs/sidebar.md` "Spinners"), so the rings
stay in their layers while one is open. A frame with something over the shell draws the window
whole and the upper surface too, where one without draws as before.

`just latency --idle 10 --popup` opens the command palette before the phases at rest. On this Mac
(M1 Pro), release builds, the window 2400 × 1600 px in the middle of the built-in display, on an
isolated core. "main" is the build before, given as `--app`. Other windows were on screen, so
WindowServer's numbers and the busy share aren't comparable between runs; the window's own are.

| isolated, 10 s a phase | frames drawn per s | herdr-frontend GPU, ms/s (per frame) |
| --- | --- | --- |
| PR, palette closed, two agents working | 0.4 | 0 (0.97) |
| main, palette open, two agents working | 12.5 | 12 (0.98) |
| PR, palette open, no agent working | 0.5 | 2 (4.65) |
| PR, palette open, two agents working | 0.4 | 1 (3.54) |

With the palette open the window no longer draws a frame for each step. The picker is the
exception: its own rings are Rune's, so with a working tab listed it still draws one per step,
whole, as costly as the frames above. A frame it does draw
costs more, 3.5 to 4.7 ms of GPU against about 1: it's drawn whole, into both surfaces, where
Rune otherwise redraws only what changed.

### On Linux

`just latency --idle` runs on Linux too. `--display`, `--fill` and `--ghostty` are macOS-only;
the window manager places the window, as it places any app.

- **GPU time** is each process's DRM clients' time on the engine that draws, from
  `/proc/<pid>/fdinfo` (the kernel's `drm-usage-stats`: `drm-engine-render` on Intel's i915,
  `drm-engine-gfx` on amdgpu). A client open on several descriptors counts once. Intel's newer
  xe driver publishes GPU cycles instead (`drm-cycles-*`), which isn't read yet: with no client
  publishing time, the run stops and says so rather than report a GPU that cost nothing.
- **The compositor** is the process serving `$WAYLAND_DISPLAY`, the peer of a connection to its
  socket (`SO_PEERCRED`).
- **The busy share** is every client's time on that engine over the phase. Linux has no instant
  counter like macOS's `Device Utilization %`. Only the person's own processes can be read,
  which on a desktop is every process that draws.

On Eli's Omarchy machine (Intel Iris Xe, Hyprland), release build, the window tiled alone on
the 4K HDMI monitor at 1.333 (4093 × 2123 px), 15 s a phase:

| Linux, full screen | frames drawn per s | herdr-frontend GPU, ms/s (per frame) | Hyprland GPU, ms/s (per frame) | GPU busy |
| --- | --- | --- | --- | --- |
| before the window opens | – | – | 1 | 0% |
| no agent working | 0.5 | 1 | 4 | 0% |
| two agents working | 13.8 | 21 (1.5) | 130 (9.4) | 15% |

Each spinner step is a frame Rune draws whole, and Hyprland then recomposites for 9.4 ms of its
GPU, six times what the frame cost us. Eli's Hyprland config makes every window opaque, with no
blur, shadow or rounding, so it's the composite itself.

The same spinner (a braille spinner at 13.8 steps a second) in other terminals on the same
monitor, measured from the same counters:

| spinner, 15 s | client GPU, ms/s | Hyprland GPU, ms/s | GPU busy |
| --- | --- | --- | --- |
| Ghostty 1.3.1, full screen | 265 | 125 | 39% |
| foot, full screen | (draws on the CPU) | 124 | 12% |
| foot, 400 × 200 floating | (draws on the CPU) | 46 | 5% |

- Ghostty redraws its whole window each step: its spinner costs two and a half times ours.
- foot posts exact damage, a cell, and Hyprland's cost is still that of a full-screen window. So
  on this setup Hyprland's cost per frame follows the area of the surface that commits, not the
  damage: a finer damage region from us would save nothing.
- A small surface committing costs Hyprland 3.3 ms a step instead of 9: what rings in
  subsurfaces of their own, as the macOS layers are, would cost it.

#### Rings in subsurfaces

So on Linux under Wayland the rings are subsurfaces of the window's own surface
(`src/spinners/wayland.rs`, `docs/sidebar.md` "Spinners"), each with its twelve steps drawn once
into shared-memory buffers. A step commits only that ring's small surface. The same run, the
window full screen on the 4K monitor at 1.333:

| two agents working | frames drawn per s | herdr-frontend GPU, ms/s | Hyprland GPU, ms/s | GPU busy |
| --- | --- | --- | --- | --- |
| rings Rune draws | 13.8 | 21 | 130 | 15% |
| rings in subsurfaces | 0.5 | 1 | 58 | 6% |

The window draws nothing for a step: 0.5 frames a second is its 2.5 s refresh.

While Rune is drawing anyway (output streaming, a flood), a ring's step waits for Rune's next
frame and commits right after it, so Hyprland takes both in one composite. Committed on its own
between Rune's frames, each step had Hyprland composite once more and Rune's next frame miss a
refresh: `just latency`'s `yes` flood showed 89 to 93% of its refreshes, and one run failed the
90% check. With the steps riding Rune's frames it showed 99% in three runs out of three, against
96 to 97% with the rings Rune draws.

A subsurface's place lands with the window surface's next commit. After each frame Rune draws,
the window's surface is committed once more for the rings that moved, and the compositor may
apply that commit a refresh after the frame. Recordings of the monitor (`gpu-screen-recorder`'s
KMS capture, checked frame by frame for each ring's offset from its row's text) with a scroll of
the Agents list (wheel notches and trackpad swipes from a wlr virtual pointer), sidebar toggles,
zoom steps and live resizes showed:

- **A scroll**: no ring off its row. Rune reports where a box went (`Runtime::motion_elements`) a
  frame after a scroll moves it, which put a ring a frame behind its row on a wheel's notch, so a
  frame that scrolls the Agents list or the tab strip draws its rings in Rune and hands them
  back once the list has been still for 150 ms (`spinners::SCROLL_HANDOVER`).
- **A zoom**: in 2 of the 6 steps the recorder caught (it takes about 36 of the 60 composites a
  second), the rings landed a frame after their rows.
- **A live resize**: a frame where Hyprland still showed Rune's previous buffer, partly blank,
  with the rings already where their rows would be.

A ring a frame late on a zoom or a resize is known and accepted (Eli, 2026-11-30): the app has no
hook with the frame's layout before Rune presents, where a ring's place would go into the frame's
own commit.

## While streaming

Ticket 067 measured the GPU while terminals stream output, on v0.1.4, against Ghostty and a
prototype that draws terminal panes in layers of their own. The numbers and the prototype are in
[`native-panes.md`](research/native-panes.md); this section is how to measure it.

### Measuring it

`just latency --idle <seconds> --stream <name>` adds a phase per stream after the two at rest,
with no agent working. The stream is typed into the split tab's shell, runs for two seconds, is
measured for `<seconds>`, then stopped with Ctrl-C. `--stream all` runs all five. `--stream`
needs `--idle`, and doesn't go with `--run`: `--run`'s program would still be running when the
first stream is typed, so that phase would measure it instead:

| stream | what prints |
| --- | --- |
| `yes` | `yes` with no end |
| `cat` | the `cat` flood's file, in a loop |
| `tui` | the `tui` flood's repaints, with no end |
| `agent` | an agent answering: a couple of words every 30 ms under a three-line status block whose spinner turns every 80 ms, each update in synchronized output |
| `cargo` | `cargo build`: a `Compiling` line every 30 to 200 ms, the progress bar drawn again under each |

Each phase reports frames per second, herdr-frontend's and WindowServer's GPU time per second
and per frame, and the GPU's busy share. When the measured app was built with the
`frame-profile` feature, Rune writes its frame log (`RUNE_FRAME_LOG`, which the harness sets).
The report then says what Rune's frames redrew: how many it drew whole and why, and how much of
the window the rest redrew. To build one:

```sh
cargo build --release -p herdr-frontend --features frame-profile
cp target/release/herdr-frontend /tmp/herdr-frontend-fp
just latency --idle 20 --fill --stream all --app /tmp/herdr-frontend-fp
```

`--ghostty` runs the same phases in Ghostty.app instead: a separate instance with only the
harness's config (Operator Mono Book at 18.7 pt, the arctic colors, no padding), made fullscreen
in its AeroSpace workspace. Its shell runs each stream when the harness writes the command to a
file, so nothing is typed. The harness writes it beside that file and renames it into place, so
the shell never reads it half written. `--no-shadow` turns its window shadow off, as
herdr-frontend's window has none; it needs `--ghostty`. Only that instance is killed at the end.
`--ghostty` needs `--idle`, and refuses `--run`, `--display`, `--fill` and `--app` before
anything opens: its window always covers the main display, runs only the streams, and measures
Ghostty rather than an app. `just latency` names the release build it measures by default in
`HERDR_LATENCY_APP`, not as `--app`, so only an `--app` you give is refused.
Ghostty writes no frame trace, so its frame columns read `-`: not measured, rather than none
drawn. So do they in the row before the window opens, in every run.

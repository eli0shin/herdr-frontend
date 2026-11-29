# Terminal panes in layers of their own (tickets 067 and 070)

Eli's theory: drawing each terminal pane in its own native layer, with our own renderer like
Ghostty's instead of through Rune, will fix glyph positioning and cut GPU use while streaming.
This page measures GPU use while terminals stream on v0.1.4, then tests the theory with a
prototype. Both measurements are against main and Ghostty. Ticket 070 then puts the panes'
layers under Rune's instead of over it, with Rune leaving each pane's rect transparent
([§4](#4-under-rune-through-holes-ticket-070)).

All numbers are from Eli's Mac: M1 Pro, macOS 27, release builds, the window full screen on the
5K Samsung (5120 × 2880 px, 60 Hz), Ghostty.app 1.4.0. The reports, traces and scripts are kept
outside the repo, in `~/.local/state/herdr-frontend-067-traces/` and
`~/.local/state/herdr-frontend-070-traces/` ([Files](#files)).

## Summary

- **Glyph positions: fixed.** The prototype draws regular text, the `o` line, Nerd Font icons and
  a statusline where Ghostty does: 0.000 to 0.001 px off, at both of Eli's zooms. Main is 0.21 px
  left at zoom 1.1 and 0.22 px right at 1.2.
- **GPU under floods: cut by more than half.** With a split pane flooding, GPU busy fell from 35%
  to 14% (`cat`) and 36% to 13% (a full-screen TUI). Rune draws nothing while the pane streams,
  so the whole-window copy and present that every Rune frame costs goes away.
- **GPU in Eli's real setup: barely moved.** With an agent printing in his one big pane, about 13
  frames a second, GPU busy went from 5.5–5.8% to 4.7–4.9%. A frame still presents a pane-sized
  layer, which WindowServer composites whole. At about 13 Mpx that costs nearly what Rune's
  window did.
- **Latency: 15 ms better.** Key to screen fell from 43 to 28 ms (p50). The layer draws a
  snapshot as soon as it's published, where Rune waits for its next display-link tick.
- **Ghostty itself costs more than either while streaming.** It took 46–49% busy on the same
  floods with its window shadow off, and 54–66% with it on (its default, and Eli's).

Under Rune (ticket 070):

- **Transparent holes work with Rune as pinned.** `WindowOptions { transparent: true }` makes
  Rune clear to transparent and its layer non-opaque. With the panes left unfilled, everything
  outside the terminals' text draws pixel for pixel as on main, popups, the peek and their
  shadows over panes included. Nothing over a pane needs a hole or a native rebuild.
- **Sync holds, once Rune's frame joins the layers' transaction.** Over 2,040 recorded frames of
  sidebar toggles, zoom, resizes, a live drag resize and smooth scrolls, no frame showed a pane
  and the chrome round it apart. That needs `presentsWithTransaction` set as Rune takes each
  drawable (`on_frame_stage`), not after its frame.
- **WindowServer pays for the blend.** On floods, under keeps most of 067's saving: 13–17% busy
  against main's 21–36% (above: 12–13%). In Eli's setup with an agent printing, it costs more
  than main: 6.8–8.9% against 6.3% (above: 4.8–5.3%).

Recommendation: [below](#recommendation).

## 1. GPU while streaming, on v0.1.4

### How it's measured

`just latency --idle <seconds> --stream <name>` (`docs/latency.md` "While streaming") runs each
stream in the split tab's shell of an isolated core for the phase, and reports the following:

- frames per second;
- herdr-frontend's and WindowServer's GPU time (each process's `accumulatedGPUTime`);
- the GPU's busy share;
- what each frame redrew, from Rune's frame log in a build with the `frame-profile` feature.

`--ghostty` runs the same streams in Ghostty.app at the same window size.

| stream | what prints |
| --- | --- |
| `yes` | `yes` with no end: the same line over and over, so the screen looks the same each frame |
| `cat` | the `cat` flood's numbered, colored lines, in a loop |
| `tui` | the `tui` flood: every row repainted inside synchronized output (mode 2026), with no end |
| `agent` | an agent answering: a couple of words every 30 ms, with a three-line status block whose spinner turns every 80 ms, each update in mode 2026 |
| `cargo` | `cargo build`: a `Compiling` line every 30 to 200 ms, with the progress bar drawn again under it |

The streaming pane is the left pane of the split tab, about half the window.

### Eli's setup

Eli's metric is total GPU busy with herdr-frontend open minus closed, back to back. It was taken
on his real core and spaces, the window full screen, two rounds each (`real.txt`, `real4.txt`). In
front was either his orchestrator's pane, mostly idle ("at rest"), or this worker's own pane
while it worked ("an agent printing", about 13 frames a second). Two or three agents were working.

| Eli's setup | GPU busy | herdr-frontend GPU, ms/s | WindowServer GPU, ms/s |
| --- | --- | --- | --- |
| closed | 3.8–4.3% | – | 36–40 |
| main, at rest | 0.1–1.5% | 0.8–1.0 | 9.5–12 |
| main, an agent printing | 5.5–5.8% | 23.3 | 45 |
| v0.1.4, earlier the same night: at rest / agent printing | 6.1–6.7% / 9.7–10% | 21–22 / 35–36 | 51–56 / 77 |

"Closed" is higher than "open at rest". Something behind the window, on the desktop it covers,
costs WindowServer about 30 ms/s. So open minus closed reads negative at rest. Open, the window
costs under 1 ms/s at rest and about 23 ms/s with an agent printing. The earlier v0.1.4 round had
the orchestrator working and this worker printing to its own pane, so more of its frames
carried output.

### Isolated, per frame

`just latency --idle 20 --fill --stream all`, main (`idle-main-2.txt`; `idle-main-1.txt` agrees
within run-to-run noise):

| stream | frames/s | herdr-frontend GPU, ms/s (per frame) | WindowServer GPU, ms/s (per frame) | GPU busy | what a frame redraws |
| --- | --- | --- | --- | --- | --- |
| at rest | 0.4 | 1 | 3 | 0% | – |
| `yes` | 54 | 84 (1.57) | 133 (2.49) | 19% | 0.01 Mpx (the cursor) |
| `cat` | 60 | 232 (3.88) | 144 (2.42) | 35% | the whole window: "many changed" |
| `tui` | 58 | 211 (3.67) | 112 (1.95) | 36% | the whole window |
| `agent` | 28 | 56 (2.04) | 63 (2.28) | 14% | 77% under 0.01 Mpx; the rest whole, as a line scrolls |
| `cargo` | 9 | 24 (2.70) | 19 (2.16) | 4% | 75% whole (a new line scrolls the pane) |

Three costs make up a frame:

- **Rune's present, about 1.5 ms of our GPU however little changed.** `yes` redraws only the
  cursor's 0.01 Mpx and still costs 1.57 ms a frame. Rune redraws the damaged rectangle into the
  frame it keeps, then copies the whole 14.7 Mpx frame into the drawable and presents it
  (`rune.md` §1).
- **A whole redraw, about 2 to 2.4 ms more.** A scroll moves every row, past Rune's limit of
  256 changed instances, so it draws the whole window (`damage.rs` `MANY`).
- **WindowServer's composite, about 2 to 2.5 ms per frame presented.** A present of the whole
  window has WindowServer composite all of it.

### Ghostty

`--ghostty`, the same streams in a Ghostty window of the same size (2560 × 1440 pt, AeroSpace
fullscreen), Operator Mono Book 18.7 pt (`idle-ghostty-1.txt`, `idle-ghostty-noshadow-1.txt`):

| stream | Ghostty GPU, ms/s | WindowServer GPU, ms/s | GPU busy | same, shadow off |
| --- | --- | --- | --- | --- |
| at rest | 7 | 18 | 20% | 7 / 4 / 1% |
| `yes` | 130 | 509 | 66% | 292 / 195 / 46% |
| `cat` | 129 | 491 | 65% | 280 / 185 / 49% |
| `tui` | 116 | 428 | 54% | 316 / 191 / 48% |
| `agent` | 120 | 409 | 61% | 170 / 120 / 29% |
| `cargo` | 38 | 160 | 39% | 46 / 46 / 11% |

Ghostty keeps AppKit's window shadow by default (`macos-window-shadow`), and Eli's Ghostty config
leaves it on. WindowServer re-renders the shadow for every frame presented, as ticket 062 found
for herdr-frontend. With it, WindowServer is the bottleneck and Ghostty draws fewer frames.
Without it, Ghostty's own GPU time doubles.

A Metal System Trace of Ghostty streaming `cat`, shadow off, 4 s (`mst-ghostty-cat.trace`): 275
frames, 4.15 ms of Ghostty's GPU each, and WindowServer 2.53 ms per composite. Ghostty redraws its
whole surface every frame; its Metal renderer has no damage tracking. That's about main's
whole-window cost.

So Ghostty doesn't stream more cheaply than herdr-frontend; on these floods it costs more.

## 2. The prototype

The prototype isn't on main. It's on the branch `067-native-panes-prototype`
(`crates/app/src/native_pane/` there), and a build of it turns it on with
`HERDR_FRONTEND_NATIVE_PANES=1`. Rune still draws the window: the
sidebar, the tab strip, popups. Each terminal pane gets a `CAMetalLayer` of its own over Rune's
layer, drawn by our own renderer. libghostty-vt stays the terminal's state.

- **Layout.** Rune lays out an empty box where each pane's grid goes. After every frame it draws,
  the box's place moves the pane's layer, as the working rings' layers move (`spinners.rs`).
- **Rendering**, after Ghostty's Metal renderer (`shaders.metal`): one pass draws every cell's
  background from a buffer in a single triangle (Ghostty's `cell_bg`). A second draws each glyph,
  sprite box and cursor box as an instanced quad at whole device pixels (`cell_text`). Colors
  blend as sRGB-encoded values, as Ghostty's default `alpha-blending = native` does.
- **Rows.** `build.rs` reads the rows `rows::build` makes for Rune's grid, so colors, selection,
  find hits, decorations and sprites are the same port of Ghostty's `rebuildRow`. Only the text
  differs: every glyph comes from the glyph atlas, rasterized by `glyph::coretext` as Ghostty's
  `renderGlyph` does. That centers the glyph in its cell by `(cell − advance) / 2` at its subpixel
  position.
- **Snapshots.** A pane's terminal wakes the layer, not Rune, when it publishes a snapshot
  (`Terminal::set_snapshot_waker`). A run-loop source on the UI thread takes the snapshot
  (`terminal::Taker`) and draws the pane at once, at most once a refresh. So while a pane streams,
  only its layer presents: Rune draws no frame. The snapshot is kept for Rune's next poll, so the
  rest of the app sees it whenever Rune next draws.
- `herdr-frontend --native-snap <out.png> <w>x<h> <scale>` draws a screen file offscreen with the
  same renderer, for `pixel-diff`.

Not drawn yet:

- bold and italic in their own faces (the atlas has only the regular face);
- clusters of several code points;
- kitty images;
- smooth scrolling's rows above and below the screen;
- the input method's text.

None of them was on screen in the measurements.

### Glyph positions

`scripts/ghostty-diff long`'s screen: Operator Mono Book, lines of each style, Nerd Font icons
and a statusline, as wide as the window. Ghostty draws it at 18.7 pt and at 20.4 pt on the 2x
display. Those are the pixel sizes of Eli's 17 pt at his zoom of 1.1 (scale 2.2) and 1.2 (2.4).
`pixel-diff` now reports each region's ink centroid against Ghostty's
(`glyphs/long`, `glyphs/long-20.4`):

| region | main, 18.7 pt | prototype, 18.7 pt | main, 20.4 pt | prototype, 20.4 pt |
| --- | --- | --- | --- | --- |
| regular | −0.214 px | +0.001 | +0.222 | +0.001 |
| `o` | −0.213 | 0.000 | +0.220 | 0.000 |
| icons | −0.194 | 0.000 | +0.202 | 0.000 |
| statusline | −0.206 | 0.000 | +0.212 | 0.000 |
| bold / italic | −0.215 / −0.205 | −0.021 / −0.327 | +0.224 / +0.215 | −0.020 / −0.340 |

Pixels differing by more than 16 of 255 went from 5.7% to 0.02% on the regular line, 7.5% to 0.0%
on the `o` line, 1.8% to 0.0% on the icons, and 4.6% to 0.0% on the statusline. Bold and italic
are off only because the prototype draws them in the regular face.

### GPU

Isolated, the same runs back to back with main (`idle-proto-1.txt`, `idle-main-2.txt`):

| stream | frames/s, main → prototype | herdr-frontend GPU, ms/s (per frame) | WindowServer GPU, ms/s (per frame) | GPU busy |
| --- | --- | --- | --- | --- |
| `yes` | 54 → 57 | 84 (1.57) → 50 (0.87) | 133 (2.49) → 105 (1.83) | 19% → 13% |
| `cat` | 60 → 58 | 232 (3.88) → 74 (1.28) | 144 (2.42) → 92 (1.59) | 35% → 14% |
| `tui` | 58 → 60 | 211 (3.67) → 62 (1.03) | 112 (1.95) → 85 (1.42) | 36% → 13% |
| `agent` | 28 → 27 | 56 (2.04) → 30 (1.11) | 63 (2.28) → 50 (1.88) | 14% → 6% |
| `cargo` | 9 → 8 | 24 (2.70) → 10 (1.14) | 19 (2.16) → 17 (2.07) | 4% → 2% |

Rune logged 4 to 48 frames over each 20 s stream, none of them whole. A layer frame redraws the
whole pane, about half the window, as Ghostty redraws its whole surface. That costs about 1 ms
of our GPU, less than Rune's copy of the whole window alone. WindowServer still takes 1.4 to
2.1 ms per frame to composite the pane's layer, against 2 to 2.5 ms for the whole window. Its
cost shrinks with the layer, but far less than in proportion: a working ring's 12-point layer
cost 0.03 ms (ticket 064).

Eli's setup, back to back with main, two rounds each (`real4.txt`; traces and Rune's frame logs
in `real/`):

| Eli's setup | GPU busy | herdr-frontend GPU, ms/s | WindowServer GPU, ms/s |
| --- | --- | --- | --- |
| closed | 3.8–4.3% | – | 36–40 |
| main, at rest | 0.1–1.5% | 0.8–1.0 | 9.5–12 |
| prototype, at rest | 0.1% | 0.8–0.9 | 11.8–11.9 |
| main, an agent printing | 5.5–5.8% | 23.3 | 45 |
| prototype, an agent printing | 4.7–4.9% | 19.7–21.4 | 40–41 |

Both drew about 13 frames a second with the agent printing. Main's were Rune frames, nearly
all redrawing less than 0.01 Mpx, each still presenting the whole window. The prototype's were
the pane's layer, plus 56 to 59 Rune frames over its 80 s open (the sidebar's changes). Eli's tab has one pane,
about 90% of the window. A layer frame redraws and presents all 13 Mpx of it, which costs nearly
what Rune's present of the window does: 1.5–1.6 ms of our GPU per frame against 1.7 ms.

### Latency

`just latency --keys 100`, the window on the Samsung, main and the prototype back to back
(`latency-main-1.txt`, `latency-proto-1.txt`):

| keys, ms | main p50 / p90 | prototype p50 / p90 |
| --- | --- | --- |
| published to the UI taking it | 15.7 / 23.2 | 0.8 / 1.6 |
| taken to the frame encoded | 0.7 / 0.8 | 0.2 / 0.4 |
| encoded to on screen | 22.8 / 38.9 | 25.5 / 31.9 |
| **handler to on screen** | **43.2 / 54.1** | **28.1 / 35.2** |

The floods painted 60, 55.6 and 59.5 fps with the prototype, against 60, 59.8 and 59.7 on main.
Its `cat` flood missed 8% of the refreshes: it paces itself with a timer, not the display link.
Both passed the run's check.

## 3. What a full move costs

The prototype draws a pane's cells. Moving terminals off Rune also means the following:

| | today, on Rune | in a layer of its own |
| --- | --- | --- |
| Selection, find hits, the hovered link's underline | colors and boxes in the rows | already drawn: they come from the same rows |
| Cursor | an overlay, with the glyph under a block cursor | drawn: block, bar, underline and hollow |
| Bold and italic | Rune shapes them in their faces | the atlas needs each face, as Ghostty's collection has them |
| Clusters (combining marks, ZWJ emoji) | pinned cells Rune shapes | needs shaping (CoreText or HarfBuzz), as Ghostty shapes runs |
| Scrollback and smooth scrolling | the grid's offset and the rows above and below, in the frame the scroll lands | the layer moves its content by the part row; the scroll event reaches it outside Rune's frame, so layer and grid must agree on one offset |
| Kitty images, three layers | Rune images between two grids | upload each image as a texture, drawn between the passes |
| Links, hover and mouse | Rune hit-tests the grid element | unchanged: the empty box still takes the events |
| The peek | a second view of the same terminal | a second layer for the same terminal, inside the peek's popup |
| Popups, menus, dialogs, toasts over panes | Rune draws them over the grid | a layer sits above Rune's: anything over a pane must hide or cut the layer, as the rings do for popups and toasts, or move into layers itself |
| Damage tracking | Rune redraws changed rectangles | none, as in Ghostty; in Eli's one-pane setup that keeps each frame about as costly as today. Tiles or row layers that present only changed rows would cut WindowServer's composite, as the rings' layers did; that needs its own measurement |
| A covered or minimized window | Rune draws nothing for it | the layer draws on every snapshot regardless: it must skip frames while the window is occluded, as Rune does |
| Zoom and resize | one transaction moves everything | the layer must follow the window's resize and zoom in the frame Rune lays them out, with `presentsWithTransaction` as the rings do |
| Accessibility and the IME caret | the grid element reads as text; the caret is a Rune element | the box must carry the text and caret, as it does now |
| Tests and scenes | `--snap` draws the grid headless | `--snap` draws Rune only: scenes and `pixel-diff` need the layer drawn into the snap |

## 4. Under Rune, through holes (ticket 070)

067's layers sit over Rune's, so anything Rune draws over a pane (popups, menus, dialogs, toasts,
the peek, the find bar) would have to cut a hole in the pane's layer or be rebuilt natively.
Ticket 070 tries the other order. Each pane's layer goes under Rune's, and Rune leaves the pane's
rect transparent. Rune keeps all the chrome and everything over panes. The native renderer owns
only what's inside the terminal.

The spike is on the branch `070-native-panes-under-rune-prototype`: 067's prototype ported onto
main, plus `HERDR_FRONTEND_NATIVE_PANES=under`. `=1` still puts the layers over Rune's, as 067
built them, so one build measures both orders.

### Transparent holes, with Rune as pinned

Yes, with Rune's own option and no change to Rune. `WindowOptions { transparent: true }`
(`window::options`, under the spike's mode) does all of it at `15041b21`:

- The surface takes the non-opaque alpha mode its backend offers (`window/host/create.rs`
  `alpha_mode`). On Metal that's `PostMultiplied`, which sets the `CAMetalLayer`'s `opaque` to
  false (`rune-gpu/src/metal/surface.rs`). Rune writes premultiplied pixels, which is what Core
  Animation composites.
- Every frame clears to transparent black instead of the root's fill (`runtime/paint/blend.rs`
  `clear_color`), damaged-rect redraws included (Rune tests that one over a transparent root
  leaves no ghost: `render/damaged_tests.rs`).
- winit makes the `NSWindow` non-opaque, with a clear background
  (`vendor/winit/src/platform_impl/macos/window_delegate.rs`).

The view already paints almost nothing where the panes go. The root's fill is the background at
alpha 0. The tab area has no fill, and the sidebar, tab strip and split gaps fill themselves. The
only change is that a pane no longer fills its background where a program set its own (OSC 11):
its layer draws that. Everything Rune draws over a pane composites as usual. A popup's pixels are
opaque where it's solid. Its edges, its shadow, the peek's scrim and anti-aliased text are partly
transparent, and WindowServer blends them over the pane's layer as Rune would have blended them
over the grid.

Rune's `CAMetalLayer` is a sublayer of the content view's layer (raw-window-metal, as wgpu-hal
makes it). The panes' layers go in a host layer beside it at `zPosition` −5, so they composite
under it. The rings' host stays at +10, over it.

Checked on screen, pixel by pixel against main, in the same state, at 2x:

| screen | pixels differing by more than 16/255 | where |
| --- | --- | --- |
| a split tab | 0.2% | only the terminals' text: the native renderer's glyph positions (§2) |
| the palette open over both panes | 0.1% | the same text; the palette, its rim and shadow over the pane are identical |
| the peek open over a pane | 1.0% | the same text, under the scrim too; the peek itself is Rune's grid, identical |

![the palette's corner over a pane: main, then under Rune](../images/native-under-palette.png)

Three things the window needs, all in the app:

- **The host paints the terminals' background.** Main clears the window to it, and the app
  relies on that: after the tab area grows (a resize, a zoom step), the panes are laid out from the
  model's geometry, which `State::laid_out` updates from `on_layout_tx`, so they catch up a frame
  later. For that one frame main shows the background where the panes will be (until ticket 071,
  which lays them out in the frame the area changes). Transparent, that
  strip would show the desktop. The host's `backgroundColor` is the background, so it shows the
  same as main. (Making the `NSWindow` opaque again on top of that is possible, but it saves
  nothing: [GPU](#gpu-while-terminals-stream-isolated-under-rune).)
- **Pane edges cover whole pixels.** A pane's edge can fall inside a device pixel: Rune's gap or
  sidebar then covers part of it and leaves the rest transparent. Each pane's clip layer grows out
  to whole pixels and fills with the terminal's background, and the grid's layer sits on a whole
  pixel. Without that, a 1 px line of whatever is under showed along each split.
- **Rune's frame and the layers present together.** See [Sync](#sync-on-screen).

### Sync, on screen

How it was checked: `HERDR_FRONTEND_NATIVE_SEAMS=1` turns the host's background green and puts a
magenta layer under the host, out past the window's edges. Through a hole, green then shows
wherever no pane's layer is: a pane's layer off its hole, or the panes a frame behind a grown tab
area, as on main. Magenta shows only where the host itself lags the window's edge. The window,
1200 × 800 pt on the Samsung with a split tab and 3,000 lines of scrollback, was recorded at
60 fps (`ffmpeg` screen capture, lossless) through 4 sidebar toggles, 5 zoom steps, 4 resizes,
a 2 s live drag resize, and trackpad smooth scrolls up, down and a flick. Every frame was scanned,
and each frame with green was checked for where the green sits (`greens.py`).

The first recording, before the host had a background, found a real desync: during the drag
resize, in 2 frames a pane's layer was about 9 pt off its hole, its text over the split gap, and
magenta where the hole had no layer. The cause: the layers present in Core
Animation's transaction, after Rune's frame. Rune's layer joins that transaction only while
`presentsWithTransaction` is on. Rune asks for it "only while the window's frame moves" at the
start of every frame (`window/host/stepping.rs` `step_frame`) and asks to turn it off after every
present (`window/host/render.rs`), but writes the layer only when its own reasons change
(`system_material::PresentFlag`): a live resize, a moving frame or native materials ending turn
it off, whatever the app set. So setting it from `on_frame_drawn` doesn't reach the next frame's
present whenever Rune has just turned it off. The spike sets it from `on_frame_stage` as Rune
enters `FrameStage::Acquire`, after Rune's last word and before it takes the drawable
(`native_pane::frame_stage`).

![the drag desync, before the fix: the frame before, then the pane's layer left of its gap](../images/native-under-desync.png)

After that, over 2,040 frames:

| | frames |
| --- | --- |
| green beside a split, the sidebar or the tab strip: a pane's layer off its hole | 0 |
| green only along the window's grown right and bottom edge: the panes a frame behind the tab area, as on main | 46: 2 zoom steps, 3 frames of two resizes, 41 frames of the drag |
| magenta: the host behind the window's edge | 0 |
| a seam or tear between a pane and the chrome round it | 0 |

The green frames are the app's own lag, the same on main, where they show the background
instead. Fixing it means laying the panes out from the tab area's size in the frame it changes,
not the next one. That's its own ticket, and it would help main too: its panes reach a resized
edge a frame late. Ticket 071 did that on main: the view reads the tab area's size
(`Cx::layout_size`) and lays the panes out in it (`view::shell`), so they reach a resized or
zoomed area's edges in its frame.

Smooth scrolling draws the snapshot's rows above or below the screen at the grid's part-row
offset, as the grid does (`nudge_px`). It lands in the transaction of the Rune frame that moved
the scrollbar. Through the same scrolls, the native panes changed on 24 frames and main's grid
on 25, and both showed the same rows, down to a blank row an earlier resize's reflow left in the
scrollback.

The same applied to main's rings: `spinners` set `presentsWithTransaction` in `on_frame_drawn`,
so a ring's layer could land a refresh after the frame that moved its row, as the panes' did
before the fix. At 12 pt nobody reported it. Ticket 071 sets it from `on_frame_stage` at
`FrameStage::Acquire`, as the spike does (`spinners::frame_stage`).

### GPU while terminals stream, isolated, under Rune

`just latency --idle 20 --fill --stream all`, two rounds, each round all four builds back to back.
"Above" is 067's order, "under" is 070's, and "under, opaque window" adds
`HERDR_FRONTEND_NATIVE_OPAQUE_WINDOW=1`. GPU busy, both rounds:

| stream | main | above | under | under, opaque window |
| --- | --- | --- | --- | --- |
| `yes` | 21%, 21% | 12%, 12% | 16%, 17% | 15%, 15% |
| `cat` | 30%, 35% | 12%, 13% | 15%, 17% | 17%, 14% |
| `tui` | 35%, 36% | 13%, 12% | 13%, 15% | 16%, 15% |
| `agent` | 12%, 11% | 6%, 7% | 8%, 6% | 7%, 8% |
| `cargo` | 4%, 5% | 2%, 2% | 3%, 3% | 3%, 3% |

Per frame, ms of GPU (ours / WindowServer's), round 1, round 2:

| stream | main | above | under | under, opaque window |
| --- | --- | --- | --- | --- |
| `yes` | 1.58 / 2.45, 1.62 / 2.54 | 1.03 / 1.86, 1.18 / 1.51 | 1.04 / 2.33, 1.24 / 2.09 | 1.22 / 1.91, 1.01 / 2.29 |
| `cat` | 3.44 / 2.22, 3.78 / 2.36 | 0.98 / 1.71, 1.29 / 1.46 | 1.01 / 2.12, 1.24 / 2.10 | 1.19 / 2.44, 0.99 / 2.05 |
| `tui` | 4.00 / 2.19, 4.08 / 2.18 | 0.89 / 1.89, 0.95 / 1.80 | 0.90 / 1.91, 0.99 / 2.27 | 1.11 / 2.40, 0.90 / 2.27 |
| `agent` | 2.09 / 2.30, 2.11 / 2.36 | 1.08 / 1.82, 1.09 / 1.92 | 1.10 / 2.40, 1.04 / 2.14 | 1.12 / 2.26, 1.13 / 2.52 |
| `cargo` | 2.66 / 2.09, 2.73 / 2.30 | 1.16 / 2.04, 1.13 / 2.05 | 1.19 / 2.55, 1.15 / 2.66 | 1.20 / 2.53, 1.18 / 2.63 |

- **Our GPU is the same in either order,** about 1 ms a frame: the pane's layer draws the same
  frame.
- **WindowServer pays for the blend.** With the pane's layer over Rune's, WindowServer composites
  an opaque layer and skips what's under it: 1.46 to 2.05 ms a frame. Under Rune's non-opaque
  layer it reads and blends Rune's pixels over the whole pane on every present: 1.9 to 2.7 ms,
  about what main's whole-window composite costs (2.1 to 2.5 ms). That's up to 0.65 ms more a
  frame than above, about 0.5 on most streams, and 0 to 5 points of busy.
- **Under still keeps most of 067's saving:** 13–17% against main's 21–36%. Our own GPU is the
  saving (Rune's whole-window copy is gone); WindowServer's share is back to main's.
- **An opaque window doesn't help.** Making the `NSWindow` opaque again only spares WindowServer
  what's behind the window, and the host's background already covers it. Rune's layer stays
  non-opaque either way.

### GPU in Eli's real setup

As 067 measured it (§1, "Eli's setup"): total GPU busy with the app open minus closed, on his
real core and spaces, the window AeroSpace full screen on the Samsung, at rest on his
orchestrator's pane and then with this worker's pane in front while it worked, 30 s each after
10 s to settle, all four builds back to back, two rounds (`real.txt`). One agent was working.

| Eli's setup | GPU busy | herdr-frontend GPU, ms/s | WindowServer GPU, ms/s |
| --- | --- | --- | --- |
| closed | 4.1–4.5% | – | 38.7–40.3 |
| main, at rest | 0.0–0.1% | 0.8–0.9 | 10.9–11.1 |
| above, at rest | 0.1% | 0.7 | 11.0–11.3 |
| under, at rest | 0.2–0.3% | 1.2–1.5 | 11.6–11.9 |
| under, opaque window, at rest | 0.3% | 1.3–1.5 | 12.1–12.2 |
| main, an agent printing | 6.3% | 24.3–25.2 | 49.0–49.7 |
| above, an agent printing | 4.8–5.3% | 18.7–23.3 | 38.3–41.8 |
| under, an agent printing | 6.8–8.9% | 19.0–20.9 | 57.8–67.8 |
| under, opaque window, an agent printing | 6.9–8.0% | 18.8–20.2 | 60.8–65.9 |

All four drew 13.3 to 14.5 frames a second with the agent printing (their latency traces). Per
frame, WindowServer took 2.75–2.85 ms on main, 2.0–2.3 ms above, and 3.2–4.2 ms under, over its
time at rest.

- **At rest, the same.** Nothing presents. Under takes 0.4 to 0.7 ms/s more of our GPU, which
  shows in no busy figure. Its trace has no more pane frames than above's; this spike didn't
  look further.
- **With an agent printing, under costs more than main:** 0.5 to 2.6 points of busy, and 8 to
  19 ms/s more WindowServer time, where above costs 1 to 1.5 points less. Eli's tab is one pane, about
  90% of the window. Every present of the pane's 13 Mpx layer has WindowServer blend Rune's
  transparent layer over all of it as well. On main it composites one opaque layer; above, one
  opaque layer too.

### What changes in the full move

Under Rune, [§3](#3-what-a-full-move-costs)'s table changes in these rows:

| | over Rune (067) | under Rune (070) |
| --- | --- | --- |
| Popups, menus, dialogs, toasts, the find bar, the scrollbar over panes | cut the layer or move into layers | nothing to do: Rune draws them over the hole, pixel for pixel as on main |
| The peek | a second layer inside the peek's popup | nothing to do: Rune's grid draws it, as now |
| Zoom and resize | `presentsWithTransaction`, as the rings | the same, set at `FrameStage::Acquire`; plus the host's background for the frame the panes lag |
| A pane's edge | the layer's own | whole pixels, filled with the background |
| WindowServer per pane present | an opaque layer: 1.46–2.05 ms for half the 5K window, 2.0–2.3 ms for Eli's 90% | a blend under Rune's layer: 1.9–2.7 ms and 3.2–4.2 ms |

The rest of §3 holds in either order: bold and italic faces, clusters, kitty images, damage
tracking, occlusion, accessibility, and `--snap`. Under Rune, the scrollbar can stay Rune's: it's
over the pane, as a popup is. The ticket lists it as the native renderer's, which the full move
would decide.

## Recommendation

Not as a GPU fix for Eli's everyday case. With one big pane and agents printing a dozen frames a
second, the native layer saves under a point of GPU busy. What's left there is one present of
about 13 Mpx per frame, which WindowServer composites either way. Present less area per update
(rows or tiles in layers of their own) and that cost would fall, but it's a measurement of its
own before any build.

It does deliver the other two things the theory claimed, and one it didn't:

- **Glyphs exactly where Ghostty puts them,** at both of Eli's zooms.
- **Floods at a third of the GPU:** 35% down to 14%.
- **Key-to-screen latency 15 ms shorter.**

Each of these could also come without the full move:

- **Glyph centering:** not through Rune's grid as pinned, cheaply. Ticket 058 measured the
  atlas route, found no other way within the pinned grid, and built it in the font instead
  ([Cheaper routes](#cheaper-routes)).
- **Latency:** Rune has a one-shot urgent frame that skips the display-link wait
  (`AppHandle::wake_urgent`, `Tx::request_urgent_frame`). Asking for one when a typed key's echo
  arrives may take most of the 15 ms. Ticket 072 found it doesn't on its own; with the key's frame
  waiting a moment for the echo, it does (`docs/latency.md` "An urgent frame for the echo").
- **Floods:** with neither change, floods stay at about a third of the GPU.

The full move is the table above, several tickets of work. Whether it's worth that for exact
glyphs, cheap floods and lower latency together is Eli's call. The prototype is on the branch
`067-native-panes-prototype`, off unless `HERDR_FRONTEND_NATIVE_PANES=1`.

### After ticket 070

If Eli makes the full move, build it under Rune. Under Rune, popups, menus, dialogs, toasts, the
find bar and the peek need no work at all and look exactly as they do now, where over Rune each
needs a cut-out or a native rebuild. The renderer owns only what's inside the terminal, and sync
takes one hook. The cost is WindowServer's blend: in Eli's everyday case, under is 0.5 to 2.6
points of GPU busy above main and 1.5 to 4 above 067's order. On floods it's still well under
main.

As a GPU fix for the everyday case, 067's order barely helps (1 to 1.5 points) and under Rune
is worse than main. Both lose to the same thing: every present of the pane composites all of its
13 Mpx, and under Rune WindowServer blends Rune's layer over it too. Presenting only the rows that
changed, in layers of their own, should cut that in either order, and under Rune cut the blend to
the rows presented. That's the next measurement before a build, not part of this one.

The cheaper fixes above stand as they were: glyph centering (but see
[Cheaper routes](#cheaper-routes)), and an urgent frame for a key's echo. They change nothing
about who owns what on screen. The spike is on the branch
`070-native-panes-under-rune-prototype`, off unless `HERDR_FRONTEND_NATIVE_PANES=under` (`=1`
there is 067's order).

### Cheaper routes

Ticket 058 tried to centre glyphs as Ghostty does, by `(cell − face_width) / 2`, inside Rune's
grid with Rune as pinned (`15041b21`). None of the routes there is cheap.

**The atlas, a glyph at a time.** I routed every regular glyph on the row's line through the glyph
atlas, which already centres them. That's one image element over the grid per glyph, as icons
are drawn now. `just pane-budget`, UI thread per frame (JetBrains Mono 14 pt, at 2x):

| panes | load | main p50 / p99 ms | atlas per glyph p50 / p99 ms |
| --- | --- | --- | --- |
| 1 × 200×60 | one row | 0.20 / 0.54 | 18.64 / 23.45 |
| 9 × 58×17 | one row | 0.26 / 0.94 | 11.23 / 15.27 |
| 1 × 200×60 | one line | 1.16 / 1.37 | 21.18 / 24.50 |
| 1 × 200×60 | screen scrolls | 3.84 / 4.44 | 28.27 / 33.62 |
| 4 × 88×25 | full repaint | 3.02 / 3.48 | 18.90 / 25.28 |

About 12,000 elements a frame on a full screen. The cost holds when only one row changes:
Rune pays for every element in every frame, not just the ones that changed. That misses 60 Hz,
let alone 120.

**The row's line, shifted.** `El::pixel_snap(false)` on a grid does start `paint_grid`'s row line
at a fractional x: the box keeps its exact edges (`r = r_exact`), and the line's origin follows.
So a text-only grid could sit Ghostty's offset right of the backgrounds and sprites. The glyphs
still land on whole pixels, though. Rune's CoreText-matching raster floors every pen to the steps
CoreGraphics quantises to (`rune-text` `raster/coretext_match.rs`, `quantisation_steps`):
halves up to 33⅓ ppem, whole pixels above. Operator Mono at 18.7 pt on the 2x display is 37.4
ppem. So a +0.24 px shift draws at +0, and −0.23 px draws a whole pixel left. Every Rune text
path does this: the line, pinned cells and text elements. Only images get past it, and an image
per glyph is the table above. So the fractional `GridRow` offset asked of Rune
([`rune.md`](rune.md) "Asks for Rune") isn't enough at Eli's size on its own: the grid's pens
would also need to skip the quantisation.

**An image per row,** our own glyphs composited into it, would mean one element a row. But a
full row of the `long` screen (243 columns of 21 px, 45 px tall) is about 0.9 MB of RGBA. A flood
of 64 rows would upload about 59 MB a frame, and rows that wide don't fit an atlas page. I didn't
build it.

What was left: shift the outlines inside the font, change Rune, or move to native panes. Eli chose
the first.

#### Built: outlines shifted in the font

The line draws from copies of the installed terminal faces with every outline moved by Ghostty's
offset, `(cell − face width) / 2` ([`font-shift`](../../crates/font-shift/src/lib.rs),
[`view::terminal::centered`](../../crates/app/src/view/terminal/centered.rs)). Rune draws the line
exactly as before, on the same pens, at the same cost; only the outlines it rasterizes sit where
Ghostty's do. Bold, italic, pinned cells and the text under a block cursor draw from the same
faces and follow. The cell, the character map and the glyph atlas keep the installed faces: the
atlas centers its own glyphs.

**One file can't serve every zoom.** A shift baked into a font is a number of font units, so in
pixels it grows with the size. The offset Ghostty wants depends on how the cell rounds, so it
changes size and sign from one zoom step to the next (Operator Mono at 17 pt on the 2x display,
all four faces alike):

| zoom | ppem | face width px | cell | shift px | shift, font units |
| --- | --- | --- | --- | --- | --- |
| 0.9 | 30.694 | 16.882 | 17 | +0.059 | +1.92 |
| 1.0 | 34.000 | 18.700 | 19 | +0.150 | +4.41 |
| 1.1 | 37.306 | 20.518 | 21 | +0.241 | +6.46 |
| 1.2 | 40.847 | 22.466 | 22 | −0.233 | −5.70 |
| 1.3 | 44.153 | 24.284 | 24 | −0.142 | −3.22 |

The file made for 1.1 would draw +0.26 px at 1.2, where Ghostty wants −0.23. So the faces are made
per size. The first time the app draws a size, a thread builds the four styles into the state
folder (`fonts/centered/`), or reads them back from an earlier run, and the line draws from them
once they're registered. Until then it draws from the faces as they are, so no frame waits. A file
is named by the face's PostScript name, a hash of its bytes and the shift in font units, so a
changed font file makes new files and its old ones are removed. A size whose shift rounds to no
font unit draws from the faces as they are. The bundled JetBrains Mono isn't centered: only an
installed family is.

**The rewrite.** For CFF, which Operator Mono is, every charstring is evaluated (subroutines,
flex and `seac` resolved) and written again with its points and vertical stem hints moved, and
its horizontal hints and hint masks kept. Swash reads no FontMatrix, so a FontMatrix translation
wouldn't move anything. For TrueType, each simple glyph's points move, and so do scaled
components' offsets, then `loca` is rebuilt. The shift is rounded to whole font units because
skrifa, which Rune reads outlines through, drops the fractions of a CFF point, as FreeType does.
That costs at most half a unit, 0.02 px at these sizes. On macOS, Rune draws from the unhinted
outline, plus its own vertical autohint from font-wide metrics. So neither the shift nor the
re-encoded hints change its hinting.

**Against Ghostty** (`just ghostty-diff long` and `long-20.4`; main's snaps compared with the same
captures), ink centroid dx in px, ours − Ghostty:

| region | main, 18.7 pt | centered, 18.7 pt | main, 20.4 pt | centered, 20.4 pt |
| --- | --- | --- | --- | --- |
| regular | −0.214 | +0.010 | +0.221 | +0.019 |
| bold | −0.215 | +0.010 | +0.224 | +0.020 |
| italic | −0.205 | +0.015 | +0.215 | +0.019 |
| bold italic | −0.207 | +0.008 | +0.207 | +0.019 |
| `o` | −0.213 | +0.011 | +0.220 | +0.018 |
| icons | −0.194 | +0.009 | +0.202 | +0.017 |
| statusline | −0.206 | +0.010 | +0.212 | +0.018 |

Text pixels off by more than 16 of 255 went from 6.69% to 0.07% at 18.7 pt, and from 6.55% to
0.06% at 20.4 pt. What's left is the half unit of rounding.

**Cost.** None on the frame: the line is the same line. `just pane-budget`, main and the branch run
back to back in both orders, came out equal. Whichever ran second was up to 13% slower, the
worker's untouched parse column included, so that was the machine, not the change. Every
`just snap` scene draws byte-identical to main (they draw the bundled JetBrains Mono). Making a
face's copy takes about 1.2 ms in a release build.

## Files

In `~/.local/state/herdr-frontend-067-traces/`:

| file | what |
| --- | --- |
| `idle-main-1.txt`, `idle-main-2.txt` | main, isolated, all streams (traces `20261129-013854.jsonl`, `20261129-022458.jsonl`, each with its `.rune.jsonl`) |
| `idle-proto-1.txt` | the prototype, isolated, all streams (`20261129-022136.jsonl`) |
| `idle-ghostty-1.txt`, `idle-ghostty-noshadow-1.txt` | Ghostty, shadow on and off |
| `mst-ghostty-cat.trace`, `mst-gpu.xml` | Metal System Trace of Ghostty streaming `cat` (summarized with `mst.py`) |
| `real.sh`, `real.txt` | Eli's setup, v0.1.4 |
| `real4.sh`, `real4.txt`, `real/real4-*` | Eli's setup, main and the prototype back to back, with traces and Rune's frame logs |
| `real2.txt`, `real3.txt` | earlier back-to-back runs: in `real2.txt` the prototype was never quit after its first round, so its second round measured the prototype throughout; `real3.txt` is one valid round |
| `latency-main-1.txt`, `latency-proto-1.txt` | `just latency --keys 100` (`20261129-025431.jsonl`, `20261129-025517.jsonl`) |
| `glyphs/long`, `glyphs/long-20.4` | Ghostty's captures, main's and the prototype's snaps, the diffs and reports |
| `gpu.py`, `quit-pid.sh` | the GPU sampler for Eli's setup, and quitting one app instance by pid |

In `~/.local/state/herdr-frontend-058-traces/`:

| file | what |
| --- | --- |
| `budget-main.txt`, `budget-hack.txt` | `just pane-budget` on main `8b15b90`, and with every regular glyph on the line drawn as an atlas image instead |
| `shift-by-zoom.txt` | Ghostty's shift for Operator Mono's four faces at 17 pt, zoom 0.5 to 2.0 on the 2x display |
| `glyphs/long`, `glyphs/long-20.4` | `just ghostty-diff` with the centered faces: Ghostty's capture, ours, the diff and the report, and main's snap and report (`main.png`, `report-main.md`) |
| `budget-main-2.txt`, `budget-ours-2.txt`, `budget-ours-3.txt`, `budget-main-3.txt` | `just pane-budget`, main and the centered faces back to back, in both orders |
| `idle-ours-1.txt`, `idle-main-1.txt` | `just latency --idle 20 --stream all`, centered and main |

In `~/.local/state/herdr-frontend-070-traces/` (the scripts ran from `/tmp/hf070/`):

| file | what |
| --- | --- |
| `floods/idle-{main,above,under,opaque}-{1,2}.txt` | `just latency --idle 20 --fill --stream all`, two rounds of the four builds, each with its trace (`.jsonl`) |
| `real.txt`, `real/real-*.jsonl` | Eli's setup, the four builds back to back, two rounds, with their latency traces (`scripts/real.sh`) |
| `video/under1.mkv`, `video/under2.mkv`, `video/off2.mkv` | the sync recordings: under before and after the `FrameStage::Acquire` fix, and main, with each event's time (`.events`; `scripts/sync.sh`) |
| `shots/` | the window in each mode, the palette and the peek over panes, and the diffs against main (`scripts/three.sh`, `scripts/diff.py`) |
| `crops/` | the frames the images here come from |
| `scripts/` | the isolated core and app (`env.sh`, `launch.sh`, `probe.py`), the frame scans (`scan.py`, `greens.py`, `motion.py`, `dump.py`), the trackpad scroll and drag (`scroll.swift`, `drag.swift`) |

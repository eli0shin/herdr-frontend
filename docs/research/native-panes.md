# Terminal panes in layers of their own (ticket 067)

Eli's theory: drawing each terminal pane in its own native layer, with our own renderer like
Ghostty's instead of through Rune, will fix glyph positioning and cut GPU use while streaming.
This page measures GPU use while terminals stream on v0.1.4, then tests the theory with a
prototype. Both measurements are against main and Ghostty.

All numbers are from Eli's Mac: M1 Pro, macOS 27, release builds, the window full screen on the
5K Samsung (5120 × 2880 px, 60 Hz), Ghostty.app 1.4.0. The reports, traces and scripts are kept
outside the repo, in `~/.local/state/herdr-frontend-067-traces/` ([Files](#files)).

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

- **Glyph centering:** draw narrow glyphs through the existing atlas in Rune's grid (ticket 058's
  route), then measure what the extra image instances cost.
- **Latency:** Rune has a one-shot urgent frame that skips the display-link wait
  (`AppHandle::wake_urgent`, `Tx::request_urgent_frame`). Asking for one when a typed key's echo
  arrives may take most of the 15 ms.
- **Floods:** with neither change, floods stay at about a third of the GPU.

The full move is the table above, several tickets of work. Whether it's worth that for exact
glyphs, cheap floods and lower latency together is Eli's call. The prototype is on the branch
`067-native-panes-prototype`, off unless `HERDR_FRONTEND_NATIVE_PANES=1`.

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

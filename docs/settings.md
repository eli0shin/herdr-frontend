# Look and settings

herdr-frontend reads its look and preferences from files in its config folder
(`$XDG_CONFIG_HOME/herdr-frontend`, else `~/.config/herdr-frontend`). With no files at all it
looks like Eli's Herdr app (`docs/research/feature-inventory.md` §2): the arctic theme,
Operator Mono's Book weight (and its own Bold) at 17 pt, zoom 1.1. The code is
`crates/app/src/config/`.

| File | What it is |
| --- | --- |
| `settings.json` | Zoom, fonts, terminal metrics, minimum contrast, theme, color overrides |
| `themes/<name>.json` | A theme in Herdr app's format; `arctic` is built in |
| `programs.json` | Program names, icons and colors over the built-in table |
| `icons/`, `program-icons/` | Icon files `programs.json` names, by path relative to the config folder |

## Config and state

The config folder holds what the person writes and can keep in dotfiles: `settings.json`,
`keys.json` (`docs/keys.md`), `themes/`, `programs.json`, `icons/` and `program-icons/`. It also
holds `frontend`, the frontend selection file that Eli's tools read to pick herdr-frontend or
Herdr app (`docs/cli.md` "Frontend selection"). Its path is always
`${XDG_CONFIG_HOME:-$HOME/.config}/herdr-frontend/frontend`, even when `$HERDR_FRONTEND_HOME` is
set, and the app never reads it. The app reads the rest live and never writes them, with two
exceptions for `keys.json`. A missing one is
created with Eli's keys so there is a file to edit, and the escape hatch sets a broken one aside
and writes Eli's keys in its place (`docs/keys.md`).

Everything the app writes goes in its state folder (`$XDG_STATE_HOME/herdr-frontend`, else
`~/.local/state/herdr-frontend`), so it never shows up as a dotfiles diff:

| File | What it is |
| --- | --- |
| `zoom.json` | The zoom the zoom keys set ([Zoom keys](#zoom-keys)) |
| `window.json` | The window's position and size, saved when it closes (macOS; on Linux the compositor places the window) |
| `view.json` | This screen's view: the space shown, each space's tab and pane, recents, seen attention |
| `shared.json`, `agents.json` | The sidebar's shared state and the Agents list's times (`docs/sidebar.md`) |
| `keys.error` | Why `keys.json` can't be used, while it can't (`docs/keys.md`) |
| `herdr-frontend.sock` | The control socket (`docs/cli.md`) |
| `fonts/centered/` | The installed terminal font's faces centered in their cells, one file per face and shift, made the first time a size is drawn (`docs/research/native-panes.md` "Cheaper routes"). Safe to delete: they're made again |

Empty `XDG_*` variables count as unset. `$HERDR_FRONTEND_HOME` names one folder that serves as
both, for tests and the end-to-end harness. Versions up to 0.1.1 kept the state files in the
config folder. At launch the app moves any of them it finds there to the state folder and deletes
them from the config folder. When the state folder already has the file, its copy is kept and the
config folder's copy is deleted. A control socket left there that nobody answers on is removed
too. While an older window still answers on that socket (right after an install, before it's
quit), nothing moves, since that window would write its files back. The CLI and a bare launch
reach that window there instead (`docs/cli.md` "Transport"), and the files move at the first
launch after it closes. The code is `crates/app/src/home.rs`.

## Live reload

A thread looks at these files twice a second (`config::Watcher`). When one changes, it reads them
all again and the window applies the result at once: a new font, size or line height re-measures
the cell and tells the core (FACTS, then RESIZE for the pane in use); a new theme recolors the
panels and every terminal on screen; a new zoom lays the window out again. A file that can't be
read keeps what the window had and says why in `herdr-frontend status`'s `errors`.

Each look is compared with the files as they were just before the last load (at start, just
before the first one), so a file written while a load runs is loaded on the next look: say,
`settings.json` written and then the theme it names.

So anyone can write or link `settings.json` while the window runs, and the window follows.

## The settings dialog

`cmd-,` and `ctrl-g c` (and the palette's "Settings") open a dialog that lists these files with
their paths and what is wrong with them now. Enter on one opens it in a new tab running `$EDITOR`,
else Neovim; the window follows the saved file. It edits no values itself (`docs/popups.md`).

## `settings.json`

The keys are Herdr app's (`~/.config/herdr-app/settings.json`), so a line copied from one works in
the other, except the four `font_style*` keys, which are Ghostty's, and `update_check_minutes`,
which is herdr-frontend's own. Every key is optional; a missing one takes the default, which is Eli's current value.

| Key | Default | What it does |
| --- | --- | --- |
| `zoom` | `1.1` | The zoom the window starts at, which the [zoom keys](#zoom-keys) step from. It scales the whole window: terminals, panels and the layout's sizes (0.5 to 3). Rune's page zoom (`Cx::zoom`): the view lays out in `1 / zoom` as many points at `zoom` times the display scale, so cells stay whole device pixels. |
| `font` | `"Operator Mono"` | The terminals' font family, an installed one (Ghostty's `font-family`; see [Fonts](#fonts)). |
| `font_style` | `"Book"` | The style name of the face regular text draws with (Ghostty's `font-style`). `null` finds the family's regular face by its traits. |
| `font_style_bold` | `"Bold"` | The same for bold text (`font-style-bold`); `null` finds the family's bold face. |
| `font_style_italic` | `"Book Italic"` | The same for italic text (`font-style-italic`). |
| `font_style_bold_italic` | `"Bold Italic"` | The same for bold italic text (`font-style-bold-italic`). |
| `font_size` | `17` | The terminals' size in points at zoom 1 (6 to 72). |
| `ui_font` | `"Operator Mono"` | The panels' font family. Their text is 13 pt at zoom 1. |
| `terminal_line_height` | `1` | Row height multiplier, clamped to 0.8..2 (Ghostty's `adjust-cell-height` as a factor; text stays centered). |
| `terminal_cell_width` | `1` | Column width multiplier, clamped to 0.8..2 (Ghostty's `adjust-cell-width`). |
| `terminal_scroll_speed` | `1` | Wheel and trackpad multiplier, clamped to 0.1..5: the scrollback, and the wheel buttons and arrows a program hears. Part of a notch counts as a whole one, and a notch always moves at least a line. |
| `minimum_contrast` | `1` | 1 to 21. Text below this contrast ratio with its background is drawn white or black, whichever contrasts more (Ghostty's `minimum-contrast`). Box drawing, block elements, legacy computing and Powerline keep their colors. 1 leaves program colors alone. |
| `pane_scrollbars` | `false` | A scroll thumb at a pane's right edge, as Herdr app draws it: none on the alternate screen or with no scrollback. Dragging the thumb, or pressing beside it, scrolls there. |
| `copy_on_select` | `true` | Letting go of a mouse selection copies it. |
| `appearance` | `"dark"` | `"dark"`, `"light"` or `"system"`: picks Rune's token set for shadows. |
| `theme` | `"arctic"` | `arctic`, or the name of a file in `themes/`. |
| `colors` | `{}` | Theme colors by name over the theme's own (`{"accent": "#ff8800"}`), `#rrggbb` or `#rrggbbaa`. Terminal colors too (`background`, `terminal_foreground`, `cursor`, `selection`, `ansi0`…`ansi15`). |
| `update_check_minutes` | `60` | How often an installed app checks GitHub for a newer release, in minutes, after its check at startup; at least 5, which keeps it inside GitHub's limit of 60 requests an hour without a token (5000 with the GitHub CLI's token, which the check uses when `gh` is logged in). An edit counts from the last check, within 30 s, without a restart. The app also checks right after the machine wakes or the network comes back (`docs/release.md` "Installing and updating"). herdr-frontend's own key. |

A value out of range takes its default (or is clamped, where noted; an `update_check_minutes`
under 5 takes 5) and is reported; a `colors`
value that isn't a color is skipped and reported, and the rest apply. Keys
herdr-frontend doesn't read are ignored: `sounds` and `telemetry` (it has neither, ever),
`font_ligatures` (terminals are drawn without ligatures), `core`, `worktrees`, `option_as_alt`
and `clipboard_write` (the input and clipboard tickets read their own).

### Zoom keys

`cmd-=` / `cmd-+` zoom in a tenth, `cmd--` out, `cmd-0` back to 1, as Herdr app's do. They reach
the window as `AppCommand::ZoomIn`, `ZoomOut` and `ZoomReset` effects of `model::step`
(`State::zoom_by`). The zoom they set is state, not config. It's saved in the state folder's
`zoom.json` as `{"zoom": 1.3, "settings": 1.1}`, which also records the `settings.json` zoom it
was set over. `settings.json` is never written.

`settings.json`'s `zoom` is the starting value. The saved zoom applies, at launch and while the
window runs, for as long as `settings.json`'s `zoom` is still the value it records. When that
`zoom` is edited, while the window runs or between runs, the edited value is the zoom again and
replaces the saved one. With no `zoom.json`, the window opens at `settings.json`'s `zoom`.

## Themes

A theme file is Herdr app's format:

```json
{ "background": "#1e1e1e", "foreground": "#D4D4D4", "selection": "#04395E", "cursor": "#D4D4D4",
  "ansi": ["#1e1e1e", "…16 colors…"],
  "colors": { "canvas": "#1e1e1e", "raised": "#2A2D2E", "working": "#3794FF" } }
```

The panel colors not in `colors` are derived from the palette as Herdr app derives them
(`config::theme::resolve`, a port of `app:src/settings.rs` `resolve`). The window uses three
views of the result:

- **Terminals** (`Theme::terminal`, `Theme::look`): background, foreground, cursor, the 16 ANSI
  colors and the selection, set on every terminal worker and reported to the core in FACTS.
- **Panels** (`Theme::chrome`, the `Chrome` struct): `canvas`, `chrome`, `surface`, `popover`,
  `raised`, `hover`, `selected`, `border`, `input`, `foreground`, `muted`, `dim`, `accent`,
  `accent_foreground`, `ring`, `working`, `blocked`, `done`, `idle`.
- **Rune's tokens** (`Theme::tokens`, a `rune::tok::Theme`): `bg` is canvas, `card` surface,
  `text` foreground, `text_secondary` muted, `separator` border, `hover` and `press` hover and
  selected, for what Rune draws with its own tokens.

`assets/themes/arctic.json` is Eli's arctic. The config folder's `themes/arctic.json` replaces it.

## Fonts

The terminal font is found among the fonts installed on the Mac (`~/Library/Fonts`,
`/Library/Fonts`, the system's), or those fontconfig knows on Linux (`~/.local/share/fonts`,
`/usr/share/fonts`), the way Ghostty finds its `font-family` (`crates/app/src/config/fonts.rs`, a
port of `ghostty:src/font/SharedGridSet.zig` `Key.init` and `collection` and
`src/font/discovery.zig` at `v1.4.0`, `83fb9562`). On Linux the lookup is Ghostty's fontconfig
one (`config/fonts/fontconfig.rs`): fontconfig sorts the installed faces and the first one of the
family draws the style, with fontconfig's order standing in for CoreText's `Score`. It takes a
face only of the asked family, where Ghostty takes whatever fontconfig sorts first, so a family
that isn't installed falls back to JetBrains Mono on both. To use a font, install it;
herdr-frontend reads no font folder of its own and never reads Herdr app's home or its fonts.
Fonts are looked up again whenever the config folder's files change, so a font installed while the window
runs is found at the next edit to `settings.json`.

- **Four styles, four faces.** Regular, bold, italic and bold italic each ask CoreText for the
  `font` family. With a `font_style*` name the face must have that style name; without one, bold
  and italic ask for the bold and italic traits. CoreText's matches are sorted by Ghostty's
  `Score` (monospace, the exact style name, italic and bold as asked, the closest style name, the
  most glyphs) and the best one draws the style.
- **A family or a face.** `font` is matched as CoreText matches a family name: a typographic
  family (`"Operator Mono"`) or a legacy one, which can name a single weight
  (`"Operator Mono Book"`).
- **Eli's default** is Operator Mono by style name: Book for regular, Book Italic for italic, and
  the family's own Bold and Bold Italic. Operator Mono has to be named this way: its Bold face
  carries weight class 400 and no bold flag, so a search by traits finds no bold face (Ghostty
  would then synthesize one). The style keys' defaults go with the default family: a file that
  names another `font` and none of the `font_style*` keys gets that family's faces by trait, as
  Ghostty does with no `font-style`.
- **Not installed.** A family with no regular face falls back to the bundled JetBrains Mono (the
  panels to the system font), and `herdr-frontend status` lists it in `errors`:
  `font "<name>" isn't installed; terminals use JetBrains Mono`. A `font_style*` name the family
  has no face for is listed too. JetBrains Mono itself needs no install.
- **A style with no face** is drawn from the faces there are: bold from the regular face, italic
  as Rune's oblique of it. Ghostty synthesizes them (`font-synthetic-style`); herdr-frontend
  doesn't yet.

The regular face is the one the cell is measured from. The panels' `ui_font` is found the same
way: Operator Mono by the style names Medium, Bold, Medium Italic and Bold Italic (Book and its
italic where Medium isn't installed); another family with the terminal's faces when it's the same
one, and by traits otherwise. The panels draw with its regular and bold faces.

**Why the panels are Medium.** Herdr app draws its panels in Operator Mono Book (its prepared
"Operator Mono Book Herdr" family's regular face) through CoreText with font smoothing on. GPUI
asks CoreGraphics to smooth each glyph by the text color's luminance
(`gpui-pre-macos/src/text_system.rs` `glyph_dilation_for_color`), which thickens light text on a
dark canvas. herdr-frontend's window draws without smoothing so the terminals match Ghostty
([font smoothing](research/renderer-gates.md#font-smoothing)), and Rune sets smoothing for a whole
window, not for one element. Unsmoothed Book is thinner: CoreGraphics gives "Free up disk space"
at 13.05 pt on a 2x screen (14.5 pt titles at zoom 0.9) 1307 of ink in Herdr app's
smoothed Book, 946 unsmoothed, and 1262 in unsmoothed Medium. So the panels use Medium, which
carries about a third more ink than Book (1.34 times, at every size measured), as much as
smoothing adds to arctic's text (1.27 for `dim`, 1.31 to 1.50 for `foreground` and the live
titles). Bold stays Bold, as Herdr app's semibold and bold text draw it. The terminals keep Book.

**Why the faces are registered as a private family.** Rune can't name a face for a span: a bold
span asks its family for weight 700 and fontique picks the face whose `OS/2` weight class is
closest. Operator Mono's weight classes collide (Book is 325, Bold is 400), so a 400 request would
draw Bold. So each face Ghostty's discovery chose is read from its installed file and handed to
Rune, in memory, as a font of its own in a family named for those faces alone, tagged 400 or 700,
upright or italic (`config/fonts/sfnt.rs`). Only the `name` table and those tags change; the
outlines and metrics are the face's own, and nothing is written to disk.

A terminal font other than JetBrains Mono keeps Ghostty's fallback order: its own faces, then the
JetBrains Mono Ghostty embeds as its backup (`ghostty:src/font/SharedGridSet.zig:260-316`), then
what the system finds. The text style names the font's private family, then `"JetBrains Mono"`,
so Rune tries them in that order before its own fallback, and the glyph atlas (cells the font
lacks) tries JetBrains Mono, resized by its ideograph width as Ghostty resizes a fallback, before
the Symbols Nerd Font, Apple Color Emoji and CoreText's discovery.

## Programs

The tab strip draws each tab's program icon: its first agent's, else its first pane's. A program
comes from the terminal's status `app` (an agent's OSC 7501 name), else its foreground argv, else
the argv it started with, resolved through the table as Herdr app resolves it
(`config::programs`, a port of `app:src/programs.rs`). One-color glyphs (`tint`) are drawn in the
program's `color`, else the theme's accent; pictures keep their colors.

The table is Herdr app's built-in one (`assets/programs/herdr.json`, its icons in
`assets/icons/`), then Eli's `programs.json` (Pi `#a78bfa`; Neovim's full-color logo
`program-icons/neovim.svg`), then the config folder's `programs.json`, entry by entry. An icon path is
relative to the config folder: a file there wins, else the bundled one by the same path.
`assets/programs/README.md` has where each file comes from and its license.

## `status`

`State::window_status` is what only the window knows for `herdr-frontend status`: `zoom`,
`font_size`, `ui_font_size` (13) and `errors` from the files. The control socket's frame-loop
wiring (ticket 036) passes it to `Control::drain`.

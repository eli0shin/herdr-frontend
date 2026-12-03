//! The which-key popup (`docs/keys.md` "Which key"): the keys that can come next, as Eli's
//! Neovim's which-key shows them (`preset = 'helix'`), drawn natively in the window's top right
//! corner over everything else. It never takes the keyboard or moves anything, and appears and
//! goes in one frame. The model says what it lists ([`model::Model::which_key`]); on iOS the key
//! bar's armed modifiers show it at once too ([`model::Model::which_key_armed`]).
//!
//! ```text
//! ctrl-g
//! 1–9 ➜      Go to tab
//! t   ➜  +   New tab
//! ...
//! s   ➜      +3 keymaps
//!          esc close · backspace back
//! ```
//!
//! One column in the popup frame ([`crate::view::overlay`]'s look): the keys so far as its
//! title, then a row per key: the key in Eli's syntax, `➜`, the action's icon where the window
//! already draws one for it ([`crate::view::icons::action_icon`]), and its title, or a group
//! (`+N keymaps`). A prefix's popup says how to leave it; a held modifier's goes when it's let go.
//! Taller than the window, its rows scroll.

use model::which_key::{What, WhichKey};
use rune::{Color, Cx, El, col, el, row, text};

use crate::State;
use crate::view::icons::action_icon;
use crate::view::{jump, wheel};

/// The box's key.
pub const KEY: &str = "which-key";
/// Its rows' scroll viewport.
pub const ROWS: &str = "which-key-rows";
/// Its width.
pub const WIDTH: f32 = 320.0;
/// A row's height.
pub const ROW: f32 = 22.0;
/// About how wide a key's character draws, for the keys' column: as wide as the longest key.
const KEY_CHAR: f32 = 7.5;

/// What the popup lists now, if it shows. The key bar's armed modifiers count only while the bar
/// shows: a hardware keyboard hides it and its keys never pass through it.
pub fn shown(s: &State) -> Option<WhichKey> {
    let terminal = s.keyboard_surface().is_some();
    let bar = crate::ios::view::bar_shown(s);
    match s.ios().filter(|ios| bar && ios.keybar.active()) {
        Some(ios) => {
            let (mods, prefix) = ios.keybar.armed();
            s.model.which_key_armed(mods, prefix, terminal)
        }
        None => s.model.which_key(),
    }
}

/// The popup in the top right corner, `None` when it doesn't show.
pub fn view(s: &State, cx: &Cx<State>) -> Option<El> {
    let which = shown(s)?;
    let c = &s.chrome;
    let (top, right, bottom) = crate::ios::view::which_key_lift(s, cx);
    let margin = jump::top(s.zoom());
    let (_, vh) = s.view_size();
    let room = (vh - top - bottom - 2.0 * margin).max(ROW * 3.0);
    let longest = which.rows.iter().map(|r| r.key.chars().count()).max();
    let key_w = longest.unwrap_or(1) as f32 * KEY_CHAR + 2.0;
    let rows = which.rows.iter().enumerate().map(|(i, r)| {
        let group = matches!(r.what, What::Group { .. });
        let glyph = match &r.what {
            What::Run { action, .. } => action_icon(action),
            What::Group { .. } => None,
        };
        row()
            .key(format!("which-key-row-{i}"))
            .w_full()
            .h(ROW)
            .gap(8.0)
            .items_center()
            .child(
                text(r.key.clone())
                    .key(format!("which-key-key-{i}"))
                    .font(s.ui_font(12.5, 600.0))
                    .color(c.accent)
                    .w(key_w),
            )
            .child(text("➜").font(s.ui_font(12.0, 400.0)).color(c.dim))
            .child(
                el().w(14.0)
                    .h(14.0)
                    .children(glyph.map(|g| rune::icon(g, 14.0).color(c.muted))),
            )
            .child(
                text(r.what.label())
                    .key(format!("which-key-label-{i}"))
                    .font(s.ui_font(12.5, 400.0))
                    .color(if group { c.accent } else { c.foreground })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
    });
    let list = col()
        .key(ROWS)
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .children(rows);
    let list = wheel::notches_at_once(list, ROWS, wheel::Axis::Y, s);
    let footer = which.prefix.then(|| {
        row().w_full().center().child(
            text("esc close · backspace back")
                .key("which-key-footer")
                .font(s.ui_font(11.0, 400.0))
                .color(c.dim),
        )
    });
    let body = col()
        .key(KEY)
        .w(WIDTH)
        .max_h(room)
        .px(12.0)
        .py(8.0)
        .gap(4.0)
        .fill(c.popover)
        .border(1.0, c.border)
        .radius(8.0)
        .shadow(8.0, 28.0, Color::BLACK.alpha(0.45))
        .clip_soft(8.0)
        .child(
            text(which.title.clone())
                .key("which-key-title")
                .font(s.ui_font(12.5, 600.0))
                .color(c.foreground)
                .truncate(),
        )
        .child(el().h(1.0).w_full().fill(c.border))
        .child(list)
        .children(footer);
    Some(body.pin(None, Some(top + margin), Some(right + margin), None))
}

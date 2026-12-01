//! The window's top row, the sidebar's top row and the tab strip together: 38 pt, 6 above the
//! 29 pt tabs and 3 below (`feature-inventory.md` §1), less what it lends the terminals under it.
//!
//! A terminal's rows are whole cells, so the tab area's height rarely divides into them: what's
//! left under the last whole row sits above the top panes' grids. When that leftover is close to
//! a whole row, the bar gives up the pixels the row is missing, out of its padding, and the panes
//! under it get the row: the rows round to the nearest count instead of down. It lends at most
//! [`LEND_MAX`], never half a row, and never from the tabs or their text. The padding above and
//! below the tabs shrinks in proportion (6 : 3), and the sidebar's top row with it, so "Agents"
//! stays level with the tabs.
//!
//! The bar's height goes by the work column's height alone, which it doesn't change, so it lands
//! in the frame the column, the zoom, the font or the shown tab's splits change. The rest of the
//! pane, under a row's height, stays above the grid as before (`view::terminal::top_padding`).
//!
//! Nothing beside the panes is padding: the sidebar's width is the one Eli drags, and the window's
//! edge is on the right. So columns round down, as Ghostty's do.

/// The bar's full height, and its padding above and below the 29 pt tabs.
pub const BAR: f32 = 38.0;
const TOP: f32 = 6.0;
const BOTTOM: f32 = 3.0;

/// The most the bar lends the panes, in view points: it keeps 2 pt above the tabs and 1 below,
/// so their borders and the selected one's fill never touch the window's top edge or the
/// terminal's first row.
pub const LEND_MAX: f32 = 6.0;

/// The bar's height and its padding above and below the tabs, in view points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopBar {
    pub height: f32,
    pub top: f32,
    pub bottom: f32,
}

impl TopBar {
    /// The bar lending nothing.
    pub const FULL: TopBar = TopBar {
        height: BAR,
        top: TOP,
        bottom: BOTTOM,
    };

    /// The bar over a work column `column` points tall, at `scale` device pixels a point, whose
    /// panes' rows are `cell` device pixels tall. `gaps` is the points of split gaps down the
    /// shown tab's column with the most of them ([`model::Model::column_gaps`]): the rows of
    /// the top pane in that column share what the gaps leave, and it gets the row.
    pub fn over(column: f32, gaps: f32, cell: u32, scale: f32) -> TopBar {
        let lend = lend(column - BAR - gaps, cell, scale);
        if lend <= 0.0 {
            return TopBar::FULL;
        }
        let share = |padding: f32| padding - lend * padding / (TOP + BOTTOM);
        TopBar {
            height: BAR - lend,
            top: share(TOP),
            bottom: share(BOTTOM),
        }
    }
}

/// The points to add to a stack of rows `rows` points tall, at `scale`, for it to hold one more
/// row of `cell` device pixels: exactly what makes its whole device pixels the next whole number
/// of rows. 0 when that's over [`LEND_MAX`] or half a row, it already ends on a row, or it holds
/// no whole row.
fn lend(rows: f32, cell: u32, scale: f32) -> f32 {
    if cell == 0 || scale <= 0.0 || rows <= 0.0 {
        return 0.0;
    }
    let px = rows * scale;
    // Whole device pixels as the panes count them (`State::px`).
    let whole = (px + 1e-3).floor();
    let left = whole as u32 % cell;
    if whole < cell as f32 || left == 0 {
        return 0.0;
    }
    let short = (cell - left) as f32 - (px - whole).max(0.0);
    if short > (LEND_MAX * scale).min(cell as f32 / 2.0) {
        return 0.0;
    }
    short / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The whole device pixels the panes get under `bar`, as `State::px` counts them.
    fn rows_px(column: f32, gaps: f32, bar: TopBar, scale: f32) -> u32 {
        ((column - bar.height - gaps) * scale + 1e-3).floor() as u32
    }

    #[test]
    fn elis_window_gets_the_row_it_was_short_of() {
        // 1512 × 950 at zoom 1.2 on a 2x display: a 791.67 pt column at 2.4 px a point, and
        // Operator Mono 17 pt's 49 px rows. 1808.8 px under the full bar is 36 rows and 44.8 px;
        // 4.2 px (1.75 pt) more makes 37.
        let column = 950.0 / 1.2;
        let bar = TopBar::over(column, 0.0, 49, 2.4);
        assert!((bar.height - (BAR - 1.75)).abs() < 1e-3, "{bar:?}");
        assert_eq!(rows_px(column, 0.0, bar, 2.4), 37 * 49);
        // The padding gives it up 6 : 3; the tabs keep their 29 pt.
        assert!((bar.top - (TOP - 1.75 * 2.0 / 3.0)).abs() < 1e-3);
        assert!((bar.bottom - (BOTTOM - 1.75 / 3.0)).abs() < 1e-3);
        assert!((bar.height - bar.top - bar.bottom - 29.0).abs() < 1e-3);
    }

    #[test]
    fn a_leftover_far_from_a_row_stays_above_the_grid() {
        // 400 + 38 pt at 2x with 45 px rows: 800 px is 17 rows and 35 px, 10 px (5 pt) short.
        assert_eq!(TopBar::over(438.0, 0.0, 45, 2.0).height, BAR - 5.0);
        // 790 px is 17 rows and 25 px: 20 px (10 pt) short is more than the bar lends.
        assert_eq!(TopBar::over(433.0, 0.0, 45, 2.0), TopBar::FULL);
        // Rows that already fit lend nothing.
        assert_eq!(
            TopBar::over(38.0 + 45.0 * 8.0 / 2.0, 0.0, 45, 2.0),
            TopBar::FULL
        );
    }

    #[test]
    fn it_never_lends_more_than_its_padding_allows_nor_half_a_row() {
        // 1x, 20 px rows: 7 px short is 7 pt, over the 6 pt the padding lends.
        assert_eq!(TopBar::over(38.0 + 93.0, 0.0, 20, 1.0), TopBar::FULL);
        // 6 pt is all it lends: 2 pt stay above the tabs and 1 below.
        let most = TopBar::over(38.0 + 94.0, 0.0, 20, 1.0);
        assert_eq!(most.height, BAR - LEND_MAX);
        assert!((most.top - 2.0).abs() < 1e-4 && (most.bottom - 1.0).abs() < 1e-4);
        // 10 px rows at 1x: 6 px is more than half a row, so it rounds down.
        assert_eq!(TopBar::over(38.0 + 94.0, 0.0, 10, 1.0), TopBar::FULL);
    }

    #[test]
    fn the_gaps_down_a_split_count_against_the_rows() {
        // Two panes down a column with a 1 pt gap: 811 px less the gap's 2 is 17 rows and 44 px.
        let bar = TopBar::over(38.0 + 405.5, 1.0, 45, 2.0);
        assert!((bar.height - (BAR - 0.5)).abs() < 1e-4, "{bar:?}");
        assert_eq!(rows_px(38.0 + 405.5, 1.0, bar, 2.0), 18 * 45);
        // Without the gap the same column already ends 1 px past 18 rows.
        assert_eq!(TopBar::over(38.0 + 405.5, 0.0, 45, 2.0), TopBar::FULL);
    }

    #[test]
    fn a_fraction_of_a_pixel_is_lent_too() {
        // 2.2 px a point: 33.3 + 38 pt is 73.26 px, a 49 px row and 24.26; 24.74 px short is
        // more than 6 pt (13.2 px)…
        assert_eq!(TopBar::over(38.0 + 33.3, 0.0, 49, 2.2), TopBar::FULL);
        // …and 40 pt is 88 px, 10 px short: the panes get exactly two rows.
        let bar = TopBar::over(38.0 + 40.0, 0.0, 49, 2.2);
        assert_eq!(rows_px(38.0 + 40.0, 0.0, bar, 2.2), 2 * 49);
        // 39.9 pt is 87.78 px: what it lends counts the 0.78.
        let bar = TopBar::over(38.0 + 39.9, 0.0, 49, 2.2);
        assert_eq!(rows_px(38.0 + 39.9, 0.0, bar, 2.2), 2 * 49);
    }

    #[test]
    fn a_column_without_a_whole_row_or_a_cell_lends_nothing() {
        assert_eq!(TopBar::over(38.0 + 20.0, 0.0, 45, 2.0), TopBar::FULL);
        assert_eq!(TopBar::over(20.0, 0.0, 45, 2.0), TopBar::FULL);
        assert_eq!(TopBar::over(500.0, 0.0, 0, 2.0), TopBar::FULL);
        assert_eq!(TopBar::over(500.0, 0.0, 45, 0.0), TopBar::FULL);
    }
}

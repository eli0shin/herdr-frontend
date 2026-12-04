pub const BAR: f32 = 38.0;
const TOP: f32 = 6.0;
const BOTTOM: f32 = 3.0;

pub const LEND_MAX: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TopBar {
    pub height: f32,
    pub top: f32,
    pub bottom: f32,
}

impl TopBar {
    pub const FULL: TopBar = TopBar {
        height: BAR,
        top: TOP,
        bottom: BOTTOM,
    };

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

fn lend(rows: f32, cell: u32, scale: f32) -> f32 {
    if cell == 0 || scale <= 0.0 || rows <= 0.0 {
        return 0.0;
    }
    let px = rows * scale;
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

    fn rows_px(column: f32, gaps: f32, bar: TopBar, scale: f32) -> u32 {
        ((column - bar.height - gaps) * scale + 1e-3).floor() as u32
    }

    #[test]
    fn elis_window_gets_the_row_it_was_short_of() {
        let column = 950.0 / 1.2;
        let bar = TopBar::over(column, 0.0, 49, 2.4);
        assert!((bar.height - (BAR - 1.75)).abs() < 1e-3, "{bar:?}");
        assert_eq!(rows_px(column, 0.0, bar, 2.4), 37 * 49);
        assert!((bar.top - (TOP - 1.75 * 2.0 / 3.0)).abs() < 1e-3);
        assert!((bar.bottom - (BOTTOM - 1.75 / 3.0)).abs() < 1e-3);
        assert!((bar.height - bar.top - bar.bottom - 29.0).abs() < 1e-3);
    }

    #[test]
    fn a_leftover_far_from_a_row_stays_above_the_grid() {
        assert_eq!(TopBar::over(438.0, 0.0, 45, 2.0).height, BAR - 5.0);
        assert_eq!(TopBar::over(433.0, 0.0, 45, 2.0), TopBar::FULL);
        assert_eq!(
            TopBar::over(38.0 + 45.0 * 8.0 / 2.0, 0.0, 45, 2.0),
            TopBar::FULL
        );
    }

    #[test]
    fn it_never_lends_more_than_its_padding_allows_nor_half_a_row() {
        assert_eq!(TopBar::over(38.0 + 93.0, 0.0, 20, 1.0), TopBar::FULL);
        let most = TopBar::over(38.0 + 94.0, 0.0, 20, 1.0);
        assert_eq!(most.height, BAR - LEND_MAX);
        assert!((most.top - 2.0).abs() < 1e-4 && (most.bottom - 1.0).abs() < 1e-4);
        assert_eq!(TopBar::over(38.0 + 94.0, 0.0, 10, 1.0), TopBar::FULL);
    }

    #[test]
    fn the_gaps_down_a_split_count_against_the_rows() {
        let bar = TopBar::over(38.0 + 405.5, 1.0, 45, 2.0);
        assert!((bar.height - (BAR - 0.5)).abs() < 1e-4, "{bar:?}");
        assert_eq!(rows_px(38.0 + 405.5, 1.0, bar, 2.0), 18 * 45);
        assert_eq!(TopBar::over(38.0 + 405.5, 0.0, 45, 2.0), TopBar::FULL);
    }

    #[test]
    fn a_fraction_of_a_pixel_is_lent_too() {
        assert_eq!(TopBar::over(38.0 + 33.3, 0.0, 49, 2.2), TopBar::FULL);
        let bar = TopBar::over(38.0 + 40.0, 0.0, 49, 2.2);
        assert_eq!(rows_px(38.0 + 40.0, 0.0, bar, 2.2), 2 * 49);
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

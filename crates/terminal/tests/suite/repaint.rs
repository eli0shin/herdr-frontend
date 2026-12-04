use std::time::Duration;

use terminal::{Cell, Config, Snapshot, Vt};

fn stream(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/streams/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn vt(cols: u16, rows: u16) -> Vt {
    Vt::new(&Config {
        cols,
        rows,
        cell_width: 10,
        cell_height: 22,
        render_hold_timeout: Duration::from_secs(3600),
        ..Config::default()
    })
}

fn shown(s: &Snapshot) -> Vec<(bool, &[Cell])> {
    s.screen
        .iter()
        .map(|row| (row.wrapped, row.cells.as_slice()))
        .collect()
}

fn every_frame_matches_a_fresh_render(
    name: &str,
    bytes: &[u8],
    (cols, rows): (u16, u16),
    chunk: usize,
) -> usize {
    let mut live = vt(cols, rows);
    let mut compared = 0;
    let mut end = 0;
    for write in bytes.chunks(chunk) {
        live.write(write);
        end += write.len();
        if !live.can_show() {
            continue;
        }
        let frame = live.snapshot();
        let mut fresh = vt(cols, rows);
        fresh.write(&bytes[..end]);
        let expected = fresh.snapshot();
        assert_eq!(frame.modes.held, expected.modes.held, "{name} at {end}");
        compared += 1;
        let (got, want) = (shown(&frame), shown(&expected));
        for y in 0..got.len().max(want.len()) {
            assert!(
                got.get(y) == want.get(y),
                "{name}, {chunk}-byte writes, frame at byte {end}: row {y} is stale\n  \
                 shown: {:?}\n  fresh: {:?}",
                frame.line(y),
                expected.line(y),
            );
        }
        assert_eq!(frame.cursor, expected.cursor, "{name} at {end}");
    }
    compared
}

fn replay(name: &str, size: (u16, u16), min_frames: usize) {
    let bytes = stream(name);
    for chunk in [13, 256, 4096] {
        let compared = every_frame_matches_a_fresh_render(name, &bytes, size, chunk);
        assert!(
            chunk > 13 || compared >= min_frames,
            "{name}, {chunk}-byte writes: only {compared} frames to compare"
        );
    }
}

#[test]
fn neovim_diff_floats_and_splits_repaint_every_row() {
    replay("nvim-floats.bin", (100, 30), 20);
}

#[test]
fn neovim_startup_repaints_every_row() {
    replay("nvim-startup.bin", (80, 24), 3);
}

#[test]
fn less_repaints_every_row() {
    replay("less-alt-screen.bin", (80, 24), 3);
}

#[test]
fn meters_repaint_every_row() {
    replay("meters.bin", (80, 24), 3);
}

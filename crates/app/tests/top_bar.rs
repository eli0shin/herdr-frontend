//! The top bar lends the panes under it the row their height is nearest (`view::top_bar`), on the
//! demo core through Rune's real runtime with no window: the tab strip and the sidebar's top row
//! give up padding, never the tabs, the top panes' grids get the row and the core is told it,
//! and it holds through a resize, the zoom, a new font and a pane zoomed or put back, each in
//! the frame it happens.

use herdr_frontend::config::settings::Settings;
use herdr_frontend::fixtures::demo_core;
use herdr_frontend::link::{Fake, Out};
use herdr_frontend::view::top_bar::{BAR, LEND_MAX};
use herdr_frontend::{SIZE, State, app};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

const SCALE: f32 = 2.0;

/// The demo core's split tab, pn-1 | (pn-2 / pn-3), settled in a `SIZE.0` × `h` window.
fn runtime(h: f32) -> (Runtime<State>, Fake) {
    let fake = demo_core();
    let mut rt = app().headless_runtime((SIZE.0, h), Env::new(true, SCALE));
    rt.state.with_settings(Settings::fixture());
    rt.state.connect(Box::new(fake.clone()));
    settle(&mut rt);
    (rt, fake)
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..4 {
        rt.state.settle();
        frames(rt, 2);
    }
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

/// One row, in device pixels, at the window's scale (`scale` × the zoom).
fn cell(rt: &Runtime<State>, scale: f32) -> u32 {
    rt.state.face(scale).metrics.cell_height
}

/// The window height, at zoom 1, whose tab area under the full bar is `short` device pixels
/// short of `rows` whole rows in the column with `gaps` 1 pt split gaps.
fn height(rt: &Runtime<State>, rows: u32, short: u32, gaps: f32) -> f32 {
    BAR + gaps + (rows * cell(rt, SCALE) - short) as f32 / SCALE
}

/// The shown panes' terminals, their rects in the tab area, and the grids they hold.
fn panes(rt: &Runtime<State>) -> Vec<(String, String, model::Rect, u16)> {
    rt.state
        .shown_panes()
        .into_iter()
        .filter_map(|(pane, rect, address)| {
            let rows = rt.state.grid_for(rect).rows;
            Some((pane, address?, rect, rows))
        })
        .collect()
}

/// The device pixels a pane `h` points tall leaves above its whole rows at `scale`.
fn leftover(h: f32, cell: u32, scale: f32) -> u32 {
    ((h * scale + 1e-3).floor() as u32) % cell
}

/// What the window draws of the top bar and the tab area: the strip, the sidebar's top row, the
/// tab area and each pane's slot.
fn drawn(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let mut drawn: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let key = e.key?;
            (["tabs", "brand", "main"].contains(&key.as_str()) || key.starts_with("slot-"))
                .then_some((key, e.rect))
        })
        .collect();
    drawn.sort_by(|a, b| a.0.cmp(&b.0));
    drawn
}

fn same(a: &[(String, [f32; 4])], b: &[(String, [f32; 4])]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((ka, ra), (kb, rb))| {
            ka == kb && ra.iter().zip(rb).all(|(p, q)| (p - q).abs() < 0.01)
        })
}

/// The window's top bar and the panes under it agree, to within the device pixel Rune snaps
/// what it draws to: the strip and the sidebar's top row are the bar [`State::top_bar`] makes
/// for the work column, the tab area starts under it, the tabs keep their 29 pt and 2 pt above
/// and 1 below, and the model lays the panes out in the tab area drawn. Returns the bar's
/// height.
fn consistent(rt: &Runtime<State>) -> f32 {
    let scale = SCALE * rt.state.zoom();
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0 / scale + 1e-3;
    let (work, tabs, brand, main) = (
        element(rt, "work").rect,
        element(rt, "tabs").rect,
        element(rt, "brand").rect,
        element(rt, "main").rect,
    );
    let bar = rt.state.top_bar(work[3], scale).height;
    assert!((BAR - LEND_MAX - 1e-3..=BAR).contains(&bar), "{bar}");
    assert!(
        near(tabs[3], bar) && near(brand[3], bar),
        "{tabs:?} {brand:?}, {bar}"
    );
    assert!(near(main[1], tabs[3]), "{main:?} under {tabs:?}");
    let pill = element(rt, "tab-tb-work").rect;
    assert!(near(pill[3], 29.0), "{pill:?}");
    assert!(
        pill[1] - tabs[1] >= 2.0 - 1.0 / scale
            && tabs[1] + tabs[3] - pill[1] - pill[3] >= 1.0 - 1.0 / scale,
        "the tab {pill:?} keeps 2 pt above and 1 below in {tabs:?}"
    );
    let area = rt.state.model.geometry().area;
    assert!(
        (area.h - (work[3] - bar)).abs() < 1e-3 && near(area.h, main[3]) && near(area.w, main[2]),
        "the model lays out in {area:?}, the window draws {main:?}"
    );
    bar
}

#[test]
fn a_tab_area_nearly_a_row_short_takes_the_row_from_the_bar() {
    let (probe, _) = runtime(SIZE.1);
    let c = cell(&probe, SCALE);
    // The right column's two panes and the 1 pt gap between them: 4 px short of 20 rows.
    let (rt, fake) = runtime(height(&probe, 20, 4, 1.0));
    let bar = consistent(&rt);
    assert!((bar - (BAR - 2.0)).abs() < 0.01, "lends 4 px, 2 pt: {bar}");
    let panes = panes(&rt);
    let rows: u16 = panes
        .iter()
        .filter(|(p, ..)| p != "pn-1")
        .map(|(.., rows)| rows)
        .sum();
    assert_eq!(rows, 20, "the column's panes hold the row");
    for (pane, address, rect, rows) in &panes {
        let left = leftover(rect.h, c, SCALE);
        if pane == "pn-1" {
            // Beside the column, the full-height pane keeps its gap: 2 px.
            assert!(left <= 2, "{pane}: {left} px over its rows");
        } else {
            assert_eq!(left, 0, "{pane} is whole rows");
        }
        // The core holds each terminal at that grid.
        let told = fake
            .sent_to(address)
            .into_iter()
            .rfind(|o| matches!(o, Out::Resize { .. }));
        assert!(
            matches!(told, Some(Out::Resize { rows: r, .. }) if r == *rows),
            "{pane}: {told:?}, {rows} rows"
        );
    }
}

#[test]
fn a_tab_area_far_from_a_row_keeps_the_whole_bar() {
    let (probe, _) = runtime(SIZE.1);
    let c = cell(&probe, SCALE);
    // More than the 6 pt the padding lends.
    let short = (LEND_MAX * SCALE) as u32 + 1;
    assert!(short < c / 2);
    let (rt, _) = runtime(height(&probe, 20, short, 1.0));
    assert_eq!(consistent(&rt), BAR);
    let top = panes(&rt)
        .into_iter()
        .find(|(p, ..)| p == "pn-2")
        .expect("pn-2");
    assert_eq!(leftover(top.2.h, c, SCALE), c - short, "rounds down");
}

/// `change` from a settled window: the first frame after it draws the bar and the panes as
/// every later one does.
fn lands_in_one_frame(
    what: &str,
    rt: &mut Runtime<State>,
    change: impl FnOnce(&mut Runtime<State>),
) {
    let before = drawn(rt);
    change(rt);
    frames(rt, 1);
    let first = drawn(rt);
    settle(rt);
    let settled = drawn(rt);
    assert!(!same(&before, &settled), "{what}: nothing changed");
    assert!(
        same(&first, &settled),
        "{what}: the first frame drew\n{first:?}\nand later frames\n{settled:?}"
    );
    consistent(rt);
}

#[test]
fn a_resize_lends_and_takes_back_in_one_frame() {
    let (probe, _) = runtime(SIZE.1);
    let lending = height(&probe, 20, 4, 1.0);
    let full = height(&probe, 20, 20, 1.0);
    let (mut rt, _) = runtime(full);
    assert_eq!(consistent(&rt), BAR);
    lands_in_one_frame("a resize to a row short", &mut rt, |rt| {
        rt.set_viewport((SIZE.0, lending), SCALE);
    });
    assert!(consistent(&rt) < BAR);
    lands_in_one_frame("a resize away from it", &mut rt, |rt| {
        rt.set_viewport((SIZE.0 - 100.0, full), SCALE);
    });
    assert_eq!(consistent(&rt), BAR);
}

#[test]
fn zooming_a_pane_lends_for_its_own_rows_in_one_frame() {
    // Lending for the column's gap: zoomed, pn-2 fills the area with no gap, and the area is
    // 2 px short of a row less, which the bar doesn't lend.
    let (probe, _) = runtime(SIZE.1);
    let c = cell(&probe, SCALE);
    let (mut rt, fake) = runtime(height(&probe, 20, 4, 1.0));
    assert!(consistent(&rt) < BAR);
    let address = |rt: &Runtime<State>| {
        panes(rt)
            .into_iter()
            .find(|(p, ..)| p == "pn-2")
            .map(|(_, a, ..)| a)
            .expect("pn-2")
    };
    let t2 = address(&rt);
    // A click focuses pn-2, and the zoom keys zoom it.
    let r = element(&rt, "pane-pn-2").rect;
    rt.pointer_down(r[0] + 20.0, r[1] + r[3] - 10.0);
    rt.pointer_up(r[0] + 20.0, r[1] + r[3] - 10.0);
    settle(&mut rt);
    assert_eq!(rt.state.model.focused_pane().as_deref(), Some("pn-2"));
    let sent = fake.sent_to(&t2).len();
    lands_in_one_frame("zooming pn-2", &mut rt, |rt| {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods {
                cmd: true,
                shift: true,
                ..Default::default()
            },
        });
    });
    let bar = consistent(&rt);
    let (_, _, rect, rows) = panes(&rt).into_iter().next().expect("the zoomed pane");
    let left = leftover(rect.h, c, SCALE);
    if bar < BAR {
        assert_eq!(left, 0);
    } else {
        assert!(
            c - left > (LEND_MAX * SCALE) as u32,
            "{left} px over its rows"
        );
    }
    // The core heard the zoomed pane's grid once, at the bar it ends up under.
    let resizes: Vec<Out> = fake.sent_to(&t2)[sent..]
        .iter()
        .filter(|o| matches!(o, Out::Resize { .. }))
        .cloned()
        .collect();
    assert_eq!(resizes.len(), 1, "{resizes:?}");
    assert!(matches!(resizes[0], Out::Resize { rows: r, .. } if r == rows));
}

#[test]
fn the_zoom_and_the_font_keep_the_bar_and_the_rows_in_step() {
    let (probe, _) = runtime(SIZE.1);
    let (mut rt, _) = runtime(height(&probe, 20, 4, 1.0));
    assert!(consistent(&rt) < BAR);
    // Each zoom step and font size: the bar lends exactly what TopBar::over says for the window
    // as it is, and the column's top pane is whole rows when it does.
    let check = |rt: &Runtime<State>| {
        let bar = consistent(rt);
        let scale = SCALE * rt.state.zoom();
        if bar < BAR {
            let c = cell(rt, scale);
            let (.., rect, _) = panes(rt)
                .into_iter()
                .find(|(p, ..)| p == "pn-2")
                .expect("pn-2");
            assert_eq!(leftover(rect.h, c, scale), 0, "{bar}");
        }
        bar
    };
    let cmd = Mods {
        cmd: true,
        logo: true,
        ..Default::default()
    };
    let mut lent = 0;
    for _ in 0..6 {
        lands_in_one_frame("zooming in", &mut rt, |rt| {
            rt.key(KeyEvent {
                key: Key::Text("=".into()),
                mods: cmd,
            });
        });
        lent += usize::from(check(&rt) < BAR);
    }
    for size in [13.0, 15.0, 16.0, 17.0, 18.0, 19.0, 21.0] {
        let mut settings = Settings::fixture();
        settings.font_size = size;
        rt.state.with_settings(settings);
        settle(&mut rt);
        lent += usize::from(check(&rt) < BAR);
    }
    assert!(lent > 0, "some zoom or font lends");
}

fn press(rt: &mut Runtime<State>, key: &str, shift: bool) {
    rt.key(KeyEvent {
        key: Key::Text(key.into()),
        mods: Mods {
            cmd: true,
            shift,
            ..Mods::default()
        },
    });
}

/// The last `terminal.run` the app made.
fn last_run(fake: &Fake) -> herdr_proto::methods::TerminalRun {
    fake.core()
        .calls
        .iter()
        .rev()
        .find_map(|c| match c {
            model::Request::Run(r) => Some((**r).clone()),
            _ => None,
        })
        .expect("a terminal.run")
}

#[test]
fn a_new_terminal_starts_at_the_rows_its_tab_lends_for() {
    let (probe, _) = runtime(SIZE.1);
    // The split tab's column, less its gap, is 13 px short of a row: more than the bar lends. A
    // tab of one pane is 11 px short, which it lends.
    let (mut rt, fake) = runtime(height(&probe, 20, 13, 1.0));
    assert_eq!(consistent(&rt), BAR);
    // A new tab of one pane lends the row; splitting it down puts the gap back, and it doesn't.
    for (what, key, shift, lends) in [
        ("a new tab", "t", false, true),
        ("a split down", "d", true, false),
    ] {
        press(&mut rt, key, shift);
        settle(&mut rt);
        assert_eq!(consistent(&rt) < BAR, lends, "{what}");
        let run = last_run(&fake);
        let pane = rt.state.model.focused_pane().expect("the new pane");
        let address = rt
            .state
            .model
            .focused_terminal()
            .expect("its terminal")
            .to_owned();
        let (_, _, rect, _) = panes(&rt)
            .into_iter()
            .find(|(p, ..)| *p == pane)
            .expect("the new pane shown");
        let grid = rt.state.grid_for(rect);
        assert_eq!(
            run.size,
            Some(herdr_proto::methods::InitialSize {
                cols: grid.columns,
                rows: grid.rows
            }),
            "{what}: it starts at the grid its pane holds"
        );
        // So nothing resizes it to another grid once it shows.
        for told in fake.sent_to(&address) {
            if let Out::Resize { cols, rows } = told {
                assert_eq!((cols, rows), (grid.columns, grid.rows), "{what}");
            }
        }
    }
}

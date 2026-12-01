// Portions of this file are ported from Herdr app (https://github.com/herdrdev/herdr-app at
// v0.1.18, 9a9ae13d998e6ed74c76e8eb13bdeb2e1420f50c), licensed under the Apache License 2.0
// (assets/programs/LICENSE-herdr-app.txt), and were modified for herdr-frontend: the path data
// of its shipped mods' spinner icon. See THIRD-PARTY-NOTICES.md.

//! The working spinners, the one motion the app has (`AGENTS.md`): the ring the sidebar, the tab
//! pills and the picker turn (`workspace-chrome/spinner.svg`, a ring at a quarter's strength
//! with a quarter arc on it), and the peek bar's braille glyph. Each goes round once per
//! [`PERIOD`].
//!
//! In the window, a ring is drawn in a small layer of its own over Rune's ([`crate::spinners`]):
//! Core Animation's on macOS, a Wayland subsurface on Linux. Rune lays out an empty box keyed [`NATIVE`] where it goes, and a step
//! of the turn redraws only that layer, so the window presents nothing while nothing else
//! changes. A popup, a dialog, copy mode's bar and the peek draw above the layers
//! ([`crate::over`]), so the rings inside them (the picker's, [`over_ring`]) are always Rune's.
//! Rune draws every ring itself where there are no layers ([`State::spinners_native`]): headless,
//! in scenes and tests.
//!
//! Every spinner on screen points the same way at the same moment, as Herdr app's do, however
//! long ago each one came: they all read one clock, which starts when the window opens. Rune's rotating loop
//! (`LoopSpec::rotation`) would start each spinner's turn when it mounts, so a sidebar of
//! agents that started working at different times would turn out of step. A [`Cycle`] is
//! sampled from the window's clock instead ("every cycle with the same period stays in
//! phase"), so a spinner Rune draws is its frames stacked, each shown by a `Cycle` for its slot
//! of the turn: the ring's arc at [`STEPS`] angles, the braille glyph's ten frames. The layers
//! all turn together, on one timer, at the step [`step_at`] reads from a clock started with
//! the window's (`crate::spinners`).

use std::sync::LazyLock;

use rune::{Color, Cycle, El, Icon, TextStyle, el, icon, text};

use crate::State;

/// One turn, in seconds.
pub const PERIOD: f32 = 0.9;

/// The ring's arc's angles: one every 30°, about 13 steps a second. Each step costs a
/// composite (`docs/latency.md` "At rest"), and the arc a third of the way round per step
/// still reads as turning, as the system's twelve-spoke spinner does. It was 36 (40 a
/// second).
pub const STEPS: usize = 12;

/// The key of the empty box Rune lays out where a ring's layer goes, inside the ring's own
/// keyed element ([`crate::spinners`]).
pub const NATIVE: &str = "native-spinner";

/// The ring's geometry in its 24-point view box, which both Rune's icons and the layers draw:
/// its centre, radius and stroke, and the ring's strength under the arc.
pub const VIEW: f32 = 24.0;
pub const RADIUS: f32 = 9.4;
pub const STROKE: f32 = 3.2;
pub const RING_OPACITY: f32 = 0.24;

/// The ring, still under the arc.
static RING: Icon = Icon {
    name: "herdr-spinner-ring",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="9.4" fill="none" stroke="currentColor" stroke-width="3.2" stroke-opacity="0.24"/>"#,
};

/// The arc at each of the [`STEPS`] angles, clockwise from twelve o'clock.
static ARCS: LazyLock<Vec<Icon>> = LazyLock::new(|| {
    (0..STEPS)
        .map(|i| {
            let degrees = i as f32 * 360.0 / STEPS as f32;
            let body = format!(
                r#"<path d="M12 2.6a9.4 9.4 0 0 1 9.4 9.4" transform="rotate({degrees} 12 12)" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round"/>"#
            );
            Icon {
                name: Box::leak(format!("herdr-spinner-arc-{i}").into_boxed_str()),
                view: 24.0,
                body: Box::leak(body.into_boxed_str()),
            }
        })
        .collect()
});

/// The braille glyph's frames, one every 90 ms.
const BRAILLE: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// A frame of `n` that shows for its `1 / n` of the turn, around its phase: from half a slot
/// before it up to, not including, half a slot after, so at a slot's edge only the next frame
/// shows.
const fn slot(n: usize) -> [(f32, f32); 6] {
    let half = 0.5 / n as f32;
    [
        (0.0, 1.0),
        (half - 0.0001, 1.0),
        (half, 0.0),
        (1.0 - half - 0.0001, 0.0),
        (1.0 - half, 1.0),
        (1.0, 1.0),
    ]
}

static ARC_SLOT: [(f32, f32); 6] = slot(STEPS);
static BRAILLE_SLOT: [(f32, f32); 6] = slot(BRAILLE.len());

/// Frame `i` of `n`, shown from `i / n` of the way round the window's clock's turn, `n` frames a
/// turn. The first frame shows when motion is reduced.
fn frame(i: usize, n: usize, stops: &'static [(f32, f32)]) -> Cycle {
    Cycle {
        period: PERIOD,
        phase: i as f32 / n as f32,
        stops,
        still: if i == 0 { 1.0 } else { 0.0 },
        fps: n as f32 / PERIOD,
    }
}

/// The step of the turn the window's clock is on at `t` seconds: the arc whose slot `t` is in,
/// as the `Cycle`s show them.
pub fn step_at(t: f64) -> usize {
    let turns = (t / f64::from(PERIOD)).rem_euclid(1.0);
    (turns * STEPS as f64).round() as usize % STEPS
}

/// The working ring, `size` points square, keyed `key`, in the working color: an empty box for
/// its layer ([`NATIVE`]) when the window draws rings natively, else Rune's ([`rune_ring`]).
pub fn ring(s: &State, key: impl Into<String>, size: f32) -> El {
    if s.spinners_native() {
        el().key(key)
            .size(size, size)
            .child(el().key(NATIVE).size(size, size))
    } else {
        rune_ring(key, size, s.chrome.working)
    }
}

/// A working ring inside what's drawn over the shell (the picker's), which sits above the
/// rings' layers (`crate::over`): always Rune's.
pub fn over_ring(s: &State, key: impl Into<String>, size: f32) -> El {
    rune_ring(key, size, s.chrome.working)
}

/// The ring as Rune draws it: its arcs are its children, keyed `arc-<i>` for the `i`th of
/// [`STEPS`] angles.
fn rune_ring(key: impl Into<String>, size: f32, color: Color) -> El {
    let arcs = ARCS.iter().enumerate().map(|(i, arc)| {
        icon(arc, size)
            .key(format!("arc-{i}"))
            .color(color)
            .absolute(0.0, 0.0)
            .cycle(frame(i, STEPS, &ARC_SLOT))
    });
    el().key(key)
        .size(size, size)
        .child(icon(&RING, size).color(color).absolute(0.0, 0.0))
        .children(arcs)
}

/// The peek bar's braille spinner in `font`, keyed `key`: its frames are its children, keyed
/// `frame-<i>`.
pub fn braille(key: impl Into<String>, font: TextStyle, color: Color) -> El {
    let n = BRAILLE.len();
    let frames = BRAILLE.iter().enumerate().map(|(i, glyph)| {
        text(*glyph)
            .key(format!("frame-{i}"))
            .font(font)
            .color(color)
            .absolute(0.0, 0.0)
            .cycle(frame(i, n, &BRAILLE_SLOT))
    });
    el().key(key).size(12.0, 16.0).children(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which of `n` frames shows at `t` on the window's clock.
    fn shown(t: f64, n: usize, stops: &'static [(f32, f32)]) -> Vec<usize> {
        (0..n)
            .filter(|&i| frame(i, n, stops).sample(t) > 0.5)
            .collect()
    }

    #[test]
    fn one_frame_shows_at_a_time_and_they_go_round_once_a_period() {
        for k in 0..400 {
            let t = f64::from(k) * 0.0071;
            let arc = shown(t, STEPS, &ARC_SLOT);
            assert_eq!(arc.len(), 1, "t = {t}: {arc:?}");
            // The arc nearest the turn's angle, but for a time on the edge between two.
            let steps = (t / f64::from(PERIOD)).rem_euclid(1.0) * STEPS as f64;
            if (steps.fract() - 0.5).abs() > 0.01 {
                assert_eq!(arc[0], steps.round() as usize % STEPS, "t = {t}");
            }
            assert_eq!(shown(t, BRAILLE.len(), &BRAILLE_SLOT).len(), 1, "t = {t}");
        }
    }

    #[test]
    fn the_layers_step_with_the_arcs_rune_shows() {
        for k in 0..400 {
            let t = f64::from(k) * 0.0071;
            let steps = (t / f64::from(PERIOD)).rem_euclid(1.0) * STEPS as f64;
            if (steps.fract() - 0.5).abs() > 0.01 {
                assert_eq!(vec![step_at(t)], shown(t, STEPS, &ARC_SLOT), "t = {t}");
            }
        }
    }

    #[test]
    fn the_arcs_are_the_spinner_turned_a_step_at_a_time() {
        assert_eq!(ARCS.len(), STEPS);
        assert!(ARCS[0].body.contains("rotate(0 12 12)"));
        assert!(ARCS[3].body.contains("rotate(90 12 12)"));
        assert!(RING.body.contains(&format!(r#"r="{RADIUS}""#)));
        assert!(RING.body.contains(&format!(r#"stroke-width="{STROKE}""#)));
        assert!(
            RING.body
                .contains(&format!(r#"stroke-opacity="{RING_OPACITY}""#))
        );
        let names: std::collections::BTreeSet<_> = ARCS.iter().map(|a| a.name).collect();
        assert_eq!(names.len(), STEPS, "each angle is its own icon");
    }
}

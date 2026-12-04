use std::sync::LazyLock;

use rune::{Color, Cycle, El, Icon, TextStyle, el, icon, text};

use crate::State;

pub const PERIOD: f32 = 0.9;

pub const STEPS: usize = 12;

pub const NATIVE: &str = "native-spinner";

pub const VIEW: f32 = 24.0;
pub const RADIUS: f32 = 9.4;
pub const STROKE: f32 = 3.2;
pub const RING_OPACITY: f32 = 0.24;

static RING: Icon = Icon {
    name: "herdr-spinner-ring",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="9.4" fill="none" stroke="currentColor" stroke-width="3.2" stroke-opacity="0.24"/>"#,
};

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

const BRAILLE: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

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

fn frame(i: usize, n: usize, stops: &'static [(f32, f32)]) -> Cycle {
    Cycle {
        period: PERIOD,
        phase: i as f32 / n as f32,
        stops,
        still: if i == 0 { 1.0 } else { 0.0 },
        fps: n as f32 / PERIOD,
    }
}

pub fn step_at(t: f64) -> usize {
    let turns = (t / f64::from(PERIOD)).rem_euclid(1.0);
    (turns * STEPS as f64).round() as usize % STEPS
}

pub fn ring(s: &State, key: impl Into<String>, size: f32) -> El {
    if s.spinners_native() {
        el().key(key)
            .size(size, size)
            .child(el().key(NATIVE).size(size, size))
    } else {
        rune_ring(key, size, s.chrome.working)
    }
}

pub fn over_ring(s: &State, key: impl Into<String>, size: f32) -> El {
    rune_ring(key, size, s.chrome.working)
}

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

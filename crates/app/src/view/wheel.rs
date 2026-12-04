use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune::{El, ScrollPos, Tx, WheelEvent};

use crate::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
}

#[derive(Clone, Default)]
pub struct Offsets {
    at: Rc<RefCell<HashMap<&'static str, ScrollPos>>>,
    moved: Rc<Cell<Option<Instant>>>,
}

impl Offsets {
    pub fn moving(&self, hold: Duration) -> bool {
        self.moved.get().is_some_and(|at| at.elapsed() < hold)
    }

    fn moves(&self) {
        self.moved.set(Some(Instant::now()));
    }

    fn reported(&self, key: &'static str, at: ScrollPos) {
        if self
            .at
            .borrow_mut()
            .insert(key, at)
            .is_some_and(|was| was.offset != at.offset)
        {
            self.moves();
        }
    }

    pub fn wheel(&self, key: &'static str, axis: Axis, e: &WheelEvent, tx: &mut Tx) -> bool {
        let delta = match axis {
            Axis::X => e.dx,
            Axis::Y => e.dy,
        };
        if delta != 0.0 {
            self.moves();
        }
        if !e.notch || e.precise || e.touch || delta == 0.0 {
            return false;
        }
        self.offset(key, axis)
            .is_some_and(|at| self.scroll_to(key, axis, at - delta, tx))
    }

    pub fn offset(&self, key: &'static str, axis: Axis) -> Option<f32> {
        let i = usize::from(axis == Axis::Y);
        self.at.borrow().get(key).map(|at| at.offset[i])
    }

    pub fn scroll_to(&self, key: &'static str, axis: Axis, offset: f32, tx: &mut Tx) -> bool {
        let mut offsets = self.at.borrow_mut();
        let Some(at) = offsets.get_mut(key) else {
            return false;
        };
        let i = usize::from(axis == Axis::Y);
        at.offset[i] = offset.clamp(0.0, at.max[i].max(0.0));
        let [x, y] = at.offset;
        tx.scroll_to_instant(key, x, y);
        self.moves();
        true
    }
}

pub fn notches_at_once(viewport: El, key: &'static str, axis: Axis, s: &State) -> El {
    let seen = s.wheel.clone();
    viewport
        .on_scroll_offset(move |at: ScrollPos| seen.reported(key, at))
        .on_wheel(move |s: &mut State, e: WheelEvent, tx| s.wheel.wheel(key, axis, &e, tx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notch(dx: f32, dy: f32) -> WheelEvent {
        let mut e = WheelEvent::default();
        (e.dx, e.dy, e.notch) = (dx, dy, true);
        e
    }

    fn at(y: f32, max: f32) -> Offsets {
        let mut pos = ScrollPos::default();
        (pos.offset, pos.max) = ([0.0, y], [0.0, max]);
        let offsets = Offsets::default();
        offsets.at.borrow_mut().insert("list", pos);
        offsets
    }

    #[test]
    fn a_notch_moves_the_viewport_by_its_delta_within_its_ends() {
        let offsets = at(100.0, 300.0);
        let mut tx = Tx::default();
        assert!(offsets.wheel("list", Axis::Y, &notch(0.0, -40.0), &mut tx));
        assert_eq!(offsets.at.borrow()["list"].offset, [0.0, 140.0], "down");
        assert!(offsets.wheel("list", Axis::Y, &notch(0.0, 400.0), &mut tx));
        assert_eq!(
            offsets.at.borrow()["list"].offset,
            [0.0, 0.0],
            "back to the top, no further"
        );
        assert!(offsets.wheel("list", Axis::Y, &notch(0.0, -900.0), &mut tx));
        assert_eq!(
            offsets.at.borrow()["list"].offset,
            [0.0, 300.0],
            "to the end, no further"
        );
    }

    #[test]
    fn a_trackpad_another_axis_or_an_unseen_viewport_is_left_to_rune() {
        let offsets = at(100.0, 300.0);
        let mut tx = Tx::default();
        let mut precise = notch(0.0, -40.0);
        precise.precise = true;
        assert!(
            !offsets.wheel("list", Axis::Y, &precise, &mut tx),
            "trackpad"
        );
        let mut free = notch(0.0, -40.0);
        free.notch = false;
        assert!(
            !offsets.wheel("list", Axis::Y, &free, &mut tx),
            "not a notch"
        );
        assert!(
            !offsets.wheel("list", Axis::X, &notch(0.0, -40.0), &mut tx),
            "vertical, on a row"
        );
        assert!(
            !offsets.wheel("other", Axis::Y, &notch(0.0, -40.0), &mut tx),
            "never laid out"
        );
        assert_eq!(offsets.at.borrow()["list"].offset, [0.0, 100.0], "unmoved");
    }

    #[test]
    fn a_viewport_moves_on_any_scroll_and_on_a_new_offset() {
        let hold = Duration::from_secs(60);
        let offsets = Offsets::default();
        let mut pos = ScrollPos::default();
        offsets.reported("list", pos);
        offsets.reported("list", pos);
        assert!(!offsets.moving(hold), "first report, then the same");
        offsets.wheel("list", Axis::Y, &notch(-40.0, 0.0), &mut Tx::default());
        assert!(!offsets.moving(hold), "the other axis");
        let mut precise = notch(0.0, -3.0);
        precise.precise = true;
        offsets.wheel("list", Axis::Y, &precise, &mut Tx::default());
        assert!(offsets.moving(hold), "a trackpad, left to Rune");
        let offsets = Offsets::default();
        offsets.reported("list", pos);
        pos.offset = [0.0, 12.0];
        offsets.reported("list", pos);
        assert!(offsets.moving(hold), "Rune moved it (momentum)");
        assert!(!offsets.moving(Duration::ZERO));
    }
}

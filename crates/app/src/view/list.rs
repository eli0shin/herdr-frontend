use rune::{Color, El, ScrollSpec, col};

use crate::State;
use crate::view::wheel::{self, Axis};

pub struct Item {
    pub el: El,
    pub pick: Option<usize>,
    pub toggles: bool,
}

impl Item {
    pub fn row(el: El, pick: usize) -> Item {
        Item {
            el,
            pick: Some(pick),
            toggles: false,
        }
    }

    pub fn toggle(el: El, pick: usize) -> Item {
        Item {
            toggles: true,
            ..Item::row(el, pick)
        }
    }

    pub fn head(el: El) -> Item {
        Item {
            el,
            pick: None,
            toggles: false,
        }
    }
}

pub fn pick_key(pick: usize) -> String {
    format!("pick-{pick}")
}

pub fn view(s: &State, key: &'static str, items: Vec<Item>, max_h: Option<f32>) -> El {
    let mut places: Vec<El> = Vec::new();
    let mut title: Option<El> = None;
    for item in items {
        let Some(i) = item.pick else {
            places.extend(title.replace(item.el));
            continue;
        };
        let toggles = item.toggles;
        let row = item
            .el
            .cursor(rune::Cursor::Pointer)
            .hover(Color::WHITE.alpha(0.04))
            .on_press_tx(move |s: &mut State, tx| {
                if toggles {
                    s.toggle_row(i, tx)
                } else {
                    s.pick_row(i, tx)
                }
            });
        places.push(
            col()
                .key(pick_key(i))
                .w_full()
                .children(title.take())
                .child(row),
        );
    }
    places.extend(title);
    let list = col()
        .key(key)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .children(places);
    let list = match max_h {
        Some(h) => list.max_h(h),
        None => list,
    };
    wheel::notches_at_once(list, key, Axis::Y, s)
}

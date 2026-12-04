use model::mode::ListPopup;
use model::popups::{self, SpaceRow};
use rune::{El, col, el, row, text};

use crate::State;
use crate::view::list::{self, Item};
use crate::view::overlay::{self, Place};

pub const PLACE: Place = Place::Top {
    offset: 40.0,
    width: 520.0,
    height: 0.6,
};

pub const LIST_H: f32 = 12.0 * 32.0;

pub const ROWS: &str = "space-rows";

pub fn rows(s: &State, list: &ListPopup) -> Vec<SpaceRow> {
    popups::space_rows(&s.model, &list.query)
}

pub fn view(s: &State, list: &ListPopup) -> El {
    let c = &s.chrome;
    let rows = rows(s, list);
    let label = |t: String| text(t).font(s.ui_font(13.0, 400.0));
    let items: Vec<Item> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let on = i == list.cursor;
            let number = r.number.map(|n| n.to_string()).unwrap_or_default();
            let name = text(r.name.clone())
                .key(format!("space-name-{i}"))
                .font(s.ui_font(13.0, if r.shown { 600.0 } else { 400.0 }))
                .color(c.foreground)
                .grow(1.0)
                .min_w(0.0)
                .truncate();
            let tabs = format!("{} tab{}", r.tabs, if r.tabs == 1 { "" } else { "s" });
            Item::row(
                row()
                    .key(format!("space-row-{i}"))
                    .mx(4.0)
                    .px(10.0)
                    .h(32.0)
                    .gap(10.0)
                    .items_center()
                    .radius(7.0)
                    .fill(if on { c.selected } else { c.popover })
                    .child(el().w(14.0).child(label(number).color(c.dim)))
                    .child(
                        el().w(12.0).child(
                            label(popups::glyph(r.status).into())
                                .color(overlay::status_color(s, r.status)),
                        ),
                    )
                    .child(name)
                    .children(r.machine.clone().map(|m| overlay::note(s, m)))
                    .child(overlay::note(s, tabs)),
                i,
            )
        })
        .collect();
    let empty = rows.is_empty().then(|| {
        overlay::note(s, "No space matches")
            .key("space-empty")
            .px(14.0)
            .h(20.0)
    });
    let fill = s
        .ios()
        .is_some_and(|ios| ios.device == crate::ios::Device::Phone);
    let list = list::view(s, ROWS, items, (!fill).then_some(LIST_H));
    let body = col()
        .w_full()
        .min_h(0.0)
        .padding(14.0)
        .gap(8.0)
        .child(overlay::title(
            s,
            "space-picker-title",
            "Spaces",
            Some(match s.ios() {
                Some(_) => crate::ios::view::close_button(s),
                None => overlay::note(s, "↑/↓ · Enter · Esc"),
            }),
        ))
        .child(overlay::field(s, "Go to space…", None, None))
        .child(if fill && empty.is_none() {
            list.grow(1.0)
        } else {
            list
        })
        .children(empty);
    if fill { body.grow(1.0) } else { body }
}

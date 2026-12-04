use rune::{Cx, El, col, el};

use crate::State;
use crate::ios::Ios;

pub fn view(s: &State, shell: impl FnOnce(&State, &mut Cx<State>) -> El, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    let bar = s
        .ios()
        .filter(|_| bar_shown(s))
        .map(|ios| keybar(s, ios))
        .map(|bar| {
            col()
                .key("keybar-tray")
                .w_full()
                .fill(tray())
                .pb(if keyboard > 0.0 { 0.0 } else { bottom })
                .child(bar)
        });
    let root = col().key("ios-root").w_full().h_full();
    let edge = s.sidebar.shown().is_none() && s.ios().is_some_and(|i| i.selection.is_none());
    let root = if edge {
        root.on_edge_drag(rune::SwipeEdge::Left, 24.0, |s: &mut State, d, tx| {
            if d.phase == rune::Phase::Move && d.dx > SWIPE && s.sidebar.shown().is_none() {
                s.ios_sidebar(true, tx);
            }
        })
    } else {
        root
    };
    root.fill(s.chrome.chrome)
        .pt(top)
        .pl(left)
        .pr(right)
        .pb(if keyboard > 0.0 {
            keyboard.max(bottom)
        } else {
            0.0
        })
        .child(
            el().key("ios-content")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(shell(s, cx)),
        )
        .children(bar)
}

pub(crate) fn bar_shown(s: &State) -> bool {
    s.ios().is_some_and(|ios| !ios.hardware_keyboard) && s.keyboard_surface().is_some()
}

pub fn toast_lift(s: &State, cx: &Cx<State>) -> (f32, f32) {
    if s.ios().is_none() {
        return (0.0, 0.0);
    }
    let [_, right, bottom, _] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    let bar = if bar_shown(s) { KEYBAR } else { 0.0 };
    (right, bottom.max(keyboard) + bar)
}

pub fn which_key_lift(s: &State, cx: &Cx<State>) -> (f32, f32, f32) {
    if s.ios().is_none() {
        return (0.0, 0.0, 0.0);
    }
    let [top, right, _, _] = cx.safe_area();
    let (_, bottom) = toast_lift(s, cx);
    (top, right, bottom)
}

pub const KEYBAR: f32 = 44.0;

fn tray() -> rune::Color {
    crate::view::sidebar::hex("#262628")
}
fn key_fill() -> rune::Color {
    crate::view::sidebar::hex("#505052")
}
fn blue() -> rune::Color {
    crate::view::sidebar::hex("#0A84FF")
}

pub fn keybar(s: &State, ios: &Ios) -> El {
    use rune::{Key, row, text};

    use super::{Hold, Modifier};
    use crate::view::icons;
    let key = |k: &str, label: &str, hold: Hold| {
        let (fill, border) = match hold {
            Hold::Off => (key_fill(), key_fill()),
            Hold::Once(_) => (blue().alpha(0.35), blue()),
            Hold::Latched => (blue(), blue()),
        };
        el().key(k.to_owned())
            .h(KEYBAR - 8.0)
            .min_w(40.0)
            .px(9.0)
            .center()
            .radius(6.0)
            .fill(fill)
            .border(1.5, border)
            .label(label.to_owned())
    };
    let word = |k: &str, label: &str, hold: Hold| {
        key(k, label, hold).child(
            text(label.to_owned())
                .font(s.ui_font(14.0, 500.0))
                .color(rune::Color::WHITE),
        )
    };
    let named = |k: &str, label: &str, which: Key| {
        word(k, label, Hold::Off).on_press(move |s: &mut State| s.ios_key_bar_key(which.clone()))
    };
    let [ctrl, opt, cmd, prefix, shift] = Modifier::ALL.map(|m| {
        word(m.key(), m.label(), ios.keybar.hold(m))
            .on_press_tx(move |s: &mut State, tx| s.ios_tap_modifier(m, tx.clock()))
    });
    let keys = || {
        row()
            .h(KEYBAR)
            .px(6.0)
            .gap(6.0)
            .items_center()
            .child(named("keybar-esc", "esc", Key::Escape))
            .children([ctrl, opt, cmd, prefix])
            .child(named("keybar-tab", "tab", Key::Tab))
            .child(shift)
            .child(named("keybar-end", "end", Key::End))
            .child(named("keybar-left", "←", Key::Left))
            .child(named("keybar-up", "↑", Key::Up))
            .child(named("keybar-down", "↓", Key::Down))
            .child(named("keybar-right", "→", Key::Right))
    };
    let icon = |k: &str, label: &str, glyph: &'static rune::Icon| {
        key(k, label, Hold::Off).child(crate::view::sidebar::glyph(glyph, 20.0, rune::Color::WHITE))
    };
    let paste =
        || icon("keybar-paste", "paste", &icons::PASTE).on_press(|s: &mut State| s.ios_paste());
    let share = || {
        icon("keybar-share", "send a photo or file", &icons::SHARE)
            .on_press(|s: &mut State| s.ios_share())
    };
    let up = ios.keyboard;
    let toggle = if up {
        icon("keybar-keyboard", "hide keyboard", &icons::CHEVRON_DOWN)
    } else {
        icon("keybar-keyboard", "show keyboard", &icons::KEYBOARD)
    }
    .on_press(move |s: &mut State| s.ios_keyboard(!up));
    row()
        .key("keybar")
        .w_full()
        .h(KEYBAR)
        .items_center()
        .fill(tray())
        .child(
            el().key("keybar-keys")
                .grow(1.0)
                .min_w(0.0)
                .h(KEYBAR)
                .scroll_x()
                .child(keys().child(paste()).child(share())),
        )
        .child(
            row()
                .key("keybar-fixed")
                .h(KEYBAR)
                .px(6.0)
                .items_center()
                .child(toggle),
        )
}

pub fn selection(s: &State, pane: &str, w: f32) -> Option<El> {
    use rune::{row, text};

    use super::{Edit, Handle};
    let ios = s.ios()?;
    if ios.selection.as_deref() != Some(pane) {
        return None;
    }
    let ends = s.ios_selection_ends(pane);
    const KNOB: f32 = 10.0;
    const HIT: f32 = 36.0;
    let handle = |which: Handle, (x, y): (f32, f32), h: f32| {
        let pane = pane.to_owned();
        let name = if which == Handle::Start {
            "start"
        } else {
            "end"
        };
        let knob = el().size(KNOB, KNOB).radius(KNOB / 2.0).fill(blue());
        let bar = el()
            .key(format!("ios-handle-{name}-bar"))
            .size(2.0, h)
            .fill(blue());
        let (top, column) = match which {
            Handle::Start => (y - KNOB, rune::col().items_center().child(knob).child(bar)),
            Handle::End => (y, rune::col().items_center().child(bar).child(knob)),
        };
        el().key(format!("ios-handle-{name}"))
            .absolute(x - HIT / 2.0, top)
            .size(HIT, h + KNOB)
            .center()
            .touch_drags_at_once()
            .on_drag(move |s: &mut State, d, tx| s.ios_handle_drag(&pane, which, d, tx))
            .child(column)
    };
    let menu_fill = crate::view::sidebar::hex("#3A3A3C");
    let line = crate::view::sidebar::hex("#545458");
    let item = |key: &str, label: &str, edit: Edit| {
        el().key(key.to_owned())
            .h(38.0)
            .px(14.0)
            .center()
            .label(label.to_owned())
            .on_press_tx(move |s: &mut State, tx| s.ios_edit(edit, tx))
            .child(
                text(label.to_owned())
                    .font(s.ui_font(15.0, 400.0))
                    .color(rune::Color::WHITE),
            )
    };
    let sep = || el().size(1.0, 22.0).fill(line);
    const MENU_W: f32 = 300.0;
    let (menu_x, menu_y) = match ends {
        Some(e) => {
            let mid = (e.start.0 + e.end.0) / 2.0;
            let above = e.start.1 - KNOB - 46.0;
            let y = if above >= 0.0 {
                above
            } else {
                e.end.1 + e.height + KNOB + 8.0
            };
            (mid - MENU_W / 2.0, y)
        }
        None => ((w - MENU_W) / 2.0, 8.0),
    };
    let menu = row()
        .key("ios-edit-menu")
        .absolute(
            menu_x.clamp(4.0, (w - MENU_W - 4.0).max(4.0)),
            menu_y.max(4.0),
        )
        .w(MENU_W)
        .h(38.0)
        .justify_center()
        .items_center()
        .radius(9.0)
        .fill(menu_fill)
        .shadow(4.0, 16.0, rune::Color::BLACK.alpha(0.4))
        .on_press(|_: &mut State| {})
        .child(item("ios-edit-copy", "Copy", Edit::Copy))
        .child(sep())
        .child(item("ios-edit-paste", "Paste", Edit::Paste))
        .child(sep())
        .child(item("ios-edit-all", "Select All", Edit::SelectAll))
        .child(sep())
        .child(item("ios-edit-more", "More…", Edit::More));
    let mut layer = el()
        .key("ios-selection")
        .w_full()
        .h_full()
        .absolute(0.0, 0.0);
    if let Some(e) = ends {
        layer = layer
            .child(handle(Handle::Start, e.start, e.height))
            .child(handle(Handle::End, e.end, e.height));
    }
    Some(layer.child(menu))
}

pub fn sidebar_button(s: &State) -> El {
    use rune::col;
    let blue = s.chrome.working;
    let line = |w: f32| el().size(w, 2.0).radius(1.0).fill(blue);
    el().key("ios-sidebar-button")
        .min_w(44.0)
        .h_full()
        .center()
        .label("Agents sidebar")
        .on_press_tx(|s: &mut State, tx| {
            let shown = s.sidebar.shown().is_some();
            s.ios_sidebar(!shown, tx);
        })
        .child(
            col()
                .gap(3.5)
                .child(line(16.0))
                .child(line(12.0))
                .child(line(8.0)),
        )
}

pub fn drawer_width(s: &State, w: f32) -> f32 {
    let (vw, _) = s.view_size();
    w.min((vw - 56.0).max(200.0))
}

pub const SWIPE: f32 = 40.0;

pub fn drawer(s: &State, w: f32, cx: &mut Cx<State>) -> El {
    use rune::row;
    let w = drawer_width(s, w);
    let close = |s: &mut State, tx: &mut rune::Tx| s.ios_sidebar(false, tx);
    row()
        .key("ios-drawer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(crate::view::sidebar::view(s, w, cx))
        .child(
            el().key("ios-drawer-beside")
                .grow(1.0)
                .h_full()
                .fill(rune::Color::BLACK.alpha(0.3))
                .on_press_tx(close)
                .touch_drags_at_once()
                .on_drag(move |s: &mut State, d, tx| {
                    let tap = d.dx.abs() < 8.0 && d.dy.abs() < 8.0;
                    if d.phase == rune::Phase::Up && !d.cancelled() && (tap || d.dx < -SWIPE) {
                        close(s, tx);
                    }
                }),
        )
}

pub fn sidebar_header(
    s: &State,
    bar: crate::view::top_bar::TopBar,
    machines: El,
    sorter: El,
) -> El {
    use rune::{icon, row};

    use crate::view::icons::{GEAR, GRID};
    let c = &s.chrome;
    let target = |b: El| b.min_w(44.0).h_full().justify_center().items_center();
    let button = |key: &str, glyph: &'static rune::Icon, label: &str| {
        target(el())
            .key(key.to_owned())
            .label(label.to_owned())
            .child(icon(glyph, 15.0).color(c.dim))
    };
    row()
        .key("brand")
        .w_full()
        .h(bar.height)
        .pl(6.0)
        .pr(2.0)
        .items_center()
        .child(target(machines))
        .child(target(sorter))
        .child(el().grow(1.0))
        .child(
            button("ios-spaces-button", &GRID, "Spaces").on_press_tx(|s: &mut State, tx| {
                s.act(model::Action::Open(model::Popup::SpacePicker), tx)
            }),
        )
        .child(
            button("ios-settings-button", &GEAR, "Settings")
                .on_press(|s: &mut State| s.ios_request(super::Request::OpenSettings)),
        )
}

pub fn window_place(
    s: &State,
    [top, right, bottom, left]: [f32; 4],
    keyboard: f32,
) -> Option<crate::view::overlay::Place> {
    use crate::view::overlay::Place;
    let ios = s.ios()?;
    let (vw, vh) = s.view_size();
    Some(match ios.device {
        super::Device::Pad => Place::Dialog {
            width: 560.0,
            height: Some(0.7),
        },
        super::Device::Phone => Place::Fill {
            x: left,
            y: top,
            width: (vw - left - right).max(200.0),
            height: (vh - top - bottom.max(keyboard)).max(120.0),
        },
    })
}

pub fn close_button(s: &State) -> El {
    use rune::text;
    el().key("popup-done")
        .min_w(44.0)
        .h(32.0)
        .px(8.0)
        .center()
        .label("Done")
        .on_press_tx(|s: &mut State, tx| s.act(model::Action::Popup(model::PopupAction::Close), tx))
        .child(
            text("Done")
                .font(s.ui_font(14.0, 600.0))
                .color(s.chrome.working),
        )
}

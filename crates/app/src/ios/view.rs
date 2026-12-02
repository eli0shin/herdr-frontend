//! What the iOS app draws until its screens are specified (`docs/ios.md` "Screens"): the
//! desktop's shell, inside the safe area and above the on-screen keyboard, so the keyboard
//! resizes the terminal as in any app; and the key bar over the keyboard.

use rune::{Cx, El, col, el};

use crate::State;
use crate::ios::Ios;

/// `shell` inside the safe area, above the keyboard.
pub fn view(s: &State, shell: impl FnOnce(&State, &mut Cx<State>) -> El, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    // On iPad the key bar comes and goes with the keyboard the person asked for, and Hide takes
    // both. On iPhone it stays under a terminal, its keyboard button bringing the keyboard up or
    // putting it away.
    let bar = s
        .ios()
        .filter(|_| bar_shown(s, keyboard))
        .map(|ios| keybar(s, ios))
        // With the keyboard down, the bar's tray runs into the bottom inset and its keys stay
        // above the home indicator.
        .map(|bar| {
            col()
                .key("keybar-tray")
                .w_full()
                .fill(tray())
                .pb(if keyboard > 0.0 { 0.0 } else { bottom })
                .child(bar)
        });
    let root = col().key("ios-root").w_full().h_full();
    // A swipe in from the screen's left edge opens the Agents sidebar. Only while it's closed and
    // no touch selection is up: an edge swipe wins over what's under the finger, and a
    // selection's start handle at the left edge drags with the finger.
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
        // The keyboard's top, or with it down the screen's bottom edge: the terminal runs into
        // the rounded corners' inset rather than stopping above it.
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

/// Whether the key bar shows, with the on-screen keyboard `keyboard` points tall (0 when down).
fn bar_shown(s: &State, keyboard: f32) -> bool {
    s.ios().is_some_and(|ios| {
        s.keyboard_surface().is_some()
            && ((keyboard > 0.0 && ios.keyboard) || ios.device == super::Device::Phone)
    })
}

/// How far in from the window's right and bottom edges the toasts stand on iOS: clear of the
/// safe area, the keyboard and the key bar, so they never cover a key. Nothing on the desktop.
pub fn toast_lift(s: &State, cx: &Cx<State>) -> (f32, f32) {
    if s.ios().is_none() {
        return (0.0, 0.0);
    }
    let [_, right, bottom, _] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    let bar = if bar_shown(s, keyboard) { KEYBAR } else { 0.0 };
    (right, bottom.max(keyboard) + bar)
}

/// The key bar's height.
pub const KEYBAR: f32 = 44.0;

/// iOS's dark keyboard: its tray, its keys, and the system blue a pending or latched modifier
/// lights in (`UIColor.systemBlue`, dark).
fn tray() -> rune::Color {
    crate::view::sidebar::hex("#262628")
}
fn key_fill() -> rune::Color {
    crate::view::sidebar::hex("#505052")
}
fn blue() -> rune::Color {
    crate::view::sidebar::hex("#0A84FF")
}

/// The key bar over the on-screen keyboard while it's up for a terminal: esc, the
/// modifiers, tab, shift, end, the arrows and paste, in the keyboard's own look. A modifier tapped once is lit
/// until the key it goes with is sent; a latched one is filled until it's tapped again.
///
/// On iPad the keys fit, then share, paste and Hide (on an iPad mini in portrait only just, and
/// they'd scroll rather than push Hide off). On iPhone they don't: they scroll across with a
/// swipe, and a keyboard button pinned on the right, outside the scroll, brings the keyboard up
/// or puts it away; the bar stays either way.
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
            // Shift and End right before the arrows, for Shift+arrows and Shift+End.
            .child(shift)
            .child(named("keybar-end", "end", Key::End))
            .child(named("keybar-left", "←", Key::Left))
            .child(named("keybar-down", "↓", Key::Down))
            .child(named("keybar-up", "↑", Key::Up))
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
    let bar = row()
        .key("keybar")
        .w_full()
        .h(KEYBAR)
        .items_center()
        .fill(tray());
    // The keys in a strip that scrolls sideways when they don't fit, beside what's pinned.
    let strip = |keys: El| {
        el().key("keybar-keys")
            .grow(1.0)
            .min_w(0.0)
            .h(KEYBAR)
            .scroll_x()
            .child(keys)
    };
    match ios.device {
        // They fit, but only just on an iPad mini in portrait: there they scroll rather than
        // push Hide off the screen.
        super::Device::Pad => bar
            .pr(6.0)
            .child(strip(keys()))
            .child(share().mr(6.0))
            .child(paste())
            .child(
                icon("keybar-hide", "hide keyboard", &icons::CHEVRON_DOWN)
                    .ml(6.0)
                    .on_press(|s: &mut State| s.ios_keyboard(false)),
            ),
        super::Device::Phone => {
            // What the person asked for, not the keyboard's height: with a hardware keyboard
            // there is none to show, and the button still says what a tap does.
            let up = ios.keyboard;
            // A down arrow puts it away, as on iPad; the keyboard brings it up.
            let toggle = if up {
                icon("keybar-keyboard", "hide keyboard", &icons::CHEVRON_DOWN)
            } else {
                icon("keybar-keyboard", "show keyboard", &icons::KEYBOARD)
            }
            .on_press(move |s: &mut State| s.ios_keyboard(!up));
            bar.child(strip(keys().child(paste()).child(share())))
                .child(
                    row()
                        .key("keybar-fixed")
                        .h(KEYBAR)
                        .px(6.0)
                        .items_center()
                        .child(toggle),
                )
        }
    }
}

/// The touch selection's handles and edit menu over pane `pane` (`w` points wide), while a long
/// press's selection is there, drawn as iOS draws them: a system-blue bar at each end with a
/// knob above the start and below the end, and the dark edit menu above the selection (below
/// it when there's no room). A handle follows the finger from where it lands.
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
            // Centered across: the bar stands on the edge `x`, in the middle of the touch target.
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
        // A press on the menu stays on it.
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

/// The sidebar button at the tab strip's start: opens and closes the Agents sidebar, as ctrl-b
/// does. Terminal-style, in the theme's blue: three lines, the top one longest and the bottom
/// one shortest. A finger's target (44 pt wide, the strip's height).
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

/// The drawer's width: the sidebar's, but leaving a strip of the terminal beside it to tap.
pub fn drawer_width(s: &State, w: f32) -> f32 {
    let (vw, _) = s.view_size();
    w.min((vw - 56.0).max(200.0))
}

/// How far a swipe goes before it opens or closes the sidebar (points).
pub const SWIPE: f32 = 40.0;

/// The Agents sidebar as a drawer over the terminal (iPhone, iPad portrait): the desktop's
/// sidebar, `w` wide (no wider than leaves a strip of the terminal to tap), and beside it the
/// rest of the screen, where a tap or a swipe to the left closes it. A swipe to the left across
/// the drawer itself closes it too: the host's swipe recognizer (`State::ios_swiped_left`), as
/// the list under the finger takes the touch's drags for its scrolling. It opens and closes in one
/// frame, as everything in the app does.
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

/// The Agents sidebar's top row on iOS: no "Agents" title, the desktop's machine filter and sort
/// buttons, then Spaces and Settings, each a finger's target (44 pt wide) in the desktop's
/// terminal icon style.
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

/// Where a window-like popup (Spaces) goes on iOS: floating in the middle on iPad; on iPhone,
/// across the screen inside the safe area (`[top, right, bottom, left]`), from its top down to
/// the keyboard at most.
/// `None` on the desktop, where it keeps its own place.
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
        // From the top of the safe area down to the keyboard (or the home indicator), across
        // the safe area: never behind the keyboard, in landscape too.
        super::Device::Phone => Place::Fill {
            x: left,
            y: top,
            width: (vw - left - right).max(200.0),
            height: (vh - top - bottom.max(keyboard)).max(120.0),
        },
    })
}

/// A window-like popup's close button on iOS (Spaces), where there may be no keyboard for Esc
/// and nothing outside it to tap: Done, in the theme's blue, a finger's target.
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

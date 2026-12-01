// Portions of this file are ported from Herdr app (https://github.com/herdrdev/herdr-app at
// v0.1.18, 9a9ae13d998e6ed74c76e8eb13bdeb2e1420f50c), licensed under the Apache License 2.0
// (assets/programs/LICENSE-herdr-app.txt), and were modified for herdr-frontend. See
// THIRD-PARTY-NOTICES.md.

//! The tab strip, as Eli's `eli-tabs` mod draws it (`feature-inventory.md` §4,
//! `cfg/mods/eli-tabs/main.js`):
//!
//! ```text
//! tabs  38 pt, drags the window (not on iOS): 10 pt in, 6 above the 29 pt pills and 3 below,
//! │     less the padding it lends the panes for a row (`view::top_bar`)
//! ├─ tab-scroll   the shown space's shown tabs, scrolling sideways when they overflow; a tab
//! │  │            shown (a key, a click, the picker, a new tab) scrolls into view in its frame
//! │  └─ tab-pills its pills, each its own width, never squeezed; the selected one's colors
//! │     │         and × change at once when the shown tab changes
//! │     └─ tab-<id>  icon · name (at most 170 pt, cut short, its whole name as a tooltip) ·
//! │                  " Z" when zoomed · a spinner while working, a dot when blocked or
//! │                  done · × on the selected one
//! └─ tab-machine  where the shown space runs: "This computer", or the machine's name
//! ```
//!
//! The mouse, on a pill: a click selects on release, a double-click renames, a press released
//! on another pill moves the tab to that one's place among all the space's tabs (by id, as the
//! shown set can change mid-drag), a right-click opens the tab menu and × closes it. The iPad's
//! pointer does the same. A finger (iOS): a tap selects and a double tap renames; a swipe
//! scrolls the strip; a hold then a move drags the tab, released over another pill to move it
//! there; a hold released where it landed opens the tab menu.
//!
//! The strip scrolls sideways under a trackpad's sideways swipe (Rune follows it 1:1), Shift and
//! the wheel, and the plain wheel too: a notch down or up moves the pills one notch sideways, in
//! its frame (`view::wheel`). The sidebar button at an iOS strip's start stays put.
//! There is no new-tab button (Cmd+T, Ctrl+G T) and no Files or Changes buttons: Eli's
//! `workspace.panels` is empty.

use herdr_shared::{Displayed, Space, Tab, machine_of};
use model::{Action, SpaceExt, TabPill};
use rune::{Cx, Drag, El, Phase, Tx, WheelEvent, el, icon, row, text};

use crate::State;
use crate::config::programs::Program;
use crate::ios::{TabGesture, TabTouch};
use crate::state::tab_key;
use crate::view::icons::{CLOSE, MONITOR, SERVER};
use crate::view::shell::{program_icon, top_bar};
use crate::view::spinner;
use crate::view::wheel::{self, Axis};

/// The strip's scroll viewport, around the pills.
pub const SCROLL: &str = "tab-scroll";

/// A pill's height, corner radius and widest name.
pub const PILL: f32 = 29.0;
const RADIUS: f32 = 7.0;
const NAME_MAX: f32 = 170.0;
/// A pill's text, and the machine label's.
const PILL_TEXT: f32 = 12.8;
const MACHINE_TEXT: f32 = 11.8;
/// A program icon on a pill (eli-tabs' `size(14)`).
const ICON: f32 = 14.0;
/// The spinner and the ×.
const MARK: f32 = 12.0;
const DOT: f32 = 6.0;

/// Which tab a pill stands for, read back from a hit when a press is released over it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PillOf(String);

/// Whether a terminal runs Pi, as the program table says: its tab may go by its session name.
fn is_pi(s: &State) -> impl Fn(&herdr_proto::Terminal) -> bool + '_ {
    |t| s.config.programs.of_terminal(t).key == "pi"
}

/// The program a tab shows: its first agent's, else its first pane's (eli-tabs).
pub fn tab_program(s: &State, tab: &Tab) -> Option<Program> {
    let world = s.model.world();
    let programs: Vec<Program> = tab
        .root
        .panes()
        .into_iter()
        .filter_map(|pane| world.address_of(&pane.id))
        .filter_map(|address| world.terminal(address))
        .map(|record| s.config.programs.of_terminal(record))
        .collect();
    let first = programs.first().cloned();
    programs.into_iter().find(|p| p.agent).or(first)
}

pub fn view(s: &State, cx: &Cx<State>) -> El {
    let c = &s.chrome;
    let space = s.model.active_space();
    let pills: Vec<El> = space
        .map(|space| {
            s.model
                .tab_pills(space, is_pi(s))
                .into_iter()
                .filter_map(|p| Some(pill(s, space.tab(&p.tab)?, p, cx)))
                .collect()
        })
        .unwrap_or_default();
    let bar = top_bar(s, cx);
    let strip = row()
        .key("tabs")
        .w_full()
        .h(bar.height)
        .pt(bar.top)
        .pb(bar.bottom)
        .px(10.0)
        .gap(3.0)
        .items_center()
        .fill(c.chrome);
    // An iOS app has no window to drag, and a finger's drag between the pills scrolls them.
    let strip = if s.ios().is_some() {
        strip
    } else {
        strip.window_drag()
    };
    strip
        .on_wheel(wheel)
        .children(s.ios().map(|_| crate::ios::view::sidebar_button(s)))
        .child(wheel::notches_at_once(
            row()
                .key(SCROLL)
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .scroll_x()
                .child(pills_row(pills)),
            SCROLL,
            Axis::X,
            s,
        ))
        .children(space.map(|space| machine(s, space)))
}

/// The pills, in one row the strip scrolls: Rune's `scroll_x` stretches its content to the
/// strip's width, and a lone pill would be that content.
fn pills_row(pills: Vec<El>) -> El {
    row()
        .key("tab-pills")
        .h_full()
        .gap(3.0)
        .items_center()
        .children(pills)
}

fn pill(s: &State, tab: &Tab, p: TabPill, cx: &Cx<State>) -> El {
    let c = &s.chrome;
    let icon_el =
        tab_program(s, tab).and_then(|program| program_icon(s, &program, ICON, c.accent, cx));
    let shown = if p.zoomed {
        format!("{} Z", p.label)
    } else {
        p.label.clone()
    };
    let name = text(shown)
        .key("tab-name")
        .font(s.ui_font(PILL_TEXT, 400.0))
        .color(if p.active { c.foreground } else { c.muted })
        .max_w(NAME_MAX)
        .truncate()
        .help(p.label.clone());
    let status = match p.status {
        Some(Displayed::Working) => Some(spinner::ring(s, "tab-working", MARK)),
        Some(state @ (Displayed::Blocked | Displayed::Done)) => Some(
            el().key(if state == Displayed::Blocked {
                "tab-blocked"
            } else {
                "tab-done"
            })
            .size(DOT, DOT)
            .radius(DOT / 2.0)
            .fill(if state == Displayed::Blocked {
                c.blocked
            } else {
                c.done
            }),
        ),
        Some(Displayed::Idle) | None => None,
    };
    let close = p.active.then(|| {
        let id = p.tab.clone();
        el().key("tab-close")
            .size(MARK, MARK)
            .focusable(false)
            .label("Close tab")
            .on_press_tx(move |s: &mut State, tx| s.act(Action::CloseTabOf(id.clone()), tx))
            .child(icon(&CLOSE, MARK).color(c.dim))
    });
    let menu = p.tab.clone();
    let pill = row()
        .key(tab_key(&p.tab))
        .data(PillOf(p.tab.clone()))
        .h(PILL)
        .px(10.0)
        .gap(7.0)
        .items_center()
        .radius(RADIUS)
        .border(1.0, if p.active { c.border } else { c.chrome })
        // Its border takes room, as GPUI's does in eli-tabs, so a pill is as wide as Herdr
        // app's; a Rune border otherwise takes none.
        .border_layout()
        .fill(if p.active { c.raised } else { c.chrome })
        .hover(c.hover);
    let drag = p.tab.clone();
    let pill = pill.on_drag(move |s: &mut State, d: &mut Drag, tx| pressed(s, &drag, d, tx));
    // A finger on a pill is the pill's from where it lands, with no long press of Rune's: Rune
    // would give a finger's drag on it to the pill anyway, never to the strip, so the pill tells
    // a swipe from a hold itself (`fingered`).
    let pill = if s.ios().is_some() {
        pill.touch_drags_at_once()
    } else {
        pill
    };
    pill.focusable(false)
        .on_secondary_press(move |s: &mut State, _, tx| s.act(Action::TabMenu(menu.clone()), tx))
        .children(icon_el)
        .child(name)
        .children(status)
        .children(close)
}

/// A press on the pill of `tab`: the second of a double-click renames it; let go over a pill,
/// it shows that tab (its own) or moves there (another's); let go anywhere else, nothing.
/// The iPad's pointer does the same; a finger is [`fingered`].
fn pressed(s: &mut State, tab: &str, d: &mut Drag, tx: &mut Tx) {
    if s.ios().is_some_and(|ios| ios.finger) {
        fingered(s, tab, d, tx);
        return;
    }
    match d.phase {
        Phase::Down if d.clicks == 2 => s.act(Action::RenameTabOf(tab.to_owned()), tx),
        Phase::Up if !d.cancelled() => dropped(tab, d, tx),
        _ => {}
    }
}

/// A press on the pill of `tab` let go where `d` is: over its own pill it shows the tab, over
/// another's it moves there, anywhere else nothing.
fn dropped(tab: &str, d: &Drag, tx: &mut Tx) {
    let [x, y] = d.window_point();
    let from = tab.to_owned();
    tx.element_at_in("tabs", x, y, move |s: &mut State, picked, tx| {
        let Some(onto) = picked.and_then(|p| p.data::<PillOf>().map(|o| o.0.clone())) else {
            return;
        };
        if onto == from {
            s.act(Action::ShowTab(from), tx);
            return;
        }
        let to = s
            .model
            .world()
            .space_of(&onto)
            .and_then(|space| space.tabs.iter().position(|t| t.id == onto));
        if let Some(to) = to {
            s.act(Action::MoveTab { tab: from, to }, tx);
        }
    });
}

/// A finger on the pill of `tab` (iOS, [`TabTouch`]): a tap shows the tab and a double tap
/// renames it; moved off before the hold, it scrolls the strip with the finger; held, then moved,
/// it drags the tab, let go over another pill to move it there; held and let go where it landed,
/// it opens the tab's menu there.
fn fingered(s: &mut State, tab: &str, d: &mut Drag, tx: &mut Tx) {
    let now = tx.clock();
    let from = s.wheel.offset(SCROLL, Axis::X).unwrap_or(0.0);
    let Some(ios) = s.ios.as_mut() else {
        return;
    };
    match d.phase {
        Phase::Down => {
            // A finger on the strip catches its coast, as on a UIScrollView.
            ios.strip_coast = None;
            ios.tab_touch = (d.clicks < 2).then(|| TabTouch::new(tab, now, from));
            if d.clicks == 2 {
                s.act(Action::RenameTabOf(tab.to_owned()), tx);
            }
        }
        Phase::Move => {
            let Some(touch) = ios.tab_touch.as_mut() else {
                return;
            };
            if touch.moved(d.dx, d.dy, now) == TabGesture::Scroll {
                let to = touch.from - d.dx;
                s.wheel.scroll_to(SCROLL, Axis::X, to, tx);
            }
        }
        Phase::Up => {
            let Some(touch) = ios.tab_touch.take() else {
                return;
            };
            match touch.gesture {
                _ if d.cancelled() => {}
                TabGesture::Scroll => s.ios_strip_fling(touch.fling(now)),
                TabGesture::Drag => dropped(tab, d, tx),
                TabGesture::Pending if touch.held(now) => {
                    let [x, y] = d.window_point();
                    let zoom = s.zoom();
                    s.menu_at = Some((x / zoom, y / zoom));
                    s.act(Action::TabMenu(tab.to_owned()), tx);
                }
                TabGesture::Pending => s.act(Action::ShowTab(tab.to_owned()), tx),
            }
        }
    }
}

/// The wheel over the strip, past the pills' own handler (which takes a sideways notch): a notch
/// down or up scrolls the pills sideways by as much, down towards the end, in its frame. Shift
/// and the wheel off macOS comes this way too. A trackpad's vertical swipe moves nothing.
fn wheel(s: &mut State, mut e: WheelEvent, tx: &mut Tx) -> bool {
    if !e.notch || e.dx != 0.0 {
        return false;
    }
    (e.dx, e.dy) = (e.dy, 0.0);
    s.wheel.wheel(SCROLL, Axis::X, &e, tx)
}

/// Where the shown space runs, at the strip's end.
fn machine(s: &State, space: &Space) -> El {
    let c = &s.chrome;
    let (glyph, name) = match machine_of(&space.id) {
        Some(machine) => (&SERVER, machine.to_owned()),
        None => (&MONITOR, s.model.local_name().to_owned()),
    };
    row()
        .key("tab-machine")
        .px(6.0)
        .gap(6.0)
        .items_center()
        .child(icon(glyph, 13.0).color(c.muted))
        .child(
            text(name)
                .key("tab-machine-name")
                .font(s.ui_font(MACHINE_TEXT, 400.0))
                .color(c.muted),
        )
}

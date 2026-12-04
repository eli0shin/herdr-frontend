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

pub const SCROLL: &str = "tab-scroll";

pub const PILL: f32 = 29.0;
const RADIUS: f32 = 7.0;
const NAME_MAX: f32 = 170.0;
const PILL_TEXT: f32 = 12.8;
const MACHINE_TEXT: f32 = 11.8;
const ICON: f32 = 14.0;
const MARK: f32 = 12.0;
const DOT: f32 = 6.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct PillOf(String);

fn is_pi(s: &State) -> impl Fn(&herdr_proto::Terminal) -> bool + '_ {
    |t| s.config.programs.of_terminal(t).key == "pi"
}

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
        .border_layout()
        .fill(if p.active { c.raised } else { c.chrome })
        .hover(c.hover);
    let drag = p.tab.clone();
    let pill = pill.on_drag(move |s: &mut State, d: &mut Drag, tx| pressed(s, &drag, d, tx));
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

fn fingered(s: &mut State, tab: &str, d: &mut Drag, tx: &mut Tx) {
    let now = tx.clock();
    let from = s.wheel.offset(SCROLL, Axis::X).unwrap_or(0.0);
    let Some(ios) = s.ios.as_mut() else {
        return;
    };
    match d.phase {
        Phase::Down => {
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

fn wheel(s: &mut State, mut e: WheelEvent, tx: &mut Tx) -> bool {
    if !e.notch || e.dx != 0.0 {
        return false;
    }
    (e.dx, e.dy) = (e.dy, 0.0);
    s.wheel.wheel(SCROLL, Axis::X, &e, tx)
}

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

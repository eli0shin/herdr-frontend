//! The iOS app's input and settings through Rune's real runtime with no window, driven as the
//! UIKit host drives it (`docs/ios.md`): a finger on a terminal, the on-screen keyboard's height,
//! a pinch and the font size the app writes.

use std::path::PathBuf;

use herdr_frontend::config::settings::Settings;
use herdr_frontend::fixtures;
use herdr_frontend::home::Home;
use herdr_frontend::ios::{AppKey, Device, FONT_MAX, Ios, Machines};
use herdr_frontend::link::Offline;
use herdr_frontend::window::Keeper;
use herdr_frontend::{State, app};
use rune::{Env, Runtime, TouchPhase};

const PAD: (f32, f32) = (1133.0, 744.0);

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-frontend-ios-input-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The iOS app on an iPad, on the demo core as the machine "MacBook", with its own home.
fn runtime(name: &str) -> (Runtime<State>, PathBuf) {
    let (rt, _, dir) = runtime_with_core(name);
    (rt, dir)
}

/// [`runtime`], with the fake core, to read what the app sent it.
fn runtime_with_core(name: &str) -> (Runtime<State>, herdr_frontend::link::Fake, PathBuf) {
    let dir = scratch(name);
    let fake = fixtures::demo_core();
    let mut rt = app().headless_runtime(PAD, Env::new(true, 2.0));
    rt.state = State::new(
        Box::new(Offline),
        Some(Home::at(dir.join("home"))),
        Keeper::default(),
    );
    State::setup(&mut rt.state, std::sync::Arc::new(|| {}));
    rt.state.with_settings(Settings::fixture());
    let mut machines = Machines::default();
    machines.add("MacBook", "eli@macbook.local").unwrap();
    machines.last = Some("MacBook".into());
    rt.state
        .set_ios(Ios::new(Device::Pad, machines, AppKey::default()));
    rt.state.window_sized(PAD.0, PAD.1);
    rt.state.connect(Box::new(fake.clone()));
    rt.state.settle();
    frames(&mut rt, 3);
    (rt, fake, dir)
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

/// The pane a `pane-…` key names.
fn pane_of(key: &str) -> String {
    key.trim_start_matches("pane-").replace(':', "/")
}

fn focused_pane_key(rt: &Runtime<State>) -> String {
    let pane = rt.state.model.focused_pane().expect("a focused pane");
    format!("pane-{}", pane.replace('/', ":"))
}

#[test]
fn the_core_goes_by_its_machines_name_never_this_computer() {
    let (rt, _) = runtime("name");
    assert_eq!(rt.state.model.local_name(), "MacBook");
    let elements = rt.elements();
    let label = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("tab-machine-name"))
        .and_then(|e| e.text.clone());
    assert_eq!(label.as_deref(), Some("MacBook"));
}

#[test]
fn a_finger_tap_on_a_terminal_brings_up_the_keyboard() {
    let (mut rt, _) = runtime("tap");
    let key = focused_pane_key(&rt);
    let (x, y) = rt.find(&key).unwrap();
    assert!(!rt.state.ios().unwrap().keyboard);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    frames(&mut rt, 2);
    assert!(
        rt.state.ios().unwrap().keyboard,
        "the tap asks for the keyboard"
    );
    assert!(rt.state.wants_soft_keyboard(rt.presented_focus_key()));
}

#[test]
fn a_finger_drag_on_a_terminal_scrolls_rather_than_asking_for_the_keyboard() {
    let (mut rt, _) = runtime("drag");
    let key = focused_pane_key(&rt);
    let (x, y) = rt.find(&key).unwrap();
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for i in 1..=10 {
        rt.touch(
            1,
            TouchPhase::Moved,
            x,
            y + 10.0 * i as f32,
            0.01 * i as f64,
        );
        frames(&mut rt, 1);
    }
    rt.touch(1, TouchPhase::Ended, x, y + 100.0, 0.2);
    frames(&mut rt, 1);
    let ios = rt.state.ios().unwrap();
    assert!(ios.moved, "the finger moved past a tap");
    assert!(!ios.keyboard);
    assert!(ios.coast.is_some(), "the flick coasts on");
    // And stops on its own.
    for _ in 0..600 {
        frames(&mut rt, 1);
        if rt.state.ios().unwrap().coast.is_none() {
            break;
        }
    }
    assert!(rt.state.ios().unwrap().coast.is_none());
}

#[test]
fn the_keyboard_takes_the_bottom_of_the_screen_from_the_panes() {
    let (mut rt, _) = runtime("keyboard");
    let key = focused_pane_key(&rt);
    let before = rt.presented(&key).unwrap().0;
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 3);
    let after = rt.presented(&key).unwrap().0;
    let bottom = |r: [f32; 4]| r[1] + r[3];
    assert!(bottom(after) <= PAD.1 - 300.0 + 0.5, "{after:?}");
    assert!(bottom(after) < bottom(before));
}

#[test]
fn the_font_size_is_written_to_settings_and_a_pinch_stays_in_range() {
    let (mut rt, dir) = runtime("font-size");
    let before = rt.state.config.settings.font_size;
    rt.state.ios_font_size(before + 0.5);
    assert_eq!(rt.state.config.settings.font_size, before + 0.5);
    let written = std::fs::read_to_string(dir.join("home/settings.json")).unwrap();
    assert!(written.contains("\"font_size\""), "{written}");
    rt.state.ios_pinch(100.0);
    assert_eq!(rt.state.config.settings.font_size, FONT_MAX);
    rt.state.ios_font(Some("JetBrains Mono".into()));
    assert_eq!(rt.state.config.settings.font, "JetBrains Mono");
    rt.state.ios_font(None);
    assert_eq!(rt.state.config.settings.font, "SF Mono");
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.touch(9, TouchPhase::Started, x, y, 0.0);
    rt.touch(9, TouchPhase::Ended, x, y, 0.05);
    frames(rt, 2);
}

#[test]
fn the_key_bar_comes_with_the_keyboard_lights_its_modifiers_and_hide_takes_both() {
    use herdr_frontend::ios::{Hold, Modifier, Request};
    let (mut rt, _) = runtime("keybar");
    let key = focused_pane_key(&rt);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    assert!(
        rt.find("keybar").is_none(),
        "not before the terminal asks for the keyboard"
    );
    tap(&mut rt, &key);
    assert!(rt.find("keybar").is_some());

    // Once: lit until the next key goes; twice: latched.
    tap(&mut rt, "keybar-ctrl");
    assert!(matches!(
        rt.state.ios().unwrap().keybar.hold(Modifier::Ctrl),
        Hold::Once(_)
    ));
    tap(&mut rt, "keybar-opt");
    tap(&mut rt, "keybar-opt");
    assert_eq!(
        rt.state.ios().unwrap().keybar.hold(Modifier::Option),
        Hold::Latched
    );
    rt.state.take_ios_requests();
    tap(&mut rt, "keybar-esc");
    let requests = rt.state.take_ios_requests();
    let [Request::Keys(presses)] = &requests[..] else {
        panic!("{requests:?}")
    };
    assert!(presses[0].event.mods.ctrl && presses[0].event.mods.alt);
    assert_eq!(
        rt.state.ios().unwrap().keybar.hold(Modifier::Ctrl),
        Hold::Off
    );
    assert_eq!(
        rt.state.ios().unwrap().keybar.hold(Modifier::Option),
        Hold::Latched
    );

    tap(&mut rt, "keybar-paste");
    assert!(matches!(
        &rt.state.take_ios_requests()[..],
        [Request::Paste(_)]
    ));

    let before = rt.presented(&key).unwrap().0;
    tap(&mut rt, "keybar-hide");
    assert!(!rt.state.ios().unwrap().keyboard);
    assert!(rt.find("keybar").is_none(), "Hide takes the key bar away");
    // The host gives the keyboard's rows back once the app stops asking for it.
    rt.set_keyboard_inset(0.0);
    frames(&mut rt, 3);
    assert!(rt.presented(&key).unwrap().0[3] > before[3]);
}

#[test]
fn the_keyboard_put_away_by_the_system_stays_away() {
    let (mut rt, _) = runtime("dismiss");
    let key = focused_pane_key(&rt);
    tap(&mut rt, &key);
    assert!(rt.state.wants_soft_keyboard(rt.presented_focus_key()));
    rt.state
        .ios_keyboard_dismissed(rt.presented_focus_key().map(str::to_owned).as_deref());
    assert!(!rt.state.wants_soft_keyboard(rt.presented_focus_key()));
}

#[test]
fn a_long_press_selects_with_handles_and_the_edit_menu_copies() {
    use herdr_frontend::ios::Request;
    let (mut rt, _) = runtime("select");
    let key = focused_pane_key(&rt);
    let (x, y) = rt.find(&key).unwrap();
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for _ in 0..50 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    rt.touch(1, TouchPhase::Ended, x, y, 0.9);
    rt.state.settle();
    frames(&mut rt, 3);
    let ios = rt.state.ios().unwrap();
    assert!(ios.selection.is_some(), "the long press selected");
    assert!(!ios.keyboard, "a long press isn't a tap");
    assert!(rt.find("ios-edit-menu").is_some());
    assert!(rt.find("ios-handle-start").is_some() && rt.find("ios-handle-end").is_some());
    assert!(rt.find("menu").is_none(), "no desktop right-click menu");

    // The handles' bars stand on the highlight's edges: the start's on its first cell's left,
    // the end's on its last cell's right.
    let ends = rt
        .state
        .ios_selection_ends(&pane_of(&key))
        .expect("a selection");
    let pane_x = rt.presented(&key).unwrap().0[0];
    let bar_x = |k: &str| {
        let r = rt.presented(k).unwrap_or_else(|| panic!("no {k}")).0;
        r[0] + r[2] / 2.0
    };
    let start = bar_x("ios-handle-start-bar");
    let end = bar_x("ios-handle-end-bar");
    assert!(
        (start - (pane_x + ends.start.0)).abs() < 1.5,
        "start bar {start}, highlight {}",
        pane_x + ends.start.0
    );
    assert!(
        (end - (pane_x + ends.end.0)).abs() < 1.5,
        "end bar {end}, highlight {}",
        pane_x + ends.end.0
    );

    rt.state.take_ios_requests();
    tap(&mut rt, "ios-edit-copy");
    rt.state.settle();
    frames(&mut rt, 2);
    let requests = rt.state.take_ios_requests();
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, Request::Copy(t) if !t.is_empty())),
        "{requests:?}"
    );
    assert!(rt.state.ios().unwrap().selection.is_none());
    assert!(rt.find("ios-edit-menu").is_none());
}

/// Going to the background lets the core go without waiting for a connect under way, which can
/// take its whole timeout (an SSH dial to a sleeping machine): iOS ends an app that takes seconds.
#[cfg(unix)]
#[test]
fn letting_the_core_go_never_waits_for_a_connect_under_way() {
    use herdr_client::{HcCommand, Transport};
    use herdr_frontend::link::{Link, Live};
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("close");
    let hc = dir.join("hc");
    // An `hc connect` that never answers hello.
    std::fs::write(&hc, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&hc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut live = Live::new(Transport::Hc(HcCommand::new(&hc)));
    live.start(std::sync::Arc::new(|| {}));
    std::thread::sleep(std::time::Duration::from_millis(300));
    let started = std::time::Instant::now();
    let mut s = State::default();
    s.connect(Box::new(live));
    s.disconnect("in the background");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "waited {:?}",
        started.elapsed()
    );
}

#[test]
fn a_short_tap_on_a_terminal_tracking_the_mouse_is_a_click_at_that_cell() {
    use herdr_frontend::link::Out;
    let (mut rt, fake, _) = runtime_with_core("tap-click");
    // `t1`, the focused pane's terminal, reset to a shell that turns on SGR mouse reports.
    fake.output("t1", b"\x1bc$ \x1b[?1000h\x1b[?1006h");
    frames(&mut rt, 3);
    let grid = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("screen") && e.path.contains("pane-pn-1/"))
        .expect("t1's grid");
    let (w, h) = rt.state.face(2.0).cell_pt();
    // The middle of column 4, row 2 (1-based 5;3 in the report).
    let (x, y) = (grid.rect[0] + 4.5 * w, grid.rect[1] + 2.5 * h);
    let from = fake.sent_to("t1").len();
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.touch(1, TouchPhase::Ended, x, y, 0.08);
    frames(&mut rt, 3);
    rt.state.settle();
    let sent: Vec<u8> = fake.sent_to("t1")[from..]
        .iter()
        .filter_map(|o| match o {
            Out::Input(bytes) => Some(bytes.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(String::from_utf8(sent).unwrap(), "\x1b[<0;5;3M\x1b[<0;5;3m");
    assert!(
        rt.state.ios().unwrap().keyboard,
        "the tap still brings up the keyboard"
    );

    // A program that leaves the mouse hears nothing from a tap.
    fake.output("t1", b"\x1b[?1000l");
    frames(&mut rt, 3);
    let from = fake.sent_to("t1").len();
    rt.touch(2, TouchPhase::Started, x, y, 1.0);
    rt.touch(2, TouchPhase::Ended, x, y, 1.08);
    frames(&mut rt, 3);
    assert!(
        fake.sent_to("t1")[from..]
            .iter()
            .all(|o| !matches!(o, Out::Input(_))),
        "{:?}",
        &fake.sent_to("t1")[from..]
    );
}

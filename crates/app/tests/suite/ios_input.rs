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
use rune::{Env, Key, KeyEvent, Mods, Runtime, TouchPhase};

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
    runtime_at(name, PAD)
}

/// [`runtime_with_core`] on a screen `size` points (an iPad in portrait, say).
fn runtime_at(
    name: &str,
    size: (f32, f32),
) -> (Runtime<State>, herdr_frontend::link::Fake, PathBuf) {
    runtime_on(name, size, fixtures::demo_core())
}

/// [`runtime_at`] on the core `fake`.
fn runtime_on(
    name: &str,
    size: (f32, f32),
    fake: herdr_frontend::link::Fake,
) -> (Runtime<State>, herdr_frontend::link::Fake, PathBuf) {
    // An iPad, unless it's narrower than the narrowest iPad.
    let device = if size.0.min(size.1) < 700.0 {
        Device::Phone
    } else {
        Device::Pad
    };
    let dir = scratch(name);
    let mut rt = app().headless_runtime(size, Env::new(true, 2.0));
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
        .set_ios(Ios::new(device, machines, AppKey::default()));
    rt.state.window_sized(size.0, size.1);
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

/// A key bar modifier shows the which-key popup at once (`docs/keys.md` "Which key"): ⌃G armed
/// lists ctrl-g's next keys (with ctrl armed too, those held with ctrl), ctrl armed or latched its
/// own; the key that spends it, or a tap that turns it off, closes it.
#[test]
fn an_armed_key_bar_modifier_shows_the_which_key_popup_at_once() {
    let (mut rt, _) = runtime("keybar-which-key");
    let key = focused_pane_key(&rt);
    tap(&mut rt, &key);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    let title = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("which-key-title") && !e.exiting)
            .and_then(|e| e.text)
    };
    assert_eq!(title(&rt), None);
    tap(&mut rt, "keybar-prefix");
    assert_eq!(title(&rt).as_deref(), Some("ctrl-g"));
    // A second tap later turns it off, and the popup goes.
    rt.state
        .ios_tap_modifier(herdr_frontend::ios::Modifier::Prefix, 10.0);
    frames(&mut rt, 1);
    assert_eq!(title(&rt), None);
    tap(&mut rt, "keybar-ctrl");
    assert_eq!(title(&rt).as_deref(), Some("ctrl"));
    // The key it applies to spends it.
    tap(&mut rt, "keybar-esc");
    assert_eq!(title(&rt), None);
    // ⌃G and ctrl together: the keys after ctrl-g held with ctrl, which `s` there sends.
    tap(&mut rt, "keybar-prefix");
    tap(&mut rt, "keybar-ctrl");
    assert_eq!(title(&rt).as_deref(), Some("ctrl-g ctrl"));
    let row_s = rt.elements().into_iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("which-key-label-"))
            && e.text.as_deref() == Some("New space in a picked folder")
    });
    assert!(row_s, "s: ctrl-g ctrl-s");
    tap(&mut rt, "keybar-esc");
    assert_eq!(title(&rt), None);
    // A hardware keyboard hides the bar, and its armed modifiers no longer apply: no popup.
    tap(&mut rt, "keybar-ctrl");
    assert_eq!(title(&rt).as_deref(), Some("ctrl"));
    rt.state.ios_hardware_keyboard(true);
    frames(&mut rt, 2);
    assert_eq!(title(&rt), None);
    rt.state.ios_hardware_keyboard(false);
    frames(&mut rt, 2);
    assert_eq!(
        title(&rt).as_deref(),
        Some("ctrl"),
        "back with the bar, as it was"
    );
    tap(&mut rt, "keybar-esc");
    // Shift alone shows nothing.
    tap(&mut rt, "keybar-shift");
    assert_eq!(title(&rt), None);
}

#[test]
fn the_ipad_key_bar_lights_its_modifiers_and_its_keyboard_button_puts_the_keyboard_away() {
    use herdr_frontend::ios::{Hold, Modifier, Request};
    let (mut rt, _) = runtime("keybar");
    let key = focused_pane_key(&rt);
    // Under the terminal before it asks for the keyboard, as on iPhone.
    assert!(rt.find("keybar").is_some());
    assert_eq!(label(&rt, "keybar-keyboard"), "show keyboard");
    tap(&mut rt, &key);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    assert_eq!(label(&rt, "keybar-keyboard"), "hide keyboard");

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
    // Share: the host lets the person pick photos or files for the focused terminal.
    tap(&mut rt, "keybar-share");
    let pane = rt.state.model.focused_pane().unwrap();
    let address = rt.state.model.world().address_of(&pane).map(str::to_owned);
    assert_eq!(
        rt.state.take_ios_requests(),
        [Request::Share(address.expect("its terminal"))]
    );

    let before = rt.presented(&key).unwrap().0;
    assert!(rt.find("keybar-hide").is_none(), "no Hide key of its own");
    tap(&mut rt, "keybar-keyboard");
    assert!(!rt.state.ios().unwrap().keyboard);
    // The host gives the keyboard's rows back once the app stops asking for it; the bar stays.
    rt.set_keyboard_inset(0.0);
    frames(&mut rt, 3);
    assert!(rt.presented(&key).unwrap().0[3] > before[3]);
    assert!(rt.find("keybar").is_some(), "the bar stays");
    assert_eq!(label(&rt, "keybar-keyboard"), "show keyboard");
    tap(&mut rt, "keybar-keyboard");
    assert!(rt.state.ios().unwrap().keyboard);
    assert!(rt.state.wants_soft_keyboard(rt.presented_focus_key()));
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
    let (mut rt, fake, _) = runtime_with_core("select");
    let key = focused_pane_key(&rt);
    // Every row one word, whatever the font's rows and columns: wrapping off, a run of letters
    // longer than any row.
    let pane = rt.state.model.focused_pane().unwrap();
    let address = rt.state.model.world().address_of(&pane).unwrap().to_owned();
    let mut screen = b"\x1bc\x1b[?7l".to_vec();
    for row in 1..=100 {
        screen.extend_from_slice(format!("\x1b[{row};1H{}", "w".repeat(300)).as_bytes());
    }
    fake.output(&address, &screen);
    frames(&mut rt, 3);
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
            .any(|r| matches!(r, Request::Copy(t) if !t.is_empty() && t.chars().all(|c| c == 'w'))),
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

/// The iPad mini in portrait.
const PAD_PORTRAIT: (f32, f32) = (744.0, 1133.0);

fn width(rt: &Runtime<State>, key: &str) -> f32 {
    rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0[2]
}

#[test]
fn in_ipad_landscape_the_sidebar_button_pushes_the_terminal_aside_as_ctrl_b_does() {
    let (mut rt, _, _) = runtime_at("push", PAD);
    let key = focused_pane_key(&rt);
    assert!(rt.find("sidebar").is_some());
    assert!(
        rt.find("ios-sidebar-button").is_some(),
        "the three-line button"
    );
    let beside = width(&rt, &key);
    tap(&mut rt, "ios-sidebar-button");
    assert!(rt.find("sidebar").is_none());
    assert!(
        width(&rt, &key) > beside,
        "the terminal takes the sidebar's room back"
    );
    tap(&mut rt, "ios-sidebar-button");
    assert!(rt.find("sidebar").is_some());
    assert!(
        rt.find("ios-drawer").is_none(),
        "pushed aside, not a drawer"
    );
    // A swipe to the left across it (the host's recognizer) closes it here too; one on the
    // terminal beside it doesn't.
    rt.update(|s, tx| s.ios_swiped_left(900.0, tx));
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_some());
    rt.update(|s, tx| s.ios_swiped_left(100.0, tx));
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_none());
}

#[test]
fn a_selection_handle_at_the_left_edge_drags_rather_than_opening_the_sidebar() {
    let (mut rt, fake, _) = runtime_at("edge-handle", PAD_PORTRAIT);
    rt.update(|s, tx| s.ios_sidebar(false, tx));
    fake.output("t1", b"\x1bchello world");
    frames(&mut rt, 3);
    let key = focused_pane_key(&rt);
    let grid = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("screen") && e.path.contains("pane-pn-1/"))
        .expect("t1's grid");
    let (w, h) = rt.state.face(2.0).cell_pt();
    // A long press on "hello", at the screen's left edge.
    let (x, y) = (grid.rect[0] + 1.5 * w, grid.rect[1] + 0.5 * h);
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    for _ in 0..50 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    rt.touch(1, TouchPhase::Ended, x, y, 0.9);
    rt.state.settle();
    frames(&mut rt, 3);
    let pane = pane_of(&key);
    let before = rt.state.ios_selection_ends(&pane).expect("a selection");
    // Its start handle, dragged right by three cells.
    let (hx, hy) = rt.find("ios-handle-start").unwrap();
    swipe(&mut rt, 7, (hx, hy), (3.0 * w, 0.0));
    rt.state.settle();
    frames(&mut rt, 3);
    assert!(
        rt.find("sidebar").is_none(),
        "no edge swipe while a selection is up"
    );
    let after = rt
        .state
        .ios_selection_ends(&pane)
        .expect("still a selection");
    assert!(after.start.0 > before.start.0, "{before:?} -> {after:?}");
}

#[test]
fn in_ipad_portrait_the_sidebar_is_a_drawer_over_the_terminal_which_keeps_its_size() {
    let (mut rt, _, _) = runtime_at("drawer", PAD_PORTRAIT);
    let key = focused_pane_key(&rt);
    // Start with it closed (the drawer lies over the button).
    rt.update(|s, tx| s.ios_sidebar(false, tx));
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_none());
    let alone = width(&rt, &key);

    tap(&mut rt, "ios-sidebar-button");
    assert!(rt.find("ios-drawer").is_some() && rt.find("sidebar").is_some());
    assert_eq!(
        width(&rt, &key),
        alone,
        "the terminal's size doesn't change"
    );

    // A tap beside it closes it.
    tap(&mut rt, "ios-drawer-beside");
    assert!(rt.find("sidebar").is_none());
    assert_eq!(width(&rt, &key), alone);

    // A swipe in from the left edge opens it, and a swipe to the left beside it closes it.
    let (_, y) = rt.find(&key).unwrap();
    rt.touch(3, TouchPhase::Started, 4.0, y, 0.0);
    for i in 1..=6 {
        rt.touch(
            3,
            TouchPhase::Moved,
            4.0 + 15.0 * i as f32,
            y,
            0.02 * i as f64,
        );
        frames(&mut rt, 1);
    }
    rt.touch(3, TouchPhase::Ended, 94.0, y, 0.2);
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_some(), "the edge swipe opened it");
    let (bx, by) = rt.find("ios-drawer-beside").unwrap();
    rt.touch(4, TouchPhase::Started, bx, by, 1.0);
    for i in 1..=6 {
        rt.touch(
            4,
            TouchPhase::Moved,
            bx - 15.0 * i as f32,
            by,
            1.0 + 0.02 * i as f64,
        );
        frames(&mut rt, 1);
    }
    rt.touch(4, TouchPhase::Ended, bx - 90.0, by, 1.2);
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_none(), "the swipe away closed it");
}

fn swipe(rt: &mut Runtime<State>, id: u64, from: (f32, f32), by: (f32, f32)) {
    rt.touch(id, TouchPhase::Started, from.0, from.1, 0.0);
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        rt.touch(
            id,
            TouchPhase::Moved,
            from.0 + by.0 * t,
            from.1 + by.1 * t,
            0.02 * f64::from(i),
        );
        frames(rt, 1);
    }
    rt.touch(id, TouchPhase::Ended, from.0 + by.0, from.1 + by.1, 0.2);
    frames(rt, 2);
}

#[test]
fn on_iphone_the_drawer_scrolls_and_opens_agents_and_a_swipe_across_it_closes_it() {
    let (mut rt, _, _) = runtime_on("drawer-list", (402.0, 520.0), fixtures::agents_core());
    rt.update(|s, tx| s.ios_sidebar(true, tx));
    frames(&mut rt, 3);
    assert!(rt.find("ios-drawer").is_some(), "a drawer on the iPhone");
    // Up and down scroll the list and leave the drawer open.
    let (x, y) = rt.find("ag-list").unwrap();
    swipe(&mut rt, 5, (x, y + 100.0), (0.0, -120.0));
    assert!(
        rt.find("sidebar").is_some(),
        "a vertical drag doesn't close it"
    );
    // A swipe to the left across it (the host's recognizer) closes it; one beside it on the
    // terminal, when there's no drawer, does nothing.
    rt.update(|s, tx| s.ios_swiped_left(120.0, tx));
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_none(), "the swipe across closed it");
    rt.update(|s, tx| s.ios_swiped_left(120.0, tx));
    assert!(rt.find("sidebar").is_none());

    // An agent opened from the drawer: the drawer gets out of its way.
    rt.update(|s, tx| s.ios_sidebar(true, tx));
    frames(&mut rt, 2);
    let row = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|k| k.starts_with("ag-t"))
        .expect("an agent row");
    tap(&mut rt, &row);
    assert!(
        rt.find("sidebar").is_none(),
        "opening an agent closes the drawer"
    );
}

#[test]
fn the_drawer_closes_on_any_jump_pick_and_on_a_peek() {
    let (mut rt, _, _) = runtime_on("drawer-jump", (402.0, 520.0), fixtures::agents_core());
    // A peek (a sub-agent's row) closes it.
    rt.update(|s, tx| s.ios_sidebar(true, tx));
    frames(&mut rt, 2);
    assert!(rt.find("ios-drawer").is_some());
    rt.update(|s, tx| s.act(model::Action::Peek("t11".into()), tx));
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_none(), "a peek closed it");
    rt.update(|s, tx| s.act(model::Action::ClosePeek, tx));

    // A jump key's pick closes it, whichever agent it picks.
    rt.update(|s, tx| s.ios_sidebar(true, tx));
    frames(&mut rt, 2);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    rt.key_with(
        KeyEvent {
            key: Key::Text(";".into()),
            mods: ctrl,
        },
        rune::PhysicalKeyCode::Semicolon,
        Some(';'),
    );
    frames(&mut rt, 2);
    assert!(matches!(
        rt.state.model.mode(),
        model::Mode::Popup(model::mode::PopupState::Jump(_))
    ));
    rt.key_with(
        KeyEvent {
            key: Key::Text("1".into()),
            mods: Mods::default(),
        },
        rune::PhysicalKeyCode::Digit1,
        Some('1'),
    );
    frames(&mut rt, 2);
    assert!(rt.find("sidebar").is_none(), "the jump pick closed it");

    // ctrl-; twice opens the jump bar and leaves it without a pick: the drawer stays.
    rt.update(|s, tx| s.ios_sidebar(true, tx));
    frames(&mut rt, 2);
    for _ in 0..2 {
        rt.key_with(
            KeyEvent {
                key: Key::Text(";".into()),
                mods: ctrl,
            },
            rune::PhysicalKeyCode::Semicolon,
            Some(';'),
        );
        frames(&mut rt, 2);
    }
    assert!(!matches!(
        rt.state.model.mode(),
        model::Mode::Popup(model::mode::PopupState::Jump(_))
    ));
    assert!(
        rt.find("sidebar").is_some(),
        "leaving the jump bar isn't a pick"
    );
}

#[test]
fn the_sidebar_header_has_no_title_and_opens_spaces_and_the_native_settings() {
    use herdr_frontend::ios::Request;
    let (mut rt, _, _) = runtime_at("header", PAD);
    assert!(rt.find("sidebar").is_some());
    assert!(
        rt.find("brand-title").is_none(),
        "no \"Agents\" title on iOS"
    );
    for key in [
        "ag-machines",
        "ag-sort",
        "ios-spaces-button",
        "ios-settings-button",
    ] {
        let (rect, _) = rt.presented(key).unwrap_or_else(|| panic!("no {key}"));
        assert!(rect[2] >= 44.0, "{key} is a finger's target: {rect:?}");
    }
    rt.state.take_ios_requests();
    tap(&mut rt, "ios-settings-button");
    assert!(matches!(
        &rt.state.take_ios_requests()[..],
        [Request::OpenSettings]
    ));
    tap(&mut rt, "ios-spaces-button");
    assert!(
        matches!(rt.state.model.mode(), model::Mode::Popup(_)),
        "the spaces open"
    );
}

#[test]
fn the_desktops_settings_and_machines_popups_open_the_native_settings_on_ios() {
    use herdr_frontend::ios::Request;
    let (mut rt, _, _) = runtime_at("native-popups", PAD);
    rt.state.take_ios_requests();
    rt.update(|s, tx| s.act(model::Action::Open(model::Popup::Settings), tx));
    frames(&mut rt, 2);
    assert!(!matches!(rt.state.model.mode(), model::Mode::Popup(_)));
    assert!(matches!(
        &rt.state.take_ios_requests()[..],
        [Request::OpenSettings]
    ));
    rt.update(|s, tx| s.act(model::Action::Open(model::Popup::Machines), tx));
    frames(&mut rt, 2);
    assert!(!matches!(rt.state.model.mode(), model::Mode::Popup(_)));
    assert!(matches!(
        &rt.state.take_ios_requests()[..],
        [Request::OpenMachines]
    ));
}

#[test]
fn spaces_float_in_the_middle_on_ipad_and_fill_the_iphone() {
    let (mut rt, _, _) = runtime_at("spaces-pad", PAD);
    rt.update(|s, tx| s.act(model::Action::Open(model::Popup::SpacePicker), tx));
    frames(&mut rt, 3);
    let boxed = |rt: &Runtime<State>| rt.presented("space-picker").expect("the spaces' box").0;
    let r = boxed(&rt);
    let centre = r[0] + r[2] / 2.0;
    assert!((centre - PAD.0 / 2.0).abs() < 2.0, "{r:?}");
    assert!(
        r[1] > 40.0,
        "in the middle, not hanging from the top: {r:?}"
    );
    let rows = rt.presented("space-rows").expect("the spaces' list").0;
    assert!(rows[3] > 0.0, "the list shows its rows: {rows:?}");

    let (mut rt, _, _) = runtime_at("spaces-phone", (402.0, 874.0));
    // The iPhone's status bar and home indicator.
    rt.set_safe_area([62.0, 0.0, 34.0, 0.0]);
    rt.update(|s, tx| s.act(model::Action::Open(model::Popup::SpacePicker), tx));
    frames(&mut rt, 3);
    let r = boxed(&rt);
    assert!(r[2] >= 400.0, "the iPhone's width: {r:?}");
    assert!(
        r[1] >= 62.0 && (r[1] + r[3] - (874.0 - 34.0)).abs() < 0.5,
        "inside the safe area, down to its bottom: {r:?}"
    );
    // The list grows into the box, uncapped.
    let list = rt.presented("space-rows").expect("the spaces' list").0;
    assert!(
        list[1] + list[3] > r[1] + r[3] - 30.0,
        "the list fills the box: {list:?} in {r:?}"
    );
    // Done closes it: there may be no Esc to press and nothing beside it to tap.
    tap(&mut rt, "popup-done");
    assert!(!matches!(rt.state.model.mode(), model::Mode::Popup(_)));

    // In landscape with the keyboard up, it reaches down to the keyboard, not behind it.
    let (mut rt, _, _) = runtime_at("spaces-landscape", (874.0, 402.0));
    rt.set_safe_area([0.0, 62.0, 21.0, 62.0]);
    rt.set_keyboard_inset(250.0);
    rt.update(|s, tx| s.act(model::Action::Open(model::Popup::SpacePicker), tx));
    frames(&mut rt, 3);
    let r = boxed(&rt);
    assert!(
        (r[1] + r[3] - (402.0 - 250.0)).abs() < 0.5,
        "down to the keyboard, not behind it: {r:?}"
    );
}

#[test]
fn a_narrow_drawer_row_keeps_its_ticket_off_the_workers_chip() {
    let (mut rt, _, _) = runtime_on("drawer-chips", (300.0, 874.0), fixtures::agents_core());
    rt.update(|s, tx| s.ios_sidebar(true, tx));
    frames(&mut rt, 3);
    let at = |rt: &Runtime<State>, end: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.path.ends_with(end) && !e.exiting)
            .unwrap_or_else(|| panic!("{end}"))
            .rect
    };
    let place = at(&rt, "ag-t12/body/line2/where");
    let ticket = at(&rt, "ag-t12/body/line2/where/ticket");
    let workers = at(&rt, "ag-t12/body/line2/workers");
    assert!(
        ticket[0] + ticket[2] <= workers[0] && ticket[0] + ticket[2] <= place[0] + place[2] + 0.5,
        "the ticket {ticket:?} stays in its place {place:?}, off the workers {workers:?}"
    );
}

#[test]
fn a_tap_outside_the_sidebars_menus_closes_them() {
    let (mut rt, _, _) = runtime_on("menus-tap-away", PAD, fixtures::agents_core());
    for (button, popup) in [
        ("ag-sort", model::Popup::SortMenu),
        ("ag-machines", model::Popup::AgentMachines),
    ] {
        tap(&mut rt, button);
        assert!(
            matches!(rt.state.model.mode(), model::Mode::Popup(p) if p.popup() == Some(popup)),
            "{button} opens its menu: {:?}",
            rt.state.model.mode()
        );
        // Over the terminal, far from the menu.
        rt.touch(9, TouchPhase::Started, PAD.0 - 60.0, PAD.1 - 120.0, 0.0);
        rt.touch(9, TouchPhase::Ended, PAD.0 - 60.0, PAD.1 - 120.0, 0.05);
        frames(&mut rt, 2);
        assert!(
            !matches!(rt.state.model.mode(), model::Mode::Popup(_)),
            "a tap away closes {button}'s menu"
        );
    }
}

#[test]
fn on_iphone_the_key_bar_scrolls_its_keys_and_pins_the_keyboard_button() {
    use herdr_frontend::ios::{Hold, Modifier};
    let phone = (402.0, 874.0);
    let (mut rt, _, _) = runtime_at("keybar-phone", phone);
    rt.set_safe_area([62.0, 0.0, 34.0, 0.0]);
    frames(&mut rt, 2);
    // Under the terminal with no keyboard up: the bar is there, its button brings the keyboard.
    assert!(!rt.state.ios().unwrap().keyboard);
    let bar = rt
        .presented("keybar")
        .expect("the key bar without the keyboard")
        .0;
    assert!(
        (bar[1] + bar[3] - (phone.1 - 34.0)).abs() < 0.5,
        "on the home indicator: {bar:?}"
    );
    let button = rt.presented("keybar-keyboard").unwrap().0;
    assert!(
        (button[0] + button[2] - phone.0).abs() < 8.0,
        "on the right: {button:?}"
    );
    assert_eq!(label(&rt, "keybar-keyboard"), "show keyboard");
    // With the keyboard down, the terminal runs to the bar and the bar's tray to the screen's
    // bottom edge.
    let tray = rt.presented("keybar-tray").unwrap().0;
    assert!((tray[1] + tray[3] - phone.1).abs() < 0.5, "{tray:?}");
    tap(&mut rt, "keybar-keyboard");
    assert!(rt.state.ios().unwrap().keyboard);
    assert!(rt.state.wants_soft_keyboard(rt.presented_focus_key()));

    // The keys don't fit: the strip scrolls with a swipe, and the swipe presses nothing.
    rt.set_keyboard_inset(336.0);
    frames(&mut rt, 2);
    // Paste and the keyboard button are icons; the button's a down arrow now.
    assert_eq!(label(&rt, "keybar-keyboard"), "hide keyboard");
    for k in ["keybar-paste", "keybar-keyboard"] {
        assert!(no_text_under(&rt, k), "{k} is an icon");
    }
    let strip = rt.presented("keybar-keys").unwrap().0;
    let paste = rt.presented("keybar-paste").unwrap().0;
    let fixed = rt.presented("keybar-fixed").unwrap().0;
    assert!(
        paste[0] + paste[2] > strip[0] + strip[2],
        "paste starts off the strip: {paste:?} past {strip:?}"
    );
    assert!(
        strip[0] + strip[2] <= fixed[0] + 0.5,
        "the strip stops at the pinned button"
    );
    rt.state.take_ios_requests();
    let y = strip[1] + strip[3] / 2.0;
    swipe(&mut rt, 7, (strip[0] + 240.0, y), (-220.0, 0.0));
    frames(&mut rt, 30);
    let moved = rt.presented("keybar-paste").unwrap().0;
    assert!(
        moved[0] < paste[0] - 50.0,
        "the keys scrolled: {paste:?} → {moved:?}"
    );
    assert!(
        moved[0] + moved[2] <= fixed[0] + 0.5,
        "paste in view: {moved:?}"
    );
    assert_eq!(
        rt.presented("keybar-fixed").unwrap().0,
        fixed,
        "the button stays put"
    );
    assert!(
        rt.state.take_ios_requests().is_empty(),
        "the swipe sent no key"
    );
    for m in Modifier::ALL {
        assert_eq!(rt.state.ios().unwrap().keybar.hold(m), Hold::Off);
    }

    // The button puts the keyboard away and the bar stays, usable.
    tap(&mut rt, "keybar-keyboard");
    assert!(!rt.state.ios().unwrap().keyboard);
    rt.set_keyboard_inset(0.0);
    frames(&mut rt, 2);
    assert!(
        rt.find("keybar").is_some(),
        "the bar stays without the keyboard"
    );
    tap(&mut rt, "keybar-paste");
    assert!(matches!(
        &rt.state.take_ios_requests()[..],
        [herdr_frontend::ios::Request::Paste(_)]
    ));
}

/// The accessibility label of the element keyed `key`.
fn label(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
        .unwrap_or_else(|| panic!("no label on {key}"))
}

/// Whether nothing under the element keyed `key` draws text (it's an icon).
fn no_text_under(rt: &Runtime<State>, key: &str) -> bool {
    let path = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key}"))
        .path;
    rt.elements()
        .into_iter()
        .filter(|e| e.path.starts_with(&path))
        .all(|e| e.text.as_deref().is_none_or(str::is_empty))
}

#[test]
fn with_the_keyboard_down_the_ipad_key_bar_runs_into_the_bottom_inset() {
    let (mut rt, _) = runtime("bottom-inset");
    rt.set_safe_area([24.0, 0.0, 20.0, 0.0]);
    frames(&mut rt, 2);
    // The terminal runs to the bar, the bar's tray to the screen's bottom edge, and its keys
    // stay above the home indicator.
    let content = rt.presented("ios-content").unwrap().0;
    let bar = rt.presented("keybar").unwrap().0;
    let tray = rt.presented("keybar-tray").unwrap().0;
    assert!(
        (content[1] + content[3] - tray[1]).abs() < 0.5,
        "down to the bar: {content:?} {tray:?}"
    );
    assert!((tray[1] + tray[3] - PAD.1).abs() < 0.5, "{tray:?}");
    assert!((bar[1] + bar[3] - (PAD.1 - 20.0)).abs() < 0.5, "{bar:?}");
    // With the keyboard up, the bar sits on it, its keyboard button a down arrow.
    let key = focused_pane_key(&rt);
    tap(&mut rt, &key);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    let bar = rt.presented("keybar").unwrap().0;
    assert!((bar[1] + bar[3] - (PAD.1 - 300.0)).abs() < 0.5, "{bar:?}");
    assert_eq!(label(&rt, "keybar-keyboard"), "hide keyboard");
    assert!(no_text_under(&rt, "keybar-keyboard") && no_text_under(&rt, "keybar-paste"));
}

#[test]
fn a_long_press_selection_leaves_the_keyboard_up() {
    let (mut rt, _) = runtime("select-keyboard");
    let key = focused_pane_key(&rt);
    tap(&mut rt, &key);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    assert!(rt.state.ios().unwrap().keyboard);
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
    assert!(
        ios.keyboard,
        "the keyboard stays up: only the keyboard button puts it away"
    );
    assert!(rt.state.wants_soft_keyboard(rt.presented_focus_key()));
}

#[test]
fn on_iphone_a_toast_stands_above_the_key_bar() {
    use model::{Level, Toast};
    let phone = (402.0, 874.0);
    let (mut rt, _, _) = runtime_at("toast-phone", phone);
    rt.set_safe_area([62.0, 0.0, 34.0, 0.0]);
    rt.update(|s, _| s.toast(Toast::new(Level::Success, "Copied", "hello")));
    frames(&mut rt, 2);
    let toasts = rt.presented("toasts").expect("the toast").0;
    let bar = rt.presented("keybar").unwrap().0;
    assert!(
        toasts[1] + toasts[3] <= bar[1],
        "the toast {toasts:?} clears the key bar {bar:?}"
    );
    // And with the keyboard up, it clears the bar on the keyboard.
    tap(&mut rt, "keybar-keyboard");
    rt.set_keyboard_inset(336.0);
    frames(&mut rt, 2);
    let toasts = rt.presented("toasts").unwrap().0;
    let bar = rt.presented("keybar").unwrap().0;
    assert!(toasts[1] + toasts[3] <= bar[1], "{toasts:?} over {bar:?}");
}

/// How far the tab strip has scrolled its pills to the left.
fn strip_scrolled(rt: &Runtime<State>) -> f32 {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("tab-pills"))
        .expect("the pills")
        .scrolled[0]
}

fn shown_tab(rt: &Runtime<State>) -> String {
    rt.state.model.shown_tab().expect("a shown tab").id.clone()
}

/// A finger dragged `by` points sideways from `from`, held still, then lifted: no fling.
fn drag_still(rt: &mut Runtime<State>, from: (f32, f32), by: f32) {
    touch_now(rt, 7, TouchPhase::Started, from.0, from.1);
    for i in 1..=4 {
        let x = from.0 + by * i as f32 / 4.0;
        touch_now(rt, 7, TouchPhase::Moved, x, from.1);
    }
    frames(rt, 1);
    hold(rt, 0.2);
    touch_now(rt, 7, TouchPhase::Ended, from.0 + by, from.1);
    frames(rt, 2);
}

/// The tab strip on an iPad and an iPhone, its tabs more than it fits: a finger's swipe across
/// the pills scrolls them, from a pill or between two, and the sidebar button at its start stays
/// put; a tap still shows a tab, whole.
#[test]
fn a_finger_swipe_scrolls_the_tab_strip_and_the_sidebar_button_stays() {
    for (name, size) in [("strip-pad", PAD), ("strip-phone", (402.0, 874.0))] {
        let (mut rt, _, _) = runtime_on(name, size, fixtures::many_tabs_core());
        // The iPhone's drawer out of the way.
        rt.update(|s, tx| s.ios_sidebar(false, tx));
        frames(&mut rt, 2);
        assert!(rt.find("ios-drawer").is_none());
        let button = rt.presented("ios-sidebar-button").expect("the button").0;
        let strip = rt.presented("tab-scroll").expect("the strip").0;
        assert!(
            strip[0] >= button[0] + button[2],
            "{name}: the button is before the strip"
        );
        let (x, y) = rt.find("tab-tb-02").unwrap();
        drag_still(&mut rt, (x, y), -120.0);
        let after = strip_scrolled(&rt);
        assert!(after > 100.0, "{name}: from a pill, {after}");
        assert_eq!(shown_tab(&rt), "tb-01", "{name}: the swipe shows no tab");
        assert!(
            !matches!(rt.state.model.mode(), model::Mode::Popup(_)),
            "{name}: and opens no menu"
        );
        assert_eq!(
            rt.presented("ios-sidebar-button").unwrap().0,
            button,
            "{name}: the button stays"
        );
        // Between two pills, the strip itself.
        // The gap after the first pill that ends inside the strip.
        let gap = |rt: &Runtime<State>| {
            (1..=20)
                .map(|i| rt.presented(&format!("tab-tb-{i:02}")).unwrap().0)
                .map(|a| (a[0] + a[2] + 1.5, a[1] + a[3] / 2.0))
                .find(|&(x, _)| x > strip[0] + 20.0 && x < strip[0] + strip[2] - 20.0)
                .expect("a gap in view")
        };
        let from = gap(&rt);
        drag_still(&mut rt, from, 60.0);
        assert!(strip_scrolled(&rt) < after - 50.0, "{name}: between pills");
        // A tap on a pill cut off at the strip's start shows it, whole.
        let from = gap(&rt);
        drag_still(&mut rt, from, -150.0);
        let cut = (1..=20)
            .map(|i| format!("tab-tb-{i:02}"))
            .find(|k| {
                let r = rt.presented(k).unwrap().0;
                r[0] < strip[0] && r[0] + r[2] > strip[0] + 12.0
            })
            .unwrap_or_else(|| panic!("{name}: a pill cut off at the start"));
        let r = rt.presented(&cut).unwrap().0;
        let (tx, ty) = (strip[0] + 6.0, r[1] + r[3] / 2.0);
        rt.touch(8, TouchPhase::Started, tx, ty, 1.0);
        rt.touch(8, TouchPhase::Ended, tx, ty, 1.05);
        frames(&mut rt, 1);
        assert_eq!(
            format!("tab-{}", shown_tab(&rt)),
            cut,
            "{name}: the tap shows it"
        );
        let r = rt.presented(&cut).unwrap().0;
        assert!(r[0] >= strip[0] - 0.5, "{name}: whole, {r:?}");
    }
}

/// The tabs of the first space in the core's document, in order.
fn tab_order(fake: &herdr_frontend::link::Fake) -> Vec<String> {
    let doc = fake.core().docs[&None].0.clone();
    doc["spaces"][0]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap().to_owned())
        .collect()
}

/// Frames for `seconds` of the runtime's clock, a finger held still meanwhile.
fn hold(rt: &mut Runtime<State>, seconds: f32) {
    for _ in 0..(seconds * 60.0).ceil() as usize {
        rt.frame(1.0 / 60.0);
    }
}

/// A double tap on a pill renames its tab; a hold let go where it landed opens its menu there.
#[test]
fn a_double_tap_on_a_pill_renames_and_a_hold_let_go_opens_the_tab_menu() {
    let (mut rt, _, _) = runtime_on("pill-taps", PAD, fixtures::many_tabs_core());
    let (x, y) = rt.find("tab-tb-02").unwrap();
    for (i, t) in [(1, 0.0), (2, 0.15)] {
        rt.touch(i, TouchPhase::Started, x, y, t);
        rt.touch(i, TouchPhase::Ended, x, y, t + 0.05);
        frames(&mut rt, 1);
    }
    frames(&mut rt, 1);
    assert!(matches!(
        rt.state.model.mode(),
        model::Mode::Popup(model::PopupState::Prompt(p))
            if p.rename == model::mode::Rename::Tab("tb-02".into())
    ));
    rt.state
        .step(0.0, model::Action::Popup(model::PopupAction::Close));
    frames(&mut rt, 1);
    let (x, y) = rt.find("tab-tb-03").unwrap();
    rt.touch(3, TouchPhase::Started, x, y, 2.0);
    hold(&mut rt, 0.3);
    assert!(
        !matches!(rt.state.model.mode(), model::Mode::Popup(_)),
        "not while it's held"
    );
    hold(&mut rt, 0.3);
    rt.touch(3, TouchPhase::Ended, x, y, 2.8);
    frames(&mut rt, 2);
    assert!(matches!(
        rt.state.model.mode(),
        model::Mode::Popup(model::PopupState::Menu(m))
            if m.target == model::MenuTarget::Tab("tb-03".into())
    ));
    assert_eq!(rt.state.menu_at, Some((x, y)), "where the finger was");
    assert_eq!(
        shown_tab(&rt),
        "tb-02",
        "the double tap's; a hold shows none"
    );
}

/// A hold on a pill, then a move, drags the tab: let go over another pill, it takes that one's
/// place, and the strip doesn't scroll. Let go where no pill is, nothing moves.
#[test]
fn a_hold_then_a_drag_on_a_pill_moves_the_tab() {
    let (mut rt, fake, _) = runtime_on("pill-drag", PAD, fixtures::many_tabs_core());
    let (x0, y0) = rt.find("tab-tb-02").unwrap();
    let (x1, y1) = rt.find("tab-tb-04").unwrap();
    rt.touch(1, TouchPhase::Started, x0, y0, 0.0);
    hold(&mut rt, 0.6);
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        rt.touch(
            1,
            TouchPhase::Moved,
            x0 + (x1 - x0) * t,
            y0 + (y1 - y0) * t,
            0.6 + 0.02 * f64::from(i),
        );
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        strip_scrolled(&rt),
        0.0,
        "a held tab drags, the strip stays"
    );
    rt.touch(1, TouchPhase::Ended, x1, y1, 0.8);
    frames(&mut rt, 3);
    rt.state.settle();
    let order = tab_order(&fake);
    assert_eq!(
        &order[..4],
        ["tb-01", "tb-03", "tb-04", "tb-02"],
        "tb-04's place"
    );
    assert_eq!(shown_tab(&rt), "tb-01", "moving shows nothing new");
    assert!(
        !matches!(rt.state.model.mode(), model::Mode::Popup(_)),
        "and opens no menu"
    );
    // Dragged off the strip and let go there: nothing moves.
    let (x, y) = rt.find("tab-tb-03").unwrap();
    rt.touch(2, TouchPhase::Started, x, y, 2.0);
    hold(&mut rt, 0.6);
    rt.touch(2, TouchPhase::Moved, x, y + 300.0, 2.7);
    rt.frame(1.0 / 60.0);
    rt.touch(2, TouchPhase::Ended, x, y + 300.0, 2.8);
    frames(&mut rt, 3);
    rt.state.settle();
    assert_eq!(tab_order(&fake), order);
}

/// The iPad's pointer (a trackpad or a mouse) drags a tab to another pill's place at once, as
/// on the desktop, and a click shows one.
#[test]
fn the_ipad_pointer_drags_a_tab_to_another_place_as_on_the_desktop() {
    let (mut rt, fake, _) = runtime_on("pill-pointer", PAD, fixtures::many_tabs_core());
    let (x0, y0) = rt.find("tab-tb-02").unwrap();
    let (x1, y1) = rt.find("tab-tb-04").unwrap();
    // As the host does for the pointer's touches.
    rt.state.ios_finger(false);
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.frame(1.0 / 60.0);
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        rt.pointer_move(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x1, y1);
    frames(&mut rt, 3);
    rt.state.settle();
    assert_eq!(&tab_order(&fake)[..4], ["tb-01", "tb-03", "tb-04", "tb-02"]);
    let (x, y) = rt.find("tab-tb-05").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    frames(&mut rt, 2);
    assert_eq!(shown_tab(&rt), "tb-05");
}

/// The runtime's clock: the time a touch at this frame carries.
fn clock(rt: &mut Runtime<State>) -> f64 {
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    now
}

/// A touch now, on the runtime's clock.
fn touch_now(rt: &mut Runtime<State>, id: u64, phase: TouchPhase, x: f32, y: f32) {
    let t = clock(rt);
    rt.touch(id, phase, x, y, t);
}

/// A quick swipe of `by` points from `from`, a move each frame, let go while still moving; then
/// a second of frames for any coast. How far the strip scrolled when the finger let go, and
/// once it came to rest.
fn fling(rt: &mut Runtime<State>, id: u64, from: (f32, f32), by: f32) -> (f32, f32) {
    let t = clock(rt);
    rt.touch(id, TouchPhase::Started, from.0, from.1, t);
    rt.frame(1.0 / 60.0);
    for i in 1..=6 {
        let x = from.0 + by * i as f32 / 6.0;
        touch_now(rt, id, TouchPhase::Moved, x, from.1);
        rt.frame(1.0 / 60.0);
    }
    let lifted = strip_scrolled(rt);
    touch_now(rt, id, TouchPhase::Ended, from.0 + by, from.1);
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
    (lifted, strip_scrolled(rt))
}

/// A swipe that starts on a pill flings the strip on after the finger lifts, as one that starts
/// between two pills does with Rune's own touch pan, and to the same place; a finger landing
/// on the coasting strip stops it.
#[test]
fn a_swipe_flings_the_strip_on_alike_from_a_pill_or_between_two() {
    let (mut rt, _, _) = runtime_on("strip-fling", PAD, fixtures::many_tabs_core());
    let strip = rt.presented("tab-scroll").expect("the strip").0;
    let y = strip[1] + strip[3] / 2.0;
    // Between tb-03 and tb-04, and on tb-04 itself, at the same place on the screen.
    let gap = {
        let a = rt.presented("tab-tb-03").unwrap().0;
        a[0] + a[2] + 1.5
    };
    let (lifted, rest) = fling(&mut rt, 1, (gap, y), -120.0);
    assert!(
        rest > lifted + 20.0,
        "between pills it coasts on: {lifted} then {rest}"
    );
    // Back to the start; the same swipe from a pill.
    rt.update(|s, tx| {
        s.wheel.scroll_to(
            herdr_frontend::view::tabs::SCROLL,
            herdr_frontend::view::wheel::Axis::X,
            0.0,
            tx,
        );
    });
    frames(&mut rt, 2);
    assert_eq!(strip_scrolled(&rt), 0.0);
    let on = rt.presented("tab-tb-04").unwrap().0;
    let (pill_lifted, pill_rest) = fling(&mut rt, 2, (on[0] + 6.0, y), -120.0);
    assert!(
        pill_rest > pill_lifted + 20.0,
        "from a pill it coasts on too: {pill_lifted} then {pill_rest}"
    );
    assert!(
        (pill_rest - rest).abs() <= 0.05 * rest,
        "to the same place: {pill_rest} from a pill, {rest} between"
    );
    assert_eq!(shown_tab(&rt), "tb-01", "a swipe shows no tab");

    // A finger landing on the strip as it coasts catches it.
    rt.update(|s, tx| {
        s.wheel.scroll_to(
            herdr_frontend::view::tabs::SCROLL,
            herdr_frontend::view::wheel::Axis::X,
            0.0,
            tx,
        );
    });
    frames(&mut rt, 2);
    let t = clock(&mut rt);
    let x = on[0] + 6.0;
    rt.touch(3, TouchPhase::Started, x, y, t);
    rt.frame(1.0 / 60.0);
    for i in 1..=6 {
        touch_now(&mut rt, 3, TouchPhase::Moved, x - 20.0 * i as f32, y);
        rt.frame(1.0 / 60.0);
    }
    touch_now(&mut rt, 3, TouchPhase::Ended, x - 120.0, y);
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    let (cx, cy) = rt.find("tab-scroll").unwrap();
    touch_now(&mut rt, 4, TouchPhase::Started, cx, cy);
    rt.frame(1.0 / 60.0);
    let caught = strip_scrolled(&rt);
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(strip_scrolled(&rt), caught, "caught where it was");
    touch_now(&mut rt, 4, TouchPhase::Ended, cx, cy);
    frames(&mut rt, 2);
}

#[test]
fn every_terminal_is_on_another_machine_so_a_pasted_file_is_sent_there() {
    use herdr_frontend::link::Upload;
    let (mut rt, fake, _) = runtime_with_core("send");
    let content = rune::ClipboardContent::default().with_files([PathBuf::from("/tmp/shot.png")]);
    rt.update(|s: &mut State, _| {
        // The core's own terminals too: they run on the Mac, not on this iPad.
        assert!(!s.on_this_device("t1"));
        s.paste_content("t1", &content);
    });
    frames(&mut rt, 3);
    assert_eq!(
        fake.core().puts,
        [(
            "t1".to_owned(),
            vec![Upload::File(PathBuf::from("/tmp/shot.png"))]
        )]
    );
    // An image alone goes as a PNG of its own, never as Ctrl+V for the Mac's clipboard.
    let png = rune::ClipboardImage::from_rgba(1, 1, &[255, 0, 0, 255]).unwrap();
    rt.update(|s: &mut State, _| {
        s.paste_content("t1", &rune::ClipboardContent::default().with_image(png))
    });
    frames(&mut rt, 3);
    assert_eq!(fake.core().puts.len(), 2);
}

#[test]
fn what_the_host_read_from_the_clipboard_is_sent_and_its_paths_pasted() {
    use herdr_frontend::ios::Request;
    use herdr_frontend::link::Upload;
    use model::{Action, TerminalAction};
    let (mut rt, fake, _) = runtime_with_core("ios-send");
    // "Paste an image" asks the host for the clipboard's image, not its text.
    rt.update(|s: &mut State, tx| {
        s.step(tx.clock(), Action::Terminal(TerminalAction::PasteImage));
    });
    frames(&mut rt, 1);
    let address = match &rt.state.take_ios_requests()[..] {
        [Request::PasteImage(address)] => address.clone(),
        other => panic!("{other:?}"),
    };
    let photo = Upload::Bytes {
        name: "IMG_0042.jpg".into(),
        data: vec![1, 2, 3].into(),
    };
    rt.update(|s: &mut State, tx| s.ios_send(&address, vec![photo.clone()], tx));
    frames(&mut rt, 3);
    assert_eq!(fake.core().puts, [(address.clone(), vec![photo])]);
    let typed: Vec<u8> = fake
        .sent_to(&address)
        .iter()
        .filter_map(|o| match o {
            herdr_frontend::link::Out::Input(bytes) => Some(bytes.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let typed = String::from_utf8(typed).unwrap();
    assert!(typed.contains("/there/IMG_0042.jpg "), "{typed:?}");
}

#[test]
fn going_to_the_background_ends_an_upload_under_way_and_says_so() {
    use herdr_frontend::link::Upload;
    let (mut rt, fake, _) = runtime_with_core("send-background");
    fake.core().hold_puts = true;
    let upload = Upload::Bytes {
        name: "shot.png".into(),
        data: vec![7u8; 2 << 20].into(),
    };
    rt.update(|s: &mut State, tx| s.ios_send("t1", vec![upload], tx));
    frames(&mut rt, 40);
    let titles = |rt: &Runtime<State>| -> Vec<(String, String)> {
        rt.state
            .toasts
            .shown
            .iter()
            .map(|t| (t.toast.title.clone(), t.toast.body.clone()))
            .collect()
    };
    assert_eq!(
        titles(&rt),
        [(
            "Sending shot.png to MacBook".to_owned(),
            "1.0 of 2.0 MB".to_owned()
        )]
    );
    // The core is let go, so no answer will come: the sending toast goes, and the file is
    // reported as not sent.
    rt.state.disconnect("in the background");
    // Nothing draws in the background: the next frame comes once the app is back, well after
    // a toast's 8 s, and the failure still shows then.
    rt.invalidate();
    rt.frame(30.0);
    frames(&mut rt, 2);
    assert_eq!(
        titles(&rt),
        [(
            "Couldn't send shot.png to MacBook".to_owned(),
            "The app went to the background before it was sent".to_owned()
        )]
    );
}

/// What `address`'s terminal was sent since `from`: its typed input as text, and its FOCUS frames.
fn typed_and_focus(
    fake: &herdr_frontend::link::Fake,
    address: &str,
    from: usize,
) -> (String, Vec<bool>) {
    use herdr_frontend::link::Out;
    let mut typed = Vec::new();
    let mut focus = Vec::new();
    for out in &fake.sent_to(address)[from..] {
        match out {
            Out::Input(bytes) => typed.extend_from_slice(bytes),
            Out::Focus(gained) => focus.push(*gained),
            _ => {}
        }
    }
    (String::from_utf8_lossy(&typed).into_owned(), focus)
}

/// A quick app switch keeps the core (`docs/ios.md` "In the background"): every pane detaches at
/// once, the one in use telling the core it lost focus first, so the size goes back to the
/// desktop; none attaches while the app is away, however often the state is pumped; back, they
/// attach again over the same connection, with no new handshake or snapshot.
#[test]
fn a_quick_switch_detaches_the_panes_and_reattaches_them_over_the_same_core() {
    let (mut rt, fake, _) = runtime_with_core("quick-switch");
    rt.update(|s: &mut State, tx| State::on_focus(s, true, tx));
    frames(&mut rt, 3);
    rt.state.settle();
    let attached: Vec<String> = rt
        .state
        .viewers
        .iter()
        .filter(|(_, v)| v.attach == herdr_frontend::state::Attach::Attached)
        .map(|(a, _)| a.clone())
        .collect();
    assert!(attached.contains(&"t1".to_owned()), "{attached:?}");
    let (_, focus) = typed_and_focus(&fake, "t1", 0);
    assert_eq!(focus.last(), Some(&true));
    let sent_before = fake.sent_to("t1").len();
    let attaches_before = fake.core().attaches.len();

    rt.update(|s: &mut State, tx| State::on_focus(s, false, tx));
    rt.state.pause();
    let mut detached = fake.core().detached.clone();
    detached.sort();
    let mut want = attached.clone();
    want.sort();
    assert_eq!(detached, want);
    let (_, focus) = typed_and_focus(&fake, "t1", sent_before);
    assert_eq!(focus, [false]);
    frames(&mut rt, 5);
    assert_eq!(
        fake.core().attaches.len(),
        attaches_before,
        "none attaches while away"
    );

    rt.state.resume();
    rt.update(|s: &mut State, tx| State::on_focus(s, true, tx));
    frames(&mut rt, 3);
    rt.state.settle();
    let core = fake.core();
    let again: Vec<&str> = core.attaches[attaches_before..]
        .iter()
        .map(|a| a.terminal.as_str())
        .collect();
    assert_eq!(again.len(), attached.len(), "{again:?}");
    assert!(core.attaches[attaches_before..].iter().all(|a| a.resumed));
    drop(core);
    assert_eq!(rt.state.status, herdr_frontend::state::Status::Connected);
    let (_, focus) = typed_and_focus(&fake, "t1", sent_before);
    assert_eq!(focus.last(), Some(&true), "the pane in use has focus again");
}

/// An upload under way when the app goes away carries on over the kept core. Its paths land
/// while the pane is detached, so the paste waits for the pane to attach again, rather than go
/// to a stream that isn't up. It's bracketed as the program asked before the switch, though
/// attaching again resets the terminal and this repaint doesn't bring the mode back.
#[test]
fn an_upload_carries_on_through_a_quick_switch_and_its_paths_paste_once_back() {
    use herdr_frontend::link::Upload;
    let (mut rt, fake, _) = runtime_with_core("quick-switch-send");
    // The shell in `t1` has bracketed paste on; the repaint on attaching again leaves it out,
    // as a repaint that hasn't got to the modes yet.
    fake.output("t1", b"\x1b[?2004h");
    frames(&mut rt, 3);
    rt.state.settle();
    let repaint = String::from_utf8_lossy(&fake.core().screens["t1"]).replace("\x1b[?2004h", "");
    fake.core()
        .screens
        .insert("t1".into(), repaint.into_bytes());
    fake.core().hold_puts = true;
    let upload = Upload::Bytes {
        name: "shot.png".into(),
        data: vec![7u8; 2 << 20].into(),
    };
    rt.update(|s: &mut State, tx| s.ios_send("t1", vec![upload], tx));
    frames(&mut rt, 40);
    let from = fake.sent_to("t1").len();
    rt.state.pause();
    fake.core().finish_puts();
    // Pumped while away: the upload is over, and its paste waits.
    frames(&mut rt, 3);
    rt.state.settle();
    assert_eq!(typed_and_focus(&fake, "t1", from).0, "");
    rt.state.resume();
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    let (typed, _) = typed_and_focus(&fake, "t1", from);
    assert!(
        typed.contains("\x1b[200~/there/shot.png \x1b[201~"),
        "{typed:?}"
    );
    // Whereas a paste made now, after attaching again reset the terminal, isn't bracketed.
    let from = fake.sent_to("t1").len();
    rt.update(|s: &mut State, tx| s.ios_pasted("t1", "later", tx));
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    assert_eq!(typed_and_focus(&fake, "t1", from).0, "later");
    assert!(
        rt.state.toasts.shown.is_empty(),
        "{:?}",
        rt.state
            .toasts
            .shown
            .iter()
            .map(|t| &t.toast.title)
            .collect::<Vec<_>>()
    );
}

/// The background task running out lets the kept core go, as today: an upload under way ends
/// as not sent, and back in front a new core connects and the panes attach to it.
#[test]
fn the_background_task_running_out_lets_the_kept_core_go() {
    use herdr_frontend::link::Upload;
    let (mut rt, fake, _) = runtime_with_core("quick-switch-expire");
    fake.core().hold_puts = true;
    let upload = Upload::Bytes {
        name: "shot.png".into(),
        data: vec![7u8; 2 << 20].into(),
    };
    rt.update(|s: &mut State, tx| s.ios_send("t1", vec![upload], tx));
    frames(&mut rt, 40);
    rt.state.pause();
    rt.state.disconnect("in the background");
    let attaches_before = fake.core().attaches.len();
    let again = fixtures::demo_core();
    rt.state.connect(Box::new(again.clone()));
    rt.state.resume();
    rt.invalidate();
    rt.frame(30.0);
    frames(&mut rt, 3);
    rt.state.settle();
    assert_eq!(fake.core().attaches.len(), attaches_before);
    assert!(again.core().attaches.iter().any(|a| a.terminal == "t1"));
    let titles: Vec<String> = rt
        .state
        .toasts
        .shown
        .iter()
        .map(|t| t.toast.title.clone())
        .collect();
    assert_eq!(titles, ["Couldn't send shot.png to MacBook"]);
}

#[test]
fn a_network_change_goes_to_the_core_link() {
    let (mut rt, fake, _) = runtime_with_core("network-change");
    rt.state.network_changed();
    assert_eq!(fake.core().network_changes, 1);
}

/// The presses the key bar or the on-screen keyboard made, sent as the host sends them
/// (`crates/ios/src/host/view.rs`, `send`): with the key they're on where it has one.
fn send_presses(rt: &mut Runtime<State>, presses: Vec<herdr_frontend::ios::Press>) {
    use rune::PhysicalKeyCode as P;
    for press in presses {
        let physical = match (&press.event.key, press.base) {
            (_, Some('a')) => Some(P::KeyA),
            (_, Some(';')) => Some(P::Semicolon),
            (Key::End, _) => Some(P::End),
            (Key::Left, _) => Some(P::ArrowLeft),
            (Key::Up, _) => Some(P::ArrowUp),
            (Key::Tab, _) => Some(P::Tab),
            (Key::Enter, _) => Some(P::Enter),
            _ => None,
        };
        match physical {
            Some(code) => rt.key_with(press.event, code, press.base),
            None => rt.key(press.event),
        }
        rt.frame(1.0 / 60.0);
    }
}

/// A key bar key tapped, and what it sent to the terminal.
fn tap_bar_key(rt: &mut Runtime<State>, key: &str) {
    use herdr_frontend::ios::Request;
    rt.state.take_ios_requests();
    tap(rt, key);
    let presses = rt
        .state
        .take_ios_requests()
        .into_iter()
        .flat_map(|r| match r {
            Request::Keys(presses) => presses,
            other => panic!("{other:?}"),
        })
        .collect();
    send_presses(rt, presses);
}

/// `text` typed on the on-screen keyboard, with the key bar's modifiers.
fn soft_type(rt: &mut Runtime<State>, key: Key) {
    let presses = rt.state.ios_typed(KeyEvent {
        key,
        mods: Mods::default(),
    });
    send_presses(rt, presses);
}

/// Shift and End sit right before the arrows, and send what the desktop sends: End, Shift+End,
/// Shift with the arrows, Tab (backtab), Return, letters and symbols and with ctrl, option and
/// cmd, encoded for the program's keyboard modes. A capital or a shifted symbol the on-screen
/// keyboard typed carries Shift as a hardware keyboard's does, which the kitty protocol hears.
#[test]
fn the_key_bars_shift_and_end_send_what_the_desktop_does() {
    use herdr_frontend::ios::{Hold, Modifier};
    let (mut rt, fake, _) = runtime_with_core("keybar-shift-end");
    let key = focused_pane_key(&rt);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    tap(&mut rt, &key);
    let pane = rt.state.model.focused_pane().unwrap();
    let address = rt
        .state
        .model
        .world()
        .address_of(&pane)
        .expect("its terminal")
        .to_owned();

    // tab, shift, end, then the arrows.
    let x = |k: &str| rt.presented(k).unwrap_or_else(|| panic!("no {k}")).0[0];
    assert!(x("keybar-tab") < x("keybar-shift"));
    assert!(x("keybar-shift") < x("keybar-end"));
    assert!(x("keybar-end") < x("keybar-left"));
    // The arrows: ← ↑ ↓ →.
    assert!(x("keybar-left") < x("keybar-up"));
    assert!(x("keybar-up") < x("keybar-down"));
    assert!(x("keybar-down") < x("keybar-right"));
    assert_eq!(label(&rt, "keybar-shift"), "shift");
    assert_eq!(label(&rt, "keybar-end"), "end");

    // A shell: the legacy encoding, normal cursor keys.
    fake.output(&address, b"\x1bc$ ");
    frames(&mut rt, 3);
    let sent = |rt: &mut Runtime<State>, f: &dyn Fn(&mut Runtime<State>)| {
        let from = fake.sent_to(&address).len();
        f(rt);
        typed_and_focus(&fake, &address, from).0
    };
    assert_eq!(sent(&mut rt, &|rt| tap_bar_key(rt, "keybar-end")), "\x1b[F");
    let shifted = |k: &'static str| {
        move |rt: &mut Runtime<State>| {
            tap(rt, "keybar-shift");
            tap_bar_key(rt, k);
        }
    };
    assert_eq!(sent(&mut rt, &shifted("keybar-end")), "\x1b[1;2F");
    assert_eq!(sent(&mut rt, &shifted("keybar-left")), "\x1b[1;2D");
    assert_eq!(sent(&mut rt, &shifted("keybar-tab")), "\x1b[Z");
    assert_eq!(
        rt.state.ios().unwrap().keybar.hold(Modifier::Shift),
        Hold::Off,
        "once is spent"
    );
    // The on-screen keyboard's letters and symbols, shifted.
    let typed_shifted = |k: &'static str| {
        move |rt: &mut Runtime<State>| {
            tap(rt, "keybar-shift");
            soft_type(rt, Key::Text(k.into()));
        }
    };
    assert_eq!(sent(&mut rt, &typed_shifted("a")), "A");
    assert_eq!(sent(&mut rt, &typed_shifted(";")), ":");
    // With ctrl and option.
    let with = |m: Modifier, k: &'static str| {
        move |rt: &mut Runtime<State>| {
            tap(rt, "keybar-shift");
            tap(rt, m.key());
            tap_bar_key(rt, k);
        }
    };
    assert_eq!(
        sent(&mut rt, &with(Modifier::Ctrl, "keybar-up")),
        "\x1b[1;6A"
    );
    assert_eq!(
        sent(&mut rt, &with(Modifier::Option, "keybar-end")),
        "\x1b[1;4F"
    );
    // Latched: every key until it's tapped again.
    tap(&mut rt, "keybar-shift");
    tap(&mut rt, "keybar-shift");
    assert_eq!(
        rt.state.ios().unwrap().keybar.hold(Modifier::Shift),
        Hold::Latched
    );
    let latched = sent(&mut rt, &|rt| {
        tap_bar_key(rt, "keybar-left");
        tap_bar_key(rt, "keybar-left");
        soft_type(rt, Key::Text("a".into()));
    });
    assert_eq!(latched, "\x1b[1;2D\x1b[1;2DA");
    tap(&mut rt, "keybar-shift");
    assert_eq!(
        sent(&mut rt, &|rt| tap_bar_key(rt, "keybar-left")),
        "\x1b[D"
    );

    // Under the kitty keyboard protocol with every key as an escape code: Shift+Return, and the
    // keyboard's own capital and `:` as Shift+A and Shift+;.
    fake.output(&address, b"\x1b[>11u");
    frames(&mut rt, 3);
    let shifted_return = |rt: &mut Runtime<State>| {
        tap(rt, "keybar-shift");
        soft_type(rt, Key::Enter);
    };
    assert_eq!(sent(&mut rt, &shifted_return), "\x1b[13;2u");
    assert_eq!(
        sent(&mut rt, &|rt| soft_type(rt, Key::Text("A".into()))),
        "\x1b[97;2u"
    );
    assert_eq!(
        sent(&mut rt, &|rt| soft_type(rt, Key::Text(":".into()))),
        "\x1b[59;2u"
    );
    // Event types on: a press says it's one.
    assert_eq!(sent(&mut rt, &shifted("keybar-end")), "\x1b[1;2:1F");
}

/// On an iPad mini in portrait the bar is the iPhone's: the keys, paste and share in a strip that
/// scrolls under a swipe, and the keyboard button alone pinned on the right.
#[test]
fn on_an_ipad_mini_in_portrait_the_key_bar_scrolls_under_the_pinned_keyboard_button() {
    let mini = (744.0, 1133.0);
    let (mut rt, _, _) = runtime_at("keybar-mini", mini);
    let key = focused_pane_key(&rt);
    tap(&mut rt, &key);
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    let strip = rt.presented("keybar-keys").unwrap().0;
    let fixed = rt.presented("keybar-fixed").unwrap().0;
    let button = rt.presented("keybar-keyboard").unwrap().0;
    assert!(
        (button[0] + button[2] - mini.0).abs() < 8.0,
        "on the right: {button:?}"
    );
    assert!(
        strip[0] + strip[2] <= fixed[0] + 0.5,
        "the strip stops at the button"
    );
    assert!(rt.find("keybar-hide").is_none());
    // Paste and share are in the strip that scrolls, after the keys, as on iPhone.
    let path = |k: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(k))
            .unwrap_or_else(|| panic!("no {k}"))
            .path
    };
    let scrolls = path("keybar-keys");
    for k in [
        "keybar-esc",
        "keybar-shift",
        "keybar-end",
        "keybar-paste",
        "keybar-share",
    ] {
        assert!(path(k).starts_with(&scrolls), "{k} scrolls");
    }
    assert!(
        !path("keybar-keyboard").starts_with(&scrolls),
        "the button doesn't"
    );
    let x = |k: &str| rt.presented(k).unwrap().0[0];
    assert!(x("keybar-right") < x("keybar-paste") && x("keybar-paste") < x("keybar-share"));
}

/// With a hardware keyboard connected the key bar hides, on iPad and iPhone alike, and the
/// terminal gets its rows; when the last one goes away the bar comes back, the on-screen keyboard
/// wanted or not as it was.
#[test]
fn a_hardware_keyboard_hides_the_key_bar_until_it_goes_away() {
    for (name, size, inset) in [
        ("hardware-pad", PAD, 300.0),
        ("hardware-phone", (402.0, 874.0), 336.0),
    ] {
        let (mut rt, _, _) = runtime_at(name, size);
        let key = focused_pane_key(&rt);
        for keyboard in [false, true] {
            if keyboard {
                tap(&mut rt, &key);
                rt.set_keyboard_inset(inset);
                frames(&mut rt, 2);
            }
            assert!(rt.find("keybar").is_some(), "{name}: the bar");
            let with_bar = rt.presented(&key).unwrap().0;

            rt.state.ios_hardware_keyboard(true);
            frames(&mut rt, 2);
            assert!(rt.find("keybar").is_none(), "{name}: hidden");
            let without = rt.presented(&key).unwrap().0;
            // The terminal runs down over where the bar was (the top bar may round it to whole
            // rows, so its top can move too).
            let bottom = |r: [f32; 4]| r[1] + r[3];
            assert!(
                (bottom(without) - bottom(with_bar) - herdr_frontend::ios::view::KEYBAR).abs()
                    < 1.0,
                "{name}: the terminal gets the bar's rows: {with_bar:?} → {without:?}"
            );
            assert_eq!(rt.state.ios().unwrap().keyboard, keyboard, "{name}");

            rt.state.ios_hardware_keyboard(false);
            frames(&mut rt, 2);
            assert!(rt.find("keybar").is_some(), "{name}: back");
            assert_eq!(
                label(&rt, "keybar-keyboard"),
                if keyboard {
                    "hide keyboard"
                } else {
                    "show keyboard"
                },
                "{name}: as it was"
            );
            assert_eq!(
                rt.state.wants_soft_keyboard(rt.presented_focus_key()),
                keyboard,
                "{name}"
            );
        }
    }
}

/// Where cell `(col, row)` of `t1`, the focused pane's terminal, is: its middle.
fn t1_cell(rt: &Runtime<State>, col: u16, row: u16) -> (f32, f32) {
    let grid = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("screen") && e.path.contains("pane-pn-1/"))
        .expect("t1's grid");
    let (w, h) = rt.state.face(2.0).cell_pt();
    (
        grid.rect[0] + (f32::from(col) + 0.5) * w,
        grid.rect[1] + (f32::from(row) + 0.5) * h,
    )
}

/// A finger's tap on `t1`'s cell `(col, row)`, `at` seconds in, and what `t1` was typed for it.
fn tap_at(
    rt: &mut Runtime<State>,
    fake: &herdr_frontend::link::Fake,
    (col, row): (u16, u16),
    at: f64,
) -> String {
    use herdr_frontend::link::Out;
    let (x, y) = t1_cell(rt, col, row);
    let from = fake.sent_to("t1").len();
    rt.touch(9, TouchPhase::Started, x, y, at);
    rt.touch(9, TouchPhase::Ended, x, y, at + 0.08);
    frames(rt, 3);
    rt.state.settle();
    frames(rt, 2);
    let sent: Vec<u8> = fake.sent_to("t1")[from..]
        .iter()
        .filter_map(|o| match o {
            Out::Input(bytes) => Some(bytes.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    String::from_utf8(sent).unwrap()
}

/// Pi on the Mac (`docs/research/open-links-where-clicked.md`): a tap on its OSC 8 link opens it
/// on the device, and Pi never hears it, so it can't open it on the Mac. A tap beside it is still
/// Pi's click, and a hold still selects.
#[test]
fn a_tap_on_a_hyperlink_opens_it_on_the_device_whatever_the_program_does_with_the_mouse() {
    let (mut rt, fake, _) = runtime_with_core("tap-hyperlink");
    fake.output(
        "t1",
        b"\x1bc\x1b[?1000h\x1b[?1006hsee \x1b]8;;https://example.com/pr\x1b\\the PR\x1b]8;;\x1b\\ and \x1b]8;;file:///srv/notes.md\x1b\\notes\x1b]8;;\x1b\\",
    );
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    rt.take_url_requests();

    let sent = tap_at(&mut rt, &fake, (6, 0), 0.0);
    assert_eq!(rt.take_url_requests(), ["https://example.com/pr"]);
    assert_eq!(sent, "", "Pi never hears the tap");
    assert!(
        !rt.state.ios().unwrap().keyboard,
        "a tap on a link leaves the keyboard down"
    );

    // The second tap of a double tap opens it no second time, and Pi hears neither.
    let sent = tap_at(&mut rt, &fake, (6, 0), 0.2);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(sent, "");
    assert!(!rt.state.ios().unwrap().keyboard);

    // A link to a file is a file on the Mac: Pi hears the tap as before, and the keyboard comes
    // up, as for any tap.
    let sent = tap_at(&mut rt, &fake, (21, 0), 1.0);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(sent, "\x1b[<0;22;1M\x1b[<0;22;1m");
    assert!(rt.state.ios().unwrap().keyboard);
    rt.state.ios_keyboard(false);

    // Beside the link, the tap is Pi's click, and the keyboard comes up.
    let sent = tap_at(&mut rt, &fake, (1, 0), 2.0);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(sent, "\x1b[<0;2;1M\x1b[<0;2;1m");
    assert!(rt.state.ios().unwrap().keyboard);

    // A hold on the link selects, as before.
    let (x, y) = t1_cell(&rt, 6, 0);
    rt.touch(10, TouchPhase::Started, x, y, 3.0);
    hold(&mut rt, 0.9);
    rt.touch(10, TouchPhase::Ended, x, y, 3.9);
    rt.state.settle();
    frames(&mut rt, 3);
    assert!(
        rt.state.ios().unwrap().selection.is_some(),
        "the hold selected"
    );
    assert!(rt.take_url_requests().is_empty());
}

/// A URL in the text opens on a tap when the program leaves the mouse; with the mouse tracked,
/// a tap there is the program's click, as anywhere else.
#[test]
fn a_tap_on_a_url_in_the_text_opens_it_when_the_program_leaves_the_mouse() {
    let (mut rt, fake, _) = runtime_with_core("tap-url");
    fake.output("t1", b"\x1bcsee https://example.com/x or src/main.rs\r\n$ ");
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    rt.take_url_requests();

    let sent = tap_at(&mut rt, &fake, (8, 0), 0.0);
    assert_eq!(rt.take_url_requests(), ["https://example.com/x"]);
    assert_eq!(sent, "");
    assert!(!rt.state.ios().unwrap().keyboard);

    // A path is a file on the Mac: the tap brings up the keyboard, as before.
    tap_at(&mut rt, &fake, (30, 0), 1.0);
    assert!(rt.take_url_requests().is_empty());
    assert!(rt.state.ios().unwrap().keyboard);

    // So does a link to a file, marked with OSC 8 (`ls --hyperlink`).
    rt.state.ios_keyboard(false);
    fake.output(
        "t1",
        b"\r\n\x1b]8;;file:///srv/notes.md\x1b\\notes.md\x1b]8;;\x1b\\\r\n$ ",
    );
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    let sent = tap_at(&mut rt, &fake, (2, 2), 1.5);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(sent, "");
    assert!(rt.state.ios().unwrap().keyboard);

    fake.output("t1", b"\x1b[?1000h\x1b[?1006h");
    frames(&mut rt, 3);
    let sent = tap_at(&mut rt, &fake, (8, 0), 2.0);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(sent, "\x1b[<0;9;1M\x1b[<0;9;1m");
}

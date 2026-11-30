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
    let dir = scratch(name);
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
    rt.state.connect(Box::new(fixtures::demo_core()));
    rt.state.settle();
    frames(&mut rt, 3);
    (rt, dir)
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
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
    frames(&mut rt, 2);
    let ios = rt.state.ios().unwrap();
    assert!(ios.moved, "the finger moved past a tap");
    assert!(!ios.keyboard);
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

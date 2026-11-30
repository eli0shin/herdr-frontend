//! The iOS app's screens (`docs/ios.md`) through Rune's real runtime with no window, driven by
//! touches as the UIKit host sends them: the iPad's shell with its machine and settings, the
//! iPhone's two pages, the machines screen's add form, the settings' font size, the key bar and
//! a finger on a terminal.

use std::path::PathBuf;

use herdr_frontend::config::settings::Settings;
use herdr_frontend::fixtures;
use herdr_frontend::home::Home;
use herdr_frontend::ios::{AppKey, Device, Hold, Ios, Machines, Modifier, Page, Request, Screen};
use herdr_frontend::link::Offline;
use herdr_frontend::window::Keeper;
use herdr_frontend::{State, app};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TouchPhase};

const PAD: (f32, f32) = (1133.0, 744.0);
const PHONE: (f32, f32) = (402.0, 874.0);

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("herdr-frontend-ios-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The iOS app on `device` at `size`, on the demo core as the machine "MacBook", with its own
/// home.
fn runtime(name: &str, device: Device, size: (f32, f32)) -> (Runtime<State>, PathBuf) {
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
    rt.state.set_ios(Ios::new(
        device,
        machines,
        AppKey {
            public: "ssh-ed25519 AAAA test".into(),
            authorize: "echo 'ssh-ed25519 AAAA test' >> ~/.ssh/authorized_keys".into(),
        },
    ));
    rt.state.window_sized(size.0, size.1);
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

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.find(key).is_some()
}

/// A finger tap on `key`'s middle.
fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rt.touch(1, TouchPhase::Ended, x, y, 0.05);
    frames(rt, 2);
}

fn ios(rt: &Runtime<State>) -> &Ios {
    rt.state.ios().expect("the iOS app")
}

#[test]
fn the_ipad_shows_the_desktop_shell_with_the_machine_and_settings() {
    let (mut rt, _) = runtime("pad", Device::Pad, PAD);
    assert!(has(&rt, "sidebar"), "the sidebar shows");
    assert!(has(&rt, "tabs"), "the tab strip shows");
    assert!(has(&rt, "ios-machine"), "the machine connected to");
    assert!(!has(&rt, "tab-machine"), "never \"This computer\"");
    assert_eq!(rt.state.model.local_name(), "MacBook");

    // "Agents" hides and shows the sidebar, as ctrl-b does.
    tap(&mut rt, "ios-sidebar");
    assert!(!has(&rt, "sidebar"));
    tap(&mut rt, "ios-sidebar");
    assert!(has(&rt, "sidebar"));

    tap(&mut rt, "ios-settings-button");
    assert_eq!(ios(&rt).screen, Screen::Settings);
    assert!(has(&rt, "ios-settings"));
    tap(&mut rt, "ios-done");
    assert_eq!(ios(&rt).screen, Screen::Main);

    tap(&mut rt, "ios-machine");
    assert_eq!(ios(&rt).screen, Screen::Machines);
}

#[test]
fn the_settings_change_the_font_size_and_write_it() {
    let (mut rt, dir) = runtime("font-size", Device::Pad, PAD);
    rt.state.ios_screen(Screen::Settings);
    frames(&mut rt, 2);
    let before = rt.state.config.settings.font_size;
    tap(&mut rt, "ios-font-larger");
    assert_eq!(rt.state.config.settings.font_size, before + 0.5);
    let written = std::fs::read_to_string(dir.join("home/settings.json")).unwrap();
    assert!(written.contains("\"font_size\""), "{written}");
    tap(&mut rt, "ios-font-smaller");
    tap(&mut rt, "ios-font-smaller");
    assert_eq!(rt.state.config.settings.font_size, before - 0.5);
    // A pinch scales it, kept in range.
    rt.state.ios_pinch(100.0);
    assert_eq!(rt.state.config.settings.font_size, 32.0);
}

#[test]
fn a_machine_is_added_saved_and_connected_to_by_a_tap() {
    let (mut rt, dir) = runtime("add", Device::Phone, PHONE);
    rt.state.ios_screen(Screen::Machines);
    frames(&mut rt, 2);
    tap(&mut rt, "ios-add-destination");
    rt.key(KeyEvent {
        key: Key::Text("eli@devbox.local".into()),
        mods: Mods::default(),
    });
    frames(&mut rt, 2);
    assert_eq!(ios(&rt).add_destination.text, "eli@devbox.local");
    tap(&mut rt, "ios-add");
    assert!(ios(&rt).machines.get("devbox").is_some());
    assert!(has(&rt, "ios-machine-devbox"));
    // The saver thread writes it.
    let file = dir.join("home/machines.json");
    for _ in 0..100 {
        if std::fs::read_to_string(&file).is_ok_and(|t| t.contains("devbox")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("devbox.local")
    );

    rt.state.take_ios_requests();
    let (x, y) = rt.find("ios-machine-devbox").unwrap();
    rt.touch(2, TouchPhase::Started, x - 100.0, y, 0.0);
    rt.touch(2, TouchPhase::Ended, x - 100.0, y, 0.05);
    frames(&mut rt, 2);
    let requests = rt.state.take_ios_requests();
    assert!(
        matches!(&requests[..], [Request::Connect(m)] if m.name == "devbox"),
        "{requests:?}"
    );
    assert_eq!(ios(&rt).screen, Screen::Main);
}

#[test]
fn the_iphone_has_the_list_and_the_terminal_as_pages() {
    let (mut rt, _) = runtime("phone", Device::Phone, PHONE);
    assert!(has(&rt, "ios-list"), "the Agents page");
    assert!(!has(&rt, "tabs"));
    rt.state.ios_page(Page::Terminal);
    frames(&mut rt, 2);
    assert!(has(&rt, "ios-terminal"));
    assert!(has(&rt, "tabs"), "the tab strip over the panes");
    assert!(
        !has(&rt, "sidebar"),
        "no sidebar on the iPhone's terminal page"
    );
    tap(&mut rt, "ios-back");
    assert_eq!(ios(&rt).page, Page::List);
}

#[test]
fn the_key_bar_shows_over_the_keyboard_and_latches_a_double_tapped_modifier() {
    let (mut rt, _) = runtime("keybar", Device::Pad, PAD);
    assert!(!has(&rt, "keybar"), "no key bar without the keyboard");
    rt.set_keyboard_inset(300.0);
    frames(&mut rt, 2);
    assert!(has(&rt, "keybar"));

    tap(&mut rt, "keybar-ctrl");
    tap(&mut rt, "keybar-ctrl");
    assert_eq!(ios(&rt).keybar.hold(Modifier::Ctrl), Hold::Latched);
    rt.state.take_ios_requests();
    tap(&mut rt, "keybar-esc");
    let requests = rt.state.take_ios_requests();
    let [Request::Keys(presses)] = &requests[..] else {
        panic!("{requests:?}")
    };
    assert_eq!(presses[0].event.key, Key::Escape);
    assert!(presses[0].event.mods.ctrl);
    // Still latched for the next key.
    assert_eq!(ios(&rt).keybar.hold(Modifier::Ctrl), Hold::Latched);
    tap(&mut rt, "keybar-hide");
    assert!(!ios(&rt).keyboard);
}

#[test]
fn a_finger_tap_on_a_terminal_brings_up_the_keyboard() {
    let (mut rt, _) = runtime("tap-terminal", Device::Pad, PAD);
    let pane = rt.state.model.focused_pane().expect("a focused pane");
    let key = format!("pane-{}", pane.replace('/', ":"));
    assert!(!ios(&rt).keyboard);
    tap(&mut rt, &key);
    assert!(ios(&rt).keyboard, "the tap asks for the keyboard");
    assert!(rt.state.wants_soft_keyboard(rt.presented_focus_key()));
}

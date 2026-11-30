//! The iOS app's screens, in the theme's colors and the panels' font (`docs/ios.md` "Layout"):
//!
//! ```text
//! ios-root   inside the safe area, and above the on-screen keyboard
//! ├─ the shell (iPad), or the Agents page or the terminal page (iPhone), or a screen:
//! │  ios-machines   the machines: connect, add (with the command that adds the app's key), remove
//! │  ios-settings   the terminal font size, a font file from Files, the app's key
//! └─ keybar     Escape, the modifiers, Tab and the arrows, while the keyboard is up for a terminal
//! ```
//!
//! Every change lands in one frame, as on the desktop: no screen slides or fades in.

use model::Action;
use rune::{Cx, El, Key, col, el, icon, row, text, text_input};

use super::{ADD_DESTINATION, ADD_NAME, Device, Hold, Ios, Modifier, Page, Request, Screen};
use crate::State;
use crate::view::icons::{CLOSE, MONITOR, SERVER};

/// A touch target's least size (Apple's 44 pt).
pub const TARGET: f32 = 44.0;
/// The key bar's height.
pub const KEYBAR: f32 = 44.0;
/// The terminal font sizes the settings step through.
pub const FONT_MIN: f32 = 8.0;
pub const FONT_MAX: f32 = 32.0;

/// The whole screen on iOS: `shell` (the desktop's, for the iPad) or the iPhone's page, or a
/// screen over them, inside the safe area and above the keyboard, with the key bar.
pub fn view(
    s: &State,
    ios: &Ios,
    shell: impl FnOnce(&State, &mut Cx<State>) -> El,
    cx: &mut Cx<State>,
) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    let content = match ios.screen {
        Screen::Machines => machines(s, ios),
        Screen::Settings => settings(s, ios),
        Screen::Main => match (ios.device, ios.page) {
            (Device::Pad, _) => shell(s, cx),
            (Device::Phone, Page::List) => phone_list(s, ios, cx),
            (Device::Phone, Page::Terminal) => phone_terminal(s, ios, cx),
        },
    };
    let keybar = (keyboard > 0.0 && ios.screen == Screen::Main && s.keyboard_surface().is_some())
        .then(|| keybar(s, ios));
    col()
        .key("ios-root")
        .w_full()
        .h_full()
        .fill(s.chrome.chrome)
        .pt(top)
        .pl(left)
        .pr(right)
        .pb(bottom.max(keyboard))
        .child(
            el().key("ios-content")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(content),
        )
        .children(keybar)
}

/// A text button at least [`TARGET`] tall, in the accent color. The iOS screens draw only the
/// desktop's icons; a button with no desktop icon says what it does.
fn button(s: &State, key: &str, label: &str) -> El {
    el().key(key.to_owned())
        .h(TARGET)
        .min_w(TARGET)
        .px(8.0)
        .center()
        .label(label.to_owned())
        .child(
            text(label.to_owned())
                .font(s.ui_font(13.0, 500.0))
                .color(s.chrome.accent),
        )
}

/// The connected machine's name, which opens the machines; and the settings.
pub fn corner(s: &State, ios: &Ios) -> El {
    let c = &s.chrome;
    let name = ios.connected.clone().unwrap_or_else(|| "No machine".into());
    row()
        .key("ios-corner")
        .items_center()
        .child(
            row()
                .key("ios-machine")
                .h(TARGET)
                .px(8.0)
                .gap(6.0)
                .items_center()
                .label(format!("Machines: {name}"))
                .on_press(|s: &mut State| s.ios_screen(Screen::Machines))
                .child(icon(&MONITOR, 14.0).color(c.muted))
                .child(
                    text(name)
                        .key("ios-machine-name")
                        .font(s.ui_font(12.0, 400.0))
                        .color(c.muted),
                ),
        )
        .child(
            button(s, "ios-settings-button", "Settings")
                .on_press(|s: &mut State| s.ios_screen(Screen::Settings)),
        )
}

/// The iPad's sidebar button, at the tab strip's start: shows or hides the Agents list, as
/// ctrl-b does.
pub fn sidebar_button(s: &State) -> El {
    button(s, "ios-sidebar", "Agents")
        .on_press_tx(|s: &mut State, tx| s.act(Action::App(model::AppCommand::ToggleSidebar), tx))
}

/// What the empty tab area offers on iOS, under its `status`: with no machine, adding one; on a
/// core with no spaces, a new space (as the desktop's new space popup makes them).
pub fn empty(s: &State, ios: &Ios, status: El) -> El {
    let next = if ios.connected.is_none() {
        Some(
            action(s, "ios-empty-add", "Add a machine")
                .on_press(|s: &mut State| s.ios_screen(Screen::Machines)),
        )
    } else if s.status == crate::state::Status::Connected && s.model.active_space().is_none() {
        Some(
            action(s, "ios-empty-space", "New space")
                .on_press_tx(|s: &mut State, tx| s.act(Action::Open(model::Popup::NewSpace), tx)),
        )
    } else {
        None
    };
    let status = if ios.connected.is_none() {
        text("No machine yet")
            .key("status")
            .font(s.ui_font(13.0, 400.0))
            .color(s.chrome.muted)
    } else {
        status
    };
    col().items_center().gap(14.0).child(status).children(next)
}

/// The iPhone's Agents page: its title row, then the Agents list across the screen.
fn phone_list(s: &State, ios: &Ios, cx: &mut Cx<State>) -> El {
    let c = &s.chrome;
    let (w, _) = s.view_size();
    col()
        .key("ios-list")
        .w_full()
        .h_full()
        .child(
            row()
                .key("ios-list-title")
                .w_full()
                .h(TARGET)
                .pl(16.0)
                .items_center()
                .child(
                    text("Agents")
                        .font(s.ui_font(20.0, 700.0))
                        .color(c.foreground)
                        .grow(1.0),
                )
                .child(corner(s, ios)),
        )
        .child(crate::view::sidebar::view(s, w, cx).grow(1.0).min_h(0.0))
}

/// The iPhone's terminal page: back to the list, then the tab strip and the panes.
fn phone_terminal(s: &State, ios: &Ios, cx: &mut Cx<State>) -> El {
    let c = &s.chrome;
    col()
        .key("ios-terminal")
        .w_full()
        .h_full()
        .child(
            row()
                .key("ios-terminal-bar")
                .w_full()
                .h(TARGET)
                .items_center()
                .fill(c.chrome)
                .child(
                    row()
                        .key("ios-back")
                        .h(TARGET)
                        .pl(12.0)
                        .pr(12.0)
                        .items_center()
                        .label("Back to Agents")
                        .on_press(|s: &mut State| s.ios_page(Page::List))
                        .child(
                            text("‹ Agents")
                                .font(s.ui_font(15.0, 500.0))
                                .color(c.accent),
                        ),
                )
                .child(el().grow(1.0))
                .child(corner(s, ios)),
        )
        .child(crate::view::shell::work(s, cx))
}

/// A screen's title row, with Done to go back.
fn title(s: &State, title: &str) -> El {
    let c = &s.chrome;
    row()
        .w_full()
        .h(TARGET)
        .px(16.0)
        .items_center()
        .child(
            text(title.to_owned())
                .font(s.ui_font(20.0, 700.0))
                .color(c.foreground)
                .grow(1.0),
        )
        .child(
            el().key("ios-done")
                .h(TARGET)
                .px(8.0)
                .center()
                .label("Done")
                .on_press(|s: &mut State| s.ios_screen(Screen::Main))
                .child(text("Done").font(s.ui_font(15.0, 600.0)).color(c.accent)),
        )
}

/// A section's heading.
fn heading(s: &State, text_: &str) -> El {
    text(text_.to_owned())
        .font(s.ui_font(12.0, 600.0))
        .color(s.chrome.dim)
        .pt(18.0)
        .pb(6.0)
}

/// A filled button with a label.
fn action(s: &State, key: &str, label: &str) -> El {
    let c = &s.chrome;
    el().key(key.to_owned())
        .h(36.0)
        .px(14.0)
        .center()
        .radius(8.0)
        .fill(c.accent)
        .label(label.to_owned())
        .child(
            text(label.to_owned())
                .font(s.ui_font(13.0, 600.0))
                .color(c.accent_foreground),
        )
}

/// A text a person copies: shown whole, with Copy under it.
fn copyable(s: &State, key: &str, value: &str) -> El {
    let c = &s.chrome;
    let copied = value.to_owned();
    col()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .child(
            text(breakable(value))
                .font(s.ui_font(11.0, 400.0))
                .color(c.foreground)
                .w_full()
                .wrap(),
        )
        .child(
            row().child(action(s, &format!("{key}-copy"), "Copy").on_press(
                move |s: &mut State| {
                    if let Some(ios) = s.ios.as_mut() {
                        ios.requests.push(Request::Copy(copied.clone()));
                    }
                },
            )),
        )
}

/// `text` with a place to break after every 24 characters of a word, so a key's base64 wraps
/// at the screen's edge instead of running off it. What's copied is the text itself.
fn breakable(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 24);
    let mut run = 0;
    for c in text.chars() {
        out.push(c);
        run = if c.is_whitespace() { 0 } else { run + 1 };
        if run == 24 {
            out.push('\u{200B}');
            run = 0;
        }
    }
    out
}

/// A field of the add form.
fn field(
    s: &State,
    key: &'static str,
    label: &str,
    edit: fn(&mut Ios) -> &mut rune::TextEdit,
    value: &rune::TextEdit,
) -> El {
    let c = &s.chrome;
    row()
        .w_full()
        .h(40.0)
        .px(10.0)
        .items_center()
        .radius(8.0)
        .border(1.0, c.border)
        .fill(s.background())
        .child(
            text_input(value, s.ui_font(14.0, 400.0))
                .single_line()
                .key(key)
                .label(label.to_owned())
                .placeholder(label.to_owned(), c.dim)
                .color(c.foreground)
                .grow(1.0)
                .min_w(0.0)
                .on_edit(move |s: &mut State| {
                    let ios = s.ios.as_mut().expect("the add form is on iOS");
                    edit(ios)
                }),
        )
}

/// The machines: the one connected, the saved ones to connect to, the ones its core relays,
/// and the form to add one.
fn machines(s: &State, ios: &Ios) -> El {
    let c = &s.chrome;
    let status = match (&ios.connected, &s.status) {
        (None, _) => "Not connected. Add a machine, then tap it.".to_owned(),
        (Some(name), crate::state::Status::Connected) => format!("Connected to {name}."),
        (Some(name), crate::state::Status::Connecting) => format!("Connecting to {name}…"),
        (Some(name), crate::state::Status::Down(why)) => format!("{name}: {why}"),
        (Some(name), crate::state::Status::Offline) => format!("{name}: not connected."),
    };
    let saved = ios.machines.list.iter().map(|m| {
        let connected = ios.connected.as_deref() == Some(m.name.as_str());
        let name = m.name.clone();
        let gone = m.name.clone();
        row()
            .key(format!("ios-machine-{}", m.name))
            .w_full()
            .min_h(56.0)
            .gap(10.0)
            .items_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .label(format!("Connect to {}", m.name))
                    .on_press(move |s: &mut State| {
                        if let Some(ios) = s.ios.as_mut() {
                            ios.connect(&name);
                        }
                    })
                    .child(
                        row()
                            .gap(6.0)
                            .items_center()
                            .child(icon(&MONITOR, 14.0).color(if connected {
                                c.accent
                            } else {
                                c.muted
                            }))
                            .child(
                                text(m.name.clone())
                                    .font(s.ui_font(15.0, 600.0))
                                    .color(c.foreground),
                            ),
                    )
                    .child(
                        text(m.destination())
                            .font(s.ui_font(12.0, 400.0))
                            .color(c.dim),
                    ),
            )
            .child(
                el().key(format!("ios-remove-{}", m.name))
                    .size(TARGET, TARGET)
                    .center()
                    .label(format!("Remove {}", m.name))
                    .on_press(move |s: &mut State| s.ios_remove_machine(&gone))
                    .child(icon(&CLOSE, 14.0).color(c.dim)),
            )
    });
    let relay = ios.connected.clone().unwrap_or_default();
    let relayed: Vec<El> = s
        .model
        .world()
        .machines()
        .filter_map(|(key, m)| {
            let name = key.clone()?;
            Some(
                row()
                    .key(format!("ios-relayed-{name}"))
                    .w_full()
                    .h(40.0)
                    .gap(6.0)
                    .items_center()
                    .child(icon(&SERVER, 14.0).color(if m.reachable() { c.muted } else { c.dim }))
                    .child(text(name).font(s.ui_font(14.0, 400.0)).color(c.foreground))
                    .child(
                        text(format!("relayed by {relay}"))
                            .font(s.ui_font(12.0, 400.0))
                            .color(c.dim),
                    ),
            )
        })
        .collect();
    let relayed = (!relayed.is_empty()).then(|| {
        col()
            .w_full()
            .child(heading(s, &format!("Through {relay}")))
            .children(relayed)
    });
    col()
        .key("ios-machines")
        .w_full()
        .h_full()
        .child(title(s, "Machines"))
        .child(
            col()
                .key("ios-machines-body")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(16.0)
                .scroll(rune::ScrollSpec::default())
                .child(
                    text(status)
                        .key("ios-status")
                        .font(s.ui_font(13.0, 400.0))
                        .color(c.muted)
                        .wrap(),
                )
                .child(heading(s, "Machines"))
                .children(saved)
                .children(relayed)
                .child(heading(s, "Add machine"))
                .child(
                    col()
                        .w_full()
                        .gap(8.0)
                        .child(field(s, ADD_NAME, "Name (MacBook, devbox)", |i| &mut i.add_name, &ios.add_name))
                        .child(field(s, ADD_DESTINATION, "user@host or user@host:port", |i| &mut i.add_destination, &ios.add_destination))
                        .children(ios.add_error.as_ref().map(|why| {
                            text(why.clone())
                                .key("ios-add-error")
                                .font(s.ui_font(12.0, 400.0))
                                .color(c.blocked)
                        }))
                        .child(
                            row().child(
                                action(s, "ios-add", "Add machine")
                                    .on_press(|s: &mut State| s.ios_add_machine()),
                            ),
                        ),
                )
                .child(heading(s, "Let this device in"))
                .child(
                    text("Run this once on the machine, to add this device's key to its ~/.ssh/authorized_keys:")
                        .font(s.ui_font(12.0, 400.0))
                        .color(c.muted)
                        .wrap()
                        .pb(6.0),
                )
                .child(copyable(s, "ios-authorize", &ios.key.authorize))
                .child(el().h(24.0)),
        )
}

/// The settings: the terminal font size, its font, and the app's key.
fn settings(s: &State, ios: &Ios) -> El {
    let c = &s.chrome;
    let size = s.config.settings.font_size;
    let step = |key: &str, label: &str, by: f32| {
        el().key(key.to_owned())
            .size(TARGET, TARGET)
            .center()
            .radius(8.0)
            .border(1.0, c.border)
            .label(label.to_owned())
            .on_press(move |s: &mut State| s.ios_font_size(s.config.settings.font_size + by))
            .child(
                text(label.to_owned())
                    .font(s.ui_font(18.0, 500.0))
                    .color(c.foreground),
            )
    };
    let font = if ios.font.is_empty() {
        "SF Mono".to_owned()
    } else {
        ios.font.clone()
    };
    col()
        .key("ios-settings")
        .w_full()
        .h_full()
        .child(title(s, "Settings"))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(16.0)
                .scroll(rune::ScrollSpec::default())
                .child(heading(s, "Terminal font size"))
                .child(
                    row()
                        .gap(12.0)
                        .items_center()
                        .child(step("ios-font-smaller", "−", -0.5))
                        .child(
                            text(format!("{size:.1} pt"))
                                .key("ios-font-size")
                                .font(s.ui_font(15.0, 500.0))
                                .color(c.foreground)
                                .min_w(64.0),
                        )
                        .child(step("ios-font-larger", "+", 0.5)),
                )
                .child(
                    text("Pinch a terminal to change it too.")
                        .font(s.ui_font(12.0, 400.0))
                        .color(c.dim)
                        .pt(6.0),
                )
                .child(heading(s, "Terminal font"))
                .child(
                    text(font)
                        .key("ios-font")
                        .font(s.ui_font(15.0, 500.0))
                        .color(c.foreground)
                        .pb(8.0),
                )
                .child(
                    row()
                        .gap(10.0)
                        .child(action(s, "ios-font-pick", "Choose font files…").on_press(|s: &mut State| {
                            if let Some(ios) = s.ios.as_mut() {
                                ios.requests.push(Request::ImportFont);
                            }
                        }))
                        .children((!ios.font.is_empty()).then(|| {
                            action(s, "ios-font-default", "Use SF Mono")
                                .on_press(|s: &mut State| s.ios_font(None))
                        })),
                )
                .child(
                    text("Pick a font's files (its regular, bold and italic faces) in Files. They're copied into the app.")
                        .font(s.ui_font(12.0, 400.0))
                        .color(c.dim)
                        .wrap()
                        .pt(6.0),
                )
                .child(heading(s, "This device's SSH key"))
                .child(copyable(s, "ios-public-key", &ios.key.public))
                .child(el().h(24.0)),
        )
}

/// The key bar: Escape, the modifiers (lit once, filled while latched), Tab, the arrows, and a
/// key that hides the keyboard.
fn keybar(s: &State, ios: &Ios) -> El {
    let c = &s.chrome;
    let key = |k: &str, label: &str, lit: bool, filled: bool| {
        el().key(k.to_owned())
            .h(KEYBAR - 8.0)
            .min_w(40.0)
            .px(8.0)
            .center()
            .radius(6.0)
            .fill(if filled { c.accent } else { c.raised })
            .border(1.0, if lit { c.accent } else { c.border })
            .label(label.to_owned())
            .child(
                text(label.to_owned())
                    .font(s.ui_font(13.0, 500.0))
                    .color(if filled {
                        c.accent_foreground
                    } else {
                        c.foreground
                    }),
            )
    };
    let named = |k: &str, label: &str, which: Key| {
        key(k, label, false, false).on_press(move |s: &mut State| s.ios_key_bar_key(which.clone()))
    };
    let modifiers = Modifier::ALL.map(|m| {
        let hold = ios.keybar.hold(m);
        key(m.key(), m.label(), hold != Hold::Off, hold == Hold::Latched)
            .on_press_tx(move |s: &mut State, tx| s.ios_tap_modifier(m, tx.clock()))
    });
    row()
        .key("keybar")
        .w_full()
        .h(KEYBAR)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .fill(c.chrome)
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border)
        .child(named("keybar-esc", "esc", Key::Escape))
        .children(modifiers)
        .child(named("keybar-tab", "tab", Key::Tab))
        .child(named("keybar-left", "←", Key::Left))
        .child(named("keybar-down", "↓", Key::Down))
        .child(named("keybar-up", "↑", Key::Up))
        .child(named("keybar-right", "→", Key::Right))
        .child(el().grow(1.0))
        .child(
            key("keybar-hide", "hide", false, false)
                .on_press(|s: &mut State| s.ios_keyboard(false)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_word_gets_places_to_break_and_spaces_reset_the_count() {
        let key = "a".repeat(50);
        let shown = breakable(&format!("echo {key} done"));
        assert_eq!(shown.matches('\u{200B}').count(), 2);
        assert_eq!(shown.replace('\u{200B}', ""), format!("echo {key} done"));
        assert_eq!(breakable("short words only"), "short words only");
    }
}

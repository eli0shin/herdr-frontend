//! Plain clicks on links the program would open itself (`docs/research/open-links-where-clicked.md`
//! option B): on a terminal on another machine, a plain click on an OSC 8 link in a program
//! tracking the mouse opens it on this computer, and the program hears nothing; a press that
//! moves is the program's drag. A terminal on this computer keeps Ghostty's way: the program
//! hears the click.

use herdr_frontend::fixtures::machines_core;
use herdr_frontend::link::{Fake, Out};
use herdr_frontend::{SIZE, State, app};
use rune::{Env, Mods, PhysicalInput, Runtime};

/// Devbox's shell, in devbox's space.
const THERE: &str = "devbox/t2";
/// The shell on this computer, in the first space.
const HERE: &str = "t1";

/// Pi's way: the mouse tracked with SGR reports, an OSC 8 link to a URL on the first row from
/// column 4, and one to a file from column 20.
const PI: &[u8] = b"\x1bc\x1b[?1000h\x1b[?1002h\x1b[?1006hsee \x1b]8;;https://example.com/pr\x1b\\the PR\x1b]8;;\x1b\\ and \x1b]8;;file:///srv/notes.md\x1b\\notes\x1b]8;;\x1b\\";

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

/// The machines core, showing the space with terminal `address`, which runs [`PI`].
fn runtime(address: &str) -> (Runtime<State>, Fake) {
    let fake = machines_core();
    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.connect(Box::new(fake.clone()));
    rt.state.settle();
    frames(&mut rt, 3);
    if address == THERE {
        rt.state
            .step(0.0, model::Action::ShowSpace("devbox/sp-api".into()));
        rt.state
            .step(0.0, model::Action::ShowTab("devbox/tb-sh".into()));
        rt.state.settle();
        frames(&mut rt, 3);
    }
    assert!(
        rt.state.viewers.contains_key(address),
        "{address} is shown: {:?}",
        rt.state.viewers.keys().collect::<Vec<_>>()
    );
    fake.output(address, PI);
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    (rt, fake)
}

/// Where cell `(col, row)` of `address`'s grid is in the window: its middle, which every
/// platform's cell size rounds into that cell.
fn cell(rt: &Runtime<State>, address: &str, col: u16, row: u16) -> (f32, f32) {
    let pane = rt
        .state
        .model
        .world()
        .pane_of(address)
        .expect("a pane for it");
    let slot = format!("pane-{}/", pane.replace('/', ":"));
    let grid = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("screen") && e.path.contains(&slot))
        .unwrap_or_else(|| panic!("{address}'s grid"));
    let (w, h) = rt.state.face(2.0).cell_pt();
    (
        grid.rect[0] + (f32::from(col) + 0.5) * w,
        grid.rect[1] + (f32::from(row) + 0.5) * h,
    )
}

/// What `address` was typed since `from`, as text.
fn typed(fake: &Fake, address: &str, from: usize) -> String {
    let bytes: Vec<u8> = fake.sent_to(address)[from..]
        .iter()
        .filter_map(|o| match o {
            Out::Input(bytes) => Some(bytes.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    String::from_utf8(bytes).unwrap()
}

/// A click at `at`, after one that makes the pane the one in use (on an empty row).
fn click(rt: &mut Runtime<State>, at: (f32, f32)) {
    rt.pointer_down(at.0, at.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(at.0, at.1);
    frames(rt, 3);
    rt.state.settle();
    frames(rt, 2);
}

/// Focuses `address`'s pane with a click on its empty last row, and forgets what that sent.
fn focus(rt: &mut Runtime<State>, address: &str) {
    let at = cell(rt, address, 0, 10);
    click(rt, at);
    rt.take_url_requests();
}

#[test]
fn a_plain_click_on_a_link_on_another_machine_opens_it_here_and_the_program_hears_nothing() {
    let (mut rt, fake) = runtime(THERE);
    focus(&mut rt, THERE);
    let from = fake.sent_to(THERE).len();
    let at = cell(&rt, THERE, 6, 0);
    click(&mut rt, at);
    assert_eq!(rt.take_url_requests(), ["https://example.com/pr"]);
    assert_eq!(typed(&fake, THERE, from), "");

    // A link to a file names one there: the program hears the click, as before.
    let from = fake.sent_to(THERE).len();
    let at = cell(&rt, THERE, 21, 0);
    click(&mut rt, at);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(typed(&fake, THERE, from), "\x1b[<0;22;1M\x1b[<0;22;1m");

    // Off a link, the program hears a click at once.
    let from = fake.sent_to(THERE).len();
    let at = cell(&rt, THERE, 1, 0);
    rt.pointer_down(at.0, at.1);
    frames(&mut rt, 2);
    rt.state.settle();
    assert_eq!(typed(&fake, THERE, from), "\x1b[<0;2;1M");
    rt.pointer_up(at.0, at.1);
    frames(&mut rt, 2);
}

/// A link this computer's opener doesn't open (`ssh:`) stays the program's: it hears the click,
/// and nothing opens here.
#[test]
fn a_plain_click_on_an_ssh_link_on_another_machine_reaches_the_program() {
    let (mut rt, fake) = runtime(THERE);
    fake.output(
        THERE,
        b"\x1bc\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b]8;;ssh://eli@devbox\x1b\\devbox\x1b]8;;\x1b\\",
    );
    frames(&mut rt, 3);
    rt.state.settle();
    frames(&mut rt, 2);
    focus(&mut rt, THERE);
    let from = fake.sent_to(THERE).len();
    let at = cell(&rt, THERE, 2, 0);
    click(&mut rt, at);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(typed(&fake, THERE, from), "\x1b[<0;3;1M\x1b[<0;3;1m");
}

/// The second click of a double-click opens it no second time; on a link to a file, the program
/// hears both, its double-click.
#[test]
fn a_double_click_on_a_link_on_another_machine_opens_it_once() {
    let (mut rt, fake) = runtime(THERE);
    focus(&mut rt, THERE);
    let from = fake.sent_to(THERE).len();
    let (x, y) = cell(&rt, THERE, 6, 0);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    frames(&mut rt, 3);
    rt.state.settle();
    assert_eq!(rt.take_url_requests(), ["https://example.com/pr"]);
    assert_eq!(typed(&fake, THERE, from), "");

    let (x, y) = cell(&rt, THERE, 21, 0);
    let from = fake.sent_to(THERE).len();
    rt.frame(1.0);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    frames(&mut rt, 3);
    rt.state.settle();
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(
        typed(&fake, THERE, from),
        "\x1b[<0;22;1M\x1b[<0;22;1m".repeat(2)
    );
}

#[test]
fn a_press_on_a_link_that_moves_off_it_is_the_programs_drag() {
    let (mut rt, fake) = runtime(THERE);
    focus(&mut rt, THERE);
    let from = fake.sent_to(THERE).len();
    let (x, y) = cell(&rt, THERE, 6, 0);
    rt.pointer_down(x, y);
    frames(&mut rt, 2);
    rt.state.settle();
    assert_eq!(typed(&fake, THERE, from), "", "the press is held");
    // Within the cell, it's still held.
    rt.pointer_move(x + 1.0, y);
    frames(&mut rt, 2);
    rt.state.settle();
    assert_eq!(typed(&fake, THERE, from), "");
    let (x2, y2) = cell(&rt, THERE, 8, 1);
    rt.pointer_move(x2, y2);
    frames(&mut rt, 2);
    rt.pointer_up(x2, y2);
    frames(&mut rt, 3);
    rt.state.settle();
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(
        typed(&fake, THERE, from),
        "\x1b[<0;7;1M\x1b[<32;9;2M\x1b[<0;9;2m",
        "the held press, the drag and the release"
    );
}

#[test]
fn a_modified_click_on_a_link_on_another_machine_is_as_before() {
    let (mut rt, fake) = runtime(THERE);
    focus(&mut rt, THERE);
    // Shift selects, whatever the program does with the mouse.
    rt.physical_input(PhysicalInput::Modifiers(Mods {
        shift: true,
        ..Mods::default()
    }));
    frames(&mut rt, 2);
    let from = fake.sent_to(THERE).len();
    let at = cell(&rt, THERE, 6, 0);
    click(&mut rt, at);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(typed(&fake, THERE, from), "");
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    frames(&mut rt, 2);
}

#[test]
fn a_plain_click_on_a_link_on_this_computer_reaches_the_program() {
    let (mut rt, fake) = runtime(HERE);
    focus(&mut rt, HERE);
    let from = fake.sent_to(HERE).len();
    let at = cell(&rt, HERE, 6, 0);
    click(&mut rt, at);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(typed(&fake, HERE, from), "\x1b[<0;7;1M\x1b[<0;7;1m");
}

//! The Horde app: its `AppSpec`, state, views and scenes.
//!
//! `main.rs` only runs [`app`] or [`live`], so headless tests drive exactly what the window
//! shows. [`State`] holds the model and the core [`link::Link`]; [`view`] draws the shell
//! (`view::shell`) around the shown tab's live terminals.

pub mod chord;
pub mod config;
pub mod control;
pub mod detach;
pub mod e2e;
pub mod fixtures;
pub mod home;
pub mod ios;
pub mod keyfile;
pub mod keys;
pub mod link;
pub mod machines;
pub mod migrate;
pub mod over;
pub mod owner;
mod scenes;
pub mod shared;
pub mod spinners;
pub mod state;
pub mod toast;
pub mod update;
pub mod view;
pub mod window;

use rune::{App, AppSpec, Cx, El, FontSmoothing, col, el, row, text};

pub use state::{State, TERMINAL_POINTS};

use home::Home;
use link::Live;
use view::terminal::TerminalPane;

/// The window title.
pub const TITLE: &str = "Horde";

/// The app's id: the macOS bundle identifier, and on Linux the Wayland `app_id` and X11
/// `WM_CLASS` that Hyprland's window rules and the desktop entry match.
pub const APP_ID: &str = "com.eli0shin.horde";

/// The window's first size, in points.
pub const SIZE: (f32, f32) = (1200.0, 800.0);

/// How text is rasterized, as Ghostty rasterizes it by default (`font-thicken = false`): CoreText
/// with font smoothing off on macOS (and iOS), and on Linux FreeType with light hinting, Ghostty's
/// `freetype-load-flags` defaults, which Rune's `Hinted` mode draws (skrifa's light autohinter on
/// whole-pixel pens). Measured against Ghostty 1.3.1 on Linux, `Hinted` puts JetBrains Mono's text
/// on its pixels where `Off` left it 0.04 to 0.27 px low. It doesn't match for CFF fonts like
/// Operator Mono, which FreeType hints with its CFF driver in light mode rather than the autohinter
/// (`docs/research/linux.md` "The text on Linux").
pub const SMOOTHING: FontSmoothing = if cfg!(target_os = "linux") {
    FontSmoothing::Hinted
} else {
    FontSmoothing::Off
};

/// The app as Rune runs it, in a window or headless, with no core: [`spec`] with glyphs
/// rasterized as Ghostty's are by default ([`SMOOTHING`]). Rune sets this per window, so the app's
/// own text draws the same way.
pub fn app() -> App<State> {
    App::new(spec())
        .font_smoothing(SMOOTHING)
        .on_focus(State::on_focus)
        .on_modifiers(State::on_modifiers)
        .on_ime(State::on_ime)
}

/// The app on a live core, with its home: the window opens where it was, borderless (Eli's
/// Ghostty frame, [`window`]), saves its view as it goes and its place when it closes. Started by the
/// end-to-end harness (`HORDE_E2E=1`), it also serves the harness's requests.
pub fn live(link: Live, home: Option<Home>) -> App<State> {
    live_with(link, home, e2e::enabled())
}

/// [`live`], serving the end-to-end harness's requests (`e2e`) when `harness`: keys sent to the
/// app, the last drawn frame's tree and the window number.
pub fn live_with(link: Live, home: Option<Home>, harness: bool) -> App<State> {
    let tap = harness.then(e2e::Tap::default);
    rune::set_app_id(APP_ID);
    window::no_zoom();
    let keeper = window::Keeper::new(home.clone());
    let state = home.as_ref().map(|h| h.state().to_owned());
    let saved = keeper.saved();
    let placed = saved.clone();
    let on_window = keeper.clone();
    let app = app();
    let handle = app.handle();
    let mut app = app
        .window_options(window::options(saved.as_ref()))
        .macos_window(window::mac())
        .chrome(window::CHROME)
        .on_window(move |handle| on_window.created(handle, placed.as_ref()))
        .on_window_geometry(|s, geometry, _| {
            let scale = geometry.scale_factor as f32;
            let (w, h) = geometry.physical_size;
            if scale > 0.0 {
                s.window_sized(w as f32 / scale, h as f32 / scale);
            }
            true
        })
        .on_close(State::on_close)
        .on_quit(State::on_close)
        .on_display_close(spinners::display_closing)
        .init({
            let tap = tap.clone();
            move || {
                let mut s = State::new(Box::new(link::Offline), home, keeper);
                s.reveal = Some(reveal);
                s.urgent_waker = Some(std::sync::Arc::new(move || handle.wake_urgent()));
                // On Linux, once the window's Wayland subsurfaces exist (`State::pump`).
                s.native_spinners = cfg!(target_os = "macos");
                // An installed app checks GitHub for a newer release; a checkout's build doesn't.
                s.updates = update::Updates::installed(state.as_deref());
                if let Some(tap) = tap {
                    s.serve_harness(tap);
                }
                s.connect(Box::new(link));
                s
            }
        });
    app = app
        .compositor(over::Over::default())
        .on_frame_stage(spinners::frame_stage)
        .on_frame_drawn(move |rt| {
            spinners::frame_drawn(rt);
            over::frame_drawn(rt);
            if let Some(tap) = &tap {
                tap.record(rt);
            }
        });
    // `HORDE_LATENCY=<file>`: each frame, for the input-to-frame trace (`docs/latency.md`).
    if terminal::latency::enabled() {
        app = app
            .on_frame_encoded(|f| match f.outcome() {
                rune::FrameOutcome::Drawn => terminal::latency::drawn(terminal::latency::Frame {
                    seq: f.seq(),
                    started: f.started(),
                    drawn: f.at(),
                    target: f.presents_at(),
                    hz: f.refresh_hz(),
                    update_ms: f.update_ms(),
                    encode_ms: f.encode_ms(),
                    urgent: f.urgent_admitted(),
                    snapshots: 0,
                }),
                rune::FrameOutcome::Skipped => terminal::latency::skipped(f.seq(), f.at()),
                _ => {}
            })
            .on_frame_presented(|p| terminal::latency::presented(p.seq(), p.presented_at()));
    }
    app
}

/// The app for a host that owns its own window and frame loop (the iOS app's UIKit host, through
/// `rune::embed::LayerHost`): the spec, and a state on `link` with `home`. Rune's `App` hooks
/// don't run there; the host calls [`State::on_focus`] and [`State::on_modifiers`] itself, and
/// [`embedded_runtime`] once the runtime is mounted.
pub fn embedded(link: Box<dyn link::Link>, home: Option<Home>) -> (AppSpec<State>, State) {
    let keeper = window::Keeper::new(home.clone());
    let mut s = State::new(Box::new(link::Offline), home, keeper);
    s.native_spinners = false;
    s.connect(link);
    (spec(), s)
}

/// What [`app`] sets on a window, for a runtime an embedding host mounted.
pub fn embedded_runtime(rt: &mut rune::Runtime<State>) {
    rt.set_font_smoothing(SMOOTHING);
}

/// What shows a folder in the file manager: `open` (Finder) on macOS, `xdg-open` elsewhere.
const REVEAL: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// Shows a folder in the file manager, without waiting for it.
fn reveal(dir: &std::path::Path) {
    if let Err(e) = herdr_client::process::spawn(std::process::Command::new(REVEAL).arg(dir)) {
        eprintln!("horde: {REVEAL} {}: {e}", dir.display());
    }
}

/// The app's spec: its title, size, state, view, scenes and core hooks.
pub fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: scenes::SCENES,
        setup: Some(State::setup),
        poll: Some(State::poll),
        on_key: Some(State::on_key),
        ..AppSpec::new(TITLE, SIZE, State::default, view)
    }
}

/// The whole window, at the settings' zoom: the shell around the shown tab's terminals
/// ([`view::shell`]), or, in the renderer's fixture scenes, their panes alone; the open popup
/// and the toasts over it. Its root previews every key for the keymap ([`State::preview_key`]),
/// and takes pastes Rune delivers and key releases with nothing focused, for the focused pane.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.zoom(s.zoom());
    let content = if !s.panes.is_empty() {
        fixture_panes(s, cx)
    } else if s.ios().is_some() {
        ios::view::view(s, view::shell::view, cx)
    } else if s.status == state::Status::Offline && s.model.shown_tab().is_none() {
        hello(s, cx)
    } else {
        view::shell::view(s, cx)
    };
    // Over the shell, in the surface above the rings' layers (`over`): these and everything
    // after them.
    let popup = view::popup::view(s, cx)
        .or_else(|| view::copy::view(s))
        .map(|e| e.mark(over::OVER));
    let peek = view::peek::view(s, cx).map(|e| e.mark(over::OVER));
    let toasts = toast::view(s, ios::view::toast_lift(s, cx));
    // The which-key popup, over the rest in the top right corner (`docs/keys.md` "Which key").
    let which_key = view::which_key::view(s, cx).map(|e| e.mark(over::OVER));
    let zoom = s.zoom();
    // The window clears to the terminals' background, and draws no fill for it. Rune clears each
    // frame to the root's fill color, opaque whatever its alpha (`clear_color`), and paints a
    // fill only where it isn't transparent: so the background costs the GPU nothing, where a
    // fill that size costs it about 5 ms a frame at 5K (`docs/latency.md` "At rest").
    still(el().key("window").fill(s.background().alpha(0.0)))
        .w_full()
        .h_full()
        .on_key_preview(State::preview_key)
        .on_paste_content(|s: &mut State, content, tx| s.pasted(content, tx))
        .on_key_up(|s: &mut State, ev, tx| {
            let pane = s.keyboard_surface();
            tx.focused().is_none() && pane.is_some_and(|pane| s.released(&pane, ev, tx))
        })
        // Where a right-click was: a menu it opens opens there.
        .on_any_press(move |s: &mut State, button, p, _| {
            if button == rune::PointerButton::Secondary {
                s.menu_at = Some((p.window_x / zoom, p.window_y / zoom));
            }
        })
        .child(content)
        .children(peek)
        .children(popup)
        .children(toasts)
        .children(which_key)
}

/// `root` and everything in it with no animation (`AGENTS.md`): every change lands in the frame
/// that draws it. Rune animates by default, and each of these, set on the root, holds for the
/// whole tree below it, the popups, menus and toasts included:
///
/// - `instant_changes`: layout (a resize, the sidebar's room, a split), opacity and transforms
///   land at once, and what comes or goes enters and leaves in one frame, with no fade;
/// - `motion(Spring::NONE)`: colours (a selection, a pill's look, a theme) change at once;
/// - `hover_motion_within`: a hover highlight comes and goes at once, without its 0.1 s fade.
///
/// Loops (the working spinner, the one motion allowed) keep turning: none of these stop them.
fn still(root: El) -> El {
    root.instant_changes()
        .motion(rune::Spring::NONE)
        .hover_motion_within(rune::Anim::INSTANT, rune::Anim::INSTANT)
}

/// Rune's tokens in the theme's colors.
fn tokens(s: &State, cx: &Cx<State>) -> rune::tok::Theme {
    s.config
        .theme
        .tokens(s.config.settings.dark(cx.system_dark()))
}

/// The app's name in the middle, before any core: the hello window.
fn hello(s: &State, cx: &mut Cx<State>) -> El {
    let t = tokens(s, cx);
    col()
        .key("root")
        .w_full()
        .h_full()
        .center()
        .fill(t.bg)
        .child(
            text(TITLE)
                .key("title")
                .font(s.ui_font(13.0, 400.0))
                .color(t.text_secondary),
        )
}

/// Fixture panes in a square-ish grid (two, four and nine panes are 2 × 1, 2 × 2 and 3 × 3)
/// with a 1 px gap, nothing around them: what the Ghostty pixel diff compares.
fn fixture_panes(s: &State, cx: &mut Cx<State>) -> El {
    let t = tokens(s, cx);
    let face = s.face(cx.env().scale);
    let gap = 1.0 / face.scale;
    let pane = |p: &TerminalPane| el().grow(1.0).h_full().child(p.view(&face, &s.look, t.bg));
    let per_row = (s.panes.len() as f32).sqrt().ceil() as usize;
    let rows = s.panes.chunks(per_row).map(|panes| {
        row()
            .w_full()
            .grow(1.0)
            .gap(gap)
            .children(panes.iter().map(pane))
    });
    col()
        .key("root")
        .w_full()
        .h_full()
        .gap(gap)
        .fill(t.bg)
        .children(rows)
}

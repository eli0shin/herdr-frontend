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

pub const TITLE: &str = "Horde";

pub const APP_ID: &str = "com.eli0shin.horde";

pub const SIZE: (f32, f32) = (1200.0, 800.0);

pub const SMOOTHING: FontSmoothing = if cfg!(target_os = "linux") {
    FontSmoothing::Hinted
} else {
    FontSmoothing::Off
};

pub fn app() -> App<State> {
    App::new(spec())
        .font_smoothing(SMOOTHING)
        .on_focus(State::on_focus)
        .on_modifiers(State::on_modifiers)
        .on_ime(State::on_ime)
}

pub fn live(link: Live, home: Option<Home>) -> App<State> {
    live_with(link, home, e2e::enabled())
}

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
                s.native_spinners = cfg!(target_os = "macos");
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

pub fn embedded(link: Box<dyn link::Link>, home: Option<Home>) -> (AppSpec<State>, State) {
    let keeper = window::Keeper::new(home.clone());
    let mut s = State::new(Box::new(link::Offline), home, keeper);
    s.native_spinners = false;
    s.connect(link);
    (spec(), s)
}

pub fn embedded_runtime(rt: &mut rune::Runtime<State>) {
    rt.set_font_smoothing(SMOOTHING);
}

const REVEAL: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

fn reveal(dir: &std::path::Path) {
    if let Err(e) = herdr_client::process::spawn(std::process::Command::new(REVEAL).arg(dir)) {
        eprintln!("horde: {REVEAL} {}: {e}", dir.display());
    }
}

pub fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: scenes::SCENES,
        setup: Some(State::setup),
        poll: Some(State::poll),
        on_key: Some(State::on_key),
        ..AppSpec::new(TITLE, SIZE, State::default, view)
    }
}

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
    let popup = view::popup::view(s, cx)
        .or_else(|| view::copy::view(s))
        .map(|e| e.mark(over::OVER));
    let peek = view::peek::view(s, cx).map(|e| e.mark(over::OVER));
    let toasts = toast::view(s, ios::view::toast_lift(s, cx));
    let which_key = view::which_key::view(s, cx).map(|e| e.mark(over::OVER));
    let zoom = s.zoom();
    still(el().key("window").fill(s.background().alpha(0.0)))
        .w_full()
        .h_full()
        .on_key_preview(State::preview_key)
        .on_paste_content(|s: &mut State, content, tx| s.pasted(content, tx))
        .on_key_up(|s: &mut State, ev, tx| {
            let pane = s.keyboard_surface();
            tx.focused().is_none() && pane.is_some_and(|pane| s.released(&pane, ev, tx))
        })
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

fn still(root: El) -> El {
    root.instant_changes()
        .motion(rune::Spring::NONE)
        .hover_motion_within(rune::Anim::INSTANT, rune::Anim::INSTANT)
}

fn tokens(s: &State, cx: &Cx<State>) -> rune::tok::Theme {
    s.config
        .theme
        .tokens(s.config.settings.dark(cx.system_dark()))
}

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

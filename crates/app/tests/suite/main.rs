//! The app's integration tests in one test binary: one compile and one link of the app for them
//! all, instead of one for each file, and the files' tests run in parallel (`docs/ci.md`). No test
//! changes what the whole process shares: what one needs (a home, an isolated core, an
//! environment) goes into the code under test or the child it starts, and a test that needs a
//! process of its own runs there ([`own_process`]).

// Shared by `switching` and `no_animations`, which `cfg(no_drawn_frames)` leaves out.
#[cfg(not(no_drawn_frames))]
#[path = "../frames/mod.rs"]
mod frames;

// The model crate's fake core, for `control`.
#[path = "../../../model/tests/support/mod.rs"]
mod fake_core;
mod own_process;
// Isolated herdr-cores and child processes (herdr-client's test support).
#[path = "../../../herdr-client/tests/support/mod.rs"]
mod support;
// The whole app as the window runs it, on an isolated core.
#[path = "../window/mod.rs"]
mod window;

mod agent_jump;
mod attention;
mod control;
mod copy_mode;
mod glyph_placement;
mod harness_probes;
mod hello_window;
mod input;
mod install_script;
mod install_script_linux;
mod ios_input;
mod isolated_core;
mod keymap;
mod latency_harness;
mod look;
mod machines;
mod migrate;
mod multi_viewer;
mod no_animations;
mod panes;
mod peek;
mod popups;
mod remote_machine;
mod resize_redraw;
mod scrollback;
mod send_files;
mod shell;
mod sidebar;
mod spinners;
mod switching;
mod tab_area;
mod tabs;
mod terminal_view;
mod tool_calls;
mod top_bar;
mod two_viewers;
mod update_race;
mod updates;
mod version;
mod window_control;

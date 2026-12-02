//! The app's integration tests in one test binary: one compile and one link of the app for them
//! all, instead of one for each file, and the files' tests run in parallel (`docs/ci.md`). A test
//! that changes what the whole process shares (its environment, every isolated core it started)
//! keeps a binary of its own in `tests/`.

// Shared by `switching` and `no_animations`, which `cfg(no_drawn_frames)` leaves out.
#[cfg(not(no_drawn_frames))]
#[path = "../frames/mod.rs"]
mod frames;

mod agent_jump;
mod attention;
mod copy_mode;
mod glyph_placement;
mod hello_window;
mod input;
mod install_script;
mod install_script_linux;
mod ios_input;
mod keymap;
mod latency_harness;
mod look;
mod machines;
mod migrate;
mod no_animations;
mod panes;
mod peek;
mod popups;
mod scrollback;
mod shell;
mod spinners;
mod switching;
mod tab_area;
mod tabs;
mod terminal_view;
mod top_bar;
mod updates;
mod version;

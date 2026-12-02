//! The terminal crate's integration tests in one test binary: one compile and one link for them
//! all, instead of one for each file, and the files' tests run in parallel (`docs/ci.md`).

#[path = "../common/mod.rs"]
mod common;

mod copy;
mod coretext;
mod golden;
mod images;
mod repaint;
mod replay;
mod vt;
mod worker;

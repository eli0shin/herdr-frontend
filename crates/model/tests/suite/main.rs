//! The model's integration tests in one test binary: one compile and one link for them all,
//! instead of one for each file, and the files' tests run in parallel (`docs/ci.md`).

#[path = "../support/mod.rs"]
mod support;

mod agents;
mod attention;
mod checkouts;
mod control;
mod dead_spaces;
mod layout;
mod links;
mod modes;
mod owner;
mod peek;
mod popups;
mod review;
mod tabs;
mod which_key;

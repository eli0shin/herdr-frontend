#![cfg(not(no_drawn_frames))]

use crate::frames;

use frames::{AT, FPS, HOLD, Pixels, START, assert_swaps, run};

#[test]
fn clicking_an_agent_swaps_its_terminal_in_at_once() {
    let script = serde_json::json!([{ "t": AT, "type": "tap", "key": "ag-t15" }]);
    let run = run("agent", "shell-agents", script, "work");
    assert_swaps("clicking an agent", &run, AT + HOLD);
}

#[test]
fn clicking_an_agent_in_another_space_swaps_the_sidebar_at_once() {
    let script = serde_json::json!([{ "t": AT, "type": "tap", "key": "ag-t15" }]);
    let run = run("agent-list", "shell-agents", script, "ag-list");
    let released = ((AT + HOLD - START) * FPS).ceil() as usize;
    let after = &run.frames[run.frames.len() - 1];
    assert!(run.frames[0] != *after, "the click moved the selection");
    for (i, frame) in run.frames.iter().enumerate().skip(released + 1) {
        assert!(
            frame == after,
            "frame {i} (t = {:.3} s) is not the list after the click, {} pixels differ",
            run.t(i),
            frame.differing(after),
        );
    }
}

#[test]
fn clicking_a_tab_swaps_its_panes_in_at_once() {
    let script = serde_json::json!([
        { "t": AT, "type": "tap", "key": "tab-tb-logs" },
        { "t": AT + HOLD + 0.02, "type": "move", "x": 100, "y": 600 },
    ]);
    let run = run("tab", "shell", script, "main");
    assert_swaps("clicking a tab", &run, AT + HOLD);
}

#[test]
fn the_next_tab_swaps_the_strip_and_the_panes_at_once() {
    let script = serde_json::json!([{ "t": AT, "type": "key", "name": "Tab", "ctrl": true }]);
    let run = run("next-tab", "shell", script, "work");
    assert_swaps("the next tab", &run, AT);
}

#[test]
fn a_space_key_swaps_the_window_at_once() {
    let script = serde_json::json!([{ "t": AT, "type": "key", "name": "2", "ctrl": true }]);
    let run = run("space-key", "shell-spaces", script, "window");
    assert_swaps("a space key", &run, AT);
}

#[test]
fn picking_a_space_swaps_the_window_at_once() {
    let script = serde_json::json!([
        { "t": 0.05, "type": "key", "name": "Down" },
        { "t": AT, "type": "key", "name": "Enter" },
    ]);
    let run = run("space-picker", "shell-space-picker", script, "window");
    assert_swaps("picking a space", &run, AT);
}

#[test]
fn closing_the_space_picker_closes_it_at_once() {
    let script = serde_json::json!([{ "t": AT, "type": "key", "name": "Escape" }]);
    let run = run(
        "space-picker-closed",
        "shell-space-picker",
        script,
        "window",
    );
    assert_swaps("closing the space picker", &run, AT);
}

#[test]
fn resizing_a_pane_keeps_its_terminal_on_its_pane() {
    let script = serde_json::json!([
        { "t": AT, "type": "key", "name": "l", "alt": true, "shift": true },
    ]);
    let run = run("resize-panes", "shell", script, "main");
    let count = |p: &Pixels| p.count(run.gap);
    let (before, after) = (&run.frames[0], &run.frames[run.frames.len() - 1]);
    assert!(before != after, "the panes resized");
    let most = count(before).max(count(after)) + before.height;
    for (i, frame) in run.frames.iter().enumerate() {
        assert!(
            count(frame) <= most,
            "frame {i}: {} pixels of the gaps' color, at most {most} at rest",
            count(frame)
        );
    }
}

use std::path::Path;

use crate::support::IsolatedCore;
use crate::window::{
    Scratch, bare_launch, cli, cli_without_window, connect, is_live, json_of, layout, layout_until,
    ls, ok, open, run, run_sh, set_layout, space_in, status, until,
};
use herdr_frontend::State;
use herdr_frontend::fixtures::{pane, split, tab};
use herdr_proto::methods::{TerminalKill, TerminalLabel};
use rune::Runtime;
use serde_json::{Value, json};

const PI: &str = r"printf '\033]7501;state=idle:app=pi\033\\'; exec cat";
const CLAUDE: &str = r"printf '\033]7501;state=working:app=claude\033\\'; exec cat";

fn fresh(kind: &str, n: u128) -> String {
    format!("{kind}{n:032x}")
}

fn local_spaces(listed: &Value) -> Vec<&Value> {
    listed["spaces"]
        .as_array()
        .expect("ls has spaces")
        .iter()
        .filter(|s| s["machine"].is_null())
        .collect()
}

fn terminals_of(space: &Value) -> Vec<&str> {
    space["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|tab| tab["terminals"].as_array().into_iter().flatten())
        .filter_map(|t| t["terminal"].as_str())
        .collect()
}

fn ls_until<T>(
    rt: &mut Runtime<State>,
    home: &Path,
    what: &str,
    mut found: impl FnMut(&Value) -> Option<T>,
) -> T {
    let mut got = None;
    until(rt, what, |rt| {
        got = found(&rt.state.model.ls());
        got.is_some()
    });
    found(&ls(rt, home)).unwrap_or_else(|| panic!("{what}: not in `horde ls`"))
}

fn hc_run(core: &IsolatedCore, args: &[&str]) -> String {
    let mut all = vec!["run"];
    all.extend_from_slice(args);
    let out = core.hc(&all);
    assert!(out.status.success(), "hc {all:?}: {out:?}");
    let reply: Value =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"));
    reply["address"]
        .as_str()
        .or_else(|| reply["terminal"]["address"].as_str())
        .unwrap_or_else(|| panic!("no address in {reply}"))
        .to_owned()
}

#[test]
fn repos_workspace_manager_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let a = run(&conn, &core);
    let folder = core.folder().display().to_string();
    let worktree = core.folder().join("repo-feature");
    let other = core.folder().join("repo-other");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let (worktree, other) = (worktree.display().to_string(), other.display().to_string());
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "work", "folder": folder, "tabs": [
                tab("tb-1", "1", split("tb-1", "row", vec![pane("pn-a", &a)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("repos");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    let listed = ls_until(&mut rt, home, "the seeded space", |l| {
        local_spaces(l)
            .iter()
            .any(|s| terminals_of(s).contains(&a.as_str()))
            .then(|| l.clone())
    });
    let work = local_spaces(&listed)[0];
    assert_eq!(
        (&work["id"], &work["name"], &work["folder"]),
        (&json!("sp-1"), &json!("work"), &json!(folder))
    );

    let args = format!(r#"{{"name":"repo@feature","folder":{worktree:?},"focus":false}}"#);
    let out = cli(&mut rt, home, &["do", "space.new", &args]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let space = json_of(&out)["space"]
        .as_str()
        .expect("space.new answers the space id")
        .to_owned();
    assert_eq!(status(&mut rt, home)["space"], "sp-1", "focus: false");
    let listed = ls(&mut rt, home);
    let made = local_spaces(&listed)
        .into_iter()
        .find(|s| s["id"] == space.as_str())
        .expect("the new space");
    assert_eq!(
        (&made["name"], &made["folder"]),
        (&json!("repo@feature"), &json!(worktree))
    );

    let args = format!(r#"{{"id":"{space}","name":"repo@feature-2"}}"#);
    ok(&mut rt, home, &["do", "space.rename", &args]);
    layout_until(&mut rt, &conn, "the rename in the core's layout", |doc| {
        space_in(doc, &space).is_some_and(|s| s["name"] == "repo@feature-2")
    });

    let args = format!(r#"{{"id":"{space}"}}"#);
    ok(&mut rt, home, &["do", "space.select", &args]);
    assert_eq!(status(&mut rt, home)["space"], space.as_str());
    let out = bare_launch(&mut rt, &core, home);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert_eq!(status(&mut rt, home)["space"], space.as_str());

    let args = format!(r#"{{"name":"repo@other","folder":{other:?}}}"#);
    let out = cli(&mut rt, home, &["do", "space.new", &args]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let shown = json_of(&out)["space"].as_str().unwrap().to_owned();
    assert_eq!(status(&mut rt, home)["space"], shown.as_str());

    let terminal = terminals_of(
        local_spaces(&ls(&mut rt, home))
            .into_iter()
            .find(|s| s["id"] == space.as_str())
            .unwrap(),
    )[0]
    .to_owned();
    let args = format!(r#"{{"id":"{space}","confirmed":true}}"#);
    ok(&mut rt, home, &["do", "space.close", &args]);
    assert!(
        local_spaces(&ls(&mut rt, home))
            .iter()
            .all(|s| s["id"] != space.as_str())
    );
    until(&mut rt, "the closed space's terminal to end", |_| {
        !is_live(&conn, &terminal)
    });
    let args = format!(r#"{{"id":"{space}","confirmed":true}}"#);
    let out = cli(&mut rt, home, &["do", "space.close", &args]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(json_of(&out)["error"].is_string(), "{out:?}");

    drop(rt);
    let out = cli_without_window(home, &["ls"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("no Herdr window"),
        "{out:?}"
    );
}

#[test]
fn repos_label_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let (main, other) = (run(&conn, &core), run(&conn, &core));
    let folder = core.folder().display().to_string();
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "repo", "folder": folder, "tabs": [
                tab("tb-1", "1", split("tb-1", "row", vec![pane("pn-m", &main)])),
            ]},
            {"id": "sp-2", "name": "repo@other", "folder": folder, "tabs": [
                tab("tb-2", "1", split("tb-2", "row", vec![pane("pn-o", &other)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("repos-labels");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    ls_until(&mut rt, home, "the seeded spaces", |l| {
        local_spaces(l)
            .iter()
            .any(|s| terminals_of(s).contains(&other.as_str()))
            .then_some(())
    });
    assert_eq!(status(&mut rt, home)["space"], "sp-1");
    let label = |terminal: &str, labels: &[(&str, &str)]| {
        conn.call(TerminalLabel {
            terminal: terminal.into(),
            labels: labels
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            ..Default::default()
        })
        .wait()
        .expect("terminal.label");
    };

    let (space, tab_id) = (fresh("sp", 0x5e), fresh("tb", 0x5e));
    let shell = hc_run(
        &core,
        &[
            "--bg",
            "--json",
            "--no-parent",
            "--keep",
            "--cwd",
            &folder,
            "--label",
            &format!("herdr.space={space}"),
            "--label",
            &format!("herdr.tab={tab_id}"),
            "--label",
            "herdr.seen=0",
            "--label",
            &format!("herdr.focus_from={main}"),
            "--",
            "/bin/sh",
            "-c",
            "exec cat",
        ],
    );
    until(&mut rt, "the new space to take focus", |rt| {
        rt.state.model.focused_terminal() == Some(shell.as_str())
    });
    assert_eq!(status(&mut rt, home)["space"], space.as_str());

    ok(
        &mut rt,
        home,
        &["do", "agent.focus", &json!({"terminal": main}).to_string()],
    );
    for nonce in ["5eed01", "5eed02"] {
        label(&other, &[("herdr.focus_from", &format!("{main}#{nonce}"))]);
        until(&mut rt, "sp-2 to take focus", |rt| {
            rt.state.model.focused_terminal() == Some(other.as_str())
        });
        assert_eq!(status(&mut rt, home)["space"], "sp-2");
        ok(
            &mut rt,
            home,
            &["do", "agent.focus", &json!({"terminal": main}).to_string()],
        );
    }

    ok(
        &mut rt,
        home,
        &["do", "agent.focus", &json!({"terminal": shell}).to_string()],
    );
    label(
        &shell,
        &[
            ("herdr.space", ""),
            ("herdr.tab", ""),
            ("herdr.close_to", &main),
        ],
    );
    let mut doc = layout(&conn);
    doc["spaces"]
        .as_array_mut()
        .unwrap()
        .retain(|s| s["id"] != space.as_str());
    set_layout(&conn, doc);
    conn.call(TerminalKill {
        terminal: shell.clone(),
        ..Default::default()
    })
    .wait()
    .expect("terminal.kill");
    until(&mut rt, "the space to leave", |rt| {
        !rt.state.model.ls().to_string().contains(space.as_str())
    });
    let shown = status(&mut rt, home);
    assert_eq!(
        (&shown["space"], &shown["focused_pane"]),
        (&json!("sp-1"), &json!("pn-m"))
    );
}

#[test]
fn spawn_worker_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let orchestrator = run_sh(&conn, &core, PI);
    let folder = core.folder().display().to_string();
    let worktree = core.folder().join("repo-042-implement-widget");
    std::fs::create_dir_all(&worktree).unwrap();
    let worktree = worktree.display().to_string();
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "repo@main", "folder": folder, "tabs": [
                tab("tb-1", "1", split("tb-1", "row", vec![pane("pn-a", &orchestrator)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("spawn");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    ls_until(&mut rt, home, "the orchestrator's terminal", |l| {
        local_spaces(l)
            .iter()
            .any(|s| terminals_of(s).contains(&orchestrator.as_str()))
            .then_some(())
    });
    let worker = "repo@042-implement-widget";
    assert!(
        local_spaces(&ls(&mut rt, home))
            .iter()
            .all(|s| s["name"] != worker)
    );

    let (space, tab_id) = (fresh("sp", 0x42), fresh("tb", 0x42));
    let terminal = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--cwd",
            &worktree,
            "--label",
            &format!("herdr.space={space}"),
            "--label",
            &format!("herdr.tab={tab_id}"),
            "--",
            "/bin/sh",
            "-c",
            PI,
        ],
    );
    ls_until(&mut rt, home, "the adopted worker space", |l| {
        l["spaces"]
            .as_array()?
            .iter()
            .any(|s| s["id"] == space.as_str())
            .then_some(())
    });
    let out = cli(
        &mut rt,
        home,
        &["do", "space.rename", "--id", &space, "--name", worker],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let listed = ls(&mut rt, home);
    let named: Vec<&Value> = local_spaces(&listed)
        .into_iter()
        .filter(|s| s["name"] == worker)
        .collect();
    assert_eq!(named.len(), 1, "{listed}");
    assert_eq!(named[0]["id"], space.as_str());
    assert_eq!(named[0]["tabs"][0]["id"], tab_id.as_str());
    assert_eq!(terminals_of(named[0]), vec![terminal.as_str()]);
    assert_eq!(status(&mut rt, home)["space"], "sp-1");

    let again = fresh("tb", 0x43);
    let recovered = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--cwd",
            &worktree,
            "--label",
            &format!("herdr.space={space}"),
            "--label",
            &format!("herdr.tab={again}"),
            "--",
            "/bin/sh",
            "-c",
            PI,
        ],
    );
    let tabs = ls_until(&mut rt, home, "the recovered worker's tab", |l| {
        let s = l["spaces"]
            .as_array()?
            .iter()
            .find(|s| s["id"] == space.as_str())?;
        let tabs = s["tabs"].as_array()?;
        tabs.iter()
            .any(|t| t["id"] == again.as_str())
            .then(|| tabs.clone())
    });
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[1]["terminals"][0]["terminal"], recovered.as_str());
    assert_eq!(status(&mut rt, home)["space"], "sp-1");
}

#[test]
fn agent_status_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let (pi, shell, claude) = (
        run_sh(&conn, &core, PI),
        run(&conn, &core),
        run_sh(&conn, &core, CLAUDE),
    );
    let folder = core.folder().display().to_string();
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "work", "folder": folder, "tabs": [
                tab("tb-1", "Review", split("tb-1", "row", vec![pane("pn-a", &pi), pane("pn-b", &shell)])),
                tab("tb-2", "Fix", split("tb-2", "row", vec![pane("pn-c", &claude)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("agents");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    let agents = ls_until(&mut rt, home, "both agents' status", |l| {
        let mut agents = Vec::new();
        for space in local_spaces(l) {
            for (index, tab) in space["tabs"].as_array()?.iter().enumerate() {
                for term in tab["terminals"].as_array()? {
                    if term["app"].is_string() {
                        agents.push(json!({
                            "space_id": space["id"], "space": space["name"],
                            "tab_id": tab["id"], "tab": tab["name"], "index": index,
                            "terminal": term["terminal"], "pane": term["pane"],
                            "app": term["app"], "status": term["status"],
                        }));
                    }
                }
            }
        }
        (agents.len() == 2).then_some(agents)
    });
    assert_eq!(
        agents,
        vec![
            json!({"space_id": "sp-1", "space": "work", "tab_id": "tb-1", "tab": "Review",
                   "index": 0, "terminal": pi, "pane": "pn-a", "app": "pi", "status": "idle"}),
            json!({"space_id": "sp-1", "space": "work", "tab_id": "tb-2", "tab": "Fix",
                   "index": 1, "terminal": claude, "pane": "pn-c", "app": "claude",
                   "status": "working"}),
        ]
    );

    ok(&mut rt, home, &["do", "agent.focus", "--terminal", &claude]);
    let shown = status(&mut rt, home);
    assert_eq!(
        (&shown["tab"], &shown["focused_pane"]),
        (&json!("tb-2"), &json!("pn-c"))
    );

    ok(&mut rt, home, &["do", "pane.close", "--pane", "pn-b"]);
    until(&mut rt, "the closed pane's terminal to end", |_| {
        !is_live(&conn, &shell)
    });

    let resumed_tab = fresh("tb", 0x7e);
    let resumed = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--cwd",
            &folder,
            "--label",
            "herdr.space=sp-1",
            "--label",
            &format!("herdr.tab={resumed_tab}"),
            "--",
            "/bin/sh",
            "-c",
            PI,
        ],
    );
    ls_until(&mut rt, home, "the resumed tab", |l| {
        local_spaces(l)
            .iter()
            .flat_map(|s| s["tabs"].as_array().into_iter().flatten())
            .any(|t| t["id"] == resumed_tab.as_str())
            .then_some(())
    });
    ok(
        &mut rt,
        home,
        &[
            "do",
            "tab.rename",
            "--id",
            &resumed_tab,
            "--name",
            "Old label",
        ],
    );
    let listed = ls(&mut rt, home);
    let resumed_in = local_spaces(&listed)[0]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == resumed_tab.as_str())
        .unwrap()
        .clone();
    assert_eq!(resumed_in["name"], "Old label");
    assert_eq!(resumed_in["terminals"][0]["terminal"], resumed.as_str());
    assert_eq!(status(&mut rt, home)["tab"], "tb-2");
}

#[test]
fn code_review_tui_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let (queue, build) = (run(&conn, &core), run(&conn, &core));
    let folder = core.folder().display().to_string();
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "work", "folder": folder, "tabs": [
                tab("tb-1", "Review Queue", split("tb-1", "row", vec![pane("pn-q", &queue)])),
                tab("tb-2", "build", split("tb-2", "row", vec![pane("pn-b", &build)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("review");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    let space = ls_until(&mut rt, home, "the Review Queue's terminal", |l| {
        local_spaces(l)
            .into_iter()
            .find(|s| terminals_of(s).contains(&queue.as_str()))
            .map(|s| s["id"].as_str().unwrap().to_owned())
    });
    assert_eq!(space, "sp-1");

    let (go, focused) = (home.join("go"), home.join("focused"));
    let focus_queue = format!(
        "{} do agent.focus '{}'",
        env!("CARGO_BIN_EXE_horde"),
        json!({"terminal": queue})
    );
    let script = format!(
        "while [ ! -e '{}' ]; do sleep 0.05; done; {focus_queue}; echo $? > '{}'",
        go.display(),
        focused.display()
    );
    let tab_id = fresh("tb", 0x5e);
    let review = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--json",
            "--cwd",
            &folder,
            "--label",
            &format!("herdr.space={space}"),
            "--label",
            &format!("herdr.tab={tab_id}"),
            "--",
            "/usr/bin/env",
            &format!("HORDE_HOME={}", home.display()),
            "/bin/sh",
            "-c",
            &script,
        ],
    );
    ls_until(&mut rt, home, "the review tab", |l| {
        local_spaces(l)
            .iter()
            .flat_map(|s| s["tabs"].as_array().into_iter().flatten())
            .any(|t| {
                t["id"] == tab_id.as_str()
                    && t["terminals"]
                        .as_array()
                        .is_some_and(|ts| ts.iter().any(|x| x["terminal"] == review.as_str()))
            })
            .then_some(())
    });
    let args = json!({"id": tab_id, "name": "Review #97"}).to_string();
    ok(&mut rt, home, &["do", "tab.rename", &args]);
    let args = json!({"terminal": review}).to_string();
    ok(&mut rt, home, &["do", "agent.focus", &args]);
    let shown = status(&mut rt, home);
    assert_eq!(shown["tab"], tab_id.as_str());
    let listed = ls(&mut rt, home);
    let tab = local_spaces(&listed)[0]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == tab_id.as_str())
        .unwrap()
        .clone();
    assert_eq!(tab["name"], "Review #97");
    assert_eq!(shown["focused_pane"], tab["terminals"][0]["pane"]);

    std::fs::write(&go, "").unwrap();
    until(&mut rt, "the review tab to leave", |rt| {
        !rt.state.model.ls().to_string().contains(tab_id.as_str())
    });
    assert_eq!(
        std::fs::read_to_string(&focused).unwrap().trim(),
        "0",
        "the cleanup's agent.focus succeeded"
    );
    assert!(!is_live(&conn, &review), "the review terminal ended");
    let listed = ls(&mut rt, home);
    let tabs: Vec<&Value> = local_spaces(&listed)[0]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(
        tabs.iter().map(|t| &t["id"]).collect::<Vec<_>>(),
        [&json!("tb-1"), &json!("tb-2")]
    );
    let shown = status(&mut rt, home);
    assert_eq!(
        (&shown["tab"], &shown["focused_pane"]),
        (&json!("tb-1"), &json!("pn-q"))
    );
}

#[test]
fn code_review_tui_label_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let (queue, build) = (run(&conn, &core), run(&conn, &core));
    let folder = core.folder().display().to_string();
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "work", "folder": folder, "tabs": [
                tab("tb-1", "Review Queue", split("tb-1", "row", vec![pane("pn-q", &queue)])),
                tab("tb-2", "build", split("tb-2", "row", vec![pane("pn-b", &build)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("review-labels");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    ls_until(&mut rt, home, "the Review Queue's terminal", |l| {
        local_spaces(l)
            .iter()
            .any(|s| terminals_of(s).contains(&queue.as_str()))
            .then_some(())
    });
    assert_eq!(status(&mut rt, home)["tab"], "tb-1");

    let go = home.join("go");
    let script = format!("while [ ! -e '{}' ]; do sleep 0.05; done", go.display());
    let tab_id = fresh("tb", 0x1a);
    let review = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--json",
            "--cwd",
            &folder,
            "--label",
            "herdr.space=sp-1",
            "--label",
            &format!("herdr.tab={tab_id}"),
            "--label",
            "herdr.tab_name=Review #97",
            "--label",
            &format!("herdr.focus_from={queue}"),
            "--",
            "/bin/sh",
            "-c",
            &script,
        ],
    );
    until(&mut rt, "the review tab to take focus", |rt| {
        rt.state.model.focused_terminal() == Some(review.as_str())
    });
    let shown = status(&mut rt, home);
    assert_eq!(shown["tab"], tab_id.as_str());
    let listed = ls(&mut rt, home);
    let tabs: Vec<&Value> = local_spaces(&listed)[0]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    assert_eq!(
        tabs.iter().map(|t| &t["id"]).collect::<Vec<_>>(),
        [&json!("tb-1"), &json!(tab_id), &json!("tb-2")],
        "after the tab shown"
    );
    assert_eq!(tabs[1]["name"], "Review #97");
    layout_until(&mut rt, &conn, "the name in the document", |doc| {
        doc["spaces"][0]["tabs"][1]["name"] == "Review #97"
    });

    std::fs::write(&go, "").unwrap();
    until(&mut rt, "the review tab to leave", |rt| {
        !rt.state.model.ls().to_string().contains(tab_id.as_str())
    });
    assert!(!is_live(&conn, &review), "the review terminal ended");
    let shown = status(&mut rt, home);
    assert_eq!(
        (&shown["tab"], &shown["focused_pane"]),
        (&json!("tb-1"), &json!("pn-q"))
    );
}

#[test]
fn a_review_tab_closed_from_the_window_goes_back_to_the_review_queue() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let (notes, build) = (run(&conn, &core), run(&conn, &core));
    let folder = core.folder().display().to_string();
    let queue = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--json",
            "--cwd",
            &folder,
            "--label",
            "dotfiles.review=1",
            "--",
            "/bin/sh",
            "-c",
            "exec cat",
        ],
    );
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "work", "folder": folder, "tabs": [
                tab("tb-0", "notes", split("tb-0", "row", vec![pane("pn-n", &notes)])),
                tab("tb-1", "review", split("tb-1", "row", vec![pane("pn-q", &queue)])),
                tab("tb-2", "build", split("tb-2", "row", vec![pane("pn-b", &build)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("review-close");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    ls_until(&mut rt, home, "the Review Queue's terminal", |l| {
        local_spaces(l)
            .iter()
            .any(|s| terminals_of(s).contains(&queue.as_str()))
            .then_some(())
    });
    ok(
        &mut rt,
        home,
        &["do", "agent.focus", &json!({"terminal": queue}).to_string()],
    );
    let tab_id = fresh("tb", 0xd1);
    let diff = hc_run(
        &core,
        &[
            "--bg",
            "--keep",
            "--no-parent",
            "--json",
            "--cwd",
            &folder,
            "--label",
            "herdr.space=sp-1",
            "--label",
            &format!("herdr.tab={tab_id}"),
            "--",
            "/bin/sh",
            "-c",
            "exec cat",
        ],
    );
    ls_until(&mut rt, home, "the Diff tab", |l| {
        local_spaces(l)
            .iter()
            .flat_map(|s| s["tabs"].as_array().into_iter().flatten())
            .any(|t| t["id"] == tab_id.as_str())
            .then_some(())
    });
    ok(
        &mut rt,
        home,
        &["do", "agent.focus", &json!({"terminal": diff}).to_string()],
    );
    assert_eq!(status(&mut rt, home)["tab"], tab_id.as_str());

    ok(&mut rt, home, &["do", "pane.close", "{}"]);
    until(&mut rt, "the Diff tab to leave", |rt| {
        !rt.state.model.ls().to_string().contains(tab_id.as_str())
    });
    until(&mut rt, "the Diff terminal to end", |_| {
        !is_live(&conn, &diff)
    });
    let shown = status(&mut rt, home);
    assert_eq!(
        (&shown["tab"], &shown["focused_pane"]),
        (&json!("tb-1"), &json!("pn-q")),
        "back on the Review Queue, not tb-0 to its left"
    );
}

#[test]
fn auto_session_name_calls() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let (lead, second) = (run_sh(&conn, &core, PI), run_sh(&conn, &core, PI));
    let folder = core.folder().display().to_string();
    set_layout(
        &conn,
        json!({"spaces": [
            {"id": "sp-1", "name": "work", "folder": folder, "tabs": [
                tab("tb-1", "", split("tb-1", "row", vec![pane("pn-a", &lead), pane("pn-b", &second)])),
            ]},
        ]}),
    );
    let scratch = Scratch::new("pi");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home);
    let (id, name, lead_of) = ls_until(&mut rt, home, "both Pis' status", |l| {
        let tabs: Vec<&Value> = l["spaces"]
            .as_array()?
            .iter()
            .flat_map(|s| s["tabs"].as_array().into_iter().flatten())
            .collect();
        let tab = tabs.into_iter().find(|t| {
            t["terminals"]
                .as_array()
                .is_some_and(|ts| ts.iter().any(|x| x["terminal"] == second.as_str()))
        })?;
        let pis: Vec<&Value> = tab["terminals"]
            .as_array()?
            .iter()
            .filter(|x| x["app"] == "pi")
            .collect();
        (pis.len() == 2).then(|| {
            (
                tab["id"].as_str().unwrap().to_owned(),
                tab["name"].as_str().unwrap().to_owned(),
                pis[0]["terminal"].as_str().unwrap().to_owned(),
            )
        })
    });
    assert_eq!((id.as_str(), lead_of.as_str()), ("tb-1", lead.as_str()));
    assert_eq!(name, "1");

    let args = json!({"id": id, "name": "Fix login flow"}).to_string();
    ok(&mut rt, home, &["do", "tab.rename", &args]);
    layout_until(&mut rt, &conn, "the tab name in the core's layout", |doc| {
        space_in(doc, "sp-1").is_some_and(|s| s["tabs"][0]["name"] == "Fix login flow")
    });
    assert_eq!(
        ls(&mut rt, home)["spaces"][0]["tabs"][0]["name"],
        "Fix login flow"
    );
}

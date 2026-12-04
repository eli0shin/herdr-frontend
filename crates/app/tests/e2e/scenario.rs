use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::apps::{App, Rest, Which};
use crate::isolated::Core;
use crate::report::{Shot, StepRecord};
use crate::seed::World;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    #[serde(skip)]
    pub id: String,
    pub title: String,
    pub inventory: String,
    #[serde(default)]
    pub notes: String,
    pub steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub status: Option<AgentStatus>,
    #[serde(default)]
    pub adopt: Option<Adopt>,
    #[serde(default)]
    pub send: Option<Send>,
    #[serde(rename = "do", default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Option<Value>,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(rename = "type", default)]
    pub text: Option<String>,
    #[serde(rename = "herdr-app", default)]
    pub herdr_app: Option<Value>,
    #[serde(default)]
    pub restart: bool,
    #[serde(default)]
    pub launch_from_exec: bool,
    #[serde(default)]
    pub wait: f64,
    #[serde(default)]
    pub expect: Option<Expect>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    #[serde(default)]
    pub shows: Vec<String>,
    #[serde(default)]
    pub hides: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentStatus {
    pub agent: String,
    pub to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Adopt {
    pub name: String,
    pub space: String,
    pub tab: String,
    pub status: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Send {
    pub terminal: String,
    pub text: String,
}

pub fn load(dir: &Path) -> Result<Vec<Scenario>, String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
        .iter()
        .map(|path| {
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            let mut scenario: Scenario =
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            scenario.id = path.file_stem().unwrap().to_string_lossy().into_owned();
            for step in &scenario.steps {
                step.check()
                    .map_err(|e| format!("{}: step {:?}: {e}", path.display(), step.name))?;
            }
            Ok(scenario)
        })
        .collect()
}

impl Step {
    fn check(&self) -> Result<(), String> {
        if let Some(keys) = &self.keys {
            herdr_frontend::e2e::key_events(&json!({ "keys": keys }))?;
        }
        if self.command.is_some() && (self.keys.is_some() || self.text.is_some()) {
            return Err("do and keys or type: herdr-frontend would only get the do".into());
        }
        if self.args.is_some() && self.command.is_none() {
            return Err("args without do".into());
        }
        if self.restart && self.launch_from_exec {
            return Err("restart and launch_from_exec: each opens the app again".into());
        }
        if let Some(expect) = &self.expect {
            if expect.shows.is_empty() && expect.hides.is_empty() {
                return Err("expect: give shows or hides".into());
            }
            if expect
                .shows
                .iter()
                .chain(&expect.hides)
                .any(String::is_empty)
            {
                return Err("expect: an empty text matches everything".into());
            }
        }
        if let Some(over) = &self.herdr_app {
            let valid = over.get("skip").is_some_and(Value::is_string)
                || over.get("do").is_some_and(Value::is_string)
                || over.get("wait").is_some();
            if !valid {
                return Err(
                    "herdr-app: expected {\"do\", \"args\"}, {\"skip\": why} or {\"wait\": seconds}"
                        .into(),
                );
            }
            if over.get("wait").is_some_and(|w| w.as_f64().is_none()) {
                return Err("herdr-app: wait is a number of seconds".into());
            }
        }
        Ok(())
    }

    fn wait_for(&self, which: Which) -> f64 {
        let own = match which {
            Which::HerdrApp => self.herdr_app.as_ref().and_then(|o| o["wait"].as_f64()),
            Which::Frontend => None,
        };
        own.unwrap_or(self.wait)
    }
}

pub struct Run<'a> {
    pub dir: &'a Path,
    pub settle: Duration,
}

pub fn run(
    run: &Run,
    scenario: &Scenario,
    app: &mut App,
    core: &Core,
    world: &mut World,
) -> (Vec<Shot>, Option<String>) {
    let start = "opened on the seed".to_owned();
    let mut shots = vec![capture(run, app, core, 0, "start", None, start, true)];
    for (i, step) in scenario.steps.iter().enumerate() {
        let mut done = Vec::new();
        let mut ok = true;
        match change_core(step, core, world) {
            Ok(changes) => done.extend(changes),
            Err(e) => {
                done.push(e);
                ok = false;
            }
        }
        if step.restart {
            let reopened = app.restart(core).and_then(|()| app.wait_ready(core, None));
            if let Err(e) = reopened {
                return (shots, Some(format!("step {:?}: {e}", step.name)));
            }
            done.push("quit and opened again".into());
        }
        if step.launch_from_exec {
            let reopened = match app.which {
                Which::Frontend => app.launch_from_exec(core),
                Which::HerdrApp => app
                    .restart(core)
                    .and_then(|()| app.wait_ready(core, None))
                    .map(|()| "quit and opened again directly".to_owned()),
            };
            match reopened {
                Ok(what) => done.push(what),
                Err(e) => return (shots, Some(format!("step {:?}: {e}", step.name))),
            }
        }
        match drive(step, app, core, world) {
            Ok((driven, good)) => {
                done.extend(driven);
                ok &= good;
            }
            Err(e) => {
                done.push(e);
                ok = false;
            }
        }
        let wait = step.wait_for(app.which);
        if wait > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(wait));
        }
        if let Err(e) = app.running() {
            return (shots, Some(format!("after step {:?}: {e}", step.name)));
        }
        shots.push(capture(
            run,
            app,
            core,
            i + 1,
            &step.name,
            step.expect.as_ref(),
            done.join("\n"),
            ok,
        ));
    }
    (shots, None)
}

pub fn records(scenario: &Scenario) -> Vec<StepRecord> {
    let start = StepRecord {
        name: "start".into(),
        note: "The seed, as each app opens on it.".into(),
        ..Default::default()
    };
    std::iter::once(start)
        .chain(scenario.steps.iter().map(|s| StepRecord {
            name: s.name.clone(),
            note: s.note.clone(),
            ..Default::default()
        }))
        .collect()
}

fn change_core(step: &Step, core: &Core, world: &mut World) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    if let Some(s) = &step.status {
        world.set_status(&s.agent, &s.to)?;
        done.push(format!("core: {} reports {}", s.agent, s.to));
    }
    if let Some(a) = &step.adopt {
        world.adopt(core, &a.name, &a.space, &a.tab, &a.status)?;
        done.push(format!(
            "core: {} started for {}/{}",
            a.name, a.space, a.tab
        ));
    }
    if let Some(s) = &step.send {
        let terminal = world.resolve(&s.terminal)?;
        let text = world.resolve(&s.text)?;
        let out = core.hc(&["send", &terminal, &text])?;
        if !out.status.success() {
            return Err(format!(
                "hc send: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        done.push(format!("core: sent {text:?} to {terminal}"));
    }
    Ok(done)
}

fn drive(
    step: &Step,
    app: &App,
    core: &Core,
    world: &World,
) -> Result<(Vec<String>, bool), String> {
    let mut done = Vec::new();
    let mut ok = true;
    let (command, args) = match (app.which, &step.herdr_app) {
        (Which::HerdrApp, Some(over)) if over.get("skip").is_some() || over.get("do").is_some() => {
            if let Some(why) = over.get("skip") {
                done.push(format!("skipped: {}", why.as_str().unwrap_or("")));
                return Ok((done, true));
            }
            let command = over["do"]
                .as_str()
                .ok_or("herdr-app: expected do or skip")?;
            (Some(command.to_owned()), over.get("args").cloned())
        }
        _ => (step.command.clone(), step.args.clone()),
    };
    if let Some(command) = command {
        let args = world.resolve_json(&args.unwrap_or(Value::Null))?;
        let mut cli = vec!["do".to_owned(), command.clone()];
        if !args.is_null() {
            cli.push(args.to_string());
        }
        let cli: Vec<&str> = cli.iter().map(String::as_str).collect();
        let (code, reply) = app.cli(core, &cli)?;
        ok &= code == 0;
        done.push(format!("do {command} {args} → exit {code}: {reply}"));
    } else if app.which == Which::Frontend {
        if let Some(keys) = &step.keys {
            app.probe(&json!({ "keys": keys }))?;
            done.push(format!("keys {keys}"));
        }
        if let Some(text) = &step.text {
            let text = world.resolve(text)?;
            app.probe(&json!({ "type": text }))?;
            done.push(format!("typed {text:?}"));
        }
    } else if step.keys.is_some() || step.text.is_some() {
        done.push("keys go to herdr-frontend only; no herdr-app equivalent given".into());
    }
    Ok((done, ok))
}

#[allow(clippy::too_many_arguments)]
fn capture(
    run: &Run,
    app: &App,
    core: &Core,
    i: usize,
    name: &str,
    expect: Option<&Expect>,
    action: String,
    ok: bool,
) -> Shot {
    let settled = app.settle_until(run.settle, Rest::STEP, |tree| {
        expect.is_none_or(|expect| unmet(expect, tree).is_empty())
    });
    let base = format!("{i:02}-{}.{}", slug(name), app.which.slug());
    let mut shot = Shot {
        action,
        ok,
        settled,
        ..Default::default()
    };
    let png = format!("{base}.png");
    match app.capture(core, &run.dir.join(&png)) {
        Ok(()) => shot.png = Some(png),
        Err(e) => shot.errors.push(e),
    }
    let state = json!({
        "status": app.cli(core, &["status"]).map(|(_, v)| v).unwrap_or_else(|e| json!(e)),
        "ls": app.cli(core, &["ls"]).map(|(_, v)| v).unwrap_or_else(|e| json!(e)),
    });
    let file = format!("{base}.state.json");
    if write_json(&run.dir.join(&file), &state).is_ok() {
        shot.state = Some(file);
    }
    if app.which == Which::Frontend {
        match app.tree() {
            Ok(tree) => {
                if let Some(expect) = expect {
                    shot.errors.extend(unmet(expect, &tree));
                }
                let file = format!("{base}.tree.json");
                if write_json(&run.dir.join(&file), &tree).is_ok() {
                    shot.tree = Some(file);
                }
            }
            Err(e) => shot.errors.push(format!("tree: {e}")),
        }
    }
    shot
}

fn unmet(expect: &Expect, tree: &Value) -> Vec<String> {
    let texts: Vec<&str> = tree["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|e| [e["text"].as_str(), e["label"].as_str()])
        .flatten()
        .collect();
    let shown = |wanted: &str| texts.iter().any(|t| t.contains(wanted));
    let missing = expect
        .shows
        .iter()
        .filter(|w| !shown(w))
        .map(|w| format!("expected the window to show {w:?}"));
    let present = expect
        .hides
        .iter()
        .filter(|w| shown(w))
        .map(|w| format!("expected the window not to show {w:?}"));
    missing.chain(present).collect()
}

pub fn failures(name: &str, shot: &Shot) -> Vec<String> {
    let refused = (!shot.ok).then(|| format!("step {name:?}: not done: {}", shot.action));
    refused
        .into_iter()
        .chain(shot.errors.iter().map(|e| format!("step {name:?}: {e}")))
        .collect()
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

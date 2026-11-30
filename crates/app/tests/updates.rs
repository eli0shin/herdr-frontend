//! The window's updates (`docs/release.md` "Installing and updating") through Rune's real
//! runtime with no window, on a fake source: a newer release downloads by itself, the sidebar
//! and one toast say it's ready, and "Restart to update" (its button, or the palette) swaps it in
//! and restarts.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use herdr_frontend::config::settings::Settings;
use herdr_frontend::fixtures::agents_core;
use herdr_frontend::update::{Busy, CheckFailed, Release, Source, Updates, Version};
use herdr_frontend::{SIZE, State, app};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

/// GitHub with one release, and an app that records what it's asked to do.
struct Fake {
    latest: Version,
    downloads: Mutex<Vec<Version>>,
    swaps: Mutex<Vec<Version>>,
    relaunched: AtomicUsize,
}

impl Fake {
    fn new(latest: &str) -> Arc<Fake> {
        Arc::new(Fake {
            latest: Version::parse(latest).unwrap(),
            downloads: Mutex::default(),
            swaps: Mutex::default(),
            relaunched: AtomicUsize::new(0),
        })
    }
}

impl Source for Fake {
    fn latest(&self) -> Result<Release, CheckFailed> {
        Ok(Release {
            version: self.latest.clone(),
            ready: true,
        })
    }
    fn staged(&self) -> Option<Version> {
        None
    }
    fn stage(&self, version: &Version) -> Result<(), String> {
        self.downloads.lock().unwrap().push(version.clone());
        Ok(())
    }
    fn swap(&self, version: &Version) -> Result<(), String> {
        self.swaps.lock().unwrap().push(version.clone());
        Ok(())
    }
    fn relaunch(&self) -> Result<(), String> {
        self.relaunched.fetch_add(1, SeqCst);
        Ok(())
    }
}

fn runtime(fake: &Arc<Fake>) -> Runtime<State> {
    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.with_settings(Settings::fixture());
    rt.state.connect(Box::new(agents_core()));
    let source: Arc<dyn Source> = fake.clone();
    rt.state.updates = Updates::new(Some(source), "").running(Version::parse("0.1.0").unwrap());
    rt.state.settle();
    frames(&mut rt, 3);
    rt
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

/// Frames until `done` holds (the update's jobs run on threads).
fn until(rt: &mut Runtime<State>, what: &str, done: impl Fn(&Runtime<State>) -> bool) {
    for _ in 0..500 {
        frames(rt, 1);
        if done(rt) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never: {what}");
}

fn text_of(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
}

fn has(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frames(rt, 2);
}

fn restarted(fake: &Fake) -> bool {
    fake.relaunched.load(SeqCst) == 1
}

#[test]
fn a_newer_release_downloads_and_the_sidebar_offers_restart_to_update() {
    let fake = Fake::new("0.2.0");
    let mut rt = runtime(&fake);
    assert!(!has(&rt, "update"), "nothing to show before a check");
    rt.state.updates.start(Arc::new(|| {}));
    until(&mut rt, "the download is ready", |rt| {
        rt.state.updates.ready.is_some()
    });
    frames(&mut rt, 2);
    assert_eq!(
        *fake.downloads.lock().unwrap(),
        [Version::parse("0.2.0").unwrap()]
    );
    assert!(
        fake.swaps.lock().unwrap().is_empty(),
        "nothing swapped in without a click"
    );
    assert_eq!(
        text_of(&rt, "update-text").as_deref(),
        Some("herdr-frontend 0.2.0 is ready")
    );
    let toast = &rt.state.toasts.shown.last().expect("a toast").toast;
    assert_eq!(toast.title, "herdr-frontend 0.2.0 is ready");
    assert!(has(&rt, "update-restart"));

    click(&mut rt, "update-restart");
    until(&mut rt, "the restart", |_| restarted(&fake));
    assert_eq!(
        *fake.swaps.lock().unwrap(),
        [Version::parse("0.2.0").unwrap()]
    );
    assert_eq!(
        fake.downloads.lock().unwrap().len(),
        1,
        "no second download"
    );
    assert_eq!(
        rt.state.updates.busy,
        Some(Busy::Restarting(Version::parse("0.2.0").unwrap()))
    );
    frames(&mut rt, 2);
    assert_eq!(
        text_of(&rt, "update-text").as_deref(),
        Some("Restarting on 0.2.0…")
    );
    assert!(!has(&rt, "update-restart"));
}

#[test]
fn the_palette_updates_and_restarts_with_nothing_downloaded_yet() {
    let fake = Fake::new("0.3.0");
    let mut rt = runtime(&fake);
    rt.key(KeyEvent {
        key: Key::Command('p'),
        mods: Mods {
            cmd: true,
            logo: true,
            shift: true,
            ..Mods::default()
        },
    });
    frames(&mut rt, 2);
    for c in "update".chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
        frames(&mut rt, 1);
    }
    assert_eq!(
        text_of(&rt, "palette-title-0").as_deref(),
        Some("Update herdr-frontend")
    );
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    until(&mut rt, "the restart", |_| restarted(&fake));
    let v = [Version::parse("0.3.0").unwrap()];
    assert_eq!(*fake.downloads.lock().unwrap(), v);
    assert_eq!(*fake.swaps.lock().unwrap(), v);
}

#[test]
fn a_build_that_isnt_installed_says_it_cant_update() {
    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.with_settings(Settings::fixture());
    rt.state.connect(Box::new(agents_core()));
    rt.state.settle();
    frames(&mut rt, 3);
    rt.state.updates = Updates::new(None, "a checkout updates with `just install`");
    rt.state
        .step(0.0, model::Action::App(model::AppCommand::Update));
    frames(&mut rt, 2);
    let toast = &rt.state.toasts.shown.last().expect("a toast").toast;
    assert_eq!(toast.title, "Can't update");
    assert_eq!(toast.body, "a checkout updates with `just install`");
}

#[test]
fn update_check_minutes_sets_the_interval_while_the_window_runs() {
    let fake = Fake::new("0.1.0");
    let mut rt = runtime(&fake);
    assert_eq!(
        rt.state.updates.every(),
        Duration::from_secs(60 * 60),
        "every hour by default"
    );
    rt.state.with_settings(Settings {
        update_check_minutes: 15.0,
        ..Settings::fixture()
    });
    assert_eq!(rt.state.updates.every(), Duration::from_secs(15 * 60));
    rt.state.with_settings(Settings::fixture());
    assert_eq!(rt.state.updates.every(), Duration::from_secs(60 * 60));
}

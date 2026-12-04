use herdr_frontend::config::settings::Settings;
use herdr_frontend::fixtures::busy_core;
use herdr_frontend::over::{OVER, split_at};
use herdr_frontend::spinners::{Placement, placements};
use herdr_frontend::view::spinner::NATIVE;
use herdr_frontend::{SIZE, State, app};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, MotionElement, Runtime};

fn busy(size: (f32, f32), zoom: f32, native: bool) -> Runtime<State> {
    let mut rt = app().headless_runtime(size, Env::new(true, 2.0));
    rt.state.native_spinners = native;
    rt.state.with_settings(Settings {
        zoom,
        ..Settings::fixture()
    });
    rt.state.connect(Box::new(busy_core()));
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

fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.state.settle();
    frames(rt, 2);
}

const CMD: Mods = Mods {
    cmd: true,
    logo: true,
    shift: false,
    alt: false,
    ctrl: false,
};

fn layers(rt: &Runtime<State>) -> Vec<Placement> {
    placements(rt, &mut Vec::new())
}

fn boxes(rt: &Runtime<State>) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some(NATIVE) && !e.exiting)
        .collect()
}

fn ancestor<'a>(all: &'a [ElementInfo], e: &ElementInfo, prefixes: &[&str]) -> &'a ElementInfo {
    all.iter()
        .filter(|a| e.path.starts_with(&format!("{}/", a.path)))
        .filter(|a| {
            a.key
                .as_deref()
                .is_some_and(|k| prefixes.iter().any(|p| k.starts_with(p)))
        })
        .max_by_key(|a| a.path.len())
        .unwrap_or_else(|| panic!("no {prefixes:?} around {}", e.path))
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001)
}

fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    let e = 0.01;
    inner[0] >= outer[0] - e
        && inner[1] >= outer[1] - e
        && inner[0] + inner[2] <= outer[0] + outer[2] + e
        && inner[1] + inner[3] <= outer[1] + outer[3] + e
}

#[test]
fn each_layer_sits_on_its_ring_in_its_row_at_every_zoom() {
    for zoom in [1.0, 1.3] {
        let rt = busy(SIZE, zoom, true);
        let all = rt.elements();
        let boxes = boxes(&rt);
        let shown = layers(&rt);
        assert!(
            boxes.len() >= 2,
            "the working agent's and its sub-agent's rings"
        );
        assert_eq!(shown.len(), boxes.len(), "zoom {zoom}");
        for (layer, b) in shown.iter().zip(&boxes) {
            let window = b.rect.map(|v| v * zoom);
            assert!(
                near(layer.rect, window),
                "zoom {zoom}: {layer:?} on {window:?}"
            );
            assert!(near(layer.visible, window), "nothing clips it: {layer:?}");
            assert_eq!(layer.opacity, 1.0);
            assert_eq!(layer.covered, None);
            assert_eq!(layer.tooltip, None);
            let ring = ancestor(&all, b, &["spinner", "tab-working"]);
            assert_eq!(ring.rect, b.rect);
            assert!((b.rect[2] - 12.0).abs() < 0.01);
            let row = ancestor(&all, b, &["ag-", "sub-", "tab-"]);
            assert!(row.key.as_deref() != Some("tab-working"));
            assert!(
                inside(window, row.rect.map(|v| v * zoom)),
                "zoom {zoom}: {} in {}",
                b.path,
                row.path
            );
        }
    }
}

#[test]
fn rings_rune_draws_are_where_the_layers_would_be() {
    let native = busy(SIZE, 1.0, true);
    let rune = busy(SIZE, 1.0, false);
    let rings = |rt: &Runtime<State>| -> Vec<[f32; 4]> {
        rt.elements()
            .into_iter()
            .filter(|e| matches!(e.key.as_deref(), Some("spinner" | "tab-working")))
            .map(|e| e.rect)
            .collect()
    };
    assert!(layers(&rune).is_empty(), "Rune draws them");
    let at: Vec<_> = layers(&native).iter().map(|p| p.rect).collect();
    assert_eq!(at, rings(&rune));
    assert_eq!(rings(&native), rings(&rune));
}

#[test]
fn hiding_the_sidebar_takes_its_rings_layers_with_it() {
    let mut rt = busy(SIZE, 1.0, true);
    let before = layers(&rt).len();
    press(&mut rt, Key::Text("b".into()), CMD);
    let after = layers(&rt);
    assert!(before > 0 && after.len() < before, "{before} -> {after:?}");
    let all = rt.elements();
    for b in boxes(&rt) {
        assert!(ancestor(&all, &b, &["tab-"]).key.is_some(), "{}", b.path);
    }
}

#[test]
fn a_layer_shows_only_what_the_agents_list_leaves_showing() {
    let rt = busy((SIZE.0, 150.0), 1.0, true);
    let all = rt.elements();
    let list = all
        .iter()
        .find(|e| e.key.as_deref() == Some("ag-list"))
        .expect("the agents list");
    let in_list: Vec<_> = boxes(&rt)
        .into_iter()
        .filter(|b| b.path.starts_with(&format!("{}/", list.path)))
        .collect();
    let shown: Vec<_> = layers(&rt)
        .into_iter()
        .filter(|p| inside(p.rect, list.rect) || inside(p.visible, list.visible))
        .collect();
    assert!(
        shown.len() < in_list.len(),
        "a row out of sight has none: {shown:?}"
    );
    for p in layers(&rt) {
        assert!(inside(p.visible, p.rect));
    }
    for (b, p) in in_list.iter().zip(&shown) {
        assert_eq!(p.visible, b.visible, "{}", b.path);
        assert!(inside(p.visible, list.visible), "{}", b.path);
    }
}

fn arcs(rt: &Runtime<State>) -> usize {
    rt.elements()
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("arc-")))
        .count()
}

#[test]
fn the_rings_stay_in_their_layers_under_a_popup() {
    let mut rt = busy(SIZE, 1.0, true);
    rt.track_marks = true;
    frames(&mut rt, 1);
    let before = layers(&rt);
    assert!(!before.is_empty());
    assert_eq!(arcs(&rt), 0, "the layers draw them");
    assert_eq!(
        split_at(&rt.instances, &rt.marks),
        None,
        "nothing over the shell"
    );
    press(&mut rt, Key::Command('p'), CMD);
    assert!(rt.state.model.mode().holds_keyboard(), "the picker is open");
    assert_eq!(layers(&rt), before, "the same layers, where they were");
    assert!(arcs(&rt) > 0, "the picker's rings");
    assert!(
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("arc-")))
            .all(|e| e.path.contains("picker-working-")),
        "only the picker's"
    );
    let at = split_at(&rt.instances, &rt.marks).expect("the picker splits the frame");
    assert!(rt.marks[at..].contains(&OVER) && !rt.marks[..at].contains(&OVER));
    press(&mut rt, Key::Escape, Mods::default());
    assert_eq!(layers(&rt), before);
    assert_eq!(arcs(&rt), 0);
    assert_eq!(split_at(&rt.instances, &rt.marks), None);
}

#[test]
fn rune_draws_the_rings_under_a_popup_where_there_is_no_surface_above_them() {
    let mut rt = busy(SIZE, 1.0, true);
    rt.state.over_layer = false;
    assert!(!layers(&rt).is_empty());
    press(&mut rt, Key::Command('p'), CMD);
    assert!(layers(&rt).is_empty(), "no layer over the picker");
    assert!(boxes(&rt).is_empty());
    assert!(arcs(&rt) > 0, "Rune turns them");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!layers(&rt).is_empty(), "the layers again");
    assert_eq!(arcs(&rt), 0);
}

#[test]
fn turning_rings_in_layers_ask_rune_for_no_frames() {
    for native in [false, true] {
        let mut rt = busy(SIZE, 1.0, native);
        let mut t = 3.0 / 60.0;
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
            t += 1.0 / 60.0;
            let mut elements = Vec::new();
            rt.motion_elements(&mut elements);
            let loops = elements
                .iter()
                .filter(|e| e.is(MotionElement::LOOP))
                .count();
            let wake = rt.wake_deadline().map_or(f64::INFINITY, |d| d - t);
            if native {
                assert_eq!(loops, 0, "t = {t}");
                assert!(wake > 1.0, "t = {t}: woken in {wake} s");
            } else {
                assert!(loops > 0, "t = {t}");
                assert!(wake < 0.1, "t = {t}: woken in {wake} s");
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_tooltip_over_a_ring_is_left_out_of_its_layer() {
    let zoom = 1.1;
    let mut rt = busy((900.0, 216.0), zoom, true);
    let find = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"))
            .rect
    };
    let [lx, ly, lw, lh] = find(&rt, "ag-list");
    for _ in 0..3 {
        rt.wheel_xy(lx + lw / 2.0, ly + lh / 2.0, 0.0, -40.0);
        frames(&mut rt, 1);
    }
    std::thread::sleep(std::time::Duration::from_millis(250));
    rt.state.settle();
    frames(&mut rt, 3);
    let [x, y, w, h] = find(&rt, "ag-sort");
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    frames(&mut rt, 90);
    let (_, tip) = rt.help_tooltip().expect("the sort button's tooltip");
    let window = tip.map(|v| v * zoom);
    let shown = layers(&rt);
    let overlaps = |a: [f32; 4], b: [f32; 4]| {
        a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
    };
    for p in &shown {
        let over = overlaps(window, p.visible);
        assert_eq!(p.tooltip, over.then_some(window), "{p:?} under {window:?}");
    }
    assert!(
        shown.iter().any(|p| p.tooltip.is_some()),
        "the tooltip is over a ring"
    );
}

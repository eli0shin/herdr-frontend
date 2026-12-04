use herdr_frontend::fixtures::demo_core;
use herdr_frontend::{SIZE, State, app};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const CMD: Mods = Mods {
    cmd: true,
    logo: true,
    shift: false,
    alt: false,
    ctrl: false,
};

fn runtime() -> Runtime<State> {
    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.connect(Box::new(demo_core()));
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

fn drawn(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let mut drawn: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let key = e.key?;
            let [x, y, ..] = e.rect;
            if key == "main"
                || ["slot-", "gap-", "divider-"]
                    .iter()
                    .any(|p| key.starts_with(p))
            {
                Some((key, e.rect))
            } else if key == "screen" {
                Some((e.path, [x, y, 0.0, 0.0]))
            } else {
                None
            }
        })
        .collect();
    drawn.sort_by(|a, b| a.0.cmp(&b.0));
    drawn
}

fn near(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a.iter().zip(b).all(|(p, q)| (p - q).abs() < 0.01)
}

fn same(a: &[(String, [f32; 4])], b: &[(String, [f32; 4])]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((ka, ra), (kb, rb))| ka == kb && near(ra, rb))
}

fn rect<'a>(drawn: &'a [(String, [f32; 4])], key: &str) -> &'a [f32; 4] {
    &drawn
        .iter()
        .find(|(k, _)| k == key)
        .unwrap_or_else(|| panic!("no {key} in {drawn:?}"))
        .1
}

fn lands_in_one_frame(what: &str, change: impl FnOnce(&mut Runtime<State>)) {
    let mut rt = runtime();
    let before = drawn(&rt);
    change(&mut rt);
    frames(&mut rt, 1);
    let first = drawn(&rt);
    for _ in 0..4 {
        rt.state.settle();
        frames(&mut rt, 2);
    }
    let settled = drawn(&rt);
    let area = rect(&settled, "main");
    assert!(
        !near(rect(&before, "main"), area),
        "{what}: the tab area kept its size"
    );
    assert!(
        same(&first, &settled),
        "{what}: the first frame drew the tab area as\n{first:?}\nand later frames as\n{settled:?}"
    );
    let slots: Vec<_> = settled
        .iter()
        .filter(|(k, _)| k.starts_with("slot-"))
        .collect();
    assert_eq!(slots.len(), 3, "{what}: the split tab's panes");
    let right = slots.iter().map(|(_, r)| r[0] + r[2]).fold(0.0, f32::max);
    let bottom = slots.iter().map(|(_, r)| r[1] + r[3]).fold(0.0, f32::max);
    assert!(
        (right - (area[0] + area[2])).abs() < 0.01,
        "{what}: {right} in {area:?}"
    );
    assert!(
        (bottom - (area[1] + area[3])).abs() < 0.01,
        "{what}: {bottom} in {area:?}"
    );
    let model = rt.state.model.pane_rects();
    for (pane, r) in model {
        let slot = rect(&settled, &format!("slot-{}", pane.replace('/', ":")));
        let at = [area[0] + r.x, area[1] + r.y, r.w, r.h];
        assert!(
            near(&at, slot),
            "{what}: {pane} at {at:?}, drawn at {slot:?}"
        );
    }
}

#[test]
fn hiding_the_sidebar_lays_the_panes_out_in_one_frame() {
    lands_in_one_frame("hiding the sidebar", |rt| {
        rt.key(KeyEvent {
            key: Key::Text("b".into()),
            mods: CMD,
        });
    });
}

#[test]
fn zooming_lays_the_panes_out_in_one_frame() {
    lands_in_one_frame("zooming in", |rt| {
        rt.key(KeyEvent {
            key: Key::Text("=".into()),
            mods: CMD,
        });
    });
}

#[test]
fn resizing_the_window_lays_the_panes_out_in_one_frame() {
    lands_in_one_frame("resizing the window", |rt| {
        rt.set_viewport((SIZE.0 - 170.0, SIZE.1 - 90.0), 2.0);
    });
}

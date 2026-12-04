use rune::{FrameStage, FrameStageEvent, MotionElement, Runtime, StageBoundary};

use crate::State;
use crate::view::spinner::NATIVE;

#[cfg(target_os = "linux")]
pub(crate) mod wayland;

pub const SCROLL_HANDOVER: bool = cfg!(target_os = "linux");

pub const SCROLL_HOLD: std::time::Duration = std::time::Duration::from_millis(150);

static ORIGIN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

pub fn clock() -> f64 {
    let origin = *ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
    origin.map_or(0.0, |t| t.elapsed().as_secs_f64())
}

fn follow_clock(rt: &Runtime<State>) {
    if let Some(start) = rt.wall_start {
        let mut origin = ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
        if *origin != Some(start) {
            *origin = Some(start);
        }
    }
}

const TOASTS: &str = "toasts";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub rect: [f32; 4],
    pub visible: [f32; 4],
    pub opacity: f32,
    pub covered: Option<[f32; 4]>,
    pub tooltip: Option<[f32; 4]>,
}

pub fn placements(rt: &Runtime<State>, scratch: &mut Vec<MotionElement>) -> Vec<Placement> {
    rt.motion_elements(scratch);
    let key = |e: &MotionElement| rt.element_path(e.id).and_then(|(_, key)| key);
    let zoom = rt.zoom();
    let window = |r: [f32; 4]| r.map(|v| v * zoom);
    let toasts = scratch
        .iter()
        .find(|e| key(e) == Some(TOASTS))
        .map(|e| window(e.visible));
    let tooltip = rt
        .help_tooltip()
        .map(|(_, r)| window(r))
        .filter(|_| cfg!(target_os = "linux"));
    scratch
        .iter()
        .filter(|e| key(e) == Some(NATIVE))
        .filter(|e| !e.is(MotionElement::EXITING) && e.opacity > 0.0)
        .filter(|e| e.visible[2] > 0.0 && e.visible[3] > 0.0)
        .map(|e| Placement {
            rect: window(e.rect),
            visible: window(e.visible),
            opacity: e.opacity,
            covered: toasts.filter(|t| overlap(*t, window(e.visible))),
            tooltip: tooltip.filter(|t| overlap(*t, window(e.visible))),
        })
        .collect()
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown(f64);

impl Shown {
    pub fn step(&mut self, t: f64) -> usize {
        self.0 = self.0.max(t);
        crate::view::spinner::step_at(self.0)
    }
}

pub fn srgb(c: rune::Color, alpha: f32) -> [f64; 4] {
    let k = |v: f32| f64::from(rune::color::srgb_encode(v.clamp(0.0, 1.0)).clamp(0.0, 1.0));
    [
        k(c.r),
        k(c.g),
        k(c.b),
        f64::from((c.a * alpha).clamp(0.0, 1.0)),
    ]
}

pub fn became_ready() -> bool {
    #[cfg(target_os = "linux")]
    return wayland::became_ready();
    #[cfg(not(target_os = "linux"))]
    return false;
}

pub fn display_closing() {
    #[cfg(target_os = "linux")]
    wayland::display_closing();
}

pub fn frame_stage(e: &FrameStageEvent) {
    stage(e.stage(), e.boundary());
}

fn stage(stage: FrameStage, boundary: StageBoundary) {
    if stage == FrameStage::Acquire && boundary == StageBoundary::Begin {
        #[cfg(target_os = "macos")]
        mac::present_with_transaction();
    }
}

pub fn frame_drawn(rt: &Runtime<State>) {
    follow_clock(rt);
    #[cfg(target_os = "macos")]
    if rt.state.native_spinners {
        mac::frame_drawn(rt);
    }
    #[cfg(target_os = "linux")]
    wayland::frame_drawn(rt);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = rt;
    if rt.state.rings_due_back()
        && let Some(wake) = &rt.state.urgent_waker
    {
        wake();
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::content_layer;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;

    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_core_foundation::{
        CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopTimer, CGAffineTransform,
        CGPoint, CGRect, CGSize, kCFRunLoopCommonModes,
    };
    use objc2_core_graphics::{CGColor, CGMutablePath};
    use objc2_quartz_core::{
        CALayer, CAShapeLayer, CATransaction, kCAFillRuleEvenOdd, kCALineCapRound,
    };
    use rune::raw_window_handle::RawWindowHandle;
    use rune::{Color, MotionElement, Runtime, WindowHandle};

    use super::{Placement, Shown, clock, placements, srgb};
    use crate::State;
    use crate::view::spinner::{PERIOD, RADIUS, RING_OPACITY, STEPS, STROKE, VIEW};

    fn now() -> f64 {
        clock()
    }

    fn step_time() -> f64 {
        f64::from(PERIOD) / STEPS as f64
    }

    thread_local! {
        static LAYERS: RefCell<Option<Layers>> = const { RefCell::new(None) };
        static SCRATCH: RefCell<Vec<MotionElement>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn frame_drawn(rt: &Runtime<State>) {
        let shown = SCRATCH.with_borrow_mut(|scratch| placements(rt, scratch));
        let Some(handle) = rt.state.window.handle() else {
            return;
        };
        let scale = handle.scale().unwrap_or(2.0);
        let still = rt.system_reduced_motion();
        LAYERS.with_borrow_mut(|layers| {
            let root = || content_layer(&handle);
            let look = Look {
                color: rt.state.chrome.working,
                scale,
                still,
                t: rt.clock,
            };
            place(layers, root, &shown, look);
        });
    }

    #[derive(Clone, Copy)]
    struct Look {
        color: Color,
        scale: f64,
        still: bool,
        t: f64,
    }

    fn place(
        layers: &mut Option<Layers>,
        root: impl FnOnce() -> Option<Retained<CALayer>>,
        shown: &[Placement],
        look: Look,
    ) {
        if layers.is_none() {
            *layers = root().map(Layers::on);
        }
        if let Some(l) = layers.as_mut() {
            l.show(shown, look);
        }
    }

    pub(super) fn present_with_transaction() {
        LAYERS.with(|layers| {
            if let Ok(mut layers) = layers.try_borrow_mut()
                && let Some(l) = layers.as_mut()
            {
                l.present_with_transaction();
            }
        });
    }

    struct Ring {
        clip: Retained<CALayer>,
        ring: Retained<CAShapeLayer>,
        arc: Retained<CAShapeLayer>,
        size: f64,
    }

    struct Layers {
        host: Retained<CALayer>,
        root: Retained<CALayer>,
        metal: Option<Retained<AnyObject>>,
        rings: Vec<Ring>,
        shown: usize,
        color: Option<Color>,
        scale: f64,
        step: usize,
        at: Shown,
        timer: Option<CFRetained<CFRunLoopTimer>>,
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect {
            origin: CGPoint { x, y },
            size: CGSize {
                width: w,
                height: h,
            },
        }
    }

    fn cg(c: Color, alpha: f32) -> CFRetained<CGColor> {
        let [r, g, b, a] = srgb(c, alpha);
        CGColor::new_srgb(r, g, b, a)
    }

    fn turn(step: usize) -> CGAffineTransform {
        let a = step as f64 * std::f64::consts::TAU / STEPS as f64;
        let (sin, cos) = a.sin_cos();
        CGAffineTransform {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            tx: 0.0,
            ty: 0.0,
        }
    }

    pub(crate) fn content_layer(handle: &WindowHandle) -> Option<Retained<CALayer>> {
        handle
            .with_raw_handle(|h| {
                let RawWindowHandle::AppKit(appkit) = h.as_raw() else {
                    return None;
                };
                let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
                unsafe {
                    let layer: *mut CALayer = msg_send![view, layer];
                    Retained::retain(layer)
                }
            })
            .ok()
            .flatten()
    }

    fn metal_layer(root: &CALayer) -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"CAMetalLayer")?;
        let sublayers = unsafe { root.sublayers() }?;
        sublayers.iter().find_map(|layer| {
            let object: &AnyObject = layer.as_ref();
            let metal: Bool = unsafe { msg_send![object, isKindOfClass: class] };
            metal
                .as_bool()
                .then(|| Retained::into_super(Retained::into_super(layer)))
        })
    }

    impl Layers {
        fn on(root: Retained<CALayer>) -> Layers {
            let host = CALayer::new();
            host.setZPosition(10.0);
            host.setGeometryFlipped(!root.contentsAreFlipped());
            host.setFrame(root.bounds());
            root.addSublayer(&host);
            let metal = metal_layer(&root);
            Layers {
                host,
                root,
                metal,
                rings: Vec::new(),
                shown: 0,
                color: None,
                scale: 0.0,
                step: 0,
                at: Shown::default(),
                timer: None,
            }
        }

        fn show(&mut self, shown: &[Placement], look: Look) {
            let Look {
                color,
                scale,
                still,
                t,
            } = look;
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            self.host.setFrame(self.root.bounds());
            let restyle = self.color != Some(color) || self.scale != scale;
            self.color = Some(color);
            self.scale = scale;
            if restyle {
                for r in &self.rings {
                    style(r, color, scale);
                }
            }
            self.step = if still { 0 } else { self.at.step(t) };
            for (i, p) in shown.iter().enumerate() {
                if i == self.rings.len() {
                    let ring = Ring::new();
                    style(&ring, color, scale);
                    self.host.addSublayer(&ring.clip);
                    self.rings.push(ring);
                }
                self.rings[i].place(p, scale);
                self.rings[i].arc.setAffineTransform(turn(self.step));
            }
            for r in self.rings.iter().skip(shown.len()) {
                r.clip.setHidden(true);
            }
            self.shown = shown.len();
            CATransaction::commit();
            if self.shown > 0 && !still {
                self.start();
            } else {
                self.stop();
            }
        }

        fn present_with_transaction(&mut self) {
            if self.metal.is_none() {
                self.metal = metal_layer(&self.root);
            }
            let Some(metal) = &self.metal else { return };
            unsafe {
                let on: Bool = msg_send![&**metal, presentsWithTransaction];
                if !on.as_bool() {
                    let _: () = msg_send![&**metal, setPresentsWithTransaction: Bool::YES];
                }
            }
        }

        fn start(&mut self) {
            if self.timer.is_some() {
                return;
            }
            let dt = step_time();
            let t = now();
            let next = ((t / dt - 0.5).floor() + 1.5) * dt;
            let fire = CFAbsoluteTimeGetCurrent() + (next - t) + 0.001;
            let timer = unsafe {
                CFRunLoopTimer::new(None, fire, dt, 0, 0, Some(tick), std::ptr::null_mut())
            };
            let Some(timer) = timer else { return };
            unsafe { timer.set_tolerance(0.002) };
            if let Some(main) = CFRunLoop::main() {
                main.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
            }
            self.timer = Some(timer);
        }

        fn stop(&mut self) {
            if let Some(timer) = self.timer.take() {
                timer.invalidate();
            }
        }

        fn tick(&mut self) {
            let step = self.at.step(now());
            if step == self.step {
                return;
            }
            self.step = step;
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            for r in self.rings.iter().take(self.shown) {
                r.arc.setAffineTransform(turn(step));
            }
            CATransaction::commit();
        }
    }

    unsafe extern "C-unwind" fn tick(_: *mut CFRunLoopTimer, _: *mut std::ffi::c_void) {
        LAYERS.with(|layers| {
            if let Ok(mut layers) = layers.try_borrow_mut()
                && let Some(l) = layers.as_mut()
            {
                l.tick();
            }
        });
    }

    fn style(r: &Ring, color: Color, scale: f64) {
        r.ring.setStrokeColor(Some(&cg(color, RING_OPACITY)));
        r.arc.setStrokeColor(Some(&cg(color, 1.0)));
        for layer in [&r.ring, &r.arc] {
            layer.setContentsScale(scale);
        }
        if let Some(mask) = r.clip.mask() {
            mask.setContentsScale(scale);
        }
    }

    impl Ring {
        fn new() -> Ring {
            let clip = CALayer::new();
            clip.setMasksToBounds(true);
            let shape = || {
                let s = CAShapeLayer::new();
                s.setFillColor(None);
                s.setLineCap(unsafe { kCALineCapRound });
                clip.addSublayer(&s);
                s
            };
            let ring = shape();
            let arc = shape();
            Ring {
                clip,
                ring,
                arc,
                size: 0.0,
            }
        }

        fn shape(&mut self, size: f64) {
            if self.size == size {
                return;
            }
            self.size = size;
            let k = size / f64::from(VIEW);
            let (c, r) = (12.0 * k, f64::from(RADIUS) * k);
            let ring = CGMutablePath::new();
            let arc = CGMutablePath::new();
            unsafe {
                CGMutablePath::add_ellipse_in_rect(
                    Some(&ring),
                    std::ptr::null(),
                    rect(c - r, c - r, 2.0 * r, 2.0 * r),
                );
                CGMutablePath::add_arc(
                    Some(&arc),
                    std::ptr::null(),
                    c,
                    c,
                    r,
                    -std::f64::consts::FRAC_PI_2,
                    0.0,
                    false,
                );
            }
            for (layer, path) in [(&self.ring, &ring), (&self.arc, &arc)] {
                layer.setBounds(rect(0.0, 0.0, size, size));
                layer.setLineWidth(f64::from(STROKE) * k);
                layer.setPath(Some(path));
            }
        }

        fn place(&mut self, p: &Placement, scale: f64) {
            let f = |v: f32| f64::from(v);
            let [x, y, w, h] = p.rect.map(f);
            let [vx, vy, vw, vh] = p.visible.map(f);
            self.clip.setHidden(false);
            self.clip.setOpacity(p.opacity);
            self.clip.setFrame(rect(vx, vy, vw, vh));
            self.shape(w.min(h));
            let centre = CGPoint {
                x: x - vx + w / 2.0,
                y: y - vy + h / 2.0,
            };
            self.ring.setPosition(centre);
            self.arc.setPosition(centre);
            match p.covered {
                None => unsafe { self.clip.setMask(None) },
                Some([tx, ty, tw, th]) => {
                    let mask = CAShapeLayer::new();
                    mask.setContentsScale(scale);
                    mask.setFillRule(unsafe { kCAFillRuleEvenOdd });
                    let path = CGMutablePath::new();
                    unsafe {
                        CGMutablePath::add_rect(
                            Some(&path),
                            std::ptr::null(),
                            rect(0.0, 0.0, vw, vh),
                        );
                        CGMutablePath::add_rect(
                            Some(&path),
                            std::ptr::null(),
                            rect(f(tx) - vx, f(ty) - vy, f(tw), f(th)),
                        );
                    }
                    mask.setFrame(rect(0.0, 0.0, vw, vh));
                    mask.setPath(Some(&path));
                    unsafe { self.clip.setMask(Some(&mask)) };
                }
            }
        }
    }

    impl Drop for Layers {
        fn drop(&mut self) {
            self.stop();
            self.host.removeFromSuperlayer();
        }
    }

    #[cfg(test)]
    mod tests {
        use rune::{FrameStage, StageBoundary};

        use super::*;
        use crate::config::theme::Theme;

        fn window() -> (Retained<CALayer>, Retained<CALayer>) {
            let root = CALayer::new();
            root.setBounds(rect(0.0, 0.0, 1200.0, 800.0));
            let class = AnyClass::get(c"CAMetalLayer").expect("QuartzCore's CAMetalLayer");
            let metal: Retained<CALayer> = unsafe { msg_send![class, new] };
            root.addSublayer(&metal);
            (root, metal)
        }

        fn presents_with_transaction(metal: &CALayer) -> bool {
            let on: Bool = unsafe { msg_send![metal, presentsWithTransaction] };
            on.as_bool()
        }

        fn rune_turns_it_off(metal: &CALayer) {
            let _: () = unsafe { msg_send![metal, setPresentsWithTransaction: Bool::NO] };
        }

        fn ring(row: f32) -> Placement {
            let r = [12.0, 50.0 + row * 30.0, 12.0, 12.0];
            Placement {
                rect: r,
                visible: r,
                opacity: 1.0,
                covered: None,
                tooltip: None,
            }
        }

        #[test]
        fn the_rings_move_in_the_transaction_rune_s_frame_presents_in() {
            let (root, metal) = window();
            let working = Theme::arctic().chrome().working;
            super::super::stage(FrameStage::Acquire, StageBoundary::Begin);
            assert!(!presents_with_transaction(&metal));
            let draw = |shown: &[Placement]| {
                let look = Look {
                    color: working,
                    scale: 2.0,
                    still: true,
                    t: 0.0,
                };
                LAYERS.with_borrow_mut(|l| place(l, || Some(root.clone()), shown, look));
            };
            draw(&[]);
            for row in 0..4 {
                rune_turns_it_off(&metal);
                for (stage, boundary) in [
                    (FrameStage::Redraw, StageBoundary::Begin),
                    (FrameStage::DisplayLink, StageBoundary::Begin),
                    (FrameStage::DisplayLink, StageBoundary::End),
                ] {
                    super::super::stage(stage, boundary);
                    assert!(!presents_with_transaction(&metal), "{stage:?} {boundary:?}");
                }
                super::super::stage(FrameStage::Acquire, StageBoundary::Begin);
                assert!(presents_with_transaction(&metal), "frame {row}");
                let p = ring(row as f32);
                draw(&[p]);
                LAYERS.with_borrow(|l| {
                    let frame = l.as_ref().unwrap().rings[0].clip.frame();
                    assert_eq!(frame.origin.y, f64::from(p.visible[1]), "frame {row}");
                });
            }
            LAYERS.set(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::theme::Theme;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_scroll_holds_the_rings_in_rune_until_it_stops() {
        use crate::view::wheel::Axis;
        let mut s = State::default();
        s.native_spinners = true;
        let mut e = rune::WheelEvent::default();
        (e.dy, e.precise) = (-3.0, true);
        let wheel = s.wheel.clone();
        wheel.wheel("ag-list", Axis::Y, &e, &mut rune::Tx::default());
        assert!(!s.spinners_native(), "scrolling: Rune draws them");
        assert!(!s.rings_due_back(), "still scrolling");
        std::thread::sleep(SCROLL_HOLD + std::time::Duration::from_millis(20));
        assert!(s.rings_due_back(), "stopped");
        let _ = s.spinners_native();
        assert!(!s.rings_due_back(), "the view ran");
        wheel.wheel("ag-list", Axis::Y, &e, &mut rune::Tx::default());
        let _ = s.spinners_native();
        std::thread::sleep(SCROLL_HOLD + std::time::Duration::from_millis(20));
        assert!(s.take_rings_due_back());
        assert!(!s.rings_due_back() && !s.take_rings_due_back());
    }

    #[test]
    fn a_ring_s_step_never_goes_back_across_a_popup_open_and_close() {
        use crate::view::spinner::{PERIOD, STEPS, step_at};
        let dt = f64::from(PERIOD) / STEPS as f64;
        let mut shown = Shown::default();
        let mut last: Option<usize> = None;
        let mut forward = |step: usize, at: &str| {
            if let Some(was) = last {
                let ahead = (step + STEPS - was) % STEPS;
                assert!(ahead <= 1, "{at}: from step {was} back to {step}");
            }
            last = Some(step);
        };
        let (mut frame, mut tick) = (0.0, 0.5 * dt + 0.001);
        let mut behind_frames = 0;
        while frame < 3.0 {
            let drawn = frame + 0.006;
            while tick <= drawn {
                let step = shown.step(tick);
                forward(step, &format!("timer at {tick:.4}"));
                tick += dt;
            }
            let step = shown.step(frame);
            forward(step, &format!("frame at {frame:.4}"));
            let behind = shown.0 > frame;
            let open = (1.0..2.0).contains(&frame);
            if behind {
                behind_frames += 1;
            } else {
                assert_eq!(step, step_at(frame), "frame at {frame:.4}, open: {open}");
            }
            frame += 1.0 / 60.0;
        }
        assert!(
            behind_frames > 0,
            "some frames were built behind the timer's step"
        );
    }

    #[test]
    fn a_layer_paints_the_theme_s_working_colour_as_rune_does() {
        let working = Theme::arctic().chrome().working;
        let [r, g, b, a] = srgb(working, 1.0);
        for (got, want) in [(r, 0x37), (g, 0x94), (b, 0xff)] {
            assert!(
                (got - f64::from(want) / 255.0).abs() < 1e-3,
                "{got} for {want:#x}"
            );
        }
        assert_eq!(a, 1.0);
        let [r2, g2, b2, a2] = srgb(working, crate::view::spinner::RING_OPACITY);
        assert_eq!([r2, g2, b2], [r, g, b]);
        assert!((a2 - f64::from(crate::view::spinner::RING_OPACITY)).abs() < 1e-6);
    }
}

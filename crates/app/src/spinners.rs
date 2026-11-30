//! The working rings in small layers of their own (`docs/sidebar.md` "Spinners"): a step of a
//! ring's turn redraws only its layer, about 12 points square, so the window's Metal layer
//! presents nothing while nothing else changes, and WindowServer composites only that small
//! rect. Drawn whole, each step cost a full-window present, about 2.4 ms of WindowServer's GPU
//! at 5K (`docs/latency.md` "At rest"). This is macOS's; on Linux under Wayland the layers are
//! subsurfaces (`wayland`).
//!
//! Rune lays out an empty box keyed [`NATIVE`] where each ring goes (`view::spinner::ring`).
//! After every frame Rune draws, [`frame_drawn`] reads where those boxes ended up
//! ([`placements`]) and puts a layer on each, in Core Animation's current transaction. The
//! window's Metal layer presents in that transaction too (`presentsWithTransaction`), so a layer
//! moves with its row in the same refresh: a scroll of the Agents list, the sidebar shown or
//! hidden, a resize, the zoom. A box its ancestors clip (the list's edge) shows only its
//! visible part; one that's gone, faded out or clipped away has no layer. The toasts' column,
//! which Rune draws over everything, is cut out of a layer it overlaps. Anything else Rune draws
//! over the shell (a popup, menu, dialog, copy mode's bar, the peek) goes in a surface above the
//! layers (`crate::over`), so a layer never draws over it and the rings stay in their layers.
//!
//! wgpu reads `presentsWithTransaction` as Rune takes the frame's drawable, and Rune turns it off
//! whenever its own reasons for it end (a live resize, a moving window frame). So
//! [`frame_stage`] sets it as each frame enters [`FrameStage::Acquire`], after Rune's last word
//! and before the drawable: set after a frame, it would miss the next one whenever Rune had just
//! turned it off. The layers' host is made on the window's first drawn frame, ring or not, so
//! from the next frame on every frame presents in the transaction, and the first ring to come,
//! at launch with an agent already working or when the first agent starts, lands with its row.
//!
//! Every layer shows the same step at the same moment: one timer steps them all, at
//! [`STEPS`](crate::view::spinner::STEPS) a turn, on the step [`step_at`](crate::view::spinner::step_at) reads from one clock.
//! That clock is the one Rune samples its `Cycle`s from (`Runtime::wall_start`, [`clock`]), and
//! a drawn frame places the layers at the step of the clock it was built at (`Runtime::clock`):
//! a ring Rune draws (the picker's, or one a scroll holds in Rune on Linux) and a layer show the
//! same step in the same frame, and a ring handed back to its layer carries on from the step
//! Rune showed, never a step back.
//! The layers move with no animation: each change lands in the transaction that makes it.
//! With motion reduced (System Settings), they hold still at the first step, as Rune's do.

use rune::{FrameStage, FrameStageEvent, MotionElement, Runtime, StageBoundary};

use crate::State;
use crate::view::spinner::NATIVE;

#[cfg(target_os = "linux")]
pub(crate) mod wayland;

/// Whether a frame that scrolls the Agents list or the tab strip draws its rings in Rune
/// (`State::spinners_native`). Rune reports where a box went (`Runtime::motion_elements`) a frame
/// after a scroll moves it, so a layer placed after that frame lands where its row was: on
/// Linux a recording showed a ring a frame behind its row on a wheel's notch
/// (`docs/latency.md` "Rings in subsurfaces"). macOS's layers stay as they are.
pub const SCROLL_HANDOVER: bool = cfg!(target_os = "linux");

/// How long after a list last moved its rings stay Rune's: past a wheel's notches a person turns
/// one after another, and a trackpad's momentum, which reports every frame it moves.
pub const SCROLL_HOLD: std::time::Duration = std::time::Duration::from_millis(150);

/// Where the clock every ring's step is read from starts: the window's, which Rune's `Cycle`s
/// read (`Runtime::wall_start`), as of the last drawn frame.
static ORIGIN: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Seconds on the rings' clock, Rune's window clock: `Runtime::clock` for a frame built now.
pub fn clock() -> f64 {
    let origin = *ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
    origin.map_or(0.0, |t| t.elapsed().as_secs_f64())
}

/// The rings' clock starts where `rt`'s window clock does.
fn follow_clock(rt: &Runtime<State>) {
    if let Some(start) = rt.wall_start {
        let mut origin = ORIGIN.lock().unwrap_or_else(|e| e.into_inner());
        if *origin != Some(start) {
            *origin = Some(start);
        }
    }
}

/// The toasts' column, drawn over the shell (`toast::view`).
const TOASTS: &str = "toasts";

/// Where one ring's layer goes, in window points (the view's points times the zoom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The ring's box as this frame drew it.
    pub rect: [f32; 4],
    /// The part of it its ancestors' clips leave showing.
    pub visible: [f32; 4],
    /// Its opacity, its ancestors' included.
    pub opacity: f32,
    /// The toasts' column, where it overlaps the visible part: the layer leaves it out.
    pub covered: Option<[f32; 4]>,
    /// The `.help` tooltip Rune draws, where it overlaps the visible part: the layer leaves it
    /// out too. Only on Linux, where Rune draws tooltips in the window; macOS shows them in a
    /// window of their own.
    pub tooltip: Option<[f32; 4]>,
}

/// The rings' layers for the frame `rt` last drew, in tree order: none for a box that's
/// leaving, faded out or clipped away. `scratch` keeps its capacity between frames.
pub fn placements(rt: &Runtime<State>, scratch: &mut Vec<MotionElement>) -> Vec<Placement> {
    rt.motion_elements(scratch);
    let key = |e: &MotionElement| rt.element_path(e.id).and_then(|(_, key)| key);
    // Rune lays the view out in the zoomed view's points.
    let zoom = rt.zoom();
    let window = |r: [f32; 4]| r.map(|v| v * zoom);
    let toasts = scratch
        .iter()
        .find(|e| key(e) == Some(TOASTS))
        .map(|e| window(e.visible));
    // In the zoomed view's points, x y w h, as the toasts' box is.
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

/// Whether two `[x, y, w, h]` rects share any area.
fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The latest time on the rings' clock their layers showed a step for. A frame places them at the
/// clock it was built at (`Runtime::clock`), which can be a little behind the step the timer has
/// already shown: the step never goes back for it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown(f64);

impl Shown {
    /// The step to show for `t`, or for the latest time shown if that's later.
    pub fn step(&mut self, t: f64) -> usize {
        self.0 = self.0.max(t);
        crate::view::spinner::step_at(self.0)
    }
}

/// `c` at `alpha` of its strength, as `CGColor`'s sRGB components: Rune's colours are linear
/// light (`Rgba::color`), and Core Graphics takes them gamma-encoded, as the theme's hex has
/// them. Alpha stays as it is, straight.
pub fn srgb(c: rune::Color, alpha: f32) -> [f64; 4] {
    let k = |v: f32| f64::from(rune::color::srgb_encode(v.clamp(0.0, 1.0)).clamp(0.0, 1.0));
    [
        k(c.r),
        k(c.g),
        k(c.b),
        f64::from((c.a * alpha).clamp(0.0, 1.0)),
    ]
}

/// Whether the rings' layers came since the last time this was asked: the window draws its rings
/// in them from then on (`State::pump` sets `native_spinners`). Only Linux's come after the
/// window opens, once its Wayland subsurfaces exist (`wayland`).
pub fn became_ready() -> bool {
    #[cfg(target_os = "linux")]
    return wayland::became_ready();
    #[cfg(not(target_os = "linux"))]
    return false;
}

/// `App::on_display_close`: the Wayland rings go while the display is still open.
pub fn display_closing() {
    #[cfg(target_os = "linux")]
    wayland::display_closing();
}

/// `App::on_frame_stage`: as a frame enters [`FrameStage::Acquire`], the Metal layer of a window
/// with rings in layers presents in Core Animation's transaction, so the frame Rune is drawing and
/// the layers [`frame_drawn`] moves after it reach the screen in the same refresh.
pub fn frame_stage(e: &FrameStageEvent) {
    stage(e.stage(), e.boundary());
}

/// [`frame_stage`] at `stage`'s `boundary`.
fn stage(stage: FrameStage, boundary: StageBoundary) {
    if stage == FrameStage::Acquire && boundary == StageBoundary::Begin {
        #[cfg(target_os = "macos")]
        mac::present_with_transaction();
    }
}

/// `App::on_frame_drawn` in a window that draws its rings natively: puts the layers where this
/// frame's boxes are.
pub fn frame_drawn(rt: &Runtime<State>) {
    follow_clock(rt);
    #[cfg(target_os = "macos")]
    if rt.state.native_spinners {
        mac::frame_drawn(rt);
    }
    // Every live window: its first frame makes the subsurfaces, if it's on Wayland.
    #[cfg(target_os = "linux")]
    wayland::frame_drawn(rt);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = rt;
    // A scroll that held the rings in Rune has stopped: a frame whose poll sees it
    // (`State::pump`) gives them back.
    if rt.state.rings_due_back()
        && let Some(wake) = &rt.state.urgent_waker
    {
        wake();
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::{content_layer, metal_layer};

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

    /// One step, in seconds.
    fn step_time() -> f64 {
        f64::from(PERIOD) / STEPS as f64
    }

    thread_local! {
        /// The window's layers, made on its first drawn frame ([`place`]). On the UI thread only,
        /// as Rune's frames and the step timer run.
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

    /// How a frame draws its rings: in `color` at `scale` device pixels a point, held still
    /// (motion reduced) or turned to the step of `t` on the rings' clock, the clock the frame was
    /// built at.
    #[derive(Clone, Copy)]
    struct Look {
        color: Color,
        scale: f64,
        still: bool,
        t: f64,
    }

    /// A drawn frame's rings, `shown`, in `layers`. The first frame makes the layers' host in
    /// `root`, the content view's layer, even with no ring to show: from then on every frame's
    /// drawable presents in the transaction the layers move in ([`present_with_transaction`]),
    /// so the first ring to come shows in the same refresh as its row.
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

    /// [`super::frame_stage`]: the window's Metal layer presents in Core Animation's transaction,
    /// once there are layers to move with it.
    pub(super) fn present_with_transaction() {
        LAYERS.with(|layers| {
            if let Ok(mut layers) = layers.try_borrow_mut()
                && let Some(l) = layers.as_mut()
            {
                l.present_with_transaction();
            }
        });
    }

    /// One ring: a layer clipped to the box's visible part, the ring and its arc in it.
    struct Ring {
        clip: Retained<CALayer>,
        ring: Retained<CAShapeLayer>,
        arc: Retained<CAShapeLayer>,
        /// The size its paths were made for.
        size: f64,
    }

    struct Layers {
        /// Over the content view's layer and the Metal layer in it, every ring in it.
        host: Retained<CALayer>,
        /// The content view's layer.
        root: Retained<CALayer>,
        /// Rune's Metal layer, which presents in the transaction that moves the rings
        /// ([`Layers::present_with_transaction`]).
        metal: Option<Retained<AnyObject>>,
        rings: Vec<Ring>,
        /// How many of `rings` show.
        shown: usize,
        color: Option<Color>,
        scale: f64,
        step: usize,
        /// The latest time on the rings' clock a step was shown for ([`Shown`]).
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

    /// The arc turned to `step`, clockwise from twelve o'clock (the host is top-down).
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

    /// The content view's layer, while the window is open.
    pub(crate) fn content_layer(handle: &WindowHandle) -> Option<Retained<CALayer>> {
        handle
            .with_raw_handle(|h| {
                let RawWindowHandle::AppKit(appkit) = h.as_raw() else {
                    return None;
                };
                let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
                // SAFETY: winit's content view, alive for this callback; `layer` returns the
                // view's backing layer (or nil), retained here.
                unsafe {
                    let layer: *mut CALayer = msg_send![view, layer];
                    Retained::retain(layer)
                }
            })
            .ok()
            .flatten()
    }

    /// The CAMetalLayer in `root` that wgpu draws into.
    pub(crate) fn metal_layer(root: &CALayer) -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"CAMetalLayer")?;
        // SAFETY: the sublayers are CALayers, read on the UI thread.
        let sublayers = unsafe { root.sublayers() }?;
        sublayers.iter().find_map(|layer| {
            let object: &AnyObject = layer.as_ref();
            // SAFETY: `isKindOfClass:` on a live object.
            let metal: Bool = unsafe { msg_send![object, isKindOfClass: class] };
            metal
                .as_bool()
                .then(|| Retained::into_super(Retained::into_super(layer)))
        })
    }

    impl Layers {
        /// The layers' host in `root`, the content view's layer, with no rings yet.
        fn on(root: Retained<CALayer>) -> Layers {
            let host = CALayer::new();
            // Siblings composite by zPosition first, and AppKit re-sorts the content view's
            // sublayers to its subviews' order when it updates its layer tree.
            host.setZPosition(10.0);
            // Top-down, as Rune's points are.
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

        /// The layers as this frame's `shown` boxes, in Core Animation's current transaction, at
        /// the step Rune's rings show in the frame.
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

        /// The Metal layer presents in Core Animation's transaction: from the drawable Rune takes
        /// next, which wgpu reads it for.
        fn present_with_transaction(&mut self) {
            if self.metal.is_none() {
                self.metal = metal_layer(&self.root);
            }
            let Some(metal) = &self.metal else { return };
            // SAFETY: a live CAMetalLayer on the UI thread, before Rune takes its drawable.
            unsafe {
                let on: Bool = msg_send![&**metal, presentsWithTransaction];
                if !on.as_bool() {
                    let _: () = msg_send![&**metal, setPresentsWithTransaction: Bool::YES];
                }
            }
        }

        /// Steps the rings at each step's start, from the next one.
        fn start(&mut self) {
            if self.timer.is_some() {
                return;
            }
            let dt = step_time();
            let t = now();
            // Slots are centred on their step (`step_at`): the next starts half a step after it.
            let next = ((t / dt - 0.5).floor() + 1.5) * dt;
            let fire = CFAbsoluteTimeGetCurrent() + (next - t) + 0.001;
            // SAFETY: a repeating timer with no context; `tick` only reads `LAYERS` on the
            // UI thread's run loop.
            let timer = unsafe {
                CFRunLoopTimer::new(None, fire, dt, 0, 0, Some(tick), std::ptr::null_mut())
            };
            let Some(timer) = timer else { return };
            // SAFETY: a timer this made, not yet on a run loop.
            unsafe { timer.set_tolerance(0.002) };
            if let Some(main) = CFRunLoop::main() {
                // SAFETY: the run loop's common modes, a constant CF provides.
                main.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
            }
            self.timer = Some(timer);
        }

        fn stop(&mut self) {
            if let Some(timer) = self.timer.take() {
                timer.invalidate();
            }
        }

        /// A step: every ring turns to it at once.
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

    /// The ring's color and pixels: the ring at its strength, the arc whole.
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
                // SAFETY: a constant QuartzCore provides.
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

        /// The ring's paths for `size` points: the 24-point view box's ring and quarter arc,
        /// from twelve o'clock to three.
        fn shape(&mut self, size: f64) {
            if self.size == size {
                return;
            }
            self.size = size;
            let k = size / f64::from(VIEW);
            let (c, r) = (12.0 * k, f64::from(RADIUS) * k);
            let ring = CGMutablePath::new();
            let arc = CGMutablePath::new();
            // SAFETY: fresh paths, no transform.
            unsafe {
                CGMutablePath::add_ellipse_in_rect(
                    Some(&ring),
                    std::ptr::null(),
                    rect(c - r, c - r, 2.0 * r, 2.0 * r),
                );
                // Top-down, so the angle grows clockwise on screen.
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

        /// Over `p`'s box, clipped to its visible part, with the toasts cut out.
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
                // SAFETY: no mask.
                None => unsafe { self.clip.setMask(None) },
                Some([tx, ty, tw, th]) => {
                    let mask = CAShapeLayer::new();
                    mask.setContentsScale(scale);
                    // SAFETY: a constant QuartzCore provides.
                    mask.setFillRule(unsafe { kCAFillRuleEvenOdd });
                    let path = CGMutablePath::new();
                    // SAFETY: a fresh path, no transform.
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
                    // SAFETY: a fresh layer, in no layer tree.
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

        /// A content view's layer with a Metal layer in it, as Rune's window has them.
        fn window() -> (Retained<CALayer>, Retained<CALayer>) {
            let root = CALayer::new();
            root.setBounds(rect(0.0, 0.0, 1200.0, 800.0));
            let class = AnyClass::get(c"CAMetalLayer").expect("QuartzCore's CAMetalLayer");
            // SAFETY: `+new` on a CALayer subclass returns a retained layer.
            let metal: Retained<CALayer> = unsafe { msg_send![class, new] };
            root.addSublayer(&metal);
            (root, metal)
        }

        fn presents_with_transaction(metal: &CALayer) -> bool {
            // SAFETY: a live CAMetalLayer, on this test's thread only.
            let on: Bool = unsafe { msg_send![metal, presentsWithTransaction] };
            on.as_bool()
        }

        /// What Rune does once its own reasons for transactions end: a live resize, a moving
        /// window frame.
        fn rune_turns_it_off(metal: &CALayer) {
            // SAFETY: as above.
            let _: () = unsafe { msg_send![metal, setPresentsWithTransaction: Bool::NO] };
        }

        /// A ring's box in the sidebar's row `row`.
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
            // Before the window's first drawn frame there are no layers: it presents as Rune has it.
            super::super::stage(FrameStage::Acquire, StageBoundary::Begin);
            assert!(!presents_with_transaction(&metal));
            // The first frame, with no agent working yet, makes the layers' host all the same...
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
            // ...so the frame the first ring comes in, and each after it moving the ring a row (a
            // scroll, a resize, the sidebar), presents in the transaction the ring moves in.
            for row in 0..4 {
                rune_turns_it_off(&metal);
                // Rune's frame, up to the drawable: none of it sets the flag but taking it.
                for (stage, boundary) in [
                    (FrameStage::Redraw, StageBoundary::Begin),
                    (FrameStage::DisplayLink, StageBoundary::Begin),
                    (FrameStage::DisplayLink, StageBoundary::End),
                ] {
                    super::super::stage(stage, boundary);
                    assert!(!presents_with_transaction(&metal), "{stage:?} {boundary:?}");
                }
                super::super::stage(FrameStage::Acquire, StageBoundary::Begin);
                // wgpu reads it as Rune takes the drawable: this frame presents in Core
                // Animation's transaction...
                assert!(presents_with_transaction(&metal), "frame {row}");
                // ...where the layers then move, after Rune drew the frame.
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

    /// A trackpad over the Agents list holds the rings in Rune while it scrolls; once it has
    /// been still for the hold they're due back, until the view runs and lays out their boxes.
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
        // The poll takes it once, even when the view that follows has no ring left to clear it.
        wheel.wheel("ag-list", Axis::Y, &e, &mut rune::Tx::default());
        let _ = s.spinners_native();
        std::thread::sleep(SCROLL_HOLD + std::time::Duration::from_millis(20));
        assert!(s.take_rings_due_back());
        assert!(!s.rings_due_back() && !s.take_rings_due_back());
    }

    /// A ring's layer across a popup's opening and closing, as the window steps it: the timer at
    /// each step's start, a little late, and each drawn frame at the clock it was built at, a
    /// little before it's drawn, so sometimes behind the step the timer has just shown. While the
    /// popup is open the picker's ring is Rune's, sampled at the frame's clock. The layer never
    /// goes back a step, and in every frame not built behind the timer it shows exactly the step
    /// Rune's ring shows.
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
        // Frames at 60 Hz, each drawn 6 ms after its clock, for three seconds; the popup opens at
        // one second and closes at two.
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
        // Arctic's working is #3794ff: Rune holds it in linear light, the layer takes it back
        // as the hex says.
        let working = Theme::arctic().chrome().working;
        let [r, g, b, a] = srgb(working, 1.0);
        for (got, want) in [(r, 0x37), (g, 0x94), (b, 0xff)] {
            assert!(
                (got - f64::from(want) / 255.0).abs() < 1e-3,
                "{got} for {want:#x}"
            );
        }
        assert_eq!(a, 1.0);
        // The ring under the arc: the same colour at a quarter's strength.
        let [r2, g2, b2, a2] = srgb(working, crate::view::spinner::RING_OPACITY);
        assert_eq!([r2, g2, b2], [r, g, b]);
        assert!((a2 - f64::from(crate::view::spinner::RING_OPACITY)).abs() < 1e-6);
    }
}

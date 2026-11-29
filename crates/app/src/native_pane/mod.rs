//! Ticket 067's prototype: terminal panes drawn in Core Animation layers of their own, by our
//! own Metal renderer after Ghostty's, over Rune's layer, with Rune drawing the window around
//! them (`docs/research/native-panes.md`). Off unless the app starts with
//! `HERDR_FRONTEND_NATIVE_PANES=1`.
//!
//! - Rune lays out an empty box where each pane's grid goes ([`KEY_PREFIX`] and the pane's key;
//!   `view::terminal`), and the view hands the pane's snapshot, face, look and focus here
//!   ([`submit`]). After every frame Rune draws, [`frame_drawn`] puts a `CAMetalLayer` on each
//!   box, as `spinners` puts its rings, and draws the pane when its snapshot, place or focus
//!   changed.
//! - A pane's terminal wakes this module, not Rune, when it has a new snapshot
//!   ([`register`]): a run-loop source on the UI thread takes it ([`terminal::Taker`]) and
//!   draws the pane at once, at most once a refresh. So output streaming into a pane presents
//!   that pane's layer and nothing else: Rune draws no frame for it. A snapshot it takes is kept
//!   for Rune's next poll ([`adopt`]), so the rest of the app (selection, links, the scrollbar)
//!   sees it whenever Rune next draws.
//! - Its latency trace's frames are the layers' presents ([`metal::Gpu::draw`]), not Rune's.
//!
//! What it doesn't do yet is listed in `docs/research/native-panes.md` "What a full move costs".

#[cfg(target_os = "macos")]
mod build;
#[cfg(target_os = "macos")]
mod metal;
#[cfg(target_os = "macos")]
mod snap;

use std::sync::LazyLock;

use rune::Runtime;
use terminal::{Snapshot, Terminal};

use crate::State;
use crate::view::terminal::font::Face;
use crate::view::terminal::look::Look;

#[cfg(target_os = "macos")]
pub use snap::snap;

/// The variable that turns native panes on.
pub const VAR: &str = "HERDR_FRONTEND_NATIVE_PANES";

/// The key of a pane grid's box: this, then the pane's key.
pub const KEY_PREFIX: &str = "native-grid:";

/// Where the panes' layers go: over Rune's layer (ticket 067, `HERDR_FRONTEND_NATIVE_PANES=1`)
/// or under it (ticket 070, `HERDR_FRONTEND_NATIVE_PANES=under`), on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    /// Each pane's layer over Rune's, as ticket 067 built it.
    Above,
    /// Each pane's layer under Rune's. The window is transparent (`WindowOptions::transparent`),
    /// so Rune clears every frame to transparent black, and leaves a pane's rect clear: the
    /// pane draws no fill and nothing over its grid but what Rune draws over panes (popups,
    /// menus, toasts, the find bar, the scrollbar), so the layer under it shows through.
    Under,
}

/// The mode `HERDR_FRONTEND_NATIVE_PANES` asks for.
pub fn mode() -> Mode {
    static MODE: LazyLock<Mode> = LazyLock::new(|| {
        if !cfg!(target_os = "macos") {
            return Mode::Off;
        }
        match std::env::var(VAR).as_deref() {
            Ok("1" | "above") => Mode::Above,
            Ok("under") => Mode::Under,
            _ => Mode::Off,
        }
    });
    *MODE
}

/// Whether panes draw in layers of their own, over or under Rune's.
pub fn enabled() -> bool {
    mode() != Mode::Off
}

/// Whether the panes' layers are under Rune's, through holes Rune leaves clear.
pub fn under() -> bool {
    mode() == Mode::Under
}

/// What the view hands over for one pane, each frame it builds.
pub struct Submit<'a> {
    pub terminal: u64,
    pub snapshot: &'a Snapshot,
    pub face: &'a Face,
    pub look: &'a Look,
    pub focused: bool,
    /// The smooth scroll's offset, device px: the screen sits this far below its place, with the
    /// snapshot's rows above (or below) it showing in the room it leaves.
    pub nudge_px: f32,
    /// How many of the snapshot's rows above and below the screen show.
    pub edges: (usize, usize),
}

/// A new terminal: its snapshots wake this module, which wakes `rune_waker` for those it doesn't
/// draw.
pub fn register(terminal: &Terminal, rune_waker: rune::Waker) {
    #[cfg(target_os = "macos")]
    mac::register(terminal, rune_waker);
    #[cfg(not(target_os = "macos"))]
    let _ = (terminal, rune_waker);
}

/// A terminal that's gone: what this module kept of it goes too.
pub fn unregister(terminal: u64) {
    #[cfg(target_os = "macos")]
    if enabled() {
        mac::unregister(terminal);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = terminal;
}

/// The view's pane `key` draws natively this frame.
pub fn submit(key: &str, pane: Submit<'_>) {
    #[cfg(target_os = "macos")]
    mac::submit(key, pane);
    #[cfg(not(target_os = "macos"))]
    let _ = (key, pane);
}

/// The newest snapshot this module took of `terminal` since Rune's last poll, for the pane's
/// state.
pub fn adopt(terminal: u64) -> Option<Snapshot> {
    #[cfg(target_os = "macos")]
    return mac::adopt(terminal);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = terminal;
        None
    }
}

/// `App::on_frame_stage`: as Rune is about to take a drawable, its layer presents in Core
/// Animation's transaction, so the panes' layers [`frame_drawn`] moves and draws in that
/// transaction reach the screen in the same refresh as the frame. Rune turns the layer's
/// `presentsWithTransaction` back to "only while the window's frame moves" at the start of every
/// frame, before this, so setting it after a frame (as `spinners` does) never reaches the next
/// one's present.
pub fn frame_stage(e: &rune::FrameStageEvent) {
    #[cfg(target_os = "macos")]
    if enabled()
        && e.stage() == rune::FrameStage::Acquire
        && e.boundary() == rune::StageBoundary::Begin
    {
        mac::present_with_transaction();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = e;
}

/// `App::on_frame_drawn`: the layers where this frame's boxes are.
pub fn frame_drawn(rt: &Runtime<State>) {
    #[cfg(target_os = "macos")]
    if enabled() {
        mac::frame_drawn(rt);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = rt;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_core_foundation::{
        CFAbsoluteTimeGetCurrent, CFRunLoop, CFRunLoopSource, CFRunLoopSourceContext,
        CFRunLoopTimer, CGPoint, CGRect, CGSize, kCFRunLoopCommonModes,
    };
    use objc2_quartz_core::{CALayer, CAMetalLayer, CATransaction};
    use rune::raw_window_handle::RawWindowHandle;
    use rune::{MotionElement, Runtime, WindowHandle};
    use terminal::{Snapshot, Taker, Terminal};

    use super::build::{self, Glyphs};
    use super::metal::Gpu;
    use super::{KEY_PREFIX, Submit};
    use crate::State;
    use crate::view::terminal::font::Face;
    use crate::view::terminal::look::Look;

    /// Terminals with a snapshot waiting, from their workers.
    static PENDING: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    /// The UI thread's run loop and the source that drains [`PENDING`] on it.
    static MAIN: AtomicPtr<CFRunLoop> = AtomicPtr::new(std::ptr::null_mut());
    static SOURCE: AtomicPtr<CFRunLoopSource> = AtomicPtr::new(std::ptr::null_mut());

    /// One pane drawn natively.
    struct Pane {
        terminal: u64,
        snapshot: Snapshot,
        face: Face,
        look: Look,
        focused: bool,
        nudge_px: f32,
        edges: (usize, usize),
        /// Its box this frame: the rect and the part of it showing, in window points.
        placed: Option<([f32; 4], [f32; 4])>,
        /// Under Rune: the whole pane's box this frame, the padding round the grid included, the
        /// rect and the part of it showing. Its layer fills it with the terminal's background.
        pane: Option<([f32; 4], [f32; 4])>,
        /// What it drew last: the snapshot's generation, its place, its focus, its scroll.
        drawn: Option<Drawn>,
        clip: Option<Retained<CALayer>>,
        layer: Option<Retained<CAMetalLayer>>,
    }

    /// What a pane's layer shows: when it changes, the layer draws again.
    #[derive(Clone, Copy, PartialEq)]
    struct Drawn {
        generation: u64,
        rect: [f32; 4],
        focused: bool,
        nudge_px: f32,
        edges: (usize, usize),
    }

    impl Pane {
        fn now(&self) -> Option<Drawn> {
            let (rect, _) = self.placed?;
            Some(Drawn {
                generation: self.snapshot.generation,
                rect,
                focused: self.focused,
                nudge_px: self.nudge_px,
                edges: self.edges,
            })
        }
    }

    #[derive(Default)]
    struct Panes {
        by_key: HashMap<String, Pane>,
        takers: HashMap<u64, (Taker, rune::Waker)>,
        /// Snapshots taken here that Rune's poll hasn't seen.
        adopted: HashMap<u64, Snapshot>,
        gpu: Option<Gpu>,
        glyphs: Glyphs,
        host: Option<Retained<CALayer>>,
        root: Option<Retained<CALayer>>,
        /// [`seams`]'s magenta layer.
        seams: Option<Retained<CALayer>>,
        /// Rune's own layer.
        rune: Option<Retained<CAMetalLayer>>,
        /// [`opaque_window`] made the window opaque.
        opaque: bool,
        scale: f64,
        /// When a pane last presented, for drawing at most once a refresh.
        last: Option<Instant>,
        timer: bool,
    }

    thread_local! {
        static PANES: RefCell<Panes> = RefCell::new(Panes::default());
        static SCRATCH: RefCell<Vec<MotionElement>> = const { RefCell::new(Vec::new()) };
    }

    /// The display's refresh, s.
    fn refresh() -> f64 {
        static HZ: std::sync::LazyLock<f64> = std::sync::LazyLock::new(|| {
            let Some(class) = objc2::runtime::AnyClass::get(c"NSScreen") else {
                return 60.0;
            };
            // SAFETY: `+[NSScreen mainScreen]` and `-maximumFramesPerSecond` on the UI thread.
            let fps: isize = unsafe {
                let screen: *mut AnyObject = msg_send![class, mainScreen];
                if screen.is_null() {
                    return 60.0;
                }
                msg_send![screen, maximumFramesPerSecond]
            };
            if fps > 0 { fps as f64 } else { 60.0 }
        });
        1.0 / *HZ
    }

    pub(super) fn register(terminal: &Terminal, rune_waker: rune::Waker) {
        ensure_source();
        let id = terminal.id();
        PANES.with_borrow_mut(|p| p.takers.insert(id, (terminal.taker(), rune_waker)));
        terminal.set_snapshot_waker(Some(Arc::new(move || {
            PENDING.lock().expect("pending").push(id);
            let (main, source) = (MAIN.load(Ordering::Acquire), SOURCE.load(Ordering::Acquire));
            if !main.is_null() && !source.is_null() {
                // SAFETY: the run loop and source live as long as the process; signalling a
                // source and waking a run loop are thread-safe.
                unsafe {
                    (*source).signal();
                    (*main).wake_up();
                }
            }
        })));
    }

    /// The source on the UI thread's run loop, made once.
    fn ensure_source() {
        if !SOURCE.load(Ordering::Acquire).is_null() {
            return;
        }
        let Some(main) = CFRunLoop::main() else {
            return;
        };
        let mut context = CFRunLoopSourceContext {
            version: 0,
            info: std::ptr::null_mut(),
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(perform),
        };
        // SAFETY: a version 0 source whose callback reads only statics and the UI thread's state.
        let Some(source) = (unsafe { CFRunLoopSource::new(None, 0, &mut context) }) else {
            return;
        };
        // SAFETY: the run loop's common modes, a constant CF provides.
        main.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        MAIN.store(
            objc2_core_foundation::CFRetained::into_raw(main).as_ptr(),
            Ordering::Release,
        );
        SOURCE.store(
            objc2_core_foundation::CFRetained::into_raw(source).as_ptr(),
            Ordering::Release,
        );
    }

    unsafe extern "C-unwind" fn perform(_: *mut c_void) {
        drain();
    }

    unsafe extern "C-unwind" fn timer_fired(_: *mut CFRunLoopTimer, _: *mut c_void) {
        PANES.with_borrow_mut(|p| p.timer = false);
        drain();
    }

    /// Takes and draws the snapshots waiting, or wakes Rune for terminals no box shows.
    fn drain() {
        PANES.with_borrow_mut(|p| {
            let wait = refresh() * 0.9;
            if let Some(last) = p.last
                && last.elapsed().as_secs_f64() < wait
            {
                if !p.timer {
                    p.timer = true;
                    let fire = CFAbsoluteTimeGetCurrent() + (wait - last.elapsed().as_secs_f64());
                    // SAFETY: a one-shot timer with no context, on the UI thread's run loop.
                    let timer = unsafe {
                        CFRunLoopTimer::new(
                            None,
                            fire,
                            0.0,
                            0,
                            0,
                            Some(timer_fired),
                            std::ptr::null_mut(),
                        )
                    };
                    if let (Some(timer), Some(main)) = (timer, CFRunLoop::main()) {
                        // SAFETY: the run loop's common modes, a constant CF provides.
                        main.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
                    }
                }
                return;
            }
            let ids: Vec<u64> = std::mem::take(&mut *PENDING.lock().expect("pending"));
            let started = Instant::now();
            let mut drew = false;
            let mut seen = Vec::new();
            for id in ids {
                if seen.contains(&id) {
                    continue;
                }
                seen.push(id);
                let key = p
                    .by_key
                    .iter()
                    .find(|(_, pane)| pane.terminal == id && pane.placed.is_some())
                    .map(|(k, _)| k.clone());
                let Some((taker, waker)) = p.takers.get(&id).cloned() else {
                    continue;
                };
                let Some(key) = key else {
                    waker();
                    continue;
                };
                if let Some(snapshot) = taker.take() {
                    p.adopted.insert(id, snapshot.clone());
                    if let Some(pane) = p.by_key.get_mut(&key) {
                        pane.snapshot = snapshot;
                    }
                    // Output alone moves nothing else on screen: the pane presents at once,
                    // outside any transaction.
                    drew |= draw(p, &key, false);
                }
            }
            if drew {
                p.last = Some(started);
            }
        });
    }

    pub(super) fn submit(key: &str, s: Submit<'_>) {
        PANES.with_borrow_mut(|p| match p.by_key.get_mut(key) {
            Some(pane) => {
                if pane.terminal != s.terminal || s.snapshot.generation > pane.snapshot.generation {
                    pane.snapshot = s.snapshot.clone();
                }
                pane.terminal = s.terminal;
                pane.face = s.face.clone();
                pane.look = *s.look;
                pane.focused = s.focused;
                pane.nudge_px = s.nudge_px;
                pane.edges = s.edges;
            }
            None => {
                p.by_key.insert(
                    key.to_owned(),
                    Pane {
                        terminal: s.terminal,
                        snapshot: s.snapshot.clone(),
                        face: s.face.clone(),
                        look: *s.look,
                        focused: s.focused,
                        nudge_px: s.nudge_px,
                        edges: s.edges,
                        placed: None,
                        pane: None,
                        drawn: None,
                        clip: None,
                        layer: None,
                    },
                );
            }
        });
    }

    pub(super) fn unregister(terminal: u64) {
        PANES.with_borrow_mut(|p| {
            p.takers.remove(&terminal);
            p.adopted.remove(&terminal);
        });
    }

    pub(super) fn adopt(terminal: u64) -> Option<Snapshot> {
        PANES.with_borrow_mut(|p| p.adopted.remove(&terminal))
    }

    /// `r` grown out to whole pixels at `scale`, in points.
    fn outward(r: [f32; 4], scale: f64) -> [f64; 4] {
        let (x0, y0) = (
            (f64::from(r[0]) * scale).floor() / scale,
            (f64::from(r[1]) * scale).floor() / scale,
        );
        let (x1, y1) = (
            (f64::from(r[0] + r[2]) * scale).ceil() / scale,
            (f64::from(r[1] + r[3]) * scale).ceil() / scale,
        );
        [x0, y0, x1 - x0, y1 - y0]
    }

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
    }

    /// `HERDR_FRONTEND_NATIVE_OPAQUE_WINDOW=1`: the window is opaque to WindowServer again
    /// after Rune made it transparent. Only Rune's layer stays transparent, over the panes'
    /// layers and their host's background, which covers the whole window.
    fn opaque_window() -> bool {
        static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
            std::env::var("HERDR_FRONTEND_NATIVE_OPAQUE_WINDOW").is_ok_and(|v| v == "1")
        });
        *ON
    }

    /// Makes the window opaque, its background `bg` (sRGB).
    fn make_opaque(handle: &WindowHandle, bg: [f64; 3]) {
        let _ = handle.with_raw_handle(|h| {
            let RawWindowHandle::AppKit(appkit) = h.as_raw() else {
                return;
            };
            let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
            // SAFETY: winit's content view and its window, alive for this callback, on the UI
            // thread; `NSColor` and `setOpaque:` are plain AppKit calls.
            unsafe {
                let window: *mut AnyObject = msg_send![view, window];
                if window.is_null() {
                    return;
                }
                let Some(class) = objc2::runtime::AnyClass::get(c"NSColor") else {
                    return;
                };
                let color: *mut AnyObject = msg_send![class, colorWithSRGBRed: bg[0], green: bg[1], blue: bg[2], alpha: 1.0f64];
                let _: () = msg_send![window, setBackgroundColor: color];
                let _: () = msg_send![window, setOpaque: objc2::runtime::Bool::YES];
            }
        });
    }

    /// The content view's layer, while the window is open.
    fn content_layer(handle: &WindowHandle) -> Option<Retained<CALayer>> {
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

    pub(super) fn present_with_transaction() {
        PANES.with_borrow_mut(|p| {
            if p.rune.is_none() {
                p.rune = p.root.as_deref().and_then(rune_layer);
            }
            if let Some(rune) = &p.rune
                && !rune.presentsWithTransaction()
            {
                rune.setPresentsWithTransaction(true);
            }
        });
    }

    /// `HERDR_FRONTEND_NATIVE_SEAMS=1`: the layers' host is magenta, so a frame where Rune's
    /// hole and a pane's layer disagree shows it.
    fn seams() -> bool {
        static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
            std::env::var("HERDR_FRONTEND_NATIVE_SEAMS").is_ok_and(|v| v == "1")
        });
        *ON
    }

    /// The CAMetalLayer in `root` that Rune draws into.
    fn rune_layer(root: &CALayer) -> Option<Retained<CAMetalLayer>> {
        // SAFETY: the sublayers are CALayers, read on the UI thread.
        let sublayers = unsafe { root.sublayers() }?;
        sublayers
            .iter()
            .find_map(|layer| layer.downcast::<CAMetalLayer>().ok())
    }

    /// `c`, sRGB bytes, as a `CGColor`.
    fn cg(c: terminal::Rgb) -> objc2_core_foundation::CFRetained<objc2_core_graphics::CGColor> {
        let f = |v: u8| f64::from(v) / 255.0;
        objc2_core_graphics::CGColor::new_srgb(f(c.r), f(c.g), f(c.b), 1.0)
    }

    pub(super) fn frame_drawn(rt: &Runtime<State>) {
        // Each pane's grid box, and its pane's box (keyed by the pane's own key), in window
        // points: the rect, and the part of it its ancestors' clips leave showing.
        type Boxes = Vec<(String, [f32; 4], [f32; 4])>;
        let (grids, panes): (Boxes, Boxes) = SCRATCH.with_borrow_mut(|scratch| {
            rt.motion_elements(scratch);
            let zoom = rt.zoom();
            let window = |r: [f32; 4]| r.map(|v| v * zoom);
            let mut grids = Vec::new();
            let mut panes = Vec::new();
            for e in scratch
                .iter()
                .filter(|e| !e.is(MotionElement::EXITING) && e.opacity > 0.0)
            {
                let Some((_, Some(key))) = rt.element_path(e.id) else {
                    continue;
                };
                if let Some(pane) = key.strip_prefix(KEY_PREFIX) {
                    grids.push((pane.to_owned(), window(e.rect), window(e.visible)));
                } else {
                    panes.push((key.to_owned(), window(e.rect), window(e.visible)));
                }
            }
            (grids, panes)
        });
        let Some(handle) = rt.state.window.handle() else {
            return;
        };
        let scale = handle.scale().unwrap_or(2.0);
        let under = super::under();
        PANES.with_borrow_mut(|p| {
            if p.host.is_none() {
                let Some(root) = content_layer(&handle) else {
                    return;
                };
                let host = CALayer::new();
                // Siblings composite by zPosition first: over Rune's layer (0) and under the
                // rings' (10), or under Rune's.
                host.setZPosition(if under { -5.0 } else { 5.0 });
                host.setGeometryFlipped(!root.contentsAreFlipped());
                host.setFrame(root.bounds());
                root.addSublayer(&host);
                p.host = Some(host);
                p.root = Some(root);
            }
            if p.gpu.is_none() {
                p.gpu = Gpu::new();
            }
            if p.gpu.is_none() {
                return;
            }
            // Rune's layer presented this frame in Core Animation's transaction
            // ([`super::frame_stage`]), so a layer this moves or draws here lands in the same
            // refresh as the frame Rune just drew.
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            if let (Some(host), Some(root)) = (&p.host, &p.root) {
                host.setFrame(root.bounds());
                if under {
                    // The window's background under everything Rune leaves clear, as main clears
                    // the window to it: where the panes haven't caught up with a tab area that
                    // just grew (a resize, the zoom, the sidebar), the app shows the background
                    // for a frame, on main and here alike. `seams()` shows that in green.
                    let bg = rt.state.background();
                    let k = |v: f32| f64::from(rune::color::srgb_encode(v.clamp(0.0, 1.0)));
                    if opaque_window() && !p.opaque {
                        make_opaque(&handle, [k(bg.r), k(bg.g), k(bg.b)]);
                        p.opaque = true;
                    }
                    let cg = if seams() {
                        objc2_core_graphics::CGColor::new_srgb(0.0, 1.0, 0.0, 1.0)
                    } else {
                        objc2_core_graphics::CGColor::new_srgb(k(bg.r), k(bg.g), k(bg.b), 1.0)
                    };
                    host.setBackgroundColor(Some(&cg));
                }
                if seams() && p.seams.is_none() {
                    // Ticket 070's sync check: magenta wherever a hole shows no pane's layer,
                    // out past the window's edges so a resize can't outrun it.
                    let magenta = CALayer::new();
                    magenta.setZPosition(-6.0);
                    magenta.setFrame(rect(-4000.0, -4000.0, 16000.0, 12000.0));
                    magenta.setBackgroundColor(Some(&objc2_core_graphics::CGColor::new_srgb(
                        1.0, 0.0, 1.0, 1.0,
                    )));
                    root.addSublayer(&magenta);
                    p.seams = Some(magenta);
                }
            }
            let rescaled = p.scale != scale;
            p.scale = scale;
            for pane in p.by_key.values_mut() {
                pane.placed = None;
                pane.pane = None;
            }
            for (key, r, visible) in &grids {
                if let Some(pane) = p.by_key.get_mut(key) {
                    pane.placed = Some((*r, *visible));
                }
            }
            for (key, r, visible) in &panes {
                if let Some(pane) = p.by_key.get_mut(key) {
                    pane.pane = Some((*r, *visible));
                }
            }
            let keys: Vec<String> = p.by_key.keys().cloned().collect();
            let started = Instant::now();
            let mut drew = false;
            for key in keys {
                let Some(pane) = p.by_key.get_mut(&key) else {
                    continue;
                };
                let Some((r, visible)) = pane.placed else {
                    // Its box is gone (another tab, a closed pane): so is its layer, until the
                    // view hands it back.
                    if let Some(clip) = &pane.clip {
                        clip.removeFromSuperlayer();
                    }
                    p.by_key.remove(&key);
                    continue;
                };
                if pane.clip.is_none() {
                    let clip = CALayer::new();
                    clip.setMasksToBounds(true);
                    if let Some(host) = &p.host {
                        host.addSublayer(&clip);
                    }
                    pane.clip = Some(clip);
                }
                if pane.layer.is_none() || rescaled {
                    if let Some(old) = pane.layer.take() {
                        old.removeFromSuperlayer();
                    }
                    let layer = p.gpu.as_ref().map(|g| g.layer(scale));
                    if let (Some(layer), Some(clip)) = (&layer, &pane.clip) {
                        clip.addSublayer(layer);
                    }
                    pane.layer = layer;
                    pane.drawn = None;
                }
                let f = |v: f32| f64::from(v);
                // Under Rune, the clip is the whole pane in the terminal's background, so the
                // padding round the grid shows it through Rune's hole.
                let (outer, outer_visible) = match pane.pane {
                    Some(b) if under => b,
                    _ => (r, visible),
                };
                // Out to whole device pixels: where a pane's edge falls inside a pixel, Rune's
                // chrome covers only part of it, and the rest must show the pane's background,
                // as it shows the window's clear color on main.
                let clip_frame = if under {
                    outward(outer_visible, scale)
                } else {
                    outer_visible.map(f)
                };
                if let (Some(clip), Some(layer)) = (&pane.clip, &pane.layer) {
                    clip.setHidden(false);
                    clip.setFrame(rect(
                        clip_frame[0],
                        clip_frame[1],
                        clip_frame[2],
                        clip_frame[3],
                    ));
                    if under {
                        clip.setBackgroundColor(Some(&cg(pane.snapshot.colors.background)));
                    }
                    // A mask makes WindowServer composite the layer offscreen first: only a box
                    // its ancestors clip needs one.
                    clip.setMasksToBounds(r != visible || outer != outer_visible);
                    let m = &pane.face.metrics;
                    let w = f64::from(u32::from(pane.snapshot.cols) * m.cell_width) / scale;
                    let h = f64::from(u32::from(pane.snapshot.rows) * m.cell_height) / scale;
                    // The grid on whole device pixels, so Core Animation shows the drawable's
                    // pixels as they are rather than resampled.
                    let px = |v: f32| (f64::from(v) * scale).round() / scale;
                    layer.setFrame(rect(
                        px(r[0]) - clip_frame[0],
                        px(r[1]) - clip_frame[1],
                        w,
                        h,
                    ));
                }
                if pane.drawn != pane.now() {
                    // In the transaction Rune's frame presents in: a pane that moved, grew or
                    // scrolled shows its new place and its new rows in the same refresh as the
                    // chrome round it.
                    drew |= draw(p, &key, true);
                }
            }
            CATransaction::commit();
            if drew {
                p.last = Some(started);
            }
        });
    }

    /// Draws pane `key` from its snapshot: true if it presented. `with_rune`: it presents in
    /// Core Animation's current transaction, with the frame Rune presents in it.
    fn draw(p: &mut Panes, key: &str, with_rune: bool) -> bool {
        let Panes {
            by_key,
            gpu,
            glyphs,
            ..
        } = p;
        let (Some(pane), Some(gpu)) = (by_key.get_mut(key), gpu.as_mut()) else {
            return false;
        };
        let (Some(layer), Some(now)) = (&pane.layer, pane.now()) else {
            return false;
        };
        let started = Instant::now();
        if gpu.textures.full {
            gpu.textures.clear();
            glyphs.clear();
        }
        let frame = build::frame(
            &pane.snapshot,
            &pane.face,
            &pane.look,
            pane.focused,
            (pane.nudge_px, pane.edges),
            glyphs,
            &mut gpu.textures,
        );
        terminal::latency::mark(terminal::latency::Stage::Built, pane.terminal);
        let built = started.elapsed();
        let bg = pane.snapshot.colors.background;
        let m = &pane.face.metrics;
        let Some(drawn) = gpu.draw(
            layer,
            &frame,
            (pane.snapshot.cols, pane.snapshot.rows),
            (m.cell_width, m.cell_height),
            [bg.r, bg.g, bg.b, 255],
            with_rune,
        ) else {
            return false;
        };
        pane.drawn = Some(now);
        if terminal::latency::enabled() {
            terminal::latency::drawn(terminal::latency::Frame {
                seq: drawn.seq,
                started: Some(started),
                drawn: Instant::now(),
                target: None,
                hz: Some(1.0 / refresh()),
                update_ms: Some(built.as_secs_f64() * 1e3),
                encode_ms: Some(
                    (drawn.encode.as_secs_f64() * 1e3 - built.as_secs_f64() * 1e3).max(0.0),
                ),
                snapshots: 0,
            });
        }
        true
    }
}

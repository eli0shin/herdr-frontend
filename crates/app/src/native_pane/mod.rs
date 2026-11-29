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

/// Whether panes draw in layers of their own: `HERDR_FRONTEND_NATIVE_PANES=1`, on macOS.
pub fn enabled() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| cfg!(target_os = "macos") && std::env::var(VAR).is_ok_and(|v| v == "1"));
    *ON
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

/// The view's pane `key` draws `snapshot` of terminal `terminal` natively this frame.
pub fn submit(
    key: &str,
    terminal: u64,
    snapshot: &Snapshot,
    face: &Face,
    look: &Look,
    focused: bool,
) {
    #[cfg(target_os = "macos")]
    mac::submit(key, terminal, snapshot, face, look, focused);
    #[cfg(not(target_os = "macos"))]
    let _ = (key, terminal, snapshot, face, look, focused);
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

    use super::KEY_PREFIX;
    use super::build::{self, Glyphs};
    use super::metal::Gpu;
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
        /// Its box this frame: the rect and the part of it showing, in window points.
        placed: Option<([f32; 4], [f32; 4])>,
        /// What it drew last: the snapshot's generation, its place, its focus.
        drawn: Option<(u64, [f32; 4], bool)>,
        clip: Option<Retained<CALayer>>,
        layer: Option<Retained<CAMetalLayer>>,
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
                    drew |= draw(p, &key);
                }
            }
            if drew {
                p.last = Some(started);
            }
        });
    }

    pub(super) fn submit(
        key: &str,
        terminal: u64,
        snapshot: &Snapshot,
        face: &Face,
        look: &Look,
        focused: bool,
    ) {
        PANES.with_borrow_mut(|p| match p.by_key.get_mut(key) {
            Some(pane) => {
                if pane.terminal != terminal || snapshot.generation > pane.snapshot.generation {
                    pane.snapshot = snapshot.clone();
                }
                pane.terminal = terminal;
                pane.face = face.clone();
                pane.look = *look;
                pane.focused = focused;
            }
            None => {
                p.by_key.insert(
                    key.to_owned(),
                    Pane {
                        terminal,
                        snapshot: snapshot.clone(),
                        face: face.clone(),
                        look: *look,
                        focused,
                        placed: None,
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

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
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

    pub(super) fn frame_drawn(rt: &Runtime<State>) {
        let boxes: Vec<(String, [f32; 4], [f32; 4])> = SCRATCH.with_borrow_mut(|scratch| {
            rt.motion_elements(scratch);
            let zoom = rt.zoom();
            let window = |r: [f32; 4]| r.map(|v| v * zoom);
            scratch
                .iter()
                .filter(|e| !e.is(MotionElement::EXITING) && e.opacity > 0.0)
                .filter_map(|e| {
                    let (_, key) = rt.element_path(e.id)?;
                    let pane = key?.strip_prefix(KEY_PREFIX)?.to_owned();
                    Some((pane, window(e.rect), window(e.visible)))
                })
                .collect()
        });
        let Some(handle) = rt.state.window.handle() else {
            return;
        };
        let scale = handle.scale().unwrap_or(2.0);
        PANES.with_borrow_mut(|p| {
            if p.host.is_none() {
                let Some(root) = content_layer(&handle) else {
                    return;
                };
                let host = CALayer::new();
                host.setZPosition(5.0);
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
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            if let (Some(host), Some(root)) = (&p.host, &p.root) {
                host.setFrame(root.bounds());
            }
            let rescaled = p.scale != scale;
            p.scale = scale;
            for pane in p.by_key.values_mut() {
                pane.placed = None;
            }
            for (key, r, visible) in &boxes {
                if let Some(pane) = p.by_key.get_mut(key) {
                    pane.placed = Some((*r, *visible));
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
                if let (Some(clip), Some(layer)) = (&pane.clip, &pane.layer) {
                    clip.setHidden(false);
                    clip.setFrame(rect(
                        f(visible[0]),
                        f(visible[1]),
                        f(visible[2]),
                        f(visible[3]),
                    ));
                    // A mask makes WindowServer composite the layer offscreen first: only a box
                    // its ancestors clip needs one.
                    clip.setMasksToBounds(r != visible);
                    let m = &pane.face.metrics;
                    let w = f64::from(u32::from(pane.snapshot.cols) * m.cell_width) / scale;
                    let h = f64::from(u32::from(pane.snapshot.rows) * m.cell_height) / scale;
                    layer.setFrame(rect(f(r[0] - visible[0]), f(r[1] - visible[1]), w, h));
                }
                let now = (pane.snapshot.generation, r, pane.focused);
                if pane.drawn != Some(now) {
                    drew |= draw(p, &key);
                }
            }
            CATransaction::commit();
            if drew {
                p.last = Some(started);
            }
        });
    }

    /// Draws pane `key` from its snapshot: true if it presented.
    fn draw(p: &mut Panes, key: &str) -> bool {
        let Panes {
            by_key,
            gpu,
            glyphs,
            ..
        } = p;
        let (Some(pane), Some(gpu)) = (by_key.get_mut(key), gpu.as_mut()) else {
            return false;
        };
        let (Some(layer), Some((r, _))) = (&pane.layer, pane.placed) else {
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
        ) else {
            return false;
        };
        pane.drawn = Some((pane.snapshot.generation, r, pane.focused));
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

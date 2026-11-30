//! The working rings on Linux, under Wayland: each in a subsurface of the window's own
//! `wl_surface`, as on macOS each is a Core Animation layer over Rune's (`super`). A step of a
//! ring's turn commits only that subsurface, a few dozen pixels square, so Rune draws nothing and
//! the compositor recomposites only that much. Drawn whole, each step cost Hyprland a composite of
//! the whole window: 9.4 ms of its GPU on a 4K monitor (`docs/latency.md` "On Linux").
//!
//! - **The surfaces.** They're made on winit's own `wl_display` connection, through a queue of
//!   ours, on the window's `wl_surface` (`WindowHandle::with_raw_handle`), as Rune's own CPU
//!   frames are (`rune:crates/rune/src/platform/cpu_frames/wayland.rs`). They take no input: a
//!   click goes through to the window. Each ring's [`STEPS`] frames are drawn once, on the CPU,
//!   into `wl_shm` buffers, and a step attaches the next one: right after Rune's next frame while
//!   Rune is drawing ([`RUNE_DRAWING`]), from a thread of its own while it isn't.
//! - **With Rune's frames.** A subsurface's place is the window surface's state, which applies
//!   with its next commit. After each frame Rune draws ([`frame_drawn`]), a ring that moves,
//!   comes, goes or changes is put in synchronized mode, its new buffer and place are made
//!   pending, and the window's surface is committed once more, with no buffer, right after the
//!   frame's own commit. The compositor may apply it a refresh after the frame, so on a zoom or a
//!   live resize a ring can land a frame after its row: known and accepted (`docs/latency.md`
//!   "Rings in subsurfaces"). The app has no hook with the frame's layout before Rune presents,
//!   where the place would go into the frame's own commit. A frame that scrolls a list draws its
//!   rings in Rune instead (`super::SCROLL_HANDOVER`). A step ([`Layers::tick`]) commits the
//!   rings alone, in desynchronized mode, which they go back to once the window's commit has had
//!   time to land ([`SETTLE`]).
//! - **On device pixels.** A subsurface's place is in whole logical pixels, which at a fractional
//!   scale fall between device pixels. Each ring's surface goes where a logical pixel meets a
//!   device pixel ([`Grid`]), and the ring is drawn into its buffer at the offset left over, so
//!   it lands on the device pixels Rune laid its box out on.
//!
//! The window's rings are in these surfaces only once they exist ([`became_ready`] sets
//! `State::native_spinners`); until then, and anywhere they can't be made (X11, a compositor
//! missing a global, tried once), Rune draws them.

use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rune::raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use rune::{Color, MotionElement, Runtime, WindowHandle};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_subcompositor::WlSubcompositor;
use wayland_client::protocol::wl_subsurface::WlSubsurface;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use super::{Placement, Shown, clock, placements, srgb};
use crate::State;
use crate::view::spinner::{PERIOD, RADIUS, RING_OPACITY, STEPS, STROKE, VIEW};

/// How long after the window's extra commit the rings stay in synchronized mode: long enough
/// for the compositor to have applied it, which waits on the frame before it (a refresh or two).
const SETTLE: Duration = Duration::from_millis(50);

/// While Rune has drawn a frame this recently (two refreshes at 60 Hz), a step waits for its next
/// frame and commits right after it ([`Layers::show`]), so the compositor takes both in one
/// composite. A step committed on its own between Rune's frames had the compositor composite
/// once more and Rune's next frame miss a refresh: a `yes` flood showed 89 to 93% of its
/// refreshes, against 99 to 100% with the steps riding Rune's frames.
const RUNE_DRAWING: Duration = Duration::from_millis(35);

/// The subsurfaces came, and the window hasn't been told ([`became_ready`]).
static BECAME: AtomicBool = AtomicBool::new(false);

/// They can't be made for this window (not Wayland, or a global is missing): it isn't tried
/// again, and Rune draws the rings.
static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// The window's rings. The UI thread places them after its frames, and the step thread
/// ([`Ticker`]) turns them.
static LAYERS: Mutex<Option<Layers>> = Mutex::new(None);

thread_local! {
    static SCRATCH: std::cell::RefCell<Vec<MotionElement>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether they came since this was last asked ([`super::became_ready`]).
pub(super) fn became_ready() -> bool {
    BECAME.swap(false, Ordering::AcqRel)
}

fn layers() -> MutexGuard<'static, Option<Layers>> {
    LAYERS.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> f64 {
    clock()
}

/// One step, in seconds.
fn step_time() -> f64 {
    f64::from(PERIOD) / STEPS as f64
}

/// After a frame Rune drew: the first makes the surfaces (and draws again, so the view lays out
/// boxes for them), every one puts the rings where its boxes are.
pub(super) fn frame_drawn(rt: &Runtime<State>) {
    let Some(handle) = rt.state.window.handle() else {
        return;
    };
    let mut guard = layers();
    if guard.is_none() {
        if UNAVAILABLE.load(Ordering::Acquire) {
            return;
        }
        let Some(made) = Layers::on(&handle) else {
            UNAVAILABLE.store(true, Ordering::Release);
            return;
        };
        *guard = Some(made);
        BECAME.store(true, Ordering::Release);
        drop(guard);
        if let Some(wake) = &rt.state.urgent_waker {
            wake();
        }
        return;
    }
    let Some(l) = guard.as_mut() else { return };
    let shown = SCRATCH.with_borrow_mut(|scratch| placements(rt, scratch));
    let scale = handle.scale().unwrap_or(1.0);
    let still = rt.system_reduced_motion();
    l.show(&shown, rt.state.chrome.working, scale, still, rt.clock);
}

/// The display is closing: the surfaces go first, while it's still open.
pub(super) fn display_closing() {
    if let Some(mut l) = layers().take() {
        l.stop();
    }
}

/// Where logical pixels meet device pixels at a scale of `n / 120` (`wp_fractional_scale`'s
/// unit): every `logical` logical pixels, which are `device` device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Grid {
    logical: i32,
    device: i32,
}

impl Grid {
    fn new(scale: f64) -> Grid {
        let n = ((scale * 120.0).round() as i32).max(1);
        let g = gcd(n, 120);
        Grid {
            logical: 120 / g,
            device: n / g,
        }
    }

    fn scale(self) -> f64 {
        f64::from(self.device) / f64::from(self.logical)
    }
}

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Where a ring's surface goes and what its buffer holds, in the window's device pixels.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    /// The surface's place, in logical pixels from the window's top left.
    at: (i32, i32),
    /// Its size in logical pixels, which is `buffer` in device pixels.
    logical: (i32, i32),
    buffer: (u32, u32),
    /// The ring's box in the buffer: `[x, y, size]`, device pixels.
    ring: [f64; 3],
    /// The part of the buffer that shows the ring, its box's visible part: `[x0, y0, x1, y1]`.
    clip: [f64; 4],
    /// The toasts' column and Rune's tooltip over it, left out: `[x0, y0, x1, y1]` each.
    covered: Vec<[f64; 4]>,
    /// The ring's color, gamma-encoded sRGB, with the box's opacity in its alpha.
    color: [f64; 4],
}

impl Look {
    /// `p`'s ring at `grid`'s scale in `color`.
    fn new(p: &Placement, grid: Grid, color: Color) -> Option<Look> {
        let s = grid.scale();
        let d = |v: f32| f64::from(v) * s;
        let [vx, vy, vw, vh] = p.visible.map(d);
        if vw <= 0.0 || vh <= 0.0 {
            return None;
        }
        let (gl, gd) = (grid.logical, f64::from(grid.device));
        // The grid line at or left of (above) the visible part, and the size to the one at or
        // past its far edge.
        let start = |v: f64| (v / gd).floor() as i32;
        let cells = |from: i32, to: f64| ((to / gd).ceil() as i32 - from).max(1);
        let (cx, cy) = (start(vx), start(vy));
        let (nx, ny) = (cells(cx, vx + vw), cells(cy, vy + vh));
        let origin = (f64::from(cx) * gd, f64::from(cy) * gd);
        let [x, y, w, h] = p.rect.map(d);
        let local = |r: [f64; 4]| {
            [
                r[0] - origin.0,
                r[1] - origin.1,
                r[0] + r[2] - origin.0,
                r[1] + r[3] - origin.1,
            ]
        };
        Some(Look {
            at: (cx * gl, cy * gl),
            logical: (nx * gl, ny * gl),
            buffer: ((nx * grid.device) as u32, (ny * grid.device) as u32),
            ring: [x - origin.0, y - origin.1, w.min(h)],
            clip: local([vx, vy, vw, vh]),
            covered: [p.covered, p.tooltip]
                .into_iter()
                .flatten()
                .map(|c| local(c.map(d)))
                .collect(),
            color: srgb(color, p.opacity),
        })
    }

    /// The ring at `step` as premultiplied ARGB8888 (B, G, R, A in memory), row by row.
    fn draw(&self, step: usize, out: &mut [u8]) {
        let (w, h) = (self.buffer.0 as usize, self.buffer.1 as usize);
        let k = self.ring[2] / f64::from(VIEW);
        let centre = (self.ring[0] + 12.0 * k, self.ring[1] + 12.0 * k);
        let (r, half) = (f64::from(RADIUS) * k, f64::from(STROKE) * k / 2.0);
        // The arc runs a quarter turn clockwise from twelve o'clock, turned by the step; y is
        // down, so clockwise is the angle growing.
        let from =
            -std::f64::consts::FRAC_PI_2 + step as f64 * std::f64::consts::TAU / STEPS as f64;
        let to = from + std::f64::consts::FRAC_PI_2;
        let ends = [from, to].map(|a| (centre.0 + r * a.cos(), centre.1 + r * a.sin()));
        let [cr, cg, cb, ca] = self.color;
        for py in 0..h {
            for px in 0..w {
                let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
                let at = (py * w + px) * 4;
                let inside = |b: [f64; 4]| x >= b[0] && x < b[2] && y >= b[1] && y < b[3];
                let a = if !inside(self.clip) || self.covered.iter().any(|c| inside(*c)) {
                    0.0
                } else {
                    let (dx, dy) = (x - centre.0, y - centre.1);
                    let dist = dx.hypot(dy);
                    // A stroke `2 * half` wide, its edge antialiased across a pixel.
                    let cover = |d: f64| (half - d + 0.5).clamp(0.0, 1.0);
                    let ring = cover((dist - r).abs()) * f64::from(RING_OPACITY);
                    let turned = (dy.atan2(dx) - from).rem_euclid(std::f64::consts::TAU);
                    let arc = if turned <= std::f64::consts::FRAC_PI_2 {
                        cover((dist - r).abs())
                    } else {
                        // Past either end, the round cap's.
                        cover(
                            ends.iter()
                                .map(|e| (x - e.0).hypot(y - e.1))
                                .fold(f64::MAX, f64::min),
                        )
                    };
                    (arc + ring * (1.0 - arc)) * ca
                };
                let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                out[at..at + 4].copy_from_slice(&[
                    byte(cb * a),
                    byte(cg * a),
                    byte(cr * a),
                    byte(a),
                ]);
            }
        }
    }
}

/// A ring's [`STEPS`] frames, one buffer each, in one memory file.
struct Frames {
    pool: WlShmPool,
    buffers: Vec<WlBuffer>,
}

impl Frames {
    fn new(look: &Look, shm: &WlShm, qh: &QueueHandle<Noop>) -> Option<Frames> {
        let (w, h) = (look.buffer.0 as usize, look.buffer.1 as usize);
        let frame = w.checked_mul(h)?.checked_mul(4)?;
        let len = frame.checked_mul(STEPS)?;
        let mut bytes = vec![0u8; len];
        for (step, out) in bytes.chunks_exact_mut(frame).enumerate() {
            look.draw(step, out);
        }
        let file = memory_file(&bytes)?;
        let pool = shm.create_pool(file.as_fd(), i32::try_from(len).ok()?, qh, ());
        let buffers = (0..STEPS)
            .map(|i| {
                pool.create_buffer(
                    (i * frame) as i32,
                    w as i32,
                    h as i32,
                    (w * 4) as i32,
                    wl_shm::Format::Argb8888,
                    qh,
                    (),
                )
            })
            .collect();
        Some(Frames { pool, buffers })
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        for b in &self.buffers {
            b.destroy();
        }
        self.pool.destroy();
    }
}

/// An unnamed memory file holding `bytes`, which the compositor maps.
fn memory_file(bytes: &[u8]) -> Option<OwnedFd> {
    use std::io::Write;
    // SAFETY: a new descriptor, owned from here on.
    let fd = unsafe { libc::memfd_create(c"herdr-spinner".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // SAFETY: `fd` was just made and nothing else owns it.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut file = std::fs::File::from(fd);
    file.write_all(bytes).ok()?;
    Some(file.into())
}

/// One ring's surface.
struct Ring {
    surface: WlSurface,
    sub: WlSubsurface,
    viewport: WpViewport,
    look: Option<Look>,
    frames: Option<Frames>,
    /// It shows a buffer.
    mapped: bool,
    /// In synchronized mode, since a change that lands with the window's commit.
    synced: bool,
}

impl Ring {
    fn new(l: &Layers) -> Ring {
        let qh = l.queue.handle();
        let surface = l.compositor.create_surface(&qh, ());
        let sub = l.subcompositor.get_subsurface(&surface, &l.parent, &qh, ());
        // A new subsurface goes on top of its siblings: under what's drawn over the shell.
        sub.place_below(&l.over.surface);
        let viewport = l.viewporter.get_viewport(&surface, &qh, ());
        // No input: a click on a ring goes to the window under it.
        let none = l.compositor.create_region(&qh, ());
        surface.set_input_region(Some(&none));
        none.destroy();
        Ring {
            surface,
            sub,
            viewport,
            look: None,
            frames: None,
            mapped: false,
            synced: true,
        }
    }

    fn sync(&mut self) {
        if !self.synced {
            self.sub.set_sync();
            self.synced = true;
        }
    }

    /// Shows `step`'s frame, committed: pending until the window's commit when synchronized.
    fn attach(&self, step: usize) {
        let Some(frames) = &self.frames else { return };
        let Some(look) = &self.look else { return };
        self.surface.attach(Some(&frames.buffers[step]), 0, 0);
        self.surface
            .damage_buffer(0, 0, look.buffer.0 as i32, look.buffer.1 as i32);
        self.surface.commit();
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        self.frames = None;
        self.viewport.destroy();
        self.sub.destroy();
        self.surface.destroy();
    }
}

/// Turns the rings at each step's start, on a thread of its own, until told to stop.
struct Ticker {
    stop: Arc<AtomicBool>,
}

impl Ticker {
    fn start() -> Ticker {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let spawned = std::thread::Builder::new()
            .name("spinner-steps".into())
            .spawn(move || {
                let dt = step_time();
                loop {
                    let t = now();
                    // Slots are centred on their step (`step_at`): the next starts half a step
                    // after it.
                    let next = ((t / dt - 0.5).floor() + 1.5) * dt;
                    let mut wait = next - t + 0.001;
                    if let Some(l) = layers().as_ref() {
                        // Look again once the rings settle, or once Rune stops drawing.
                        for left in [l.settling(), l.drawing()].into_iter().flatten() {
                            wait = wait.min(left.as_secs_f64());
                        }
                    }
                    std::thread::sleep(Duration::from_secs_f64(wait.max(0.001)));
                    if stopped.load(Ordering::Acquire) {
                        return;
                    }
                    if let Some(l) = layers().as_mut() {
                        l.tick();
                    }
                }
            });
        if spawned.is_err() {
            stop.store(true, Ordering::Release);
        }
        Ticker { stop }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The objects the queue dispatches events for: none it acts on.
struct Noop;

/// The subsurface what Rune draws over the shell presents into (`crate::over`): Vulkan's, through
/// wgpu, which attaches and commits its frames. It sits over the window and the rings, takes no
/// input, and stays synchronized, so a frame it presents ahead of the window's applies with the
/// window's commit. With nothing over the shell it's a transparent pixel (`crate::over` presents
/// a cleared frame as it shrinks it): still mapped, so the swapchain's frames go on, and next to
/// nothing for the compositor to blend.
struct Over {
    surface: WlSurface,
    viewport: WpViewport,
    /// Its size in logical pixels, the window's while it shows.
    size: (i32, i32),
}

impl Over {
    fn new(
        compositor: &WlCompositor,
        subcompositor: &WlSubcompositor,
        viewporter: &WpViewporter,
        parent: &WlSurface,
        qh: &QueueHandle<Noop>,
    ) -> Over {
        let surface = compositor.create_surface(qh, ());
        let sub = subcompositor.get_subsurface(&surface, parent, qh, ());
        sub.set_position(0, 0);
        let viewport = viewporter.get_viewport(&surface, qh, ());
        let none = compositor.create_region(qh, ());
        surface.set_input_region(Some(&none));
        none.destroy();
        Over {
            surface,
            viewport,
            size: (0, 0),
        }
    }

    /// Its size from its next commit, in logical pixels.
    fn resize(&mut self, size: (i32, i32)) {
        let size = (size.0.max(1), size.1.max(1));
        if self.size != size {
            self.size = size;
            self.viewport.set_destination(size.0, size.1);
        }
    }
}

/// What `crate::over` holds for the upper surface on Wayland. The surface itself is the rings'
/// [`Layers`]', made with them; it outlives every swapchain on it, and isn't destroyed at
/// [`display_closing`], where the swapchain may still be live.
pub(crate) struct OverHost;

impl OverHost {
    /// A surface on the subsurface, in `instance`, once the rings' layers exist.
    pub(crate) fn make(
        rt: &Runtime<State>,
        instance: &wgpu::Instance,
    ) -> Option<(OverHost, wgpu::Surface<'static>)> {
        use wgpu::rwh::{
            RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
        };
        let handle = rt.state.window.handle()?;
        let display = handle
            .with_raw_display_handle(|d| match d.as_raw() {
                rune::raw_window_handle::RawDisplayHandle::Wayland(w) => Some(w.display),
                _ => None,
            })
            .ok()??;
        let surface = {
            let guard = layers();
            let l = guard.as_ref()?;
            std::ptr::NonNull::new(l.over.surface.id().as_ptr().cast::<std::ffi::c_void>())?
        };
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                display,
            ))),
            raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(surface)),
        };
        // SAFETY: winit's display, open while the event loop runs, and our subsurface's
        // `wl_surface`, never destroyed before the display closes (`OverHost`).
        let made = unsafe { instance.create_surface_unsafe(target) }.ok()?;
        Some((OverHost, made))
    }

    /// The window's size, `points`, for the frame about to present into it.
    pub(crate) fn show(&mut self, points: (f32, f32)) {
        let (w, h) = points;
        if let Some(l) = layers().as_mut() {
            l.over.resize((w.round() as i32, h.round() as i32));
        }
    }

    /// A pixel, from the surface's next commit, which lands with the window's.
    pub(crate) fn hide(&mut self) {
        if let Some(l) = layers().as_mut() {
            l.over.resize((1, 1));
        }
    }

    /// What's last presented into it stays there while it's a pixel: `crate::over` clears it.
    pub(crate) const CLEARS: bool = true;

    /// Commits what [`OverHost::hide`] changed, when no cleared frame could commit it.
    pub(crate) fn commit(&mut self) {
        if let Some(l) = layers().as_ref() {
            l.over.surface.commit();
            let _ = l.conn.flush();
        }
    }

    /// With its swapchain gone (Rune let go of the GPU): it shows nothing from the window's next
    /// commit, until a new swapchain attaches a frame.
    pub(crate) fn unmap(self) {
        if let Some(l) = layers().as_ref() {
            l.over.surface.attach(None, 0, 0);
            l.over.surface.commit();
            let _ = l.conn.flush();
        }
    }

    /// Premultiplied, as Rune draws and Wayland's buffers are.
    pub(crate) fn alpha(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
        [
            wgpu::CompositeAlphaMode::PreMultiplied,
            wgpu::CompositeAlphaMode::Inherit,
        ]
        .into_iter()
        .find(|m| modes.contains(m))
        .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }

    /// One that never waits on a frame callback: a synchronized subsurface's come only as the
    /// window's commits land, so FIFO could hold a present up.
    pub(crate) fn present_mode(modes: &[wgpu::PresentMode]) -> wgpu::PresentMode {
        [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
            .into_iter()
            .find(|m| modes.contains(m))
            .unwrap_or(wgpu::PresentMode::Fifo)
    }
}

struct Layers {
    conn: Connection,
    queue: EventQueue<Noop>,
    /// The window's own surface, winit's.
    parent: WlSurface,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    viewporter: WpViewporter,
    rings: Vec<Ring>,
    /// The surface what Rune draws over the shell presents into (`crate::over`), above the rings.
    over: Over,
    /// How many of `rings` show.
    shown: usize,
    step: usize,
    /// The latest time on the rings' clock a step was shown for.
    at: Shown,
    /// When the window was last committed for the rings, while they're synchronized.
    synced_at: Option<Instant>,
    /// When Rune last drew a frame ([`Layers::show`]).
    drawn_at: Option<Instant>,
    ticker: Option<Ticker>,
}

impl Layers {
    /// The rings' globals on the window's display, for its surface: none off Wayland, or on a
    /// compositor without subsurfaces or viewports.
    fn on(handle: &WindowHandle) -> Option<Layers> {
        let display = handle
            .with_raw_display_handle(|d| match d.as_raw() {
                RawDisplayHandle::Wayland(w) => Some(w.display.as_ptr()),
                _ => None,
            })
            .ok()??;
        let surface = handle
            .with_raw_handle(|h| match h.as_raw() {
                RawWindowHandle::Wayland(w) => Some(w.surface.as_ptr()),
                _ => None,
            })
            .ok()??;
        // SAFETY: winit owns this `wl_display` and keeps it open while the event loop runs;
        // `display_closing` drops these objects before it closes. A foreign backend never
        // closes it.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<Noop>(&conn).ok()?;
        let qh = queue.handle();
        // Version 4 for `damage_buffer`.
        let compositor = globals.bind::<WlCompositor, _, _>(&qh, 4..=6, ()).ok()?;
        let subcompositor = globals.bind::<WlSubcompositor, _, _>(&qh, 1..=1, ()).ok()?;
        let shm = globals.bind::<WlShm, _, _>(&qh, 1..=1, ()).ok()?;
        let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok()?;
        // SAFETY: the window's live `wl_surface` proxy, which outlives these objects (they go
        // at `display_closing`, before winit's windows).
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
        let parent = WlSurface::from_id(&conn, id).ok()?;
        let over = Over::new(&compositor, &subcompositor, &viewporter, &parent, &qh);
        Some(Layers {
            conn,
            queue,
            parent,
            compositor,
            subcompositor,
            shm,
            viewporter,
            rings: Vec::new(),
            over,
            shown: 0,
            step: 0,
            at: Shown::default(),
            synced_at: None,
            drawn_at: None,
            ticker: None,
        })
    }

    /// How long Rune counts as drawing yet, after its last frame ([`RUNE_DRAWING`]).
    fn drawing(&self) -> Option<Duration> {
        self.drawn_at
            .map(|at| RUNE_DRAWING.saturating_sub(at.elapsed()))
            .filter(|left| !left.is_zero())
    }

    /// How long the rings stay synchronized yet, after the window's last commit for them.
    fn settling(&self) -> Option<Duration> {
        self.synced_at
            .map(|at| SETTLE.saturating_sub(at.elapsed()))
            .filter(|left| !left.is_zero())
    }

    /// The rings as this frame's `shown` boxes, landing with the frame, built at `t` on the rings'
    /// clock.
    fn show(&mut self, shown: &[Placement], color: Color, scale: f64, still: bool, t: f64) {
        // What winit's last read of the connection put in this queue (buffer releases).
        let _ = self.queue.dispatch_pending(&mut Noop);
        let grid = Grid::new(scale);
        // Rings that come show the step the others are on: the turn's, when none showed.
        let restep = if still {
            self.step != 0
        } else {
            self.shown == 0
        };
        if restep {
            self.step = if still { 0 } else { self.at.step(t) };
        }
        let looks: Vec<Look> = shown
            .iter()
            .filter_map(|p| Look::new(p, grid, color))
            .collect();
        let mut changed = false;
        for (i, look) in looks.iter().enumerate() {
            if i == self.rings.len() {
                let ring = Ring::new(self);
                self.rings.push(ring);
            }
            let ring = &mut self.rings[i];
            if ring.mapped && ring.look.as_ref() == Some(look) && !restep {
                continue;
            }
            ring.sync();
            if ring
                .look
                .as_ref()
                .map(|l| (l.buffer, &l.ring, &l.clip, &l.covered, &l.color))
                != Some((
                    look.buffer,
                    &look.ring,
                    &look.clip,
                    &look.covered,
                    &look.color,
                ))
            {
                ring.frames = Frames::new(look, &self.shm, &self.queue.handle());
            }
            ring.sub.set_position(look.at.0, look.at.1);
            ring.viewport
                .set_destination(look.logical.0, look.logical.1);
            ring.look = Some(look.clone());
            ring.mapped = ring.frames.is_some();
            if ring.mapped {
                ring.attach(self.step);
            }
            changed = true;
        }
        for ring in self.rings.iter_mut().skip(looks.len()) {
            if ring.mapped {
                ring.sync();
                ring.surface.attach(None, 0, 0);
                ring.surface.commit();
                ring.mapped = false;
                changed = true;
            }
        }
        self.shown = looks.len();
        if changed {
            // The rings' changes land with the frame Rune just presented.
            self.parent.commit();
            self.synced_at = Some(Instant::now());
        } else if !still && self.settling().is_none() {
            // A step that's due rides the frame Rune just presented.
            let step = self.at.step(now());
            self.turn(step);
        }
        self.drawn_at = Some(Instant::now());
        let _ = self.conn.flush();
        if self.shown > 0 && !still {
            if self.ticker.is_none() {
                self.ticker = Some(Ticker::start());
            }
        } else {
            self.ticker = None;
        }
    }

    /// The step thread's: a step while Rune isn't drawing, which would carry it
    /// ([`RUNE_DRAWING`]).
    fn tick(&mut self) {
        if self.settling().is_some() || self.drawing().is_some() {
            return;
        }
        let step = self.at.step(now());
        self.turn(step);
        let _ = self.conn.flush();
    }

    /// Every ring turns to `step` at once, each committing alone, back in desynchronized mode.
    fn turn(&mut self, step: usize) {
        self.synced_at = None;
        if step == self.step {
            return;
        }
        self.step = step;
        let _ = self.queue.dispatch_pending(&mut Noop);
        for ring in self.rings.iter_mut().take(self.shown) {
            if !ring.mapped {
                continue;
            }
            if ring.synced {
                ring.sub.set_desync();
                ring.synced = false;
            }
            ring.attach(step);
        }
    }

    fn stop(&mut self) {
        self.ticker = None;
        self.rings.clear();
        let _ = self.conn.flush();
    }
}

impl Drop for Layers {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Noop {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Noop: WlCompositor);
delegate_noop!(Noop: WlSubcompositor);
delegate_noop!(Noop: WlSubsurface);
delegate_noop!(Noop: WlShmPool);
delegate_noop!(Noop: WlRegion);
delegate_noop!(Noop: WpViewporter);
delegate_noop!(Noop: WpViewport);
delegate_noop!(Noop: ignore WlShm);
delegate_noop!(Noop: ignore WlSurface);
delegate_noop!(Noop: ignore WlBuffer);

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(rect: [f32; 4]) -> Placement {
        Placement {
            rect,
            visible: rect,
            opacity: 1.0,
            covered: None,
            tooltip: None,
        }
    }

    #[test]
    fn the_grid_is_where_logical_pixels_meet_device_pixels() {
        assert_eq!(
            Grid::new(1.0),
            Grid {
                logical: 1,
                device: 1
            }
        );
        assert_eq!(
            Grid::new(2.0),
            Grid {
                logical: 1,
                device: 2
            }
        );
        assert_eq!(
            Grid::new(1.5),
            Grid {
                logical: 2,
                device: 3
            }
        );
        assert_eq!(
            Grid::new(160.0 / 120.0),
            Grid {
                logical: 3,
                device: 4
            }
        );
        assert_eq!(
            Grid::new(1.25),
            Grid {
                logical: 4,
                device: 5
            }
        );
    }

    /// At 4/3, a 12-point ring at (100.5, 40.25) is 16 device pixels at (134, 53.67). Its surface
    /// goes at the grid line left of and above it, 132 and 52 device pixels (99 and 39 logical),
    /// and the ring is drawn 2 and 1.67 pixels into the buffer, which spans whole grid cells to
    /// past its far edge: 5 of them, 20 device pixels, 15 logical.
    #[test]
    fn a_surface_sits_on_the_grid_and_its_ring_at_the_offset_left() {
        let grid = Grid::new(160.0 / 120.0);
        let look = Look::new(&placement([100.5, 40.25, 12.0, 12.0]), grid, Color::WHITE).unwrap();
        assert_eq!(look.at, (99, 39));
        assert_eq!(look.logical, (15, 15));
        assert_eq!(look.buffer, (20, 20));
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(look.ring[0], 2.0) && near(look.ring[1], 53.0 + 2.0 / 3.0 - 52.0));
        assert!(near(look.ring[2], 16.0));
        // In logical pixels the surface's place and size are the device ones over the scale.
        assert_eq!(f64::from(look.at.0) * grid.scale(), 132.0);
        assert_eq!(
            f64::from(look.logical.1) * grid.scale(),
            f64::from(look.buffer.1)
        );
    }

    fn pixel(look: &Look, step: usize, x: usize, y: usize) -> [u8; 4] {
        let (w, h) = (look.buffer.0 as usize, look.buffer.1 as usize);
        let mut out = vec![0; w * h * 4];
        look.draw(step, &mut out);
        let at = (y * w + x) * 4;
        [out[at], out[at + 1], out[at + 2], out[at + 3]]
    }

    /// A 24-pixel ring at 1x: radius 9.4, stroke 3.2, centred at (12, 12). Step 0's arc runs from
    /// twelve o'clock to three; the rest of the ring is at its quarter strength.
    #[test]
    fn the_ring_and_its_arc_are_drawn_where_rune_draws_them() {
        let look = Look::new(
            &placement([0.0, 0.0, 24.0, 24.0]),
            Grid::new(1.0),
            Color::WHITE,
        )
        .unwrap();
        let strength = (f64::from(RING_OPACITY) * 255.0).round() as u8;
        // On the arc, past one o'clock: (12 + 9.4 sin 45°, 12 − 9.4 cos 45°) ≈ (18.6, 5.4).
        assert_eq!(pixel(&look, 0, 18, 5)[3], 255);
        // On the ring at nine o'clock, off the arc: the ring's strength.
        assert_eq!(pixel(&look, 0, 2, 11)[3], strength);
        // The middle is empty.
        assert_eq!(pixel(&look, 0, 11, 11), [0; 4]);
        // Three steps on (90°), the arc runs from three to six: nine o'clock is still off it, and
        // past four o'clock it's on.
        assert_eq!(pixel(&look, 3, 2, 11)[3], strength);
        assert_eq!(pixel(&look, 3, 18, 18)[3], 255);
        // Premultiplied white: every channel is the alpha.
        let p = pixel(&look, 0, 2, 11);
        assert_eq!([p[0], p[1], p[2]], [p[3]; 3]);
    }

    /// The clip leaves out what's past the box's visible part, and the toasts' column is cut out.
    #[test]
    fn what_doesnt_show_is_left_out() {
        let mut p = placement([0.0, 0.0, 24.0, 24.0]);
        p.visible = [0.0, 0.0, 24.0, 12.0];
        p.covered = Some([0.0, 0.0, 6.0, 24.0]);
        p.tooltip = Some([20.0, 0.0, 4.0, 4.0]);
        let look = Look::new(&p, Grid::new(1.0), Color::WHITE).unwrap();
        assert_eq!(look.buffer, (24, 12));
        // Twelve o'clock's arc is in the visible half; the toasts take the left quarter.
        assert_eq!(pixel(&look, 0, 18, 5)[3], 255);
        assert_eq!(pixel(&look, 0, 3, 8), [0; 4]);
        // The tooltip takes the top right corner, over the arc's end.
        assert_eq!(pixel(&look, 0, 21, 2), [0; 4]);
    }
}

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

const SETTLE: Duration = Duration::from_millis(50);

const RUNE_DRAWING: Duration = Duration::from_millis(35);

static BECAME: AtomicBool = AtomicBool::new(false);

static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

static LAYERS: Mutex<Option<Layers>> = Mutex::new(None);

thread_local! {
    static SCRATCH: std::cell::RefCell<Vec<MotionElement>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn became_ready() -> bool {
    BECAME.swap(false, Ordering::AcqRel)
}

fn layers() -> MutexGuard<'static, Option<Layers>> {
    LAYERS.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> f64 {
    clock()
}

fn step_time() -> f64 {
    f64::from(PERIOD) / STEPS as f64
}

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

pub(super) fn display_closing() {
    if let Some(mut l) = layers().take() {
        l.stop();
    }
}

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

#[derive(Clone, Debug, PartialEq)]
struct Look {
    at: (i32, i32),
    logical: (i32, i32),
    buffer: (u32, u32),
    ring: [f64; 3],
    clip: [f64; 4],
    covered: Vec<[f64; 4]>,
    color: [f64; 4],
}

impl Look {
    fn new(p: &Placement, grid: Grid, color: Color) -> Option<Look> {
        let s = grid.scale();
        let d = |v: f32| f64::from(v) * s;
        let [vx, vy, vw, vh] = p.visible.map(d);
        if vw <= 0.0 || vh <= 0.0 {
            return None;
        }
        let (gl, gd) = (grid.logical, f64::from(grid.device));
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

    fn draw(&self, step: usize, out: &mut [u8]) {
        let (w, h) = (self.buffer.0 as usize, self.buffer.1 as usize);
        let k = self.ring[2] / f64::from(VIEW);
        let centre = (self.ring[0] + 12.0 * k, self.ring[1] + 12.0 * k);
        let (r, half) = (f64::from(RADIUS) * k, f64::from(STROKE) * k / 2.0);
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
                    let cover = |d: f64| (half - d + 0.5).clamp(0.0, 1.0);
                    let ring = cover((dist - r).abs()) * f64::from(RING_OPACITY);
                    let turned = (dy.atan2(dx) - from).rem_euclid(std::f64::consts::TAU);
                    let arc = if turned <= std::f64::consts::FRAC_PI_2 {
                        cover((dist - r).abs())
                    } else {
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

fn memory_file(bytes: &[u8]) -> Option<OwnedFd> {
    use std::io::Write;
    let fd = unsafe { libc::memfd_create(c"herdr-spinner".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut file = std::fs::File::from(fd);
    file.write_all(bytes).ok()?;
    Some(file.into())
}

struct Ring {
    surface: WlSurface,
    sub: WlSubsurface,
    viewport: WpViewport,
    look: Option<Look>,
    frames: Option<Frames>,
    mapped: bool,
    synced: bool,
}

impl Ring {
    fn new(l: &Layers) -> Ring {
        let qh = l.queue.handle();
        let surface = l.compositor.create_surface(&qh, ());
        let sub = l.subcompositor.get_subsurface(&surface, &l.parent, &qh, ());
        sub.place_below(&l.over.surface);
        let viewport = l.viewporter.get_viewport(&surface, &qh, ());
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
                    let next = ((t / dt - 0.5).floor() + 1.5) * dt;
                    let mut wait = next - t + 0.001;
                    if let Some(l) = layers().as_ref() {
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

struct Noop;

struct Over {
    surface: WlSurface,
    viewport: WpViewport,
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

    fn resize(&mut self, size: (i32, i32)) {
        let size = (size.0.max(1), size.1.max(1));
        if self.size != size {
            self.size = size;
            self.viewport.set_destination(size.0, size.1);
        }
    }
}

pub(crate) struct OverHost;

impl OverHost {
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
        let made = unsafe { instance.create_surface_unsafe(target) }.ok()?;
        Some((OverHost, made))
    }

    pub(crate) fn show(&mut self, points: (f32, f32)) {
        let (w, h) = points;
        if let Some(l) = layers().as_mut() {
            l.over.resize((w.round() as i32, h.round() as i32));
        }
    }

    pub(crate) fn hide(&mut self) {
        if let Some(l) = layers().as_mut() {
            l.over.resize((1, 1));
        }
    }

    pub(crate) const CLEARS: bool = true;

    pub(crate) fn commit(&mut self) {
        if let Some(l) = layers().as_ref() {
            l.over.surface.commit();
            let _ = l.conn.flush();
        }
    }

    pub(crate) fn unmap(self) {
        if let Some(l) = layers().as_ref() {
            l.over.surface.attach(None, 0, 0);
            l.over.surface.commit();
            let _ = l.conn.flush();
        }
    }

    pub(crate) fn alpha(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
        [
            wgpu::CompositeAlphaMode::PreMultiplied,
            wgpu::CompositeAlphaMode::Inherit,
        ]
        .into_iter()
        .find(|m| modes.contains(m))
        .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }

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
    parent: WlSurface,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    shm: WlShm,
    viewporter: WpViewporter,
    rings: Vec<Ring>,
    over: Over,
    shown: usize,
    step: usize,
    at: Shown,
    synced_at: Option<Instant>,
    drawn_at: Option<Instant>,
    ticker: Option<Ticker>,
}

impl Layers {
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
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<Noop>(&conn).ok()?;
        let qh = queue.handle();
        let compositor = globals.bind::<WlCompositor, _, _>(&qh, 4..=6, ()).ok()?;
        let subcompositor = globals.bind::<WlSubcompositor, _, _>(&qh, 1..=1, ()).ok()?;
        let shm = globals.bind::<WlShm, _, _>(&qh, 1..=1, ()).ok()?;
        let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok()?;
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

    fn drawing(&self) -> Option<Duration> {
        self.drawn_at
            .map(|at| RUNE_DRAWING.saturating_sub(at.elapsed()))
            .filter(|left| !left.is_zero())
    }

    fn settling(&self) -> Option<Duration> {
        self.synced_at
            .map(|at| SETTLE.saturating_sub(at.elapsed()))
            .filter(|left| !left.is_zero())
    }

    fn show(&mut self, shown: &[Placement], color: Color, scale: f64, still: bool, t: f64) {
        let _ = self.queue.dispatch_pending(&mut Noop);
        let grid = Grid::new(scale);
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
            self.parent.commit();
            self.synced_at = Some(Instant::now());
        } else if !still && self.settling().is_none() {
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

    fn tick(&mut self) {
        if self.settling().is_some() || self.drawing().is_some() {
            return;
        }
        let step = self.at.step(now());
        self.turn(step);
        let _ = self.conn.flush();
    }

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

    #[test]
    fn the_ring_and_its_arc_are_drawn_where_rune_draws_them() {
        let look = Look::new(
            &placement([0.0, 0.0, 24.0, 24.0]),
            Grid::new(1.0),
            Color::WHITE,
        )
        .unwrap();
        let strength = (f64::from(RING_OPACITY) * 255.0).round() as u8;
        assert_eq!(pixel(&look, 0, 18, 5)[3], 255);
        assert_eq!(pixel(&look, 0, 2, 11)[3], strength);
        assert_eq!(pixel(&look, 0, 11, 11), [0; 4]);
        assert_eq!(pixel(&look, 3, 2, 11)[3], strength);
        assert_eq!(pixel(&look, 3, 18, 18)[3], 255);
        let p = pixel(&look, 0, 2, 11);
        assert_eq!([p[0], p[1], p[2]], [p[3]; 3]);
    }

    #[test]
    fn what_doesnt_show_is_left_out() {
        let mut p = placement([0.0, 0.0, 24.0, 24.0]);
        p.visible = [0.0, 0.0, 24.0, 12.0];
        p.covered = Some([0.0, 0.0, 6.0, 24.0]);
        p.tooltip = Some([20.0, 0.0, 4.0, 4.0]);
        let look = Look::new(&p, Grid::new(1.0), Color::WHITE).unwrap();
        assert_eq!(look.buffer, (24, 12));
        assert_eq!(pixel(&look, 0, 18, 5)[3], 255);
        assert_eq!(pixel(&look, 0, 3, 8), [0; 4]);
        assert_eq!(pixel(&look, 0, 21, 2), [0; 4]);
    }
}

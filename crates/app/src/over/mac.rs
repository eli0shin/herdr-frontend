//! The upper surface on macOS: a CAMetalLayer of its own in the content view's layer, over the
//! rings' host (`spinners::mac`, at z 10). It presents in Core Animation's transaction, so its
//! drawable lands with the window's frame; its place and whether it shows change in that
//! transaction too, after the frame ([`frame_drawn`]), as the rings' layers do.
//!
//! The surface is made on the CAMetalLayer itself: Rune's native Metal backend would make one
//! inside any CALayer it's given, but its wgpu fallback (macOS before 13, a native backend that
//! can't start, `RUNE_GPU_BACKEND=wgpu`) takes only a CAMetalLayer.

use std::cell::RefCell;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_quartz_core::{CALayer, CATransaction};

use crate::State;
use crate::spinners::content_layer;

/// Over the rings' host, which is at 10.
const Z: f64 = 20.0;

/// The CAMetalLayer, the content view's layer, and what the next drawn frame does with it.
struct Layer {
    /// The CAMetalLayer the surface presents into.
    host: Retained<CALayer>,
    root: Retained<CALayer>,
    /// Shows it (`true`) or hides it (`false`) in the next drawn frame's transaction.
    pending: Option<bool>,
    shown: bool,
}

thread_local! {
    /// On the UI thread, where Rune's frames run.
    static LAYER: RefCell<Option<Layer>> = const { RefCell::new(None) };
}

/// The upper surface's CAMetalLayer, for as long as the surface lives.
pub(super) struct Host;

/// A new CAMetalLayer.
fn metal_layer() -> Option<Retained<CALayer>> {
    let class = AnyClass::get(c"CAMetalLayer")?;
    // SAFETY: `+new` on a CALayer subclass returns a retained layer, or nil.
    unsafe { msg_send![class, new] }
}

impl Host {
    /// A CAMetalLayer in `rt`'s window, hidden, that presents in Core Animation's transaction,
    /// and a surface on it.
    pub(super) fn make(
        rt: &rune::Runtime<State>,
        instance: &wgpu::Instance,
    ) -> Option<(Host, wgpu::Surface<'static>)> {
        let handle = rt.state.window.handle()?;
        let root = content_layer(&handle)?;
        let host = metal_layer()?;
        present_with_transaction(host.as_ref());
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        host.setHidden(true);
        host.setZPosition(Z);
        host.setFrame(root.bounds());
        host.setContentsScale(handle.scale().unwrap_or(2.0));
        root.addSublayer(&host);
        CATransaction::commit();
        let target =
            wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(Retained::as_ptr(&host) as *mut _);
        // SAFETY: a live CAMetalLayer, which `Layer` keeps until the surface is dropped (`Host`'s
        // drop comes after the surface's in `Upper`).
        let surface = match unsafe { instance.create_surface_unsafe(target) } {
            Ok(s) => s,
            Err(_) => {
                host.removeFromSuperlayer();
                return None;
            }
        };
        LAYER.set(Some(Layer {
            host,
            root,
            pending: None,
            shown: false,
        }));
        Some((Host, surface))
    }

    /// The frame drawing now presents into it: it shows from that frame, over the window's
    /// bounds (the window's size in points is the Linux surface's).
    pub(super) fn show(&mut self, _: (f32, f32)) {
        LAYER.with_borrow_mut(|l| {
            if let Some(l) = l {
                l.pending = Some(true);
            }
        });
    }

    /// The frame drawing now has nothing over the shell: it hides with it.
    pub(super) fn hide(&mut self) {
        LAYER.with_borrow_mut(|l| {
            if let Some(l) = l {
                l.pending = Some(false);
            }
        });
    }

    /// A hidden layer shows nothing: its last frame needs no clearing.
    pub(super) const CLEARS: bool = false;

    /// Nothing to commit: the host's changes land with the next drawn frame ([`frame_drawn`]).
    pub(super) fn commit(&mut self) {}

    /// With its surface gone: dropping it takes the host layer out of the window.
    pub(super) fn unmap(self) {}

    /// Core Animation's straight alpha, which it composites as premultiplied, as Rune draws.
    pub(super) fn alpha(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
        [
            wgpu::CompositeAlphaMode::PostMultiplied,
            wgpu::CompositeAlphaMode::PreMultiplied,
        ]
        .into_iter()
        .find(|m| modes.contains(m))
        .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }

    /// In step with the display, as the window's layer is.
    pub(super) fn present_mode(_: &[wgpu::PresentMode]) -> wgpu::PresentMode {
        wgpu::PresentMode::Fifo
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(l) = LAYER.take() {
            l.host.removeFromSuperlayer();
        }
    }
}

/// `metal` presents in Core Animation's transaction, from the next drawable.
fn present_with_transaction(metal: &AnyObject) {
    // SAFETY: a live CAMetalLayer, on the UI thread, before its next drawable is taken.
    unsafe {
        let on: Bool = msg_send![metal, presentsWithTransaction];
        if !on.as_bool() {
            let _: () = msg_send![metal, setPresentsWithTransaction: Bool::YES];
        }
    }
}

/// After a drawn frame, in the transaction it presented in: the host shows over the window's
/// bounds, or hides.
pub(super) fn frame_drawn(rt: &rune::Runtime<State>) {
    let scale = rt
        .state
        .window
        .handle()
        .and_then(|h| h.scale())
        .unwrap_or(2.0);
    apply(scale);
}

/// What the frame did with the host, at `scale`.
fn apply(scale: f64) {
    LAYER.with_borrow_mut(|l| {
        let Some(l) = l else { return };
        if let Some(show) = l.pending.take() {
            l.shown = show;
        } else if !l.shown {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if l.shown {
            l.host.setFrame(l.root.bounds());
            l.host.setContentsScale(scale);
        }
        l.host.setHidden(!l.shown);
        CATransaction::commit();
    });
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    use super::*;

    #[test]
    fn the_upper_layer_shows_over_the_rings_with_the_frame_that_draws_into_it() {
        let root = CALayer::new();
        root.setBounds(CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(1200.0, 800.0),
        ));
        let host = CALayer::new();
        host.setHidden(true);
        host.setZPosition(Z);
        root.addSublayer(&host);
        LAYER.set(Some(Layer {
            host: host.clone(),
            root: root.clone(),
            pending: None,
            shown: false,
        }));
        // Over the rings' host.
        assert!(host.zPosition() > 10.0);
        let mut h = Host;
        // A frame with something over the shell: it shows, over the window's bounds.
        h.show((1200.0, 800.0));
        assert!(host.isHidden(), "not before the frame is drawn");
        apply(2.0);
        assert!(!host.isHidden());
        assert_eq!(host.frame().size.width, 1200.0);
        assert_eq!(host.contentsScale(), 2.0);
        // The next with nothing over it: it hides with that frame.
        h.hide();
        apply(2.0);
        assert!(host.isHidden());
        // Dropping the surface takes the host out of the window.
        drop(h);
        assert!(host.superlayer().is_none());
    }
}

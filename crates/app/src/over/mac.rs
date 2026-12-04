use std::cell::RefCell;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_quartz_core::{CALayer, CATransaction};

use crate::State;
use crate::spinners::content_layer;

const Z: f64 = 20.0;

struct Layer {
    host: Retained<CALayer>,
    root: Retained<CALayer>,
    pending: Option<bool>,
    shown: bool,
}

thread_local! {
    static LAYER: RefCell<Option<Layer>> = const { RefCell::new(None) };
}

pub(super) struct Host;

fn metal_layer() -> Option<Retained<CALayer>> {
    let class = AnyClass::get(c"CAMetalLayer")?;
    unsafe { msg_send![class, new] }
}

impl Host {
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

    pub(super) fn show(&mut self, _: (f32, f32)) {
        LAYER.with_borrow_mut(|l| {
            if let Some(l) = l {
                l.pending = Some(true);
            }
        });
    }

    pub(super) fn hide(&mut self) {
        LAYER.with_borrow_mut(|l| {
            if let Some(l) = l {
                l.pending = Some(false);
            }
        });
    }

    pub(super) const CLEARS: bool = false;

    pub(super) fn commit(&mut self) {}

    pub(super) fn unmap(self) {}

    pub(super) fn alpha(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
        [
            wgpu::CompositeAlphaMode::PostMultiplied,
            wgpu::CompositeAlphaMode::PreMultiplied,
        ]
        .into_iter()
        .find(|m| modes.contains(m))
        .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }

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

fn present_with_transaction(metal: &AnyObject) {
    unsafe {
        let on: Bool = msg_send![metal, presentsWithTransaction];
        if !on.as_bool() {
            let _: () = msg_send![metal, setPresentsWithTransaction: Bool::YES];
        }
    }
}

pub(super) fn frame_drawn(rt: &rune::Runtime<State>) {
    let scale = rt
        .state
        .window
        .handle()
        .and_then(|h| h.scale())
        .unwrap_or(2.0);
    apply(scale);
}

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
        assert!(host.zPosition() > 10.0);
        let mut h = Host;
        h.show((1200.0, 800.0));
        assert!(host.isHidden(), "not before the frame is drawn");
        apply(2.0);
        assert!(!host.isHidden());
        assert_eq!(host.frame().size.width, 1200.0);
        assert_eq!(host.contentsScale(), 2.0);
        h.hide();
        apply(2.0);
        assert!(host.isHidden());
        drop(h);
        assert!(host.superlayer().is_none());
    }
}

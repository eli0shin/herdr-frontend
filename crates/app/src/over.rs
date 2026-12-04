use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::{Instance, Kind};

use crate::State;

#[cfg(target_os = "macos")]
mod mac;

pub const OVER: u32 = 1;

pub fn split_at(instances: &[Instance], marks: &[u32]) -> Option<usize> {
    let at = marks.iter().position(|&m| m == OVER)?;
    let mut depth = 0i32;
    for i in &instances[..at.min(instances.len())] {
        match i.kind() {
            Some(Kind::Layer) => depth += 1,
            Some(Kind::LayerEnd) => depth -= 1,
            _ => {}
        }
    }
    (depth == 0 && at < instances.len()).then_some(at)
}

#[derive(Default)]
pub struct Over {
    upper: Option<Upper>,
    drew: bool,
}

struct Upper {
    surface: wgpu::Surface<'static>,
    key: DeviceKey,
    config: Option<wgpu::SurfaceConfiguration>,
    host: Host,
}

#[cfg(target_os = "macos")]
use mac::Host;

#[cfg(target_os = "linux")]
use crate::spinners::wayland::OverHost as Host;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
struct Host;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
impl Host {
    fn make(
        _: &rune::Runtime<State>,
        _: &wgpu::Instance,
    ) -> Option<(Host, wgpu::Surface<'static>)> {
        None
    }
    fn show(&mut self, _: (f32, f32)) {}
    fn hide(&mut self) {}
    const CLEARS: bool = false;
    fn commit(&mut self) {}
    fn unmap(self) {}
    fn alpha(_: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
        wgpu::CompositeAlphaMode::Auto
    }
    fn present_mode(_: &[wgpu::PresentMode]) -> wgpu::PresentMode {
        wgpu::PresentMode::Fifo
    }
}

enum Missed {
    Frame,
    Never,
}

impl Compositor<State> for Over {
    fn render(&mut self, f: &mut Frame<'_, State>) {
        let split = f.rt.state.native_spinners && f.rt.state.over_layer;
        let at = split
            .then(|| split_at(&f.rt.instances, &f.rt.marks))
            .flatten();
        let Some(at) = at else {
            self.hide(f);
            f.draw_ui();
            return;
        };
        match self.draw_split(f, at) {
            Ok(()) => self.drew = true,
            Err(missed) => {
                self.hide(f);
                f.draw_ui();
                if let Missed::Never = missed {
                    self.upper = None;
                    f.rt.state.over_layer = false;
                    f.rt.state.redraw_soon();
                }
            }
        }
    }

    fn draws_own(&self) -> bool {
        self.drew
    }

    fn release_gpu(&mut self) {
        let shown = std::mem::take(&mut self.drew);
        if let Some(Upper { surface, host, .. }) = self.upper.take() {
            drop(surface);
            if shown {
                host.unmap();
            }
        }
    }
}

impl Over {
    fn hide(&mut self, f: &mut Frame<'_, State>) {
        if !std::mem::take(&mut self.drew) {
            return;
        }
        if let Some(u) = self.upper.as_mut() {
            u.host.hide();
            if Host::CLEARS {
                u.clear(f);
            }
        }
    }

    fn draw_split(&mut self, f: &mut Frame<'_, State>, at: usize) -> Result<(), Missed> {
        let key = f.device_key();
        if self.upper.as_ref().is_some_and(|u| u.key != key) {
            self.upper = None;
        }
        if self.upper.is_none() {
            let instance = f.instance().ok_or(Missed::Never)?;
            let (host, surface) = Host::make(f.rt, instance).ok_or(Missed::Never)?;
            self.upper = Some(Upper {
                surface,
                key,
                config: None,
                host,
            });
        }
        let Some(upper) = self.upper.as_mut() else {
            return Err(Missed::Never);
        };
        let format = upper.configure(f)?;
        let texture = match upper.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                upper.config = None;
                return Err(Missed::Frame);
            }
            _ => return Err(Missed::Frame),
        };
        if format != f.format {
            f.ui.add_format(f.device, format);
        }
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let clear = f.rt.clear_color();
        let count = f.rt.instances.len() as u32;
        f.ui.set_fade_stops(f.rt.fade_stops());
        f.ui.prepare(
            f.device,
            f.queue,
            &mut f.rt.text.atlas,
            &f.rt.instances,
            f.size,
        );
        f.ui.encode_layers(f.encoder);
        let color = |c: [f32; 4]| wgpu::Color {
            r: f64::from(c[0]),
            g: f64::from(c[1]),
            b: f64::from(c[2]),
            a: f64::from(c[3]),
        };
        f.ui.draw_target_range_with(
            f.encoder,
            f.target,
            f.format,
            wgpu::LoadOp::Clear(color(clear)),
            0..at as u32,
            &mut |_, _| {},
        );
        f.ui.draw_target_range_with(
            f.encoder,
            &view,
            format,
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            at as u32..count,
            &mut |_, _| {},
        );
        let fresh = f
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame after the upper surface"),
            });
        let recorded = std::mem::replace(f.encoder, fresh);
        f.ui.submit(f.queue, recorded);
        upper.host.show(f.rt.state.window_points());
        f.queue.present(texture);
        Ok(())
    }
}

impl Upper {
    fn clear(&mut self, f: &mut Frame<'_, State>) {
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => return self.host.commit(),
        };
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = f
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("upper surface cleared"),
            });
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("upper surface cleared"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        f.queue.submit([encoder.finish()]);
        f.queue.present(texture);
    }

    fn configure(&mut self, f: &Frame<'_, State>) -> Result<wgpu::TextureFormat, Missed> {
        let (width, height) = f.size;
        if let Some(c) = &self.config
            && (c.width, c.height) == (width, height)
        {
            return Ok(c.format);
        }
        let caps = self
            .surface
            .get_capabilities(f.adapter().ok_or(Missed::Never)?);
        let format = if caps.formats.contains(&f.format) {
            f.format
        } else {
            *caps.formats.first().ok_or(Missed::Never)?
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode: Host::present_mode(&caps.present_modes),
            desired_maximum_frame_latency: 2,
            alpha_mode: Host::alpha(&caps.alpha_modes),
            view_formats: Vec::new(),
        };
        self.surface.configure(f.device, &config);
        self.config = Some(config);
        Ok(format)
    }
}

pub fn frame_drawn(rt: &rune::Runtime<State>) {
    #[cfg(target_os = "macos")]
    mac::frame_drawn(rt);
    #[cfg(not(target_os = "macos"))]
    let _ = rt;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(k: Kind) -> Instance {
        let z = [0.0; 4];
        Instance {
            rect: z,
            radii: z,
            fill: z,
            border: z,
            params: [0.0, f32::from(k as u8), 0.0, 0.0],
            uv: z,
            clip: z,
            fade: [0; 4],
        }
    }

    #[test]
    fn a_frame_splits_at_the_first_instance_over_the_shell() {
        let shell = [kind(Kind::Rect), kind(Kind::Glyph)];
        let over = [kind(Kind::Shadow), kind(Kind::Rect)];
        let all: Vec<_> = shell.iter().chain(&over).copied().collect();
        assert_eq!(split_at(&all, &[0, 0, 0, 0]), None);
        assert_eq!(split_at(&all, &[0, 0, OVER, OVER]), Some(2));
        assert_eq!(split_at(&all, &[0, 0, OVER, 0]), Some(2));
    }

    #[test]
    fn a_frame_never_splits_inside_an_isolated_layer() {
        let all = [
            kind(Kind::Layer),
            kind(Kind::Rect),
            kind(Kind::Rect),
            kind(Kind::LayerEnd),
            kind(Kind::Rect),
        ];
        assert_eq!(split_at(&all, &[0, 0, OVER, OVER, OVER]), None);
        assert_eq!(split_at(&all, &[0, 0, 0, 0, OVER]), Some(4));
    }
}

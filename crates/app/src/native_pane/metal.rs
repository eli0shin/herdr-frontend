//! The native pane's Metal side: one device, queue and pair of pipelines for the window, the
//! glyph atlases, and a `CAMetalLayer` per pane that presents on its own, apart from Rune's.

use std::ptr::NonNull;
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBlendFactor, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLDrawable, MTLLibrary, MTLLoadAction, MTLOrigin,
    MTLPixelFormat, MTLPrimitiveType, MTLRegion, MTLRenderCommandEncoder, MTLRenderPassDescriptor,
    MTLRenderPipelineDescriptor, MTLRenderPipelineState, MTLResourceOptions, MTLSize,
    MTLStoreAction, MTLTexture, MTLTextureDescriptor, MTLTextureUsage,
};
use objc2_quartz_core::{CACurrentMediaTime, CAMetalDrawable, CAMetalLayer};

use super::build::{Atlases, Frame};
use crate::view::terminal::glyph::GlyphImage;

const SHADERS: &str = include_str!("shaders.metal");

/// Each atlas's side, px.
const ATLAS: u32 = 2048;

/// The shader's `Uniforms`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Uniforms {
    viewport: [f32; 2],
    cell: [f32; 2],
    grid: [u32; 2],
    /// Where the frame's first row of cells starts, px from the drawable's top left.
    origin: [f32; 2],
    background: [f32; 4],
}

/// A texture glyphs are packed into, row by row.
struct Atlas {
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
    depth: usize,
    x: u32,
    y: u32,
    row: u32,
}

impl Atlas {
    fn new(
        device: &ProtocolObject<dyn MTLDevice>,
        format: MTLPixelFormat,
        depth: usize,
    ) -> Option<Atlas> {
        // SAFETY: a plain 2D texture descriptor.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                format,
                ATLAS as usize,
                ATLAS as usize,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::ShaderRead);
        let texture = device.newTextureWithDescriptor(&descriptor)?;
        Some(Atlas {
            texture,
            depth,
            x: 0,
            y: 0,
            row: 0,
        })
    }

    fn clear(&mut self) {
        (self.x, self.y, self.row) = (0, 0, 0);
    }

    /// Room for `w` × `h` px, with a pixel between glyphs; `None` once it's full.
    fn put(&mut self, w: u32, h: u32, data: &[u8]) -> Option<[u32; 2]> {
        if w + 1 > ATLAS {
            return None;
        }
        if self.x + w + 1 > ATLAS {
            self.x = 0;
            self.y += self.row + 1;
            self.row = 0;
        }
        if self.y + h + 1 > ATLAS {
            return None;
        }
        let at = [self.x, self.y];
        let region = MTLRegion {
            origin: MTLOrigin {
                x: at[0] as usize,
                y: at[1] as usize,
                z: 0,
            },
            size: MTLSize {
                width: w as usize,
                height: h as usize,
                depth: 1,
            },
        };
        // SAFETY: `data` holds `w * h * depth` bytes, rows of `w * depth`, inside the texture.
        unsafe {
            self.texture
                .replaceRegion_mipmapLevel_withBytes_bytesPerRow(
                    region,
                    0,
                    NonNull::new_unchecked(data.as_ptr() as *mut _),
                    w as usize * self.depth,
                );
        }
        self.x += w + 1;
        self.row = self.row.max(h);
        Some(at)
    }
}

/// Both atlases.
pub struct Textures {
    mask: Atlas,
    color: Atlas,
    /// A glyph didn't fit: the next frame starts both over.
    pub full: bool,
}

impl Textures {
    pub fn clear(&mut self) {
        self.mask.clear();
        self.color.clear();
        self.full = false;
    }
}

impl Atlases for Textures {
    fn put(&mut self, glyph: &GlyphImage) -> Option<[u32; 2]> {
        let atlas = if glyph.color {
            &mut self.color
        } else {
            &mut self.mask
        };
        let at = atlas.put(glyph.width, glyph.height, glyph.data());
        if at.is_none() {
            self.full = true;
        }
        at
    }
}

pub struct Gpu {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    backgrounds: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    quads: Retained<ProtocolObject<dyn MTLRenderPipelineState>>,
    pub textures: Textures,
    /// Numbers the frames this draws, for the latency trace.
    seq: u64,
}

/// What a drawn frame took, for the latency trace.
pub struct Drawn {
    pub seq: u64,
    pub encode: Duration,
}

impl Gpu {
    pub fn new() -> Option<Gpu> {
        let device = MTLCreateSystemDefaultDevice()?;
        let queue = device.newCommandQueue()?;
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADERS), None)
            .map_err(|e| eprintln!("native pane: shaders: {e}"))
            .ok()?;
        let function = |name: &str| library.newFunctionWithName(&NSString::from_str(name));
        let pipeline = |vertex: &str, fragment: &str, blend: bool| {
            let descriptor = MTLRenderPipelineDescriptor::new();
            descriptor.setVertexFunction(function(vertex).as_deref());
            descriptor.setFragmentFunction(function(fragment).as_deref());
            // SAFETY: attachment 0 always exists.
            let attachment = unsafe { descriptor.colorAttachments().objectAtIndexedSubscript(0) };
            attachment.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
            if blend {
                attachment.setBlendingEnabled(true);
                attachment.setSourceRGBBlendFactor(MTLBlendFactor::SourceAlpha);
                attachment.setDestinationRGBBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
                attachment.setSourceAlphaBlendFactor(MTLBlendFactor::One);
                attachment.setDestinationAlphaBlendFactor(MTLBlendFactor::OneMinusSourceAlpha);
            }
            device
                .newRenderPipelineStateWithDescriptor_error(&descriptor)
                .map_err(|e| eprintln!("native pane: pipeline {vertex}: {e}"))
                .ok()
        };
        let backgrounds = pipeline("bg_vertex", "bg_fragment", false)?;
        let quads = pipeline("quad_vertex", "quad_fragment", true)?;
        let textures = Textures {
            mask: Atlas::new(&device, MTLPixelFormat::R8Unorm, 1)?,
            color: Atlas::new(&device, MTLPixelFormat::RGBA8Unorm, 4)?,
            full: false,
        };
        Some(Gpu {
            device,
            queue,
            backgrounds,
            quads,
            textures,
            seq: 0,
        })
    }

    /// A layer for one pane, drawing with this device.
    pub fn layer(&self, scale: f64) -> Retained<CAMetalLayer> {
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(&self.device));
        layer.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        layer.setFramebufferOnly(true);
        layer.setOpaque(true);
        layer.setContentsScale(scale);
        layer.setPresentsWithTransaction(false);
        // SAFETY: a constant CoreGraphics provides.
        let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        layer.setColorspace(srgb.as_deref());
        layer
    }

    /// Draws `frame` for a grid of `grid` cells `cell` px each on `layer`, and presents it: in
    /// Core Animation's current transaction when `with_transaction`, else as soon as it's drawn.
    pub fn draw(
        &mut self,
        layer: &CAMetalLayer,
        frame: &Frame,
        grid: (u16, u16),
        cell: (u32, u32),
        background: [u8; 4],
        with_transaction: bool,
    ) -> Option<Drawn> {
        let started = Instant::now();
        let size = (u32::from(grid.0) * cell.0, u32::from(grid.1) * cell.1);
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let want = CGSize::new(f64::from(size.0), f64::from(size.1));
        let have = layer.drawableSize();
        if have.width != want.width || have.height != want.height {
            layer.setDrawableSize(want);
        }
        if layer.presentsWithTransaction() != with_transaction {
            layer.setPresentsWithTransaction(with_transaction);
        }
        let drawable = layer.nextDrawable()?;
        let texture = drawable.texture();
        let commands = self.queue.commandBuffer()?;
        self.encode(&commands, &texture, frame, grid, cell, background, size)?;
        self.seq += 1;
        let seq = self.seq;

        if terminal::latency::enabled() {
            let presented =
                block2::RcBlock::new(move |drawable: NonNull<ProtocolObject<dyn MTLDrawable>>| {
                    // SAFETY: Metal hands the handler the live drawable.
                    let at = unsafe { drawable.as_ref() }.presentedTime();
                    let shown = (at > 0.0).then(|| {
                        let ago = (CACurrentMediaTime() - at).max(0.0);
                        Instant::now() - Duration::from_secs_f64(ago)
                    });
                    terminal::latency::presented(seq, shown);
                });
            let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
            // SAFETY: the block lives as long as Metal keeps it (it copies it).
            unsafe { drawable.addPresentedHandler(block2::RcBlock::as_ptr(&presented)) };
        }
        let drawable: &ProtocolObject<dyn MTLDrawable> = ProtocolObject::from_ref(&*drawable);
        if with_transaction {
            // As Rune presents its own drawable in a transaction: once the GPU has the work,
            // the present joins the transaction the caller commits.
            commands.commit();
            commands.waitUntilScheduled();
            drawable.present();
        } else {
            commands.presentDrawable(drawable);
            commands.commit();
        }
        Some(Drawn {
            seq,
            encode: started.elapsed(),
        })
    }

    /// Encodes `frame` into `texture`, `size` px, the grid at its top left.
    #[allow(clippy::too_many_arguments)]
    fn encode(
        &self,
        commands: &ProtocolObject<dyn MTLCommandBuffer>,
        texture: &ProtocolObject<dyn MTLTexture>,
        frame: &Frame,
        grid: (u16, u16),
        cell: (u32, u32),
        background: [u8; 4],
        size: (u32, u32),
    ) -> Option<()> {
        let pass = MTLRenderPassDescriptor::new();
        // SAFETY: attachment 0 always exists.
        let target = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        target.setTexture(Some(texture));
        // The backgrounds cover every pixel.
        target.setLoadAction(MTLLoadAction::DontCare);
        target.setStoreAction(MTLStoreAction::Store);
        let encoder = commands.renderCommandEncoderWithDescriptor(&pass)?;
        let f = |b: u8| f32::from(b) / 255.0;
        let uniforms = Uniforms {
            viewport: [size.0 as f32, size.1 as f32],
            cell: [cell.0 as f32, cell.1 as f32],
            grid: [u32::from(grid.0), frame.rows],
            origin: [0.0, frame.origin],
            background: [f(background[0]), f(background[1]), f(background[2]), 1.0],
        };
        let uniforms_ptr = NonNull::from(&uniforms).cast();
        let buffer = |bytes: &[u8]| {
            // SAFETY: the bytes are copied into a new shared buffer.
            unsafe {
                self.device.newBufferWithBytes_length_options(
                    NonNull::new_unchecked(bytes.as_ptr() as *mut _),
                    bytes.len().max(4),
                    MTLResourceOptions::StorageModeShared,
                )
            }
        };
        let cells = buffer(bytes_of(&frame.cells))?;
        // SAFETY: the pipelines' buffers and textures are bound at the indices the shaders
        // read, each as big as the draw reads.
        unsafe {
            encoder.setRenderPipelineState(&self.backgrounds);
            encoder.setFragmentBytes_length_atIndex(
                uniforms_ptr,
                std::mem::size_of::<Uniforms>(),
                0,
            );
            encoder.setFragmentBuffer_offset_atIndex(Some(&cells), 0, 1);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
            if !frame.quads.is_empty() {
                let quads = buffer(bytes_of(&frame.quads))?;
                encoder.setRenderPipelineState(&self.quads);
                encoder.setVertexBytes_length_atIndex(
                    uniforms_ptr,
                    std::mem::size_of::<Uniforms>(),
                    0,
                );
                encoder.setVertexBuffer_offset_atIndex(Some(&quads), 0, 1);
                encoder.setFragmentTexture_atIndex(Some(&self.textures.mask.texture), 0);
                encoder.setFragmentTexture_atIndex(Some(&self.textures.color.texture), 1);
                encoder.drawPrimitives_vertexStart_vertexCount_instanceCount(
                    MTLPrimitiveType::TriangleStrip,
                    0,
                    4,
                    frame.quads.len(),
                );
            }
        }
        encoder.endEncoding();
        Some(())
    }

    /// `frame` drawn offscreen into `size` px, the grid at the top left and the background
    /// around it: RGBA rows, top to bottom.
    pub fn render(
        &mut self,
        frame: &Frame,
        grid: (u16, u16),
        cell: (u32, u32),
        background: [u8; 4],
        size: (u32, u32),
    ) -> Option<Vec<u8>> {
        // SAFETY: a plain 2D texture descriptor.
        let descriptor = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                size.0 as usize,
                size.1 as usize,
                false,
            )
        };
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        descriptor.setStorageMode(objc2_metal::MTLStorageMode::Shared);
        let texture = self.device.newTextureWithDescriptor(&descriptor)?;
        let commands = self.queue.commandBuffer()?;
        self.encode(&commands, &texture, frame, grid, cell, background, size)?;
        commands.commit();
        commands.waitUntilCompleted();
        let mut bgra = vec![0u8; (size.0 * size.1 * 4) as usize];
        let region = MTLRegion {
            origin: MTLOrigin { x: 0, y: 0, z: 0 },
            size: MTLSize {
                width: size.0 as usize,
                height: size.1 as usize,
                depth: 1,
            },
        };
        // SAFETY: `bgra` holds the whole texture, rows of `width * 4` bytes.
        unsafe {
            texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                NonNull::new_unchecked(bgra.as_mut_ptr().cast()),
                size.0 as usize * 4,
                region,
                0,
            );
        }
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        Some(bgra)
    }
}

fn bytes_of<T: Copy>(items: &[T]) -> &[u8] {
    // SAFETY: plain `repr(C)` data with no padding the shader reads, viewed as its bytes.
    unsafe { std::slice::from_raw_parts(items.as_ptr().cast(), std::mem::size_of_val(items)) }
}

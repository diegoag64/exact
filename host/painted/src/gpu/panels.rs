//! A PC VR headset's panels (`docs/quest.md`, "The page on a panel"): the
//! frame vello painted goes into the next image of the page's swapchain on
//! the GPU, with no read-back. The painter draws on the headset's own Vulkan
//! device (`shared.rs`), so the image is one of its textures.
//!
//! The copy is a draw, which also puts the colour as the compositor blends
//! it. Vello's frame keeps each pixel's colour apart from its alpha, as sRGB
//! values (`fine.wgsl` stores `rgb / a`). A headset's compositor takes a
//! layer's colour as premultiplied, decodes it to linear light and blends
//! there. Shown as it is, a glow or a soft edge adds its whole colour
//! whatever its alpha, and comes out as a bright halo. The draw decodes each
//! pixel's colour and multiplies it by its alpha, into an sRGB image. Opaque
//! pixels are unchanged.

use super::*;
use ash::vk::{self, Handle as _};

/// What the painter asks of the headset's artifact (`surfaces/headset.rs`).
#[derive(Clone, Copy)]
pub struct PanelSink {
    /// The page's next image, lent until [`PanelSink::filled`]; None when
    /// nothing is to be painted.
    pub target: fn() -> Option<PanelTarget>,
    /// The image handed back, and whether it was painted.
    pub filled: fn(bool),
    /// A picture the artifact wanted back: 8-bit RGBA, its width and height,
    /// and how many bytes apart its rows are.
    pub shot: fn(&[u8], u32, u32, u32),
}

/// The page's next image: a `VkImage` of the painter's device, in
/// `COLOR_ATTACHMENT_OPTIMAL` and handed back so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelTarget {
    /// The `VkImage`.
    pub image: u64,
    /// Its `VkFormat`: 8-bit sRGB, RGBA or BGRA.
    pub format: u32,
    /// Its size, pixels.
    pub size: (u32, u32),
    /// The part the panels show: its left and top, its width and height.
    pub part: [u32; 4],
    /// The picture is wanted back ([`PanelSink::shot`]).
    pub shot: bool,
}

/// The frames' way to the panels, while they go there.
pub(super) struct Panels {
    sink: PanelSink,
    /// The draw, for the images' format.
    pipeline: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    /// The swapchain's images as wgpu's, by handle.
    images: Vec<Image>,
    /// Vello's frame as the draw reads it; None once the frame's texture is
    /// another ([`Gpu::target`]).
    pub(super) source: Option<wgpu::BindGroup>,
}

struct Image {
    handle: u64,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

const SHADER: &str = r"
@vertex
fn corner(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    // One triangle over the whole target.
    let at = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0);
}

@group(0) @binding(0) var frame: texture_2d<f32>;

fn light(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

// The frame's pixel, its colour sRGB values apart from its alpha, as linear
// light premultiplied: the target encodes it as it stores it.
@fragment
fn panel(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = textureLoad(frame, vec2<i32>(at.xy), 0);
    return vec4<f32>(light(p.rgb) * p.a, p.a);
}
";

/// The image's `VkFormat` as wgpu's.
fn format(vk_format: u32) -> Option<wgpu::TextureFormat> {
    match vk::Format::from_raw(vk_format as i32) {
        vk::Format::R8G8B8A8_SRGB => Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        vk::Format::B8G8R8A8_SRGB => Some(wgpu::TextureFormat::Bgra8UnormSrgb),
        _ => None,
    }
}

fn pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("exact panel"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("exact panel"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("corner"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("panel"),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Image {
    /// The artifact's image as a texture of the painter's device.
    fn wrap(device: &wgpu::Device, t: &PanelTarget, format: wgpu::TextureFormat) -> Result<Image, String> {
        let size = wgpu::Extent3d {
            width: t.size.0,
            height: t.size.1,
            depth_or_array_layers: 1,
        };
        // SAFETY: the device's own HAL, read only to wrap the image.
        let hal_device = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }
            .ok_or("the painter's device is not Vulkan")?;
        // SAFETY: the artifact's image of this device, made as `t` says, a
        // colour target that can be copied from; it outlives the wrapper,
        // which never frees it.
        let hal = unsafe {
            hal_device.texture_from_raw(
                vk::Image::from_raw(t.image),
                &wgpu::hal::TextureDescriptor {
                    label: Some("exact panel"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::COPY_SRC,
                    memory_flags: wgpu::hal::MemoryFlags::empty(),
                    view_formats: vec![],
                },
                Some(Box::new(|| {})),
                wgpu::hal::vulkan::TextureMemory::External,
            )
        };
        drop(hal_device);
        // SAFETY: as above; the image arrives in COLOR_ATTACHMENT_OPTIMAL.
        let texture = unsafe {
            device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                hal,
                &wgpu::TextureDescriptor {
                    label: Some("exact panel"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                },
                wgpu::TextureUses::COLOR_TARGET,
            )
        };
        let view = texture.create_view(&Default::default());
        Ok(Image {
            handle: t.image,
            texture,
            view,
        })
    }
}

impl Panels {
    pub(super) fn new(sink: PanelSink) -> Panels {
        Panels {
            sink,
            pipeline: None,
            images: Vec::new(),
            source: None,
        }
    }

    /// The part shown of `frame` (vello's, `t.size` pixels) into `t`'s
    /// image. Submitted, and the image left a colour target, as it came.
    fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &wgpu::TextureView,
        t: &PanelTarget,
    ) -> Result<(), String> {
        let format = format(t.format).ok_or_else(|| format!("a panel's format {} is not 8-bit sRGB", t.format))?;
        if self.pipeline.as_ref().is_none_or(|(made_for, _)| *made_for != format) {
            self.pipeline = Some((format, pipeline(device, format)));
            self.images.clear();
            self.source = None;
        }
        let (_, pipeline) = self.pipeline.as_ref().expect("just made");
        let known = |i: &Image| i.handle == t.image && (i.texture.width(), i.texture.height()) == t.size;
        let at = match self.images.iter().position(known) {
            Some(at) => at,
            None => {
                self.images.retain(|i| i.handle != t.image);
                self.images.push(Image::wrap(device, t, format)?);
                self.images.len() - 1
            }
        };
        let image = &self.images[at];
        let source = self.source.get_or_insert_with(|| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("exact panel frame"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(frame),
                }],
            })
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("exact panel"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("exact panel"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &image.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let [left, top, width, height] = t.part;
            pass.set_scissor_rect(left, top, width, height);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &*source, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        Ok(())
    }

    /// `t`'s image read back, waiting for the GPU, and left a colour target
    /// again: what the compositor gets.
    fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue, t: &PanelTarget) -> Result<(Vec<u8>, u32), String> {
        let image = (self.images.iter().find(|i| i.handle == t.image)).ok_or("no such image")?;
        let (width, height) = t.size;
        let stride = (width * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exact panel shot"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            image.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        encoder.transition_resources(
            std::iter::empty::<wgpu::BufferTransition<&wgpu::Buffer>>(),
            std::iter::once(wgpu::TextureTransition {
                texture: &image.texture,
                selector: None,
                state: wgpu::TextureUses::COLOR_TARGET,
            }),
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| format!("poll: {e}"))?;
        rx.recv()
            .map_err(|_| "shot: no answer".to_string())?
            .map_err(|e| format!("shot: {e}"))?;
        let mut bytes = buffer
            .slice(..)
            .get_mapped_range()
            .map(|mapped| mapped.to_vec())
            .map_err(|e| format!("shot: {e}"))?;
        buffer.unmap();
        if image.texture.format() == wgpu::TextureFormat::Bgra8UnormSrgb {
            for p in bytes.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
        }
        Ok((bytes, stride))
    }
}

impl Gpu {
    /// Whether frames for the window go to a headset's panels.
    pub(super) fn panels(&self) -> bool {
        self.panels.is_some()
    }

    /// The scene painted this frame, to the headset's panels: rendered by
    /// vello and drawn into the page's next image, nothing read back.
    /// Nothing is rendered while no panel shows.
    pub(super) fn finish_panels(&mut self) -> Result<(), String> {
        let width = ((self.width * self.scale).round() as u32).max(1);
        let height = ((self.height * self.scale).round() as u32).max(1);
        let sink = self.panels.as_ref().expect("panels").sink;
        let t0 = Instant::now();
        let Some(target) = (sink.target)() else {
            self.last_ms = (0.0, 0.0);
            return Ok(());
        };
        let lent_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t1 = Instant::now();
        let scene = std::mem::take(&mut self.scene);
        let drawn = self.draw_panels(&scene, (width, height), &target);
        self.scene = scene;
        // A picture wanted back is read while the image is still lent.
        let drawn = drawn.and_then(|()| {
            if target.shot {
                let panels = self.panels.as_ref().expect("panels");
                let (bytes, stride) = panels.read(&self.device, &self.queue, &target)?;
                (sink.shot)(&bytes, target.size.0, target.size.1, stride);
            }
            Ok(())
        });
        let t2 = Instant::now();
        (sink.filled)(drawn.is_ok());
        // What the GPU has finished is freed; nothing waits.
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.last_ms = (
            (t2 - t1).as_secs_f64() * 1000.0,
            lent_ms + t2.elapsed().as_secs_f64() * 1000.0,
        );
        drawn
    }

    fn draw_panels(
        &mut self,
        scene: &vello::Scene,
        size: (u32, u32),
        target: &PanelTarget,
    ) -> Result<(), String> {
        if target.size != size {
            return Err(format!(
                "the page is {}x{} pixels and its panel's image {}x{}",
                size.0, size.1, target.size.0, target.size.1
            ));
        }
        let [left, top, width, height] = target.part;
        let within = |from: u32, len: u32, all: u32| len > 0 && from.checked_add(len).is_some_and(|to| to <= all);
        if !(within(left, width, size.0) && within(top, height, size.1)) {
            return Err(format!("a part {:?} outside the page's {}x{}", target.part, size.0, size.1));
        }
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let [r, g, b, a] = self.page.unwrap_or([255; 4]);
        let view = self.target(size.0, size.1).view.clone();
        self.renderer
            .lock()
            .unwrap()
            .render_to_texture(
                &device,
                &queue,
                scene,
                &view,
                &RenderParams {
                    base_color: Color::from_rgba8(r, g, b, a),
                    width: size.0,
                    height: size.1,
                    antialiasing_method: AaConfig::Area,
                },
            )
            .map_err(|e| format!("vello render: {e}"))?;
        let panels = self.panels.as_mut().expect("panels");
        panels.draw(&device, &queue, &view, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::{FrameTarget, Shape};
    use std::cell::RefCell;

    thread_local! {
        static LENT: RefCell<Option<PanelTarget>> = const { RefCell::new(None) };
        static FILLED: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
        static SHOTS: RefCell<Vec<(Vec<u8>, u32, u32, u32)>> = const { RefCell::new(Vec::new()) };
    }

    fn lend() -> Option<PanelTarget> {
        LENT.with(|lent| *lent.borrow())
    }

    fn filled(painted: bool) {
        FILLED.with(|filled| filled.borrow_mut().push(painted));
    }

    fn shot(pixels: &[u8], width: u32, height: u32, stride: u32) {
        SHOTS.with(|shots| shots.borrow_mut().push((pixels.to_vec(), width, height, stride)));
    }

    /// A Vulkan device as a headset's runtime makes one for the GPU module,
    /// and what names it to the painter.
    fn headset_device() -> (wgpu::Instance, wgpu::Device, wgpu::Queue, Handles) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .expect("a Vulkan adapter");
        let (device, queue) =
            block_on(adapter.request_device(&Default::default())).expect("a Vulkan device");
        let handles = {
            // SAFETY: the device's own HAL, read only for its handles.
            let hal = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }.expect("Vulkan");
            let shared = hal.shared_instance();
            let list = |names: &[&'static std::ffi::CStr]| {
                let names = names.iter().map(|n| n.to_string_lossy().into_owned());
                names.collect::<Vec<_>>()
            };
            Handles {
                instance: shared.raw_instance().handle().as_raw(),
                physical: hal.raw_physical_device().as_raw(),
                device: hal.raw_device().handle().as_raw(),
                api_version: shared.instance_api_version(),
                queue_family: hal.queue_family_index(),
                queue_index: hal.queue_index(),
                instance_extensions: list(shared.extensions()),
                device_extensions: list(hal.enabled_device_extensions()),
            }
        };
        (instance, device, queue, handles)
    }

    /// `texture` read back on `device`: its bytes and width.
    fn read(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> (Vec<u8>, u32) {
        let (width, height) = (texture.width(), texture.height());
        let stride = (width * 4).div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("mapped"));
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .expect("polled");
        let mapped = buffer.slice(..).get_mapped_range().expect("mapped");
        let mut bytes = Vec::new();
        for row in mapped.chunks_exact(stride as usize) {
            bytes.extend_from_slice(&row[..width as usize * 4]);
        }
        (bytes, width)
    }

    fn pixel((bytes, width): &(Vec<u8>, u32), x: u32, y: u32) -> [u8; 4] {
        let at = (y * width + x) as usize * 4;
        [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]
    }

    fn near(got: [u8; 4], want: [u8; 4]) -> bool {
        got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1)
    }

    /// The painter on a second wrapper of a device paints a frame into an
    /// image of the first, as a headset's swapchain image is: the part
    /// shown, opaque colours as they are, translucent ones premultiplied in
    /// linear light, and nothing outside the part.
    #[test]
    #[ignore = "requires a native Vulkan adapter; run explicitly in native validation"]
    fn a_frame_goes_into_the_headsets_image_on_its_own_device() {
        const SIZE: (u32, u32) = (256, 64);
        const MARK: [u8; 4] = [0, 255, 0, 255];
        let (_instance, device, queue, handles) = headset_device();
        let image = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("a headset's image"),
            size: wgpu::Extent3d {
                width: SIZE.0,
                height: SIZE.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // As a runtime hands it over: a colour attachment.
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let view = image.create_view(&Default::default());
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::GREEN),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        queue.submit([encoder.finish()]);
        // SAFETY: the texture's own HAL, read only for its handle.
        let handle = unsafe { image.as_hal::<wgpu::hal::api::Vulkan>() }
            .map(|hal| unsafe { hal.raw_handle() }.as_raw())
            .expect("a Vulkan image");

        // SAFETY: the device above lives through the test, and this thread
        // alone uses its queue.
        let mut gpu = unsafe { Gpu::shared(&handles) }.expect("the device wrapped again");
        assert!(gpu.panel_sink(Some(PanelSink {
            target: lend,
            filled,
            shot,
        })));
        let square = |x: f32, y: f32, w: f32| Shape::new((x, y, w, 16.0), [0.0; 4]);
        for round in 0..2 {
            gpu.page([0, 0, 0, 0]);
            gpu.begin(SIZE.0 as f32, SIZE.1 as f32, 1.0);
            gpu.fill(&square(0.0, 0.0, 16.0), [200, 100, 50, 255], Transform::identity());
            gpu.fill(&square(16.0, 0.0, 16.0), [255, 255, 255, 128], Transform::identity());
            gpu.fill(&square(32.0, 0.0, 16.0), [255, 0, 0, 64], Transform::identity());
            gpu.fill(&square(64.0, 0.0, 16.0), [100, 100, 100, 128], Transform::identity());
            // (48 to 64 is left clear.) Every grey there is, opaque.
            for v in 0..=255u8 {
                gpu.fill(&square(f32::from(v), 16.0, 1.0), [v, v, v, 255], Transform::identity());
            }
            // The whole frame is painted, and three quarters of it shown.
            gpu.fill(&square(0.0, 32.0, 256.0), [10, 20, 30, 255], Transform::identity());
            gpu.fill(&square(0.0, 48.0, 256.0), [10, 20, 30, 255], Transform::identity());
            LENT.with(|lent| {
                *lent.borrow_mut() = Some(PanelTarget {
                    image: handle,
                    format: vk::Format::R8G8B8A8_SRGB.as_raw() as u32,
                    size: SIZE,
                    part: [0, 0, 256, 48],
                    shot: round == 1,
                })
            });
            assert_eq!(gpu.finish_for(FrameTarget::Window), Ok(None));
        }
        assert_eq!(FILLED.with(|f| f.borrow().clone()), [true, true]);

        let first = read(&device, &queue, &image);
        assert!(near(pixel(&first, 8, 8), [200, 100, 50, 255]), "{:?}", pixel(&first, 8, 8));
        // White at half: 0.502 of white's light, which sRGB stores as 188.
        assert!(near(pixel(&first, 24, 8), [188, 188, 188, 128]), "{:?}", pixel(&first, 24, 8));
        // Red at a quarter: 0.251 of red's light, stored as 137.
        assert!(near(pixel(&first, 40, 8), [137, 0, 0, 64]), "{:?}", pixel(&first, 40, 8));
        assert_eq!(pixel(&first, 56, 8), [0, 0, 0, 0]);
        // A grey at half: half of its own light (0.127), not of white's.
        assert!(near(pixel(&first, 72, 8), [72, 72, 72, 128]), "{:?}", pixel(&first, 72, 8));
        for v in 0..=255u8 {
            assert_eq!(pixel(&first, u32::from(v), 20), [v, v, v, 255], "grey {v}");
        }
        assert_eq!(pixel(&first, 100, 40), [10, 20, 30, 255]);
        // Outside the part shown, the image is as it came.
        assert_eq!(pixel(&first, 100, 56), MARK);

        // The picture wanted back is the image, as the compositor gets it.
        let shots = SHOTS.with(|s| std::mem::take(&mut *s.borrow_mut()));
        assert_eq!(shots.len(), 1);
        let (bytes, width, height, stride) = &shots[0];
        assert_eq!((*width, *height), SIZE);
        let at = (8 * stride + 24 * 4) as usize;
        assert!(near([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]], [188, 188, 188, 128]));

        // Frames come back as pixels again once the panels are gone, as vello
        // paints them: each colour apart from its alpha.
        assert!(!gpu.panel_sink(None));
        gpu.page([0, 0, 0, 0]);
        gpu.begin(64.0, 16.0, 1.0);
        gpu.fill(&square(0.0, 0.0, 16.0), [255, 255, 255, 128], Transform::identity());
        let pixels = gpu.finish_for(FrameTarget::Window).unwrap().expect("pixels");
        let got: [u8; 4] = pixels.data()[..4].try_into().unwrap();
        assert!(near(got, [255, 255, 255, 128]), "{got:?} of {}x{}", pixels.width(), pixels.height());
    }

    /// What a page's picture costs the thread that paints it, 2560 by 1440
    /// pixels: drawn into the headset's image, read back and uploaded
    /// waiting for the GPU, and read back without waiting. Printed, for
    /// `docs/quest.md`; nothing is asserted but that each way paints.
    #[test]
    #[ignore = "requires a native Vulkan adapter; run explicitly in native validation"]
    fn what_a_picture_costs_drawn_and_read_back() {
        const SIZE: (u32, u32) = (2560, 1440);
        let (_instance, device, queue, handles) = headset_device();
        // Three images, as a swapchain has.
        let images: Vec<wgpu::Texture> = (0..3)
            .map(|_| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("a headset's image"),
                    size: wgpu::Extent3d {
                        width: SIZE.0,
                        height: SIZE.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8UnormSrgb,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC
                        | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            })
            .collect();
        let mut encoder = device.create_command_encoder(&Default::default());
        for image in &images {
            let view = image.create_view(&Default::default());
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        queue.submit([encoder.finish()]);
        let handle = |image: &wgpu::Texture| {
            // SAFETY: the texture's own HAL, read only for its handle.
            unsafe { image.as_hal::<wgpu::hal::api::Vulkan>() }
                .map(|hal| unsafe { hal.raw_handle() }.as_raw())
                .expect("a Vulkan image")
        };
        let handles_of: Vec<u64> = images.iter().map(handle).collect();
        // SAFETY: the device above lives through the test, and this thread
        // alone uses its queue.
        let mut gpu = unsafe { Gpu::shared(&handles) }.expect("the device wrapped again");
        // A menu's worth of shapes, moving a little each picture.
        let walk = |gpu: &mut Gpu, turn: u32| {
            gpu.page([0, 0, 0, 0]);
            gpu.begin(1280.0, 720.0, 2.0);
            for i in 0..300u32 {
                let (x, y) = ((i % 20) as f32 * 62.0 + (turn % 7) as f32, (i / 20) as f32 * 46.0);
                let shape = Shape::new((x, y, 56.0, 40.0), [12.0; 4]);
                let alpha = if i % 3 == 0 { 120 } else { 255 };
                gpu.fill(&shape, [(i * 7) as u8, 160, (i * 3) as u8, alpha], Transform::identity());
            }
        };
        let median = |times: &mut Vec<f64>| {
            times.sort_by(f64::total_cmp);
            times[times.len() / 2]
        };
        let pace = || std::thread::sleep(std::time::Duration::from_millis(11));
        const TURNS: u32 = 90;

        assert!(gpu.panel_sink(Some(PanelSink {
            target: lend,
            filled,
            shot,
        })));
        let mut drawn = Vec::new();
        for turn in 0..TURNS {
            walk(&mut gpu, turn);
            LENT.with(|lent| {
                *lent.borrow_mut() = Some(PanelTarget {
                    image: handles_of[turn as usize % 3],
                    format: vk::Format::R8G8B8A8_SRGB.as_raw() as u32,
                    size: SIZE,
                    part: [0, 0, SIZE.0, SIZE.1],
                    shot: false,
                })
            });
            let started = Instant::now();
            assert_eq!(gpu.finish_for(FrameTarget::Window), Ok(None));
            drawn.push(started.elapsed().as_secs_f64() * 1000.0);
            pace();
        }
        assert!(!gpu.panel_sink(None));

        // Read back, then into the image from the CPU, as the GPU module's
        // `gpu_xr_upload` does.
        let upload = |pixels: &Pixmap, turn: u32| {
            queue.write_texture(
                images[turn as usize % 3].as_image_copy(),
                pixels.data(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE.0 * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: SIZE.0,
                    height: SIZE.1,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([]);
        };
        let read_back = |gpu: &mut Gpu| {
            let (mut paint, mut hand) = (Vec::new(), Vec::new());
            for turn in 0..TURNS {
                walk(gpu, turn);
                let started = Instant::now();
                let pixels = gpu.finish_for(FrameTarget::Window).unwrap().expect("pixels");
                paint.push(started.elapsed().as_secs_f64() * 1000.0);
                let started = Instant::now();
                upload(&pixels, turn);
                hand.push(started.elapsed().as_secs_f64() * 1000.0);
                pace();
            }
            (median(&mut paint), median(&mut hand))
        };
        let waited = read_back(&mut gpu);
        Backend::latent_readback(&mut gpu, true);
        let latent = read_back(&mut gpu);
        let _ = device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        eprintln!(
            "a 2560x1440 picture, median of {TURNS}: drawn into the image {:.2} ms; read back waiting {:.2} ms and uploaded {:.2} ms; read back without waiting {:.2} ms and uploaded {:.2} ms",
            median(&mut drawn),
            waited.0,
            waited.1,
            latent.0,
            latent.1,
        );
    }

    /// A painter with a device of its own cannot draw into a headset's images.
    #[test]
    #[ignore = "requires a native GPU adapter; run explicitly in native validation"]
    fn a_painter_on_its_own_device_keeps_reading_its_frames_back() {
        let mut gpu = Gpu::new().expect("native GPU adapter");
        assert!(!gpu.panel_sink(Some(PanelSink {
            target: lend,
            filled,
            shot,
        })));
    }
}

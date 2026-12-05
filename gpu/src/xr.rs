//! Immersive frames (WebXR): one frame of a canvas's surface drawn once per
//! eye into textures the session lends, instead of into the canvas.
//!
//! The host hands each eye's texture, the region of it the eye owns, and the
//! eye's matrices ([`XrEye`]); [`Module::render_xr`] gives the surface a
//! target per eye ([`XrView`]) and copies an eye that owns only part of its
//! texture (side by side) into place. A surface draws immersive frames by
//! implementing [`crate::Surface::render_xr`]; one that does not refuses the
//! session.

use crate::{shaders, Frame, Module};

/// One eye of an immersive frame, as a surface draws it.
pub struct XrView {
    /// The eye's colour target, `size` pixels.
    pub target: wgpu::TextureView,
    /// Its width and height in pixels.
    pub size: (u32, u32),
    /// Reference space → eye (`XRView.transform.inverse.matrix`), column-major.
    pub view: [f32; 16],
    /// Eye → clip (`XRView.projectionMatrix`), column-major, 0–1 depth.
    pub projection: [f32; 16],
}

/// One eye as the host lends it: the session's texture, the array layer and
/// region of it this eye owns, and its matrices.
pub struct XrEye {
    /// The session's colour texture (shared by the eyes of a texture array).
    pub texture: wgpu::Texture,
    /// The array layer this eye draws into.
    pub layer: u32,
    /// `[x, y, width, height]` in pixels of `layer`.
    pub viewport: [u32; 4],
    /// Reference space → eye, column-major.
    pub view: [f32; 16],
    /// Eye → clip, column-major, 0–1 depth.
    pub projection: [f32; 16],
}

/// Both eyes of one stereo frame in a two-layer array target (OpenXR's
/// `arraySize = 2` swapchain image): layer 0 the left eye, layer 1 the right.
/// A surface may draw both layers in one pass (multiview) through
/// [`crate::Surface::render_xr_stereo`]; the default draws each layer through
/// [`crate::Surface::render_xr`].
pub struct XrStereo {
    /// The frame's colour target: `D2` with two array layers, `size` pixels,
    /// `RENDER_ATTACHMENT` usage.
    pub target: wgpu::Texture,
    /// Each layer's width and height in pixels.
    pub size: (u32, u32),
    /// Reference space → eye, column-major, per layer.
    pub views: [[f32; 16]; 2],
    /// Eye → clip, column-major, 0–1 depth (not reversed), per layer.
    pub projections: [[f32; 16]; 2],
    /// The host can show the real room behind this frame (a headset's
    /// passthrough). A surface that wants it stores premultiplied colour and
    /// its coverage in alpha, zero where the room shows, and says so after
    /// the frame ([`crate::Surface::xr_passthrough`]); the host then composes
    /// the frame over the room, and shows any other frame opaque. False:
    /// alpha is ignored and the surface must not say so.
    pub passthrough: bool,
    /// Panels the host can show under this frame (a headset's page panels),
    /// each a rectangle's corners in the reference space, metres, in order
    /// round its edge. A surface that can leaves each clear where nothing
    /// nearer is drawn, as zero colour and zero alpha, and says so after the
    /// frame ([`crate::Surface::xr_windows`]). The host then shows those
    /// panels under the frame. A surface that cannot draws as if there were
    /// none, and the host shows them over it.
    pub windows: Vec<[[f32; 3]; 4]>,
}

impl XrStereo {
    /// One [`XrView`] per layer, each a `D2` view of its array layer in
    /// `format`: what the per-eye path draws into.
    pub fn eye_views(&self, format: wgpu::TextureFormat) -> [XrView; 2] {
        [0u32, 1].map(|layer| XrView {
            target: self.target.create_view(&wgpu::TextureViewDescriptor {
                label: Some("exact xr eye"),
                format: Some(format),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            }),
            size: (self.size.0.max(1), self.size.1.max(1)),
            view: self.views[layer as usize],
            projection: self.projections[layer as usize],
        })
    }

    /// The whole target as one `D2Array` view of both layers in `format`,
    /// what a multiview pass renders into.
    pub fn array_view(&self, format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.target.create_view(&wgpu::TextureViewDescriptor {
            label: Some("exact xr stereo"),
            format: Some(format),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            base_array_layer: 0,
            array_layer_count: Some(2),
            ..Default::default()
        })
    }

    /// [`XrStereo::eye_views`] as a `Vec`, the slice
    /// [`crate::Surface::render_xr`] takes.
    pub fn layer_views(&self, format: wgpu::TextureFormat) -> Vec<XrView> {
        self.eye_views(format).into()
    }
}

/// An eye's own texture when it owns only part of the session's, kept
/// across frames while its size and format hold.
#[derive(Default)]
pub struct XrScratch {
    textures: Vec<wgpu::Texture>,
}

impl XrEye {
    fn whole(&self) -> bool {
        let size = self.texture.size();
        self.viewport == [0, 0, size.width, size.height]
    }
}

impl Module {
    /// Take the requests for a headset's controllers, oldest first.
    pub fn take_xr_haptics(&mut self, id: u32) -> Vec<String> {
        self.instances
            .get_mut(&id)
            .map(|i| std::mem::take(&mut i.xr_haptics))
            .unwrap_or_default()
    }

    /// The immersive session ended: every surface prepares for its page again.
    pub fn end_xr(&mut self) {
        for inst in self.instances.values_mut() {
            inst.surface.immersive(None);
            inst.dirty = true;
        }
    }

    /// How canvas `id` drew its last stereo frame
    /// ([`crate::Surface::xr_stereo_mode`]); `none` for no such canvas.
    pub fn xr_stereo_mode(&self, id: u32) -> &'static str {
        self.instances
            .get(&id)
            .map_or("none", |inst| inst.surface.xr_stereo_mode())
    }

    /// Whether canvas `id` drew its last stereo frame over the real room
    /// ([`crate::Surface::xr_passthrough`]); false for no such canvas.
    pub fn xr_passthrough(&self, id: u32) -> bool {
        self.instances
            .get(&id)
            .is_some_and(|inst| inst.surface.xr_passthrough())
    }

    /// Whether canvas `id` left its last stereo frame's windows clear
    /// ([`crate::Surface::xr_windows`]); false for no such canvas.
    pub fn xr_windows(&self, id: u32) -> bool {
        self.instances
            .get(&id)
            .is_some_and(|inst| inst.surface.xr_windows())
    }

    /// What canvas `id`'s last stereo frame drew of its world
    /// ([`crate::Surface::xr_tween`]).
    pub fn xr_tween(&self, id: u32) -> Option<(u64, f32)> {
        self.instances.get(&id).and_then(|inst| inst.surface.xr_tween())
    }

    /// Where canvas `id`'s immersive subject stands in the reference space
    /// ([`crate::Surface::xr_focus`]).
    pub fn xr_focus(&self, id: u32) -> Option<[f32; 3]> {
        self.instances.get(&id)?.surface.xr_focus()
    }

    /// The format canvas `id` draws its page frames in: an immersive layer in
    /// the same format keeps the surface's renderer as it is.
    pub fn render_format(&self, id: u32) -> Option<wgpu::TextureFormat> {
        self.instances
            .get(&id)?
            .config
            .as_ref()
            .map(crate::view_format)
    }

    /// Draw one stereo frame of canvas `id` into `stereo`'s two layers (in
    /// `format`) and submit it: the surface ticks once and draws both eyes,
    /// in one multiview pass where it and the device can
    /// ([`crate::Surface::render_xr_stereo`]). Whether the surface wants
    /// another frame; None on failure ([`Module::error`] says why).
    pub fn render_xr_stereo(
        &mut self,
        id: u32,
        now_ms: f64,
        format: wgpu::TextureFormat,
        stereo: &XrStereo,
    ) -> Option<bool> {
        if let Some(error) = self.refused_instance(id) {
            return self.fail(error);
        }
        if stereo.target.depth_or_array_layers() < 2 {
            return self.fail("a stereo frame's target has fewer than two layers");
        }
        self.check_device();
        self.settle(id);
        let timing = self.timing(id, now_ms);
        let (seekable, period_ms) = (self.seekable, self.period_ms);
        let Some(gpu) = self.gpu.as_ref() else {
            return self.fail("no device");
        };
        let Some(inst) = self.instances.get_mut(&id) else {
            return self.fail("no such canvas");
        };
        if !inst.bound {
            return Some(false);
        }
        inst.surface.immersive(Some(format));
        let frame = Frame {
            width: stereo.size.0.max(1) as f32,
            height: stereo.size.1.max(1) as f32,
            scale: 1.0,
            now_ms,
            seekable,
            period_ms,
            children_generation: inst.children_generation,
            shader_generation: shaders::shader_generation(),
            headroom: 1.0,
        };
        inst.surface.timing(&timing);
        let wants = inst
            .surface
            .render_xr_stereo(&frame, &gpu.device, &gpu.queue, stereo, format);
        inst.drain();
        if let Some(crate::SurfaceError(e)) = inst.surface.take_error() {
            return self.fail(e);
        }
        let Some(wants) = wants else {
            return self.fail("this canvas draws no immersive frames");
        };
        inst.surface.submitted();
        inst.dirty = true;
        Some(wants)
    }

    /// Draw one immersive frame of canvas `id` into `eyes` (in `format`) and
    /// submit it. The surface ticks once and draws each eye; its commands are
    /// submitted before this returns, while the session's textures are lent.
    /// Whether the surface wants another frame; None on failure ([`Module::error`]
    /// says why), including a surface that draws no immersive frames.
    pub fn render_xr(
        &mut self,
        id: u32,
        now_ms: f64,
        format: wgpu::TextureFormat,
        eyes: &[XrEye],
        scratch: &mut XrScratch,
    ) -> Option<bool> {
        if let Some(error) = self.refused_instance(id) {
            return self.fail(error);
        }
        if eyes.is_empty() {
            return self.fail("an immersive frame has no eyes");
        }
        self.check_device();
        // Anything this canvas recorded for its page goes first.
        self.settle(id);
        let timing = self.timing(id, now_ms);
        let (seekable, period_ms) = (self.seekable, self.period_ms);
        let Some(gpu) = self.gpu.as_ref() else {
            return self.fail("no device");
        };
        let Some(inst) = self.instances.get_mut(&id) else {
            return self.fail("no such canvas");
        };
        if !inst.bound {
            return Some(false);
        }
        // The surface prepares its assets in `render_xr`, in `format`.
        inst.surface.immersive(Some(format));
        let (width, height) = (eyes[0].viewport[2].max(1), eyes[0].viewport[3].max(1));
        // An eye that owns part of its texture draws into its own, copied in after.
        let parts = eyes.iter().filter(|e| !e.whole()).count();
        scratch
            .textures
            .retain(|t| t.format() == format && t.width() == width && t.height() == height);
        while scratch.textures.len() < parts {
            scratch
                .textures
                .push(gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("exact xr eye"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                }));
        }
        let mut own = scratch.textures.iter();
        let mut copies = Vec::new();
        let views: Vec<XrView> = eyes
            .iter()
            .map(|eye| {
                let target = if eye.whole() {
                    eye.texture.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("exact xr eye"),
                        format: Some(format),
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: eye.layer,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                } else {
                    let texture = own.next().unwrap();
                    copies.push((texture, eye));
                    texture.create_view(&Default::default())
                };
                XrView {
                    target,
                    size: (eye.viewport[2].max(1), eye.viewport[3].max(1)),
                    view: eye.view,
                    projection: eye.projection,
                }
            })
            .collect();
        let frame = Frame {
            width: width as f32,
            height: height as f32,
            scale: 1.0,
            now_ms,
            seekable,
            period_ms,
            children_generation: inst.children_generation,
            shader_generation: shaders::shader_generation(),
            headroom: 1.0,
        };
        inst.surface.timing(&timing);
        let wants = inst
            .surface
            .render_xr(&frame, &gpu.device, &gpu.queue, &views, format);
        inst.drain();
        if let Some(crate::SurfaceError(e)) = inst.surface.take_error() {
            return self.fail(e);
        }
        let Some(wants) = wants else {
            return self.fail("this canvas draws no immersive frames");
        };
        if !copies.is_empty() {
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("exact xr copy"),
                });
            for (texture, eye) in copies {
                encoder.copy_texture_to_texture(
                    texture.as_image_copy(),
                    wgpu::TexelCopyTextureInfo {
                        texture: &eye.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: eye.viewport[0],
                            y: eye.viewport[1],
                            z: eye.layer,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: width.min(eye.viewport[2]),
                        height: height.min(eye.viewport[3]),
                        depth_or_array_layers: 1,
                    },
                );
            }
            gpu.queue.submit([encoder.finish()]);
        }
        inst.surface.submitted();
        // The page's canvas shows its last frame until the session ends.
        inst.dirty = true;
        Some(wants)
    }
}

/// The external Vulkan seams' exports are Android's and Windows' (`vulkan.rs`).
#[cfg(not(any(target_os = "android", windows)))]
#[doc(hidden)]
#[macro_export]
macro_rules! __vulkan_exports {
    () => {};
}

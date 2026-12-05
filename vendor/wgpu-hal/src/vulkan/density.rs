// EXACT (EXACT-PATCHES.md, 20): a fragment density map on multiview render
// passes (`VK_EXT_fragment_density_map`), for a headset's fixed foveation.
//
// wgpu has no density map, so the device is told apart from its API. Once
// `Device::enable_density_maps` has latched a device, every render pass and
// every render pipeline of up to two views has one more attachment, its
// last: a density map. A pass that resolves or draws into an image given a
// map (`Device::set_density_map`) takes that map. Any other takes the
// device's own map of full density, so every such pipeline is compatible
// with every such pass (Vulkan compares the attachment, not its contents).

use core::{
    num::NonZeroU32,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
};

use ash::vk;
use naga::FastHashMap;
use parking_lot::Mutex;

use super::{IdentifiedTextureView, ResourceIdentity};

/// The most views a pass with a density map draws: a map of two layers
/// serves view masks up to `0b11`.
const VIEWS: u32 = 0b11;

/// A device's density maps (`DeviceShared::density`).
pub(super) struct DensityMaps {
    /// The attachment's `VkFormat` once latched; `UNDEFINED` (0) until then.
    format: AtomicI32,
    /// Passes take the maps their images were given; false: full density.
    given: AtomicBool,
    /// Passes begun with a given map, and with the full-density one.
    passes: [AtomicU64; 2],
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The map given to each colour image, as a view of its layers.
    maps: FastHashMap<ResourceIdentity<vk::Image>, IdentifiedTextureView>,
    /// The device's own map, which is full density everywhere.
    full: Option<Full>,
}

struct Full {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: IdentifiedTextureView,
}

impl DensityMaps {
    pub(super) fn new() -> Self {
        Self {
            format: AtomicI32::new(0),
            given: AtomicBool::new(true),
            passes: [AtomicU64::new(0), AtomicU64::new(0)],
            state: Mutex::new(State::default()),
        }
    }

    /// The density attachment's format in a pass or pipeline of `views`;
    /// None where it has none (the device is not latched, or one view).
    pub(super) fn slot(&self, views: Option<NonZeroU32>) -> Option<vk::Format> {
        let format = self.format.load(Ordering::Relaxed);
        (format != 0 && views.is_some_and(|mask| mask.get() <= VIEWS))
            .then(|| vk::Format::from_raw(format))
    }

    /// The map a pass binds whose colour lands in `target`: the image's own,
    /// else the full-density one. Only called where [`Self::slot`] is Some.
    pub(super) fn bind(
        &self,
        target: Option<ResourceIdentity<vk::Image>>,
    ) -> Option<IdentifiedTextureView> {
        let state = self.state.lock();
        let given = target
            .filter(|_| self.given.load(Ordering::Relaxed))
            .and_then(|image| state.maps.get(&image));
        self.passes[usize::from(given.is_none())].fetch_add(1, Ordering::Relaxed);
        given.copied().or(state.full.as_ref().map(|full| full.view))
    }

    /// Destroy everything, with the device.
    pub(super) unsafe fn destroy(&self, device: &ash::Device) {
        let mut state = self.state.lock();
        for (_, view) in state.maps.drain() {
            unsafe { device.destroy_image_view(view.raw, None) };
        }
        if let Some(full) = state.full.take() {
            unsafe {
                device.destroy_image_view(full.view.raw, None);
                device.destroy_image(full.image, None);
                device.free_memory(full.memory, None);
            }
        }
    }
}

impl super::DeviceShared {
    /// `texture` is being destroyed: its density map's view goes with it,
    /// and every framebuffer that view is in.
    pub(super) fn forget_density_map(&self, texture: ResourceIdentity<vk::Image>) {
        let Some(view) = self.density.state.lock().maps.remove(&texture) else {
            return;
        };
        self.forget_view(view.identity);
        unsafe { self.raw.destroy_image_view(view.raw, None) };
    }

    /// A view of all `layers` of `map` as a density attachment.
    unsafe fn density_view(
        &self,
        map: vk::Image,
        format: vk::Format,
        layers: u32,
    ) -> Result<IdentifiedTextureView, crate::DeviceError> {
        let info = vk::ImageViewCreateInfo::default()
            .image(map)
            .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
            .format(format)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: layers,
            });
        let raw = unsafe { self.raw.create_image_view(&info, None) }
            .map_err(super::map_host_device_oom_and_ioca_err)?;
        Ok(IdentifiedTextureView {
            raw,
            identity: self.texture_view_identity_factory.next(),
        })
    }

    /// The device's own map: `size` texels and `layers` layers of `format`
    /// (a UNORM format), every texel one, which is full density. Its contents
    /// are complete when this returns: a density map is read on the host as a
    /// pass that uses it is recorded.
    unsafe fn full_density_map(
        &self,
        format: vk::Format,
        size: [u32; 2],
        layers: u32,
    ) -> Result<Full, crate::DeviceError> {
        let oom = super::map_host_device_oom_err;
        let device = &self.raw;
        let image = unsafe {
            device.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(vk::Extent3D {
                        width: size[0].max(1),
                        height: size[1].max(1),
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(layers)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(
                        vk::ImageUsageFlags::FRAGMENT_DENSITY_MAP_EXT
                            | vk::ImageUsageFlags::TRANSFER_DST,
                    )
                    .sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .initial_layout(vk::ImageLayout::UNDEFINED),
                None,
            )
        }
        .map_err(oom)?;
        let wanted = unsafe { device.get_image_memory_requirements(image) };
        let memories = unsafe {
            self.instance
                .raw
                .get_physical_device_memory_properties(self.physical_device)
        };
        let kind = memories
            .memory_types_as_slice()
            .iter()
            .enumerate()
            .position(|(i, kind)| {
                wanted.memory_type_bits & (1 << i) != 0
                    && kind
                        .property_flags
                        .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
            });
        let memory = kind
            .ok_or(crate::DeviceError::OutOfMemory)
            .and_then(|kind| {
                unsafe {
                    device.allocate_memory(
                        &vk::MemoryAllocateInfo::default()
                            .allocation_size(wanted.size)
                            .memory_type_index(kind as u32),
                        None,
                    )
                }
                .map_err(oom)
            });
        let memory = match memory {
            Ok(memory) => memory,
            Err(e) => {
                unsafe { device.destroy_image(image, None) };
                return Err(e);
            }
        };
        let made = unsafe { device.bind_image_memory(image, memory, 0) }
            .map_err(oom)
            .and_then(|()| unsafe { self.fill_density_map(image, layers) })
            .and_then(|()| unsafe { self.density_view(image, format, layers) });
        match made {
            Ok(view) => Ok(Full {
                image,
                memory,
                view,
            }),
            Err(e) => {
                unsafe {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                }
                Err(e)
            }
        }
    }

    /// Clear `image` to one and leave it in the density map's layout, in a
    /// submission of its own that has finished when this returns.
    unsafe fn fill_density_map(
        &self,
        image: vk::Image,
        layers: u32,
    ) -> Result<(), crate::DeviceError> {
        let oom = super::map_host_device_oom_err;
        let device = &self.raw;
        let pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(self.family_index),
                None,
            )
        }
        .map_err(oom)?;
        let fence = match unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) } {
            Ok(fence) => fence,
            Err(e) => {
                unsafe { device.destroy_command_pool(pool, None) };
                return Err(oom(e));
            }
        };
        let range = vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: layers,
        };
        let barrier = |from, to, src, dst| {
            vk::ImageMemoryBarrier::default()
                .old_layout(from)
                .new_layout(to)
                .src_access_mask(src)
                .dst_access_mask(dst)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(range)
        };
        let run = || -> Result<(), vk::Result> {
            unsafe {
                let buffers = device.allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )?;
                let cmd = buffers[0];
                device.begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )?;
                device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[barrier(
                        vk::ImageLayout::UNDEFINED,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::empty(),
                        vk::AccessFlags::TRANSFER_WRITE,
                    )],
                );
                device.cmd_clear_color_image(
                    cmd,
                    image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &vk::ClearColorValue { float32: [1.0; 4] },
                    &[range],
                );
                device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::FRAGMENT_DENSITY_PROCESS_EXT,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[barrier(
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::ImageLayout::FRAGMENT_DENSITY_MAP_OPTIMAL_EXT,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::AccessFlags::FRAGMENT_DENSITY_MAP_READ_EXT,
                    )],
                );
                device.end_command_buffer(cmd)?;
                device.queue_submit(
                    self.raw_queue,
                    &[vk::SubmitInfo::default().command_buffers(&buffers)],
                    fence,
                )?;
                device.wait_for_fences(&[fence], true, u64::MAX)
            }
        };
        let done = run();
        unsafe {
            device.destroy_fence(fence, None);
            device.destroy_command_pool(pool, None);
        }
        done.map_err(oom)
    }
}

impl super::Device {
    /// Latch this device for density maps of `format` (a two-channel UNORM
    /// format the device takes as a density map): from here on every render
    /// pass and pipeline of up to two views carries one. `full` is the size
    /// in texels of the device's own full-density map, which a pass binds
    /// when its image was given none; it has `layers` layers.
    ///
    /// Ok(false), and nothing changes, where the device already made a
    /// render pass of several views: a pipeline made for it would not be
    /// compatible with a pass that has the map.
    ///
    /// # Safety
    ///
    /// - The device was made with `VK_EXT_fragment_density_map`, its
    ///   `fragmentDensityMap` and `fragmentDensityMapNonSubsampledImages`.
    /// - No other thread submits to the device's queue, or makes a render
    ///   pipeline, during the call.
    /// - `full` covers every such pass's attachments: at least their size
    ///   over the device's `maxFragmentDensityTexelSize`.
    pub unsafe fn enable_density_maps(
        &self,
        format: vk::Format,
        full: [u32; 2],
        layers: u32,
    ) -> Result<bool, crate::DeviceError> {
        let density = &self.shared.density;
        if density.format.load(Ordering::Relaxed) != 0 {
            return Ok(true);
        }
        if (self.shared.render_passes.lock().keys()).any(|key| key.multiview_mask.is_some()) {
            return Ok(false);
        }
        let made = unsafe { self.shared.full_density_map(format, full, layers) }?;
        density.state.lock().full = Some(made);
        density.format.store(format.as_raw(), Ordering::Relaxed);
        Ok(true)
    }

    /// The density attachment's format, once [`Self::enable_density_maps`]
    /// latched the device.
    pub fn density_format(&self) -> Option<vk::Format> {
        self.shared.density.slot(NonZeroU32::new(VIEWS))
    }

    /// Give `texture` the density map `map`: a pass of several views that
    /// resolves into `texture`, or draws into it with no resolve, has `map`
    /// as its density attachment, all `layers` of it. Kept until `texture`
    /// is destroyed.
    ///
    /// # Safety
    ///
    /// - The device is latched ([`Self::enable_density_maps`]).
    /// - `map` is an image of the latched format with at least `layers`
    ///   layers and the density map usage, in
    ///   `FRAGMENT_DENSITY_MAP_OPTIMAL_EXT` whenever such a pass is recorded,
    ///   its contents complete by then. It outlives `texture`.
    pub unsafe fn set_density_map(
        &self,
        texture: &super::Texture,
        map: vk::Image,
        layers: u32,
    ) -> Result<(), crate::DeviceError> {
        let Some(format) = self.density_format() else {
            return Err(crate::DeviceError::Unexpected);
        };
        self.shared.forget_density_map(texture.identity);
        let view = unsafe { self.shared.density_view(map, format, layers) }?;
        let mut state = self.shared.density.state.lock();
        state.maps.insert(texture.identity, view);
        Ok(())
    }

    /// Whether passes take the maps their images were given (the default)
    /// or, for the passes recorded from here on, the full-density one.
    pub fn use_given_density_maps(&self, on: bool) {
        self.shared.density.given.store(on, Ordering::Relaxed);
    }

    /// How many passes have begun with a given map, and how many with the
    /// full-density one.
    pub fn density_passes(&self) -> [u64; 2] {
        let passes = &self.shared.density.passes;
        [0, 1].map(|i| passes[i].load(Ordering::Relaxed))
    }
}

//! Fixed foveation on a headset (`docs/quest.md`, "Foveation"): the runtime
//! lends a fragment density map with each swapchain image, and a stereo
//! frame's multiview passes draw fewer fragments where the map says the
//! lenses show less (`VK_EXT_fragment_density_map`, with ordinary images:
//! the driver fills each image whole again as a pass ends).
//!
//! wgpu has no density maps: the patched wgpu-hal attaches one to every
//! multiview pass once the device is latched (`vendor/wgpu-hal`,
//! EXACT-PATCHES.md, 20). This module asks for the extension as the device
//! is made, latches the device at the first target that has a map, and
//! gives each wrapped image its map.

use super::{log, StereoTarget};
use ash::vk::{self, Handle as _};
use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::OnceLock;
use wgpu::hal::vulkan as hal;

/// The format of a density map, the runtime's and the device's own. OpenXR
/// names none for `XrSwapchainImageFoveationVulkanFB::image`; it is the only
/// format a Quest 3's Adreno 740 takes as a density map ([`Probe::formats`],
/// in the device's log line), and no device is latched that does not take it.
const FORMAT: vk::Format = vk::Format::R8G8_UNORM;
/// A map's layers: one an eye, as the colour image's. OpenXR does not say
/// so either; on a Quest 3 each eye draws under its own pattern, the other's
/// mirrored (`docs/quest.md`, "Foveation").
const LAYERS: u32 = 2;
/// The largest attachment the device's own full-density map covers, pixels
/// a side: more than any eye (a Quest 3's at 1.5 times is 2520 by 2640).
const COVERS: u32 = 4096;

/// What the GPU has of fragment density maps, read before the device is made.
pub(super) struct Probe {
    /// `VK_EXT_fragment_density_map`, `…_map2` and
    /// `VK_QCOM_fragment_density_map_offset` are offered.
    extensions: [bool; 3],
    /// `fragmentDensityMap`, `…Dynamic`, `…NonSubsampledImages`,
    /// `…Deferred` (map2) and `…Offset` (QCOM).
    features: [bool; 5],
    /// `minFragmentDensityTexelSize`, `maxFragmentDensityTexelSize`.
    texel: [[u32; 2]; 2],
    invocations: bool,
    /// map2's `subsampledLoads`, `subsampledCoarseReconstructionEarlyAccess`.
    subsampled: [bool; 2],
    /// map2's `maxSubsampledArrayLayers`, `maxDescriptorSetSubsampledSamplers`.
    subsampled_limits: [u32; 2],
    /// QCOM's `fragmentDensityOffsetGranularity`.
    offset_granularity: [u32; 2],
    /// The formats that can be a density map, of Vulkan 1.0's.
    formats: Vec<vk::Format>,
}

/// The device was made with density maps: its `maxFragmentDensityTexelSize`.
static GRANTED: OnceLock<[u32; 2]> = OnceLock::new();
/// A device was latched: stereo frames may say which take the maps.
static LATCHED: AtomicBool = AtomicBool::new(false);
/// What [`frame`] last told the device.
static GIVEN: AtomicBool = AtomicBool::new(true);
/// The device's pass counts at the last [`drawn`].
static PASSES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// How the last stereo frame drew: 0 without a map, 1 under the runtime's,
/// 2 under the full-density one.
static LAST: AtomicU8 = AtomicU8::new(0);

impl Probe {
    /// Read `physical`'s density map extensions, features and properties.
    pub(super) fn read(instance: &ash::Instance, physical: vk::PhysicalDevice) -> Self {
        // SAFETY: read-only queries on the provider's instance and device.
        let offered =
            unsafe { instance.enumerate_device_extension_properties(physical) }.unwrap_or_default();
        let has = |name: &CStr| {
            offered
                .iter()
                .any(|e| e.extension_name_as_c_str() == Ok(name))
        };
        let extensions = [
            has(ash::ext::fragment_density_map::NAME),
            has(ash::ext::fragment_density_map2::NAME),
            has(ash::qcom::fragment_density_map_offset::NAME),
        ];
        let mut map = vk::PhysicalDeviceFragmentDensityMapFeaturesEXT::default();
        let mut map2 = vk::PhysicalDeviceFragmentDensityMap2FeaturesEXT::default();
        let mut offset = vk::PhysicalDeviceFragmentDensityMapOffsetFeaturesQCOM::default();
        let mut map_props = vk::PhysicalDeviceFragmentDensityMapPropertiesEXT::default();
        let mut map2_props = vk::PhysicalDeviceFragmentDensityMap2PropertiesEXT::default();
        let mut offset_props = vk::PhysicalDeviceFragmentDensityMapOffsetPropertiesQCOM::default();
        {
            // A structure is chained only where its extension is offered.
            let mut features = vk::PhysicalDeviceFeatures2::default();
            let mut properties = vk::PhysicalDeviceProperties2::default();
            if extensions[0] {
                features = features.push_next(&mut map);
                properties = properties.push_next(&mut map_props);
            }
            if extensions[1] {
                features = features.push_next(&mut map2);
                properties = properties.push_next(&mut map2_props);
            }
            if extensions[2] {
                features = features.push_next(&mut offset);
                properties = properties.push_next(&mut offset_props);
            }
            // SAFETY: as above; the chains outlive the calls.
            unsafe {
                instance.get_physical_device_features2(physical, &mut features);
                instance.get_physical_device_properties2(physical, &mut properties);
            }
        }
        let formats = (1..=vk::Format::ASTC_12X12_SRGB_BLOCK.as_raw())
            .map(vk::Format::from_raw)
            .filter(|format| {
                // SAFETY: as above.
                unsafe { instance.get_physical_device_format_properties(physical, *format) }
                    .optimal_tiling_features
                    .contains(vk::FormatFeatureFlags::FRAGMENT_DENSITY_MAP_EXT)
            })
            .collect();
        let extent = |e: vk::Extent2D| [e.width, e.height];
        Self {
            extensions,
            features: [
                map.fragment_density_map,
                map.fragment_density_map_dynamic,
                map.fragment_density_map_non_subsampled_images,
                map2.fragment_density_map_deferred,
                offset.fragment_density_map_offset,
            ]
            .map(|on| on == vk::TRUE),
            texel: [
                extent(map_props.min_fragment_density_texel_size),
                extent(map_props.max_fragment_density_texel_size),
            ],
            invocations: map_props.fragment_density_invocations == vk::TRUE,
            subsampled: [
                map2_props.subsampled_loads,
                map2_props.subsampled_coarse_reconstruction_early_access,
            ]
            .map(|on| on == vk::TRUE),
            subsampled_limits: [
                map2_props.max_subsampled_array_layers,
                map2_props.max_descriptor_set_subsampled_samplers,
            ],
            offset_granularity: extent(offset_props.fragment_density_offset_granularity),
            formats,
        }
    }

    /// Whether a device of this GPU can draw under a density map into
    /// ordinary images: the extension, its feature, non-subsampled images,
    /// and [`FORMAT`] as a map.
    pub(super) fn usable(&self) -> bool {
        self.extensions[0]
            && self.features[0]
            && self.features[2]
            && self.formats.contains(&FORMAT)
            && self.texel[1].iter().all(|side| *side > 0)
    }

    /// The device was made with [`enable`]'s extension and features.
    pub(super) fn granted(&self) {
        let _ = GRANTED.set(self.texel[1]);
    }

    /// For the device's log line: everything read, and whether the device
    /// was made with it (`enabled`).
    pub(super) fn summary(&self, enabled: bool) -> String {
        let [map, map2, offset] = self.extensions;
        if !map {
            return "density map: no VK_EXT_fragment_density_map".into();
        }
        let [on, dynamic, non_subsampled, deferred, offsets] = self.features;
        let [min, max] = self.texel;
        let mut line = format!(
            "density map {} (feature {on}, dynamic {dynamic}, non-subsampled images {non_subsampled}, \
             texel {}x{} to {}x{}, invocations {}, formats {:?})",
            if enabled { "enabled" } else { "not enabled" },
            min[0],
            min[1],
            max[0],
            max[1],
            self.invocations,
            self.formats,
        );
        if map2 {
            let [loads, early] = self.subsampled;
            let [layers, samplers] = self.subsampled_limits;
            line.push_str(&format!(
                ", map2 (deferred {deferred}, subsampled loads {loads}, coarse reconstruction \
                 early access {early}, subsampled layers {layers}, subsampled samplers {samplers})"
            ));
        } else {
            line.push_str(", no map2");
        }
        if offset {
            let [w, h] = self.offset_granularity;
            line.push_str(&format!(
                ", QCOM offset (feature {offsets}, granularity {w}x{h})"
            ));
        } else {
            line.push_str(", no QCOM offset");
        }
        line
    }
}

/// The extension a device with density maps is made with.
pub(super) fn extension() -> &'static CStr {
    ash::ext::fragment_density_map::NAME
}

/// The features a device with density maps is made with.
pub(super) fn enable() -> vk::PhysicalDeviceFragmentDensityMapFeaturesEXT<'static> {
    vk::PhysicalDeviceFragmentDensityMapFeaturesEXT::default()
        .fragment_density_map(true)
        .fragment_density_map_non_subsampled_images(true)
}

/// Whether the provider's device was made with density maps
/// (`gpu_density_maps`): a provider then makes its swapchain with them.
pub fn granted() -> bool {
    GRANTED.get().is_some()
}

/// `texture` wraps the provider's image of `t`: give it the image's density
/// map, latching the device at the first.
pub(super) fn attach(device: &hal::Device, texture: &hal::Texture, t: &StereoTarget) {
    let map = vk::Image::from_raw(t.density_map);
    let Some(max_texel) = GRANTED.get().filter(|_| t.density_map != 0) else {
        return;
    };
    if device.density_format().is_none() {
        let full = max_texel.map(|side| COVERS.div_ceil(side));
        // SAFETY: the device was made with the extension and its features
        // (`GRANTED`); this is the thread that submits, and the renderer
        // makes its first multiview pipeline in the frame this target is for.
        match unsafe { device.enable_density_maps(FORMAT, full, LAYERS) } {
            Ok(true) => {
                LATCHED.store(true, Ordering::Relaxed);
                log(&format!(
                    "foveation: multiview passes draw under a density map ({FORMAT:?}; the \
                     device's own, of full density, is {}x{}x{LAYERS})",
                    full[0], full[1]
                ));
            }
            Ok(false) => {
                log("foveation: a multiview pass was made before the first density map; frames keep full density");
                return;
            }
            Err(e) => {
                log(&format!(
                    "foveation: the device's own density map: {e}; frames keep full density"
                ));
                return;
            }
        }
    }
    // `foveation-flat` (`xr-debug`): every pass under the device's own map,
    // whose picture is the one without foveation.
    if crate::debug_switch("foveation-flat") {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            crate::debug_applied("foveation-flat: the runtime's density maps are not bound");
        }
        return;
    }
    // SAFETY: the runtime's map for this image: `LAYERS` layers of `FORMAT`,
    // written before the image is handed over, alive as long as the image.
    match unsafe { device.set_density_map(texture, map, LAYERS) } {
        Ok(()) => log(&format!(
            "foveation: image {:#x} draws under map {:#x}, {}x{}x{LAYERS}",
            t.image, t.density_map, t.density_width, t.density_height
        )),
        Err(e) => log(&format!(
            "foveation: map {:#x}: {e}; its image keeps full density",
            t.density_map
        )),
    }
}

/// [`crate::foveate`]: the passes encoded from here on take the runtime's
/// maps (`on`) or full density.
pub(crate) fn frame(device: &wgpu::Device, on: bool) {
    if !LATCHED.load(Ordering::Relaxed) || GIVEN.swap(on, Ordering::Relaxed) == on {
        return;
    }
    // SAFETY: the device's own HAL, to set a flag.
    if let Some(device) = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() } {
        device.use_given_density_maps(on);
    }
}

/// A stereo frame was drawn: which map its passes took, for [`suffix`].
pub(super) fn drawn(device: &wgpu::Device) {
    if !LATCHED.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the device's own HAL, to read two counters.
    let Some(device) = (unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }) else {
        return;
    };
    let now = device.density_passes();
    let [given, full] = [0, 1].map(|i| now[i] - PASSES[i].swap(now[i], Ordering::Relaxed));
    LAST.store(
        match (given, full) {
            (0, 0) => 0,
            (0, _) => 2,
            _ => 1,
        },
        Ordering::Relaxed,
    );
}

/// What the last stereo frame's mode ends in (`gpu_xr_stereo_mode`):
/// `+fdm` drawn under the runtime's density map, `+fdm-flat` under the
/// full-density one, nothing without.
pub(super) fn suffix() -> &'static str {
    match LAST.load(Ordering::Relaxed) {
        1 => "+fdm",
        2 => "+fdm-flat",
        _ => "",
    }
}

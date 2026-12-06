//! The GPU module's Vulkan device, wrapped again for the painter (PC VR,
//! `docs/quest.md`, "The page on a panel"). A headset's runtime makes the
//! module's device (`gpu/src/vulkan.rs`), and its panels show swapchain
//! images of that device. A painter with a device of its own must read every
//! frame back and upload it again. This painter is a second wgpu device over
//! the same `VkDevice` and queue, so vello's frame goes into the panel's
//! image on the GPU (`panels.rs`).
//!
//! Vulkan asks that a queue is used by one thread at a time. Both wrappers
//! are used on the thread that renders the headset's frames, in turn.

use ash::vk::{self, Handle as _};
use std::ffi::{CStr, CString};

/// The device to wrap, as the headset's artifact names it (`xr_page_device`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Handles {
    /// The `VkInstance`, the `VkPhysicalDevice` and the `VkDevice`.
    pub instance: u64,
    #[allow(missing_docs)]
    pub physical: u64,
    #[allow(missing_docs)]
    pub device: u64,
    /// The Vulkan version the instance was made at.
    pub api_version: u32,
    /// The device's queue: its family and its index there.
    pub queue_family: u32,
    #[allow(missing_docs)]
    pub queue_index: u32,
    /// The extensions the instance and the device were made with, as wgpu
    /// knows them.
    pub instance_extensions: Vec<String>,
    #[allow(missing_docs)]
    pub device_extensions: Vec<String>,
}

impl Handles {
    /// From `xr_page_device`'s six numbers and its names: the instance's
    /// extensions, one a line, an empty line, then the device's.
    pub fn parse(numbers: [u64; 6], names: &str) -> Handles {
        let (instance, device) = names.split_once("\n\n").unwrap_or((names, ""));
        let list = |text: &str| {
            let names = text.lines().map(str::trim).filter(|n| !n.is_empty());
            names.map(str::to_owned).collect()
        };
        Handles {
            instance: numbers[0],
            physical: numbers[1],
            device: numbers[2],
            api_version: numbers[3] as u32,
            queue_family: numbers[4] as u32,
            queue_index: numbers[5] as u32,
            instance_extensions: list(instance),
            device_extensions: list(device),
        }
    }
}

pub(super) struct Opened {
    pub info: wgpu::AdapterInfo,
    pub caching: bool,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// The names for wgpu-hal, which keeps them for the process: a device is
/// wrapped once.
fn names(list: &[String]) -> Vec<&'static CStr> {
    let names = list.iter().filter_map(|n| CString::new(n.as_str()).ok());
    names.map(|n| &*Box::leak(n.into_boxed_c_str())).collect()
}

/// A wgpu device over `h`'s, for vello: it asks for no feature the device
/// was not made with, so whatever made the device need not know of it.
///
/// # Safety
/// `h` names a live Vulkan instance and a device of it, made with those
/// extensions, that outlive what this returns; and its queue is used by no
/// other thread while this device is.
pub(super) unsafe fn open(h: &Handles) -> Result<Opened, String> {
    // SAFETY: the system's Vulkan loader, already loaded by whoever made `h`.
    let entry = unsafe { ash::Entry::load() }.map_err(|e| format!("the Vulkan loader: {e}"))?;
    let flags = wgpu::InstanceFlags::empty();
    // SAFETY: the caller's instance, loaded through this entry.
    let ash_instance =
        unsafe { ash::Instance::load(entry.static_fn(), vk::Instance::from_raw(h.instance)) };
    // SAFETY: the caller's instance, made with these extensions at this
    // version; the callback keeps wgpu-hal from destroying it.
    let hal_instance = unsafe {
        wgpu::hal::vulkan::Instance::from_raw(
            entry,
            ash_instance.clone(),
            h.api_version,
            0,
            None,
            names(&h.instance_extensions),
            flags,
            Default::default(),
            false,
            Some(Box::new(|| {})),
        )
    }
    .map_err(|e| format!("wgpu instance: {e}"))?;
    let exposed = hal_instance
        .expose_adapter(vk::PhysicalDevice::from_raw(h.physical))
        .ok_or("wgpu cannot use the headset's GPU")?;
    // A pipeline cache needs no Vulkan feature: the one feature asked for.
    let caching = exposed.features.contains(wgpu::Features::PIPELINE_CACHE);
    let features = if caching {
        wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    };
    let limits = super::requested_limits(exposed.capabilities.limits.clone())?;
    let memory_hints = wgpu::MemoryHints::MemoryUsage;
    // SAFETY: the caller's device of that instance.
    let ash_device =
        unsafe { ash::Device::load(ash_instance.fp_v1_0(), vk::Device::from_raw(h.device)) };
    // SAFETY: the caller's device, made of this adapter with these
    // extensions and that queue; the callback keeps wgpu-hal from destroying it.
    let open = unsafe {
        exposed.adapter.device_from_raw(
            ash_device,
            Some(Box::new(|| {})),
            &names(&h.device_extensions),
            features,
            &limits,
            &memory_hints,
            h.queue_family,
            h.queue_index,
        )
    }
    .map_err(|e| format!("wgpu device: {e}"))?;
    // An instance with no backend of its own, given the adapter (as
    // `gpu/src/vulkan.rs` makes the module's): no second `VkInstance`.
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::empty(),
        flags,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    drop(hal_instance);
    // SAFETY: the adapter and the device above.
    let adapter = unsafe { instance.create_adapter_from_hal(exposed) };
    let info = adapter.get_info();
    // SAFETY: as above.
    let (device, queue) = unsafe {
        adapter.create_device_from_hal(
            open,
            &wgpu::DeviceDescriptor {
                label: Some("exact page on the headset's device"),
                required_features: features,
                required_limits: limits,
                memory_hints,
                ..Default::default()
            },
        )
    }
    .map_err(|e| format!("wgpu device: {e}"))?;
    Ok(Opened {
        info,
        caching,
        device,
        queue,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_artifacts_answer_names_the_device_and_its_extensions() {
        let h = Handles::parse(
            [1, 2, 3, (1 << 22) | (1 << 12), 0, 0],
            "VK_KHR_surface\nVK_KHR_win32_surface\n\nVK_KHR_swapchain\nVK_KHR_maintenance1\n",
        );
        assert_eq!((h.instance, h.physical, h.device), (1, 2, 3));
        assert_eq!(h.api_version, (1 << 22) | (1 << 12));
        assert_eq!(h.instance_extensions, ["VK_KHR_surface", "VK_KHR_win32_surface"]);
        assert_eq!(h.device_extensions, ["VK_KHR_swapchain", "VK_KHR_maintenance1"]);
        assert_eq!(names(&h.device_extensions)[1], c"VK_KHR_maintenance1");
        let none = Handles::parse([0; 6], "");
        assert!(none.instance_extensions.is_empty() && none.device_extensions.is_empty());
    }
}

//! The GPU module's exports this artifact calls: the module's C ABI
//! (`gpu/src/native.rs`, `gpu/src/vulkan.rs`), looked up by name in the
//! image the host already loaded. Every call is made on the host's thread
//! that renders, as the host's own are, except the provider's hooks, which
//! the module calls itself.

#[cfg(target_os = "android")]
use std::ffi::CString;
use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

/// `exact_gpu::vulkan::VulkanProvider`, in its C layout.
#[repr(C)]
pub(crate) struct VulkanProvider {
    pub context: *mut c_void,
    pub api_version: u32,
    pub multiview_views: u32,
    /// 1 when the session can lend a density map with each image.
    pub density_maps: u32,
    pub create_instance:
        unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void, *mut u64) -> c_int,
    pub physical_device: unsafe extern "C" fn(*mut c_void, u64, *mut u64) -> c_int,
    pub create_device:
        unsafe extern "C" fn(*mut c_void, *const c_void, u64, *const c_void, *mut u64) -> c_int,
    pub device_made: unsafe extern "C" fn(*mut c_void, u64, u64, u64, *const u8, usize) -> c_int,
}
// SAFETY: the context is null; the hooks are plain functions.
unsafe impl Send for VulkanProvider {}
unsafe impl Sync for VulkanProvider {}

/// `exact_gpu::vulkan::StereoTarget`, in its C layout.
#[repr(C)]
pub(crate) struct StereoTarget {
    pub image: u64,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub usage: u32,
    pub views: [[f32; 16]; 2],
    pub projections: [[f32; 16]; 2],
    /// 1 when the session can show the real room behind the frame.
    pub passthrough: u32,
    /// How many of `windows` this frame has.
    pub window_count: u32,
    /// The panels that can stand under the frame, each a rectangle's corners
    /// in the reference space (`Panel::windows`).
    pub windows: [[[f32; 3]; 4]; WINDOWS],
    /// The `VkImage` of the image's fragment density map; 0 for none.
    pub density_map: u64,
    pub density_width: u32,
    pub density_height: u32,
}

/// `exact_gpu::vulkan::PictureTarget`, in its C layout.
#[repr(C)]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) struct PictureTarget {
    pub image: u64,
    pub format: u32,
    pub width: u32,
    pub height: u32,
}

/// `exact_gpu::vulkan::VulkanDevice`, in its C layout.
#[repr(C)]
#[derive(Clone, Copy, Default)]
#[cfg_attr(target_os = "android", allow(dead_code))]
pub(crate) struct VulkanDevice {
    pub instance: u64,
    pub physical: u64,
    pub device: u64,
    pub api_version: u32,
    pub queue_family: u32,
    pub queue_index: u32,
}

/// `exact_gpu::vulkan::WINDOWS`: how many windows a [`StereoTarget`] holds.
pub(crate) const WINDOWS: usize = 4;

/// `exact_gpu::vulkan::usage`: sampled, a copy's source and destination.
pub(crate) const USAGE_ALL: u32 = 1 | 2 | 4;

macro_rules! exports {
    ($($field:ident: $name:literal => $ty:ty,)*) => {
        pub(crate) struct Module {
            $($field: $ty,)*
        }

        impl Module {
            /// # Safety
            /// `handle` is the GPU module's image, open for the process.
            unsafe fn bind(handle: *mut c_void) -> Result<Self, String> {
                Ok(Self {
                    $($field: {
                        // SAFETY: a NUL-terminated name in a live image.
                        let at = unsafe { symbol(handle, concat!($name, "\0").as_ptr().cast()) };
                        if at.is_null() {
                            return Err(format!("the GPU module has no {}", $name));
                        }
                        // SAFETY: the module declares this signature (`gpu/src`).
                        unsafe { std::mem::transmute::<*mut c_void, $ty>(at) }
                    },)*
                })
            }
        }
    };
}

exports! {
    vulkan_provider: "gpu_vulkan_provider" => unsafe extern "C" fn(*const VulkanProvider),
    render_stereo: "gpu_render_stereo" => unsafe extern "C" fn(u32, *const StereoTarget, f64) -> u32,
    read_stereo: "gpu_read_stereo" => unsafe extern "C" fn(u32, *mut u8, usize) -> u32,
    xr_upload: "gpu_xr_upload" => unsafe extern "C" fn(*const PictureTarget, *const u32, *const u8, usize, u32) -> u32,
    vulkan_device: "gpu_vulkan_device" => unsafe extern "C" fn(*mut VulkanDevice) -> u32,
    input_xr: "gpu_input_xr" => unsafe extern "C" fn(u32, *const f32, usize, f64) -> u32,
    input: "gpu_input" => unsafe extern "C" fn(u32, *const u8, usize) -> u32,
    lifecycle: "gpu_lifecycle" => unsafe extern "C" fn(u32, u32),
    headset: "gpu_headset" => unsafe extern "C" fn(bool),
    debug_switches: "gpu_debug_switches" => unsafe extern "C" fn(*const u8, usize),
    density_maps: "gpu_density_maps" => unsafe extern "C" fn() -> u32,
    vulkan_format: "gpu_vulkan_format" => unsafe extern "C" fn(u32) -> u32,
    xr_focus: "gpu_xr_focus" => unsafe extern "C" fn(u32, *mut f32) -> u32,
    xr_stereo_mode: "gpu_xr_stereo_mode" => unsafe extern "C" fn(u32) -> u32,
    xr_passthrough: "gpu_xr_passthrough" => unsafe extern "C" fn(u32) -> u32,
    xr_windows: "gpu_xr_windows" => unsafe extern "C" fn(u32) -> u32,
    xr_tween: "gpu_xr_tween" => unsafe extern "C" fn(u32, *mut f32) -> u64,
    xr_haptics: "gpu_xr_haptics" => unsafe extern "C" fn(u32) -> u32,
    error: "gpu_error" => unsafe extern "C" fn() -> u32,
    out_ptr: "gpu_out_ptr" => unsafe extern "C" fn() -> *const u8,
}

#[cfg(target_os = "android")]
extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}
/// Bionic's `RTLD_NOW` and `RTLD_NOLOAD` on a 64-bit ABI.
#[cfg(target_os = "android")]
const RTLD_NOW: c_int = 2;
#[cfg(target_os = "android")]
const RTLD_NOLOAD: c_int = 4;

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `name`'s address in the image `handle`, or null.
///
/// # Safety
/// `handle` is a live image and `name` NUL-terminated.
unsafe fn symbol(handle: *mut c_void, name: *const c_char) -> *mut c_void {
    #[cfg(target_os = "android")]
    // SAFETY: the caller's contract.
    return unsafe { dlsym(handle, name) };
    #[cfg(windows)]
    // SAFETY: the caller's contract.
    return unsafe { GetProcAddress(handle, name) };
}

/// The image the host already loaded from `path`, or null.
fn loaded(path: &str) -> Result<*mut c_void, String> {
    #[cfg(target_os = "android")]
    {
        let name = CString::new(path).map_err(|_| "a GPU module path with a NUL")?;
        // SAFETY: a NUL-terminated path; NOLOAD only finds an image already open.
        Ok(unsafe { dlopen(name.as_ptr(), RTLD_NOW | RTLD_NOLOAD) })
    }
    #[cfg(windows)]
    {
        if path.contains('\0') {
            return Err("a GPU module path with a NUL".into());
        }
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated wide path; this only finds a loaded image.
        Ok(unsafe { GetModuleHandleW(wide.as_ptr()) })
    }
}

static MODULE: OnceLock<Module> = OnceLock::new();

/// Bind the GPU module the host loaded from `path`.
pub(crate) fn bind(path: &str) -> Result<&'static Module, String> {
    if let Some(module) = MODULE.get() {
        return Ok(module);
    }
    let handle = loaded(path)?;
    if handle.is_null() {
        return Err(format!("the GPU module {path} is not loaded"));
    }
    // SAFETY: the host's image, which stays loaded for the process.
    let module = unsafe { Module::bind(handle) }?;
    Ok(MODULE.get_or_init(|| module))
}

/// The module [`bind`] bound, once it has.
pub(crate) fn get() -> Option<&'static Module> {
    MODULE.get()
}

impl Module {
    /// The text in the module's output buffer, `len` bytes.
    fn out(&self, len: u32) -> String {
        // SAFETY: the module's buffer, `len` bytes until its next call.
        let ptr = unsafe { (self.out_ptr)() };
        if ptr.is_null() || len == 0 {
            return String::new();
        }
        // SAFETY: as above.
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
            .into_owned()
    }

    /// The module's last failure.
    pub(crate) fn error(&self) -> String {
        // SAFETY: the module's own export.
        let len = unsafe { (self.error)() };
        self.out(len)
    }

    pub(crate) fn set_provider(&self, provider: &'static VulkanProvider) {
        // SAFETY: a provider that lives for the process.
        unsafe { (self.vulkan_provider)(provider) }
    }

    pub(crate) fn set_debug_switches(&self, words: &str) {
        // SAFETY: `words.len()` readable bytes.
        unsafe { (self.debug_switches)(words.as_ptr(), words.len()) }
    }

    pub(crate) fn set_headset(&self, on: bool) {
        // SAFETY: the module's own export.
        unsafe { (self.headset)(on) }
    }

    pub(crate) fn lifecycle(&self, id: u32, code: u32) {
        // SAFETY: the module's own export.
        unsafe { (self.lifecycle)(id, code) }
    }

    /// Whether the module's device was made to draw under fragment density
    /// maps: a swapchain may then be made with them.
    pub(crate) fn density_maps(&self) -> bool {
        // SAFETY: the module's own export.
        unsafe { (self.density_maps)() == 1 }
    }

    /// The `VkFormat` canvas `id` draws its page in, if any.
    pub(crate) fn vulkan_format(&self, id: u32) -> Option<u32> {
        // SAFETY: the module's own export.
        Some(unsafe { (self.vulkan_format)(id) }).filter(|f| *f != 0)
    }

    pub(crate) fn xr_focus(&self, id: u32) -> Option<[f32; 3]> {
        let mut out = [0f32; 3];
        // SAFETY: three writable numbers.
        (unsafe { (self.xr_focus)(id, out.as_mut_ptr()) } == 1).then_some(out)
    }

    /// Whether canvas `id` drew its last stereo frame to stand over the
    /// real room: its alpha is its coverage, over premultiplied colour.
    pub(crate) fn xr_passthrough(&self, id: u32) -> bool {
        // SAFETY: the module's own export.
        unsafe { (self.xr_passthrough)(id) == 1 }
    }

    /// Whether the canvas left the last frame's windows clear.
    pub(crate) fn xr_windows(&self, id: u32) -> bool {
        // SAFETY: the module's own export.
        unsafe { (self.xr_windows)(id) == 1 }
    }

    /// What the canvas's last frame drew of its world: its last tick, and how
    /// far past the tick before it, 0 to 1.
    pub(crate) fn xr_tween(&self, id: u32) -> Option<(u64, f32)> {
        let mut alpha = 0.0f32;
        // SAFETY: the module's own export, given one writable f32.
        let tick = unsafe { (self.xr_tween)(id, &mut alpha) };
        (tick != u64::MAX).then_some((tick, alpha.clamp(0.0, 1.0)))
    }

    pub(crate) fn xr_stereo_mode(&self, id: u32) -> String {
        // SAFETY: the module's own export.
        let len = unsafe { (self.xr_stereo_mode)(id) };
        self.out(len)
    }

    /// Canvas `id`'s requests for the controllers since the last call
    /// (`exact_gpu::haptics::xr_request`), oldest first.
    pub(crate) fn xr_haptics(&self, id: u32) -> Vec<String> {
        // SAFETY: the module's own export.
        let len = unsafe { (self.xr_haptics)(id) };
        self.out(len)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect()
    }

    /// Deliver a headset's input; the module's refusal when it refused.
    pub(crate) fn input_xr(&self, id: u32, floats: &[f32], at_ms: f64) -> Result<(), String> {
        // SAFETY: `floats.len()` readable numbers.
        match unsafe { (self.input_xr)(id, floats.as_ptr(), floats.len(), at_ms) } {
            0 => Ok(()),
            _ => Err(self.error()),
        }
    }

    /// Post `text` to the canvas, as Contract's `postMessage`.
    pub(crate) fn message(&self, id: u32, text: &str, at_ms: f64) -> Result<(), String> {
        let event = format!(r#"{{"t":"message","text":{},"at":{at_ms}}}"#, quoted(text));
        // SAFETY: `event.len()` readable bytes.
        match unsafe { (self.input)(id, event.as_ptr(), event.len()) } {
            0 => Ok(()),
            _ => Err(self.error()),
        }
    }

    /// Draw canvas `id` into `target`: whether it wants another frame.
    pub(crate) fn render_stereo(
        &self,
        id: u32,
        target: &StereoTarget,
        now_ms: f64,
    ) -> Result<bool, String> {
        // SAFETY: one readable target.
        match unsafe { (self.render_stereo)(id, target, now_ms) } {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(self.error()),
        }
    }

    /// `rect` (`[left, top, width, height]`) of `target` filled from
    /// `pixels`, rows `stride` bytes apart.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) fn xr_upload(
        &self,
        target: &PictureTarget,
        rect: [u32; 4],
        pixels: &[u8],
        stride: u32,
    ) -> Result<(), String> {
        // SAFETY: one readable target, four readable numbers and `pixels`.
        match unsafe { (self.xr_upload)(target, rect.as_ptr(), pixels.as_ptr(), pixels.len(), stride) } {
            0 => Ok(()),
            _ => Err(self.error()),
        }
    }

    /// The device the provider made and its extensions' names
    /// (`exact_gpu::vulkan::vulkan_device`), for a host that draws on it too.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) fn vulkan_device(&self) -> Option<(VulkanDevice, String)> {
        let mut device = VulkanDevice::default();
        // SAFETY: one writable device.
        let len = unsafe { (self.vulkan_device)(&mut device) };
        (len != 0).then(|| (device, self.out(len)))
    }

    /// Layer `layer` of the last stereo frame, `len` RGBA bytes.
    pub(crate) fn read_stereo(&self, layer: u32, len: usize) -> Result<Vec<u8>, String> {
        let mut out = vec![0u8; len];
        // SAFETY: `len` writable bytes.
        match unsafe { (self.read_stereo)(layer, out.as_mut_ptr(), len) } {
            0 => Ok(out),
            _ => Err(self.error()),
        }
    }
}

/// `text` as a JSON string.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

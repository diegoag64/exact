//! The headset's session and its frames (`docs/quest.md`). One colour
//! swapchain of two array layers (left, right) serves both eyes; each frame
//! the canvas the host renders first draws a stereo frame into it (the GPU
//! module's `gpu_render_stereo`, which falls back to one pass per eye)
//! instead of into its window, and the frame is handed to the compositor as
//! one projection layer: over the real room where the canvas drew it so
//! (`passthrough.rs`), else opaque.
//!
//! The frame loop rides the host's own: the host calls [`render`] (`xr_render`)
//! where it would render the canvas, and that call waits for the headset's
//! next frame (`xrWaitFrame`), so the host is paced by the headset. The world
//! advances to each frame's predicted display time at its own tick rate.

use crate::capture::{Capture, Perf};
use crate::module::{Module, StereoTarget, USAGE_ALL, WINDOWS};
use crate::panel::Panel;
use crate::passthrough::{self, Passthrough, Room};
use crate::platform::{self, log};
use crate::pointer::Place;
use crate::pose::{fov_projection, pose_view};
use openxr as xr;
#[cfg(windows)]
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The near and far planes of each eye, metres (the stage rescales them to
/// world units).
const NEAR: f32 = 0.05;
const FAR: f32 = 200.0;
/// The display rate asked for (`XR_FB_display_refresh_rate`): a Quest's
/// own 72 Hz (90 with the `refresh-90` debug switch), a PC's ordinary 90 Hz.
fn refresh_hz() -> f32 {
    if cfg!(target_os = "android") && !platform::debug_switch("refresh-90") {
        72.0
    } else {
        90.0
    }
}

/// Each eye's image on a Quest, in times the runtime's recommended size
/// (1680×1760 on a Quest 3): sharper at a distance, where the compositor's
/// lens warp would otherwise blur it. 1.2 with foveation is the most that
/// keeps Hexguard's town at 72 Hz with the head leant in, where the frame is
/// bound by its pixels (`docs/quest.md`, "Eye size and detail"). A PC's
/// runtime keeps its own size; `eye-scale-<k>` overrides both.
const QUEST_EYE_SCALE: f32 = 1.2;

// ---------------------------------------------------------------- what the host hears

/// `xr_state`'s answer (`lib.rs`): 0 no session, 1 made, 2 running, 3
/// focused, 4 ended.
#[cfg(windows)]
static STATE: AtomicU32 = AtomicU32::new(0);
/// `xr_status`'s text: what a person should know now.
#[cfg(windows)]
static STATUS: Mutex<String> = Mutex::new(String::new());

#[cfg(windows)]
pub(crate) fn state() -> u32 {
    STATE.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub(crate) fn status() -> String {
    STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn set_status(text: &str) {
    #[cfg(windows)]
    {
        *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = text.to_owned();
    }
    #[cfg(not(windows))]
    let _ = text;
}

fn set_state(state: u32) {
    #[cfg(windows)]
    STATE.store(state, Ordering::Relaxed);
    #[cfg(not(windows))]
    let _ = state;
}

/// The session was made on the module's device (`device.rs`).
pub(crate) fn made() {
    set_state(1);
    set_status("the headset session was made; waiting for the runtime to show it");
}

// ---------------------------------------------------------------- the headset

/// The session and what it draws into, made with the device.
pub(crate) struct Headset {
    /// The real room behind the frame, where the runtime can show it. First,
    /// so that its handles go before the session they belong to.
    passthrough: Option<Passthrough>,
    /// The app's page over the frame (the `page-panel` debug switch).
    panel: Option<Panel>,
    /// The panel is wanted and not made yet.
    panel_wanted: bool,
    /// The panel was given up, which the canvas is yet to hear.
    panel_gone: bool,
    instance: xr::Instance,
    system: xr::SystemId,
    session: xr::Session<xr::Vulkan>,
    waiter: xr::FrameWaiter,
    stream: xr::FrameStream<xr::Vulkan>,
    space: Option<xr::Space>,
    swapchain: Option<Swapchain>,
    /// `xrBeginSession` was called and `xrEndSession` not since.
    running: bool,
    focused: bool,
    exiting: bool,
    /// The last frame had no valid head orientation.
    untracked: bool,
    /// The canvas drawn into the headset: the first the host renders.
    canvas: Option<u32>,
    /// Host clock − headset clock, milliseconds, fixed at the first frame.
    clock_offset: Option<f64>,
    perf: Perf,
    frames: u64,
    refresh: Option<xr::raw::DisplayRefreshRateFB>,
    foveation: Option<Foveation>,
    capture: Capture,
    /// The controllers' actions; None where the runtime refused them.
    controls: Option<crate::controls::Controls>,
    /// The last frame's time on the host's clock: what the next frame's
    /// input is stamped with, so the world's next tick takes it.
    last_frame_ms: Option<f64>,
    /// The canvas refused its input once (logged once).
    refused_input: bool,
    /// The runtime and the headset as they name themselves (a PC's log).
    #[cfg(windows)]
    pub(crate) names: (String, String),
    /// The display rate the runtime last said it shows, Hz.
    #[cfg(windows)]
    refresh_hz: Option<f32>,
    #[cfg(windows)]
    reported_start: bool,
    #[cfg(windows)]
    frame_errors: u8,
}

struct Swapchain {
    handle: xr::Swapchain<xr::Vulkan>,
    /// The `VkImage` of each index.
    images: Vec<u64>,
    /// A `VkFormat`.
    format: u32,
    size: (u32, u32),
    /// The images' usage besides colour attachment, as the module names it.
    usage: u32,
    /// Each image's fragment density map, for fixed foveation; empty where
    /// the swapchain has none.
    maps: Vec<DensityMap>,
}

/// A swapchain image's fragment density map as the runtime lends it
/// (`XrSwapchainImageFoveationVulkanFB`): the `VkImage`, and its size in
/// texels.
#[derive(Clone, Copy)]
struct DensityMap {
    image: u64,
    width: u32,
    height: u32,
}

/// `XR_FB_foveation` and its swapchain update, where the runtime has them.
pub(crate) struct Foveation {
    pub(crate) fov: xr::raw::FoveationFB,
    pub(crate) config: xr::raw::FoveationConfigurationFB,
    pub(crate) update: xr::raw::SwapchainUpdateStateFB,
}

// SAFETY: OpenXR handles are usable from any thread with external
// synchronisation, which the mutex gives.
unsafe impl Send for Headset {}

pub(crate) static HEADSET: Mutex<Option<Headset>> = Mutex::new(None);

impl Headset {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        instance: xr::Instance,
        system: xr::SystemId,
        session: xr::Session<xr::Vulkan>,
        waiter: xr::FrameWaiter,
        stream: xr::FrameStream<xr::Vulkan>,
        refresh: Option<xr::raw::DisplayRefreshRateFB>,
        foveation: Option<Foveation>,
        controls: Option<crate::controls::Controls>,
        passthrough: Option<Passthrough>,
    ) -> Self {
        Self {
            passthrough,
            panel: None,
            panel_wanted: platform::debug_switch("page-panel"),
            panel_gone: false,
            instance,
            system,
            session,
            waiter,
            stream,
            space: None,
            swapchain: None,
            running: false,
            focused: false,
            exiting: false,
            untracked: false,
            canvas: None,
            clock_offset: None,
            perf: Perf::default(),
            frames: 0,
            refresh,
            foveation,
            capture: Capture::default(),
            controls,
            last_frame_ms: None,
            refused_input: false,
            #[cfg(windows)]
            names: Default::default(),
            #[cfg(windows)]
            refresh_hz: None,
            #[cfg(windows)]
            reported_start: false,
            #[cfg(windows)]
            frame_errors: 0,
        }
    }

    /// Handle the runtime's events; whether the session runs.
    fn poll(&mut self, module: &Module) -> xr::Result<()> {
        let mut buffer = xr::EventDataBuffer::new();
        while let Some(event) = self.instance.poll_event(&mut buffer)? {
            use xr::Event;
            match event {
                Event::SessionStateChanged(change) => {
                    let state = change.state();
                    log(false, &format!("session state {state:?}"));
                    // The panel's surface takes pictures only while the
                    // session shows.
                    if let Some(panel) = &mut self.panel {
                        panel.session(matches!(
                            state,
                            xr::SessionState::VISIBLE | xr::SessionState::FOCUSED
                        ));
                    }
                    match state {
                        xr::SessionState::READY => {
                            self.session
                                .begin(xr::ViewConfigurationType::PRIMARY_STEREO)?;
                            self.running = true;
                            set_state(2);
                            set_status("the headset shows the game");
                            self.request_refresh_rate();
                            self.request_levels();
                        }
                        xr::SessionState::STOPPING => {
                            self.session.end()?;
                            self.running = false;
                            set_state(1);
                            set_status("the headset stopped showing the game; it shows it again when the runtime asks");
                        }
                        xr::SessionState::FOCUSED => {
                            self.focused = true;
                            set_state(3);
                            if let Some(id) = self.canvas {
                                module.lifecycle(id, 3);
                            }
                        }
                        xr::SessionState::VISIBLE => {
                            if self.focused {
                                if let Some(id) = self.canvas {
                                    module.lifecycle(id, 2);
                                }
                            }
                            self.focused = false;
                            set_state(2);
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                            self.running = false;
                            self.exiting = true;
                            module.set_headset(false);
                            set_state(4);
                            set_status(if state == xr::SessionState::EXITING {
                                "the headset's runtime closed the session: the game continues in the window; launch VR again to return"
                            } else {
                                "the headset session was lost (disconnected?): the game continues in the window; launch VR again to return"
                            });
                        }
                        _ => {}
                    }
                }
                Event::InstanceLossPending(_) => {
                    self.running = false;
                    self.exiting = true;
                    module.set_headset(false);
                    set_state(4);
                    set_status("the OpenXR runtime is going away: the game continues in the window; launch VR again to return");
                }
                Event::InteractionProfileChanged(_) => {
                    if let Some(controls) = &self.controls {
                        controls.profile_changed(&self.instance, &self.session);
                    }
                }
                // A recenter (the Meta button held): the runtime re-bases
                // LOCAL and LOCAL_FLOOR about the person.
                Event::ReferenceSpaceChangePending(change) => {
                    log(
                        false,
                        &format!(
                            "reference space {:?} changes (a recenter)",
                            change.reference_space_type()
                        ),
                    );
                    if let Some(controls) = &mut self.controls {
                        controls.recentered();
                    }
                }
                Event::PassthroughStateChangedFB(change) => {
                    let kept = (self.passthrough.as_mut())
                        .is_none_or(|room| room.state_changed(change.flags()));
                    if !kept {
                        self.passthrough = None;
                    }
                }
                Event::DisplayRefreshRateChangedFB(change) => {
                    #[cfg(windows)]
                    {
                        self.refresh_hz = Some(change.to_display_refresh_rate());
                    }
                    log(
                        false,
                        &format!(
                            "display {} Hz → {} Hz",
                            change.from_display_refresh_rate(),
                            change.to_display_refresh_rate()
                        ),
                    )
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Ask the runtime for its sustained-high CPU level
    /// (XR_EXT_performance_settings) on a headset of its own. Left to
    /// itself a Quest 3 runs the app at CPU level 2, where a frame's CPU
    /// work runs long about twice a second in a busy scene and the
    /// compositor shows the frame before it again: unseen under a flat sky,
    /// a hitch against the real room behind a passthrough frame. The GPU's
    /// level stays the runtime's: holding it high as well changed nothing
    /// (`docs/quest.md`, "Late frames and the CPU level").
    ///
    /// Two debug switches for A/B measurements: `dynamic-cpu` leaves the
    /// CPU's level to the runtime too, and `fixed-levels` asks for the GPU's
    /// as well (the only request made on a PC).
    fn request_levels(&self) {
        let cpu = cfg!(target_os = "android") && !platform::debug_switch("dynamic-cpu");
        let both = platform::debug_switch("fixed-levels");
        if !(cpu || both) {
            return;
        }
        let Some(perf) = self.instance.exts().ext_performance_settings else {
            log(
                false,
                "levels: the runtime has no XR_EXT_performance_settings; it chooses them",
            );
            return;
        };
        let domains = [
            Some(xr::sys::PerfSettingsDomainEXT::CPU),
            both.then_some(xr::sys::PerfSettingsDomainEXT::GPU),
        ];
        for domain in domains.into_iter().flatten() {
            // SAFETY: the extension's function on this live session.
            let result = unsafe {
                (perf.perf_settings_set_performance_level)(
                    self.session.as_raw(),
                    domain,
                    xr::sys::PerfSettingsLevelEXT::SUSTAINED_HIGH,
                )
            };
            log(
                result.into_raw() < 0,
                &format!("levels: {domain:?} sustained high ({result:?})"),
            );
        }
    }

    fn request_refresh_rate(&mut self) {
        let Some(refresh) = self.refresh else {
            #[cfg(windows)]
            log(
                false,
                "display rate: the runtime offers no XR_FB_display_refresh_rate; it chooses",
            );
            return;
        };
        let mut count = 0u32;
        // SAFETY: the extension's functions on this session.
        unsafe {
            let session = self.session.as_raw();
            if (refresh.enumerate_display_refresh_rates)(
                session,
                0,
                &mut count,
                std::ptr::null_mut(),
            )
            .into_raw()
                < 0
            {
                return;
            }
            let mut rates = vec![0f32; count as usize];
            (refresh.enumerate_display_refresh_rates)(
                session,
                count,
                &mut count,
                rates.as_mut_ptr(),
            );
            let wanted = refresh_hz();
            let rate = if rates.iter().any(|r| (r - wanted).abs() < 0.5) {
                wanted
            } else {
                rates.iter().copied().fold(0.0, f32::max)
            };
            let result = (refresh.request_display_refresh_rate)(session, rate);
            #[cfg(windows)]
            {
                let mut now = 0f32;
                let read = (refresh.get_display_refresh_rate)(session, &mut now);
                if read.into_raw() >= 0 && now > 0.0 {
                    self.refresh_hz = Some(now);
                }
                log(
                    false,
                    &format!(
                        "display rates {rates:?}: asked for {rate} Hz ({result:?}), shows {now} Hz"
                    ),
                );
            }
            #[cfg(target_os = "android")]
            log(
                false,
                &format!("display rates {rates:?}: asked for {rate} Hz ({result:?})"),
            );
        }
    }

    fn space(&mut self) -> xr::Result<&xr::Space> {
        if self.space.is_none() {
            let floor = self
                .session
                .enumerate_reference_spaces()?
                .contains(&xr::ReferenceSpaceType::LOCAL_FLOOR);
            let space = if floor {
                log(false, "reference space LOCAL_FLOOR");
                self.session.create_reference_space(
                    xr::ReferenceSpaceType::LOCAL_FLOOR,
                    xr::Posef::IDENTITY,
                )?
            } else {
                // The floor 1.6 m under where the head started.
                log(
                    false,
                    "reference space LOCAL, the floor 1.6 m under the head",
                );
                self.session.create_reference_space(
                    xr::ReferenceSpaceType::LOCAL,
                    xr::Posef {
                        orientation: xr::Quaternionf::IDENTITY,
                        position: xr::Vector3f {
                            x: 0.0,
                            y: -1.6,
                            z: 0.0,
                        },
                    },
                )?
            };
            self.space = Some(space);
        }
        Ok(self.space.as_ref().unwrap())
    }

    /// Make the page's panel where it is wanted.
    fn make_panel(&mut self, _module: &Module) {
        if !std::mem::take(&mut self.panel_wanted) {
            return;
        }
        #[cfg(target_os = "android")]
        let made = Panel::new(&self.session);
        #[cfg(windows)]
        let made = Panel::new(&self.session, _module);
        match made {
            Ok(panel) => self.panel = Some(panel),
            Err(e) => log(true, &format!("page panel: {e}")),
        }
    }

    fn swapchain(&mut self, module: &Module, id: u32) -> Result<(), String> {
        if self.swapchain.is_some() {
            return Ok(());
        }
        let views = self
            .instance
            .enumerate_view_configuration_views(
                self.system,
                xr::ViewConfigurationType::PRIMARY_STEREO,
            )
            .map_err(|e| format!("views: {e}"))?;
        let view = views.first().ok_or("no views")?;
        let mut size = (
            view.recommended_image_rect_width,
            view.recommended_image_rect_height,
        );
        // `eye-scale-<k>` (a measuring switch, docs/quest.md): eyes of k times
        // the recommended size, to price the resolution against the picture.
        static SCALE: OnceLock<Option<f32>> = OnceLock::new();
        let scale = SCALE.get_or_init(|| {
            platform::debug_switches()
                .split_whitespace()
                .find_map(|w| w.strip_prefix("eye-scale-")?.parse::<f32>().ok())
                .filter(|k| (0.25..=1.5).contains(k))
                .or(cfg!(target_os = "android").then_some(QUEST_EYE_SCALE))
        });
        if let Some(k) = (*scale).filter(|&k| k != 1.0) {
            size = (
                (size.0 as f32 * k).round() as u32,
                (size.1 as f32 * k).round() as u32,
            );
            log(
                false,
                &format!("applied: eye-scale {k}: {}x{}", size.0, size.1),
            );
        }
        let formats = self
            .session
            .enumerate_swapchain_formats()
            .map_err(|e| format!("formats: {e}"))?;
        // The canvas's own format when it is sRGB and offered (its renderer
        // is kept), else sRGB RGBA, else sRGB BGRA.
        let format = module
            .vulkan_format(id)
            .into_iter()
            .chain([R8G8B8A8_SRGB, B8G8R8A8_SRGB])
            .filter(|f| [R8G8B8A8_SRGB, B8G8R8A8_SRGB].contains(f))
            .find(|f| formats.contains(f))
            .ok_or_else(|| format!("no sRGB colour format among {formats:?}"))?;
        let usage_full = xr::SwapchainUsageFlags::COLOR_ATTACHMENT
            | xr::SwapchainUsageFlags::SAMPLED
            | xr::SwapchainUsageFlags::TRANSFER_SRC
            | xr::SwapchainUsageFlags::TRANSFER_DST;
        let info = |usage| xr::SwapchainCreateInfo::<xr::Vulkan> {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: usage,
            format,
            sample_count: 1,
            width: size.0,
            height: size.1,
            face_count: 1,
            array_size: 2,
            mip_count: 1,
        };
        // `swap-color-only` (`xr-debug`): a swapchain only drawn into, as a
        // measurement of what its other usages cost (the eye capture then
        // cannot read it back).
        let color_only = platform::debug_switch("swap-color-only");
        // Fixed foveation (`foveate`): a swapchain whose images each come
        // with a fragment density map (XR_FB_foveation_vulkan), where the
        // module's device draws under one. Refused, it is the plain one.
        let foveated = self.foveation.is_some()
            && self.instance.exts().fb_foveation_vulkan.is_some()
            && module.density_maps();
        let with_maps = foveated.then(|| {
            let (usage, bits) = if color_only {
                (xr::SwapchainUsageFlags::COLOR_ATTACHMENT, 0)
            } else {
                (usage_full, USAGE_ALL)
            };
            let handle = create_foveated(&self.session, &info(usage))?;
            let (images, maps) = images_with_maps(&handle)?;
            Ok::<_, xr::sys::Result>((handle, bits, images, maps))
        });
        let with_maps = match with_maps {
            Some(Ok(made)) => Some(made),
            Some(Err(e)) => {
                log(
                    true,
                    &format!(
                        "foveation: no swapchain with density maps ({e}); frames keep full density"
                    ),
                );
                None
            }
            None => None,
        };
        let (handle, usage, images, maps) = match with_maps {
            Some(made) => made,
            None => {
                let full = if color_only {
                    None
                } else {
                    self.session.create_swapchain(&info(usage_full)).ok()
                };
                let (handle, usage) = match full {
                    Some(handle) => (handle, USAGE_ALL),
                    None => (
                        self.session
                            .create_swapchain(&info(xr::SwapchainUsageFlags::COLOR_ATTACHMENT))
                            .map_err(|e| format!("swapchain: {e}"))?,
                        0,
                    ),
                };
                let images = handle
                    .enumerate_images()
                    .map_err(|e| format!("images: {e}"))?;
                (handle, usage, images, Vec::new())
            }
        };
        log(
            false,
            &format!(
                "swapchain {}×{}×2 {}, {} images, usage {}{}",
                size.0,
                size.1,
                if format == R8G8B8A8_SRGB {
                    "R8G8B8A8_SRGB"
                } else {
                    "B8G8R8A8_SRGB"
                },
                images.len(),
                if usage == USAGE_ALL {
                    "colour+sampled+copy"
                } else {
                    "colour"
                },
                maps.first().map_or(String::new(), |map| format!(
                    ", {} density maps {}×{}",
                    maps.len(),
                    map.width,
                    map.height
                )),
            ),
        );
        self.swapchain = Some(Swapchain {
            handle,
            images,
            format,
            size,
            usage,
            maps,
        });
        self.foveate();
        Ok(())
    }

    /// Fixed foveation on the colour swapchain (`XR_FB_foveation`): HIGH and
    /// dynamic (the runtime lowers the level while the GPU has time to
    /// spare), or the level a debug switch holds (`foveation-low`,
    /// `foveation-medium`, `foveation-high`). On Vulkan the runtime writes
    /// the profile into each image's fragment density map, which the frame's
    /// passes draw under (`docs/quest.md`, "Foveation"); on a swapchain
    /// without maps it is asked for and has no effect.
    fn foveate(&self) {
        let (Some(f), Some(swapchain)) = (self.foveation.as_ref(), self.swapchain.as_ref()) else {
            log(false, "foveation: not offered by the runtime");
            return;
        };
        use xr::sys::{FoveationDynamicFB as Dynamic, FoveationLevelFB as Level};
        let held = [
            ("foveation-low", Level::LOW),
            ("foveation-medium", Level::MEDIUM),
            ("foveation-high", Level::HIGH),
        ]
        .into_iter()
        .find(|(switch, _)| platform::debug_switch(switch));
        let (level, dynamic) = match held {
            Some((_, level)) => (level, Dynamic::DISABLED),
            None => (Level::HIGH, Dynamic::LEVEL_ENABLED),
        };
        // SAFETY: the extensions' functions with valid structures.
        unsafe {
            let level = xr::sys::FoveationLevelProfileCreateInfoFB {
                ty: xr::sys::FoveationLevelProfileCreateInfoFB::TYPE,
                next: std::ptr::null_mut(),
                level,
                vertical_offset: 0.0,
                dynamic,
            };
            let info = xr::sys::FoveationProfileCreateInfoFB {
                ty: xr::sys::FoveationProfileCreateInfoFB::TYPE,
                next: &level as *const _ as *mut _,
            };
            let mut profile = <xr::sys::FoveationProfileFB as xr::sys::Handle>::NULL;
            let made = (f.fov.create_foveation_profile)(self.session.as_raw(), &info, &mut profile);
            if made.into_raw() < 0 {
                log(true, &format!("foveation profile: {made:?}"));
                return;
            }
            let state = xr::sys::SwapchainStateFoveationFB {
                ty: xr::sys::SwapchainStateFoveationFB::TYPE,
                next: std::ptr::null_mut(),
                flags: xr::sys::SwapchainStateFoveationFlagsFB::EMPTY,
                profile,
            };
            let updated = (f.update.update_swapchain)(
                swapchain.handle.as_raw(),
                &state as *const _ as *const _,
            );
            log(
                false,
                &format!(
                    "foveation {:?}, {}: {updated:?}, {}",
                    level.level,
                    if dynamic == Dynamic::LEVEL_ENABLED {
                        "dynamic"
                    } else {
                        "held"
                    },
                    match swapchain.maps.len() {
                        0 => "no density maps (no effect)".to_owned(),
                        n => format!("{n} density maps"),
                    }
                ),
            );
            let _ = (f.fov.destroy_foveation_profile)(profile);
            let _ = &f.config;
        }
    }
}

/// `xrCreateSwapchain` with `XrSwapchainCreateInfoFoveationFB` chained,
/// asking for a fragment density map with each image.
fn create_foveated(
    session: &xr::Session<xr::Vulkan>,
    info: &xr::SwapchainCreateInfo<xr::Vulkan>,
) -> Result<xr::Swapchain<xr::Vulkan>, xr::sys::Result> {
    let foveation = xr::sys::SwapchainCreateInfoFoveationFB {
        ty: xr::sys::SwapchainCreateInfoFoveationFB::TYPE,
        next: std::ptr::null_mut(),
        flags: xr::sys::SwapchainCreateFoveationFlagsFB::FRAGMENT_DENSITY_MAP,
    };
    let info = xr::sys::SwapchainCreateInfo {
        ty: xr::sys::SwapchainCreateInfo::TYPE,
        next: (&raw const foveation).cast(),
        create_flags: info.create_flags,
        usage_flags: info.usage_flags,
        format: i64::from(info.format),
        sample_count: info.sample_count,
        width: info.width,
        height: info.height,
        face_count: info.face_count,
        array_size: info.array_size,
        mip_count: info.mip_count,
    };
    let mut handle = <xr::sys::Swapchain as xr::sys::Handle>::NULL;
    // SAFETY: a live session, and structures valid for the call.
    let result =
        unsafe { (session.instance().fp().create_swapchain)(session.as_raw(), &info, &mut handle) };
    if result.into_raw() < 0 {
        return Err(result);
    }
    // SAFETY: the swapchain just made on this session.
    Ok(unsafe { xr::Swapchain::from_raw(session.clone(), handle) })
}

/// A foveated swapchain's images, and the fragment density map of each
/// (`XrSwapchainImageFoveationVulkanFB`, chained to each image).
fn images_with_maps(
    swapchain: &xr::Swapchain<xr::Vulkan>,
) -> Result<(Vec<u64>, Vec<DensityMap>), xr::sys::Result> {
    let enumerate = swapchain.instance().fp().enumerate_swapchain_images;
    let checked = |result: xr::sys::Result| {
        if result.into_raw() < 0 {
            Err(result)
        } else {
            Ok(())
        }
    };
    let mut count = 0u32;
    // SAFETY: the two-call idiom on a live swapchain; each image's `next`
    // points at its own map structure, which outlives the call.
    unsafe {
        checked(enumerate(
            swapchain.as_raw(),
            0,
            &mut count,
            std::ptr::null_mut(),
        ))?;
        let mut maps = vec![
            xr::sys::SwapchainImageFoveationVulkanFB {
                ty: xr::sys::SwapchainImageFoveationVulkanFB::TYPE,
                next: std::ptr::null_mut(),
                image: 0,
                width: 0,
                height: 0,
            };
            count as usize
        ];
        let mut images: Vec<xr::sys::SwapchainImageVulkanKHR> = maps
            .iter_mut()
            .map(|map| xr::sys::SwapchainImageVulkanKHR {
                ty: xr::sys::SwapchainImageVulkanKHR::TYPE,
                next: (&raw mut *map).cast(),
                image: 0,
            })
            .collect();
        checked(enumerate(
            swapchain.as_raw(),
            count,
            &mut count,
            images.as_mut_ptr().cast(),
        ))?;
        images.truncate(count as usize);
        maps.truncate(count as usize);
        if maps.iter().any(|map| map.image == 0) {
            // A runtime that took the flag and lent no maps.
            return Err(xr::sys::Result::ERROR_FEATURE_UNSUPPORTED);
        }
        Ok((
            images.iter().map(|image| image.image).collect(),
            maps.iter()
                .map(|map| DensityMap {
                    image: map.image,
                    width: map.width,
                    height: map.height,
                })
                .collect(),
        ))
    }
}

/// `VK_FORMAT_R8G8B8A8_SRGB` and `VK_FORMAT_B8G8R8A8_SRGB`.
const R8G8B8A8_SRGB: u32 = 43;
const B8G8R8A8_SRGB: u32 = 50;

/// Eye → clip from an OpenXR view's field of view (0–1 depth).
fn projection(fov: xr::Fovf, near: f32, far: f32) -> [f32; 16] {
    fov_projection(
        [
            fov.angle_left,
            fov.angle_right,
            fov.angle_up,
            fov.angle_down,
        ],
        near,
        far,
    )
}

/// Reference space → eye from an OpenXR view's pose.
fn view(pose: xr::Posef) -> [f32; 16] {
    let (q, p) = (pose.orientation, pose.position);
    pose_view([q.x, q.y, q.z, q.w], [p.x, p.y, p.z])
}

/// Canvas `id`'s frame while a headset session exists: Some(the render
/// result for the host, as `gpu_render`'s: 1 another frame, 0 none), or None
/// to render it as usual (no session, or one that ended).
pub(crate) fn render(module: &Module, id: u32, host_now_ms: f64) -> Option<u32> {
    let mut slot = HEADSET.lock().unwrap_or_else(|e| e.into_inner());
    let headset = slot.as_mut()?;
    if headset.exiting {
        return None;
    }
    #[cfg(target_os = "android")]
    if headset.canvas.is_some_and(|c| c != id) {
        // Not drawn while the headset shows another.
        return Some(0);
    }
    #[cfg(windows)]
    if headset.canvas.is_some_and(|c| c != id) {
        headset.canvas = None;
        headset.last_frame_ms = None;
        headset.refused_input = false;
    }
    if let Err(e) = headset.poll(module) {
        log(true, &format!("events: {e}"));
        #[cfg(windows)]
        return headset.recover_frame_error(module);
    }
    #[cfg(windows)]
    if headset.exiting {
        return None;
    }
    if !headset.running {
        // Not shown until the session runs; rest a little so a host that
        // keeps asking does not spin.
        std::thread::sleep(Duration::from_millis(5));
        return Some(1);
    }
    match frame(headset, module, id, host_now_ms) {
        Ok(()) => {
            #[cfg(windows)]
            {
                headset.frame_errors = 0;
            }
            Some(1)
        }
        Err(e) => {
            log(true, &format!("frame: {e}"));
            #[cfg(windows)]
            return headset.recover_frame_error(module);
            #[cfg(target_os = "android")]
            Some(1)
        }
    }
}

#[cfg(windows)]
impl Headset {
    fn recover_frame_error(&mut self, module: &Module) -> Option<u32> {
        self.frame_errors += 1;
        if self.frame_errors < 3 {
            std::thread::sleep(Duration::from_millis(5));
            return Some(1);
        }
        self.running = false;
        self.exiting = true;
        // Keep the swapchain alive while the GPU module still owns its image views.
        module.set_headset(false);
        set_status("the OpenXR frame loop failed repeatedly; the game continues in the window");
        set_state(4);
        None
    }
}

fn frame(headset: &mut Headset, module: &Module, id: u32, host_now_ms: f64) -> Result<(), String> {
    let waited = Instant::now();
    let state = headset.waiter.wait().map_err(|e| format!("wait: {e}"))?;
    let wait_ms = waited.elapsed().as_secs_f64() * 1e3;
    let started = Instant::now();
    headset.capture.poll();
    headset.stream.begin().map_err(|e| format!("begin: {e}"))?;
    let time = state.predicted_display_time;
    if !state.should_render {
        headset
            .stream
            .end(time, xr::EnvironmentBlendMode::OPAQUE, &[])
            .map_err(|e| format!("end: {e}"))?;
        headset.perf.frame(wait_ms, 0.0, 0.0, false, None);
        return Ok(());
    }
    if let Err(e) = headset.swapchain(module, id) {
        let _ = headset
            .stream
            .end(time, xr::EnvironmentBlendMode::OPAQUE, &[]);
        return Err(e);
    }
    headset.space().map_err(|e| format!("space: {e}"))?;
    headset.make_panel(module);
    let space = headset.space.as_ref().unwrap();
    let (located, mut views) = headset
        .session
        .locate_views(xr::ViewConfigurationType::PRIMARY_STEREO, time, space)
        .map_err(|e| format!("views: {e}"))?;
    if views.len() < 2 {
        let _ = headset
            .stream
            .end(time, xr::EnvironmentBlendMode::OPAQUE, &[]);
        return Err(format!("{} views", views.len()));
    }
    // A capture from a fixed pose: both eyes look at the stage from it, for
    // this frame only, whether or not anyone wears the headset.
    let capture = headset.capture.pending.take();
    let held = headset.capture.hold;
    let fixed = capture.and_then(|c| c.pose).or(held).map(|pose| {
        let focus = module.xr_focus(id).unwrap_or([0.0, 1.0, -0.8]);
        for (view, (q, p)) in views.iter_mut().zip(pose.eyes(focus)) {
            view.pose = xr::Posef {
                orientation: xr::Quaternionf {
                    x: q[0],
                    y: q[1],
                    z: q[2],
                    w: q[3],
                },
                position: xr::Vector3f {
                    x: p[0],
                    y: p[1],
                    z: p[2],
                },
            };
            let f = view.fov;
            if [f.angle_left, f.angle_right, f.angle_up, f.angle_down]
                .iter()
                .all(|a| *a == 0.0)
            {
                let a = 45f32.to_radians();
                view.fov = xr::Fovf {
                    angle_left: -a,
                    angle_right: a,
                    angle_up: a,
                    angle_down: -a,
                };
            }
        }
        let focus = pose.focus.unwrap_or(focus);
        format!(
            "{} pose {:.2} m, {:.0}° down, {:.0}° turned, looking at {focus:?}",
            if pose.focus.is_some() {
                "look"
            } else {
                "stage"
            },
            pose.distance,
            pose.pitch_deg,
            pose.yaw_deg
        )
    });
    // Tracking lost (a headset nobody wears, a dark room): the compositor
    // refuses a layer without a valid orientation, so the frame shows
    // nothing and the world waits.
    if fixed.is_none() && !located.contains(xr::ViewStateFlags::ORIENTATION_VALID) {
        // A capture of the tracked head waits for tracking.
        headset.capture.pending = capture;
        headset
            .stream
            .end(time, xr::EnvironmentBlendMode::OPAQUE, &[])
            .map_err(|e| format!("end: {e}"))?;
        if !headset.untracked {
            log(
                true,
                "tracking lost: frames show nothing until the head is tracked again",
            );
        }
        headset.untracked = true;
        headset.perf.frame(wait_ms, 0.0, 0.0, false, None);
        return Ok(());
    }
    if std::mem::take(&mut headset.untracked) {
        log(false, "tracking again");
    }
    let swapchain = headset.swapchain.as_mut().unwrap();
    let image = swapchain
        .handle
        .acquire_image()
        .map_err(|e| format!("acquire: {e}"))?;
    swapchain
        .handle
        .wait_image(xr::Duration::INFINITE)
        .map_err(|e| format!("wait image: {e}"))?;
    let target = StereoTarget {
        image: swapchain.images[image as usize],
        format: swapchain.format,
        width: swapchain.size.0,
        height: swapchain.size.1,
        usage: swapchain.usage,
        views: [view(views[0].pose), view(views[1].pose)],
        projections: [
            projection(views[0].fov, NEAR, FAR),
            projection(views[1].fov, NEAR, FAR),
        ],
        passthrough: u32::from(headset.passthrough.is_some()),
        window_count: 0,
        windows: [[[0.0; 3]; 4]; WINDOWS],
        density_map: (swapchain.maps.get(image as usize)).map_or(0, |map| map.image),
        density_width: (swapchain.maps.get(image as usize)).map_or(0, |map| map.width),
        density_height: (swapchain.maps.get(image as usize)).map_or(0, |map| map.height),
    };
    // The world's clock: the frame's predicted display time on the host's.
    let xr_ms = time.as_nanos() as f64 / 1e6;
    let offset = *headset.clock_offset.get_or_insert_with(|| {
        let offset = host_now_ms - xr_ms;
        log(false, &format!("clocks: host − headset = {offset:.1} ms"));
        if offset.abs() < 1000.0 {
            0.0
        } else {
            offset
        }
    });
    if headset.canvas.is_none() {
        log(false, &format!("canvas {id} draws in the headset"));
        headset.canvas = Some(id);
        #[cfg(windows)]
        {
            module.lifecycle(id, 1);
            module.lifecycle(id, if headset.focused { 3 } else { 2 });
        }
    }
    // The controllers, before the world advances to this frame: stamped at
    // the last frame's time, so the next tick takes them rather than the one
    // whose window holds this frame's display time.
    let now_ms = xr_ms + offset;
    if let Some(controls) = headset.controls.as_mut() {
        controls.passthrough(headset.passthrough.is_some());
        let at_ms = headset.last_frame_ms.unwrap_or(now_ms).min(now_ms);
        let panel = headset.panel.as_mut();
        let (input, messages) = controls.frame(
            &headset.session,
            space,
            time,
            platform::files_dir,
            |_input| {
                if let Some(panel) = panel {
                    panel.point(_input);
                }
            },
        );
        let mut delivered =
            input.map_or(Ok(()), |input| module.input_xr(id, &input.floats(), at_ms));
        for text in messages {
            delivered = delivered.and(module.message(id, &text, at_ms));
        }
        // Once the canvas has drawn, so that its world is there to hear it.
        if headset.frames > 0 {
            let news = match headset.panel.as_mut() {
                Some(panel) => panel.announce(),
                None => std::mem::take(&mut headset.panel_gone).then_some(Panel::GONE),
            };
            if let Some(text) = news {
                delivered = delivered.and(module.message(id, text, at_ms));
            }
        }
        if let Err(e) = delivered {
            if !std::mem::replace(&mut headset.refused_input, true) {
                log(
                    true,
                    &format!("controllers: canvas {id} refused its input: {e}"),
                );
            }
        }
    }
    headset.last_frame_ms = Some(now_ms);
    // The panels that stand under the frame, where the hands put them this
    // frame: the canvas leaves their windows clear.
    let mut target = target;
    if let Some(panel) = headset.panel.as_ref() {
        let windows = panel.windows();
        target.window_count = windows.len().min(WINDOWS) as u32;
        for (to, from) in target.windows.iter_mut().zip(windows) {
            *to = from;
        }
    }
    let encode = Instant::now();
    // The module hands the image back in COLOR_ATTACHMENT_OPTIMAL.
    let drawn = module.render_stereo(id, &target, now_ms);
    let encode_ms = encode.elapsed().as_secs_f64() * 1e3;
    // What the frame asked the controllers to feel, played now.
    if let Some(controls) = headset.controls.as_ref() {
        for request in module.xr_haptics(id) {
            if match headset.panel.as_mut() {
                Some(panel) => panel.asked(&request),
                // A canvas yet to hear that its panel was given up.
                None => Place::parse(&request).is_some(),
            } {
                continue;
            }
            controls.vibrate(&headset.session, &request);
        }
    }
    // The panels between what the world's last two ticks asked, as far as
    // the frame drew the world between them.
    let between = module.xr_tween(id);
    if let Some(panel) = headset.panel.as_mut() {
        panel.tween(between);
    }
    if capture.is_some() && drawn.is_ok() {
        let what = fixed.as_deref().unwrap_or("the tracked head");
        headset.capture.take(module, swapchain.size, what);
    }
    swapchain
        .handle
        .release_image()
        .map_err(|e| format!("release: {e}"))?;
    if let Err(why) = drawn {
        let _ = headset
            .stream
            .end(time, xr::EnvironmentBlendMode::OPAQUE, &[]);
        return Err(format!("canvas {id}: {why}"));
    }
    let (w, h) = swapchain.size;
    let rect = xr::Rect2Di {
        offset: xr::Offset2Di { x: 0, y: 0 },
        extent: xr::Extent2Di {
            width: w as i32,
            height: h as i32,
        },
    };
    let projection_views = [0, 1].map(|i| {
        xr::CompositionLayerProjectionView::new()
            .pose(views[i].pose)
            .fov(views[i].fov)
            .sub_image(
                xr::SwapchainSubImage::new()
                    .swapchain(&swapchain.handle)
                    .image_array_index(i as u32)
                    .image_rect(rect),
            )
    });
    // The room behind the frame, when the canvas drew this one to stand over
    // it: its alpha is its coverage, over premultiplied colour, so the layer
    // blends by it (and is not marked unpremultiplied).
    let wanted = headset.passthrough.is_some() && module.xr_passthrough(id);
    let framed = (headset.passthrough.as_mut()).map(|room| room.frame(&headset.session, wanted));
    let room = match framed {
        Some(Ok(room)) => room,
        Some(Err(e)) => {
            log(
                true,
                &format!("passthrough: {e}; frames are opaque from here"),
            );
            headset.passthrough = None;
            Room::None
        }
        None => Room::None,
    };
    // The canvas left clear the windows of the panels under it: its alpha is
    // its coverage there, and one elsewhere.
    let windowed = target.window_count > 0 && module.xr_windows(id);
    let mut layer = xr::CompositionLayerProjection::new()
        .space(space)
        .views(&projection_views);
    if !matches!(room, Room::None) || windowed {
        layer = layer.layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA);
    }
    if let Some(panel) = headset.panel.as_mut() {
        let (left, right) = (views[0].pose.position, views[1].pose.position);
        panel.seen([left.x + right.x, left.y + right.y, left.z + right.z].map(|sum| sum / 2.0));
    }
    let [under, over] = (headset.panel.as_ref())
        .map_or_else(Default::default, |panel| panel.layers(space, windowed));
    // Back to front: the room, the panels under the frame, the frame, and
    // the panels over it.
    let mut layers: Vec<&xr::CompositionLayerBase<xr::Vulkan>> = Vec::with_capacity(3);
    if let Room::Under(under) = &room {
        // SAFETY: a passthrough layer's structure, alive until the frame ends.
        layers.push(unsafe { passthrough::as_layer(under) });
    }
    for panel in &under {
        layers.push(panel);
    }
    layers.push(&layer);
    for panel in &over {
        layers.push(panel);
    }
    let blend = match room {
        Room::Blend => xr::EnvironmentBlendMode::ALPHA_BLEND,
        _ => xr::EnvironmentBlendMode::OPAQUE,
    };
    let ended = headset.stream.end(time, blend, &layers);
    // The page's next picture, drawn as this frame is handed over: drawn at any
    // moment, it would now and then be on the GPU as a frame is due.
    if headset.panel.is_some() {
        crate::page::frame();
    }
    // A frame the runtime refuses with the panel is ended again without it:
    // the frame shows, and whether the panel is why is known.
    let ended = if let (false, Err(with)) = (under.is_empty() && over.is_empty(), ended) {
        // The frame alone, over the room: opaque where it left windows.
        let mut alone = xr::CompositionLayerProjection::new()
            .space(space)
            .views(&projection_views);
        if !matches!(room, Room::None) {
            alone = alone.layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA);
        }
        layers.clear();
        if let Room::Under(under) = &room {
            // SAFETY: as above.
            layers.push(unsafe { passthrough::as_layer(under) });
        }
        layers.push(&alone);
        let without = headset.stream.end(time, blend, &layers);
        if let Some(panel) = headset.panel.as_mut() {
            let kept = panel.refused();
            log(
                true,
                &format!(
                    "page panel: the runtime refused a frame with it ({with}), at {}{}",
                    panel.shows(),
                    if kept {
                        ""
                    } else {
                        "; it is given up, and the canvas told"
                    }
                ),
            );
            if !kept {
                headset.panel = None;
                headset.panel_gone = true;
            }
        }
        // Refused without the panel too, the room behind it may not be why: it
        // is kept for the next frame to tell.
        without.map_err(|e| format!("end: {e}"))?;
        Ok(())
    } else {
        ended
    };
    if let Err(e) = ended {
        if !matches!(room, Room::None) {
            // A runtime that offers the room and refuses a frame over it.
            log(
                true,
                "passthrough: the runtime refused a frame over the room; frames are opaque from here",
            );
            headset.passthrough = None;
        }
        return Err(format!("end: {e}"));
    }
    headset.frames += 1;
    let cpu_ms = started.elapsed().as_secs_f64() * 1e3;
    let mode = module.xr_stereo_mode(id);
    if headset.frames == 1 {
        log(false, "first frame submitted");
    }
    #[cfg(windows)]
    if !headset.reported_start && mode != "unknown" {
        // What a test reads first (`docs/quest.md`, "PC VR on Windows"): the
        // backend, the runtime and headset, the eye size, the display rate
        // and how the stereo frame drew (its samples last, `…-4x`).
        let (runtime, system) = &headset.names;
        let refresh = headset
            .refresh_hz
            .map_or_else(|| "the runtime's".to_owned(), |hz| format!("{hz:.0} Hz"));
        let line = format!(
            "PC VR: Vulkan via {runtime}, headset {system}, eyes {w}x{h} (2 layers), display {refresh}, stereo {mode}",
        );
        log(false, &line);
        set_status(&line);
        headset.reported_start = true;
    }
    headset
        .perf
        .frame(wait_ms, cpu_ms, encode_ms, true, Some(mode));
    Ok(())
}

/// The page's new picture from the Windows host (`xr_page_picture`), into the
/// panel where there is one.
#[cfg(windows)]
pub(crate) fn page_picture(
    pixels: &[u8],
    size: (u32, u32),
    stride: u32,
    straight: bool,
) -> Result<(), String> {
    let module = crate::module::get().ok_or("no GPU module")?;
    let mut headset = HEADSET.lock().unwrap_or_else(|e| e.into_inner());
    match headset.as_mut().and_then(|h| h.panel.as_mut()) {
        Some(panel) => panel.picture(module, pixels, size, stride, straight),
        None => Ok(()),
    }
}

/// The page's next image for the Windows host to paint into
/// (`xr_page_target`), where a panel shows.
#[cfg(windows)]
pub(crate) fn page_target() -> Result<Option<crate::panel::PageTarget>, String> {
    let mut headset = HEADSET.lock().unwrap_or_else(|e| e.into_inner());
    match headset.as_mut().and_then(|h| h.panel.as_mut()) {
        Some(panel) => panel.target(),
        None => Ok(None),
    }
}

/// The Windows host is done with the image [`page_target`] lent it
/// (`xr_page_filled`), and whether it painted it.
#[cfg(windows)]
pub(crate) fn page_filled(painted: bool) -> Result<(), String> {
    let mut headset = HEADSET.lock().unwrap_or_else(|e| e.into_inner());
    match headset.as_mut().and_then(|h| h.panel.as_mut()) {
        Some(panel) => panel.filled(painted),
        None => Ok(()),
    }
}

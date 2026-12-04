//! The real room behind the frame (`docs/quest.md`, "Passthrough"). A canvas
//! asks for it frame by frame (`gpu_xr_passthrough`): it then draws no sky and
//! stores its coverage in alpha, and the compositor shows the headset's
//! cameras wherever the frame left the alpha open.
//!
//! Two routes, the first the runtime has:
//!
//! - `XR_FB_passthrough` (a Quest): a passthrough layer submitted under the
//!   projection layer. The feature and its layer are made at the first frame
//!   that asks, and paused (the cameras' processing stops) once frames have
//!   stopped asking for [`IDLE_FRAMES`].
//! - The `ALPHA_BLEND` environment blend mode, which is core OpenXR: the
//!   runtime blends the frame over the room by its alpha.
//!
//! A runtime with neither keeps every frame opaque, and the canvas is told
//! so (`StereoTarget::passthrough`, `XrInput::passthrough`).

use crate::platform::{self, log};
use openxr as xr;
use xr::sys::{self, Handle as _};

/// Opaque frames after which a running `XR_FB_passthrough` is paused: two
/// seconds at 72 Hz, so a setting flicked off and on does not stop and start
/// the cameras.
const IDLE_FRAMES: u32 = 144;

/// How the session shows the room.
enum Route {
    /// `XR_FB_passthrough`'s functions, and the feature and its layer once a
    /// frame has asked.
    Layer {
        fp: xr::raw::PassthroughFB,
        made: Option<Made>,
    },
    /// The runtime's `ALPHA_BLEND` environment blend mode.
    Blend,
}

/// A passthrough feature and its one full-view layer.
struct Made {
    feature: sys::PassthroughFB,
    layer: sys::PassthroughLayerFB,
    /// Started and resumed: the layer shows the cameras.
    running: bool,
}

/// What one frame submits for the room.
pub(crate) enum Room {
    /// Nothing: the frame is opaque.
    None,
    /// This layer under the projection layer, which blends over it.
    Under(sys::CompositionLayerPassthroughFB),
    /// The frame's own alpha, under the `ALPHA_BLEND` environment blend mode.
    Blend,
}

/// The session's passthrough, where the runtime has one.
pub(crate) struct Passthrough {
    route: Route,
    /// Frames since one asked for the room, while it shows.
    idle: u32,
    /// The room showed on the last frame (the log says when it changes).
    shown: bool,
}

impl Passthrough {
    /// The runtime's passthrough for `system`, or None where it has none (or
    /// the `no-passthrough` debug switch says to do without).
    pub(crate) fn find(instance: &xr::Instance, system: xr::SystemId) -> Option<Self> {
        if platform::debug_switch("no-passthrough") {
            log(false, "applied: no-passthrough: every frame is opaque");
            return None;
        }
        let route = if let Some(fp) = instance
            .exts()
            .fb_passthrough
            .filter(|_| system_supports(instance, system))
        {
            log(
                false,
                "passthrough: XR_FB_passthrough, a layer under the frame",
            );
            Route::Layer { fp, made: None }
        } else if instance
            .enumerate_environment_blend_modes(system, xr::ViewConfigurationType::PRIMARY_STEREO)
            .is_ok_and(|modes| modes.contains(&xr::EnvironmentBlendMode::ALPHA_BLEND))
        {
            log(
                false,
                "passthrough: the runtime's ALPHA_BLEND environment blend mode",
            );
            Route::Blend
        } else {
            log(
                false,
                "passthrough: none (no XR_FB_passthrough, no ALPHA_BLEND blend mode); frames are opaque",
            );
            return None;
        };
        Some(Self {
            route,
            idle: 0,
            shown: false,
        })
    }

    /// One frame: `wanted` when the canvas drew it to stand over the room.
    /// Starts the cameras at the first frame that asks, pauses them when
    /// frames have stopped asking, and says what this frame submits. Err
    /// when the runtime refused: the session has no passthrough from then on.
    pub(crate) fn frame<G>(
        &mut self,
        session: &xr::Session<G>,
        wanted: bool,
    ) -> Result<Room, String> {
        if wanted {
            self.idle = 0;
        } else {
            self.idle = self.idle.saturating_add(1);
        }
        let room = match &mut self.route {
            Route::Blend if wanted => Room::Blend,
            Route::Blend => Room::None,
            Route::Layer { fp, made } => {
                if wanted {
                    let made = match made {
                        Some(made) => made,
                        None => made.insert(Made::new(fp, session)?),
                    };
                    made.run(fp, true)?;
                    Room::Under(sys::CompositionLayerPassthroughFB {
                        ty: sys::CompositionLayerPassthroughFB::TYPE,
                        next: std::ptr::null(),
                        flags: xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA,
                        space: sys::Space::NULL,
                        layer_handle: made.layer,
                    })
                } else {
                    if self.idle == IDLE_FRAMES {
                        if let Some(made) = made {
                            made.run(fp, false)?;
                            log(false, "passthrough: paused (no frame has asked for it)");
                        }
                    }
                    Room::None
                }
            }
        };
        let shown = !matches!(room, Room::None);
        if std::mem::replace(&mut self.shown, shown) != shown {
            log(
                false,
                if shown {
                    "passthrough: the room shows behind the frame"
                } else {
                    "passthrough: off, frames are opaque"
                },
            );
        }
        Ok(room)
    }

    /// The runtime's `XrEventDataPassthroughStateChangedFB`: whether the
    /// session still has passthrough. After `REINIT_REQUIRED` the feature and
    /// its layer are made again at the next frame that asks.
    pub(crate) fn state_changed(&mut self, flags: xr::PassthroughStateChangedFlagsFB) -> bool {
        use xr::PassthroughStateChangedFlagsFB as F;
        log(
            flags.intersects(F::NON_RECOVERABLE_ERROR | F::RECOVERABLE_ERROR),
            &format!("passthrough: the runtime says {flags:?}"),
        );
        if flags.contains(F::NON_RECOVERABLE_ERROR) {
            return false;
        }
        if flags.contains(F::REINIT_REQUIRED) {
            if let Route::Layer { fp, made } = &mut self.route {
                if let Some(made) = made.take() {
                    made.destroy(fp);
                }
            }
        }
        true
    }
}

impl Drop for Passthrough {
    fn drop(&mut self) {
        if let Route::Layer { fp, made } = &mut self.route {
            if let Some(made) = made.take() {
                made.destroy(fp);
            }
        }
    }
}

impl Made {
    /// The feature and a layer of the whole view, both paused. (The openxr
    /// crate's `Passthrough::start` pauses, in 0.22, and keeps its handle to
    /// itself: these are the extension's own functions.)
    fn new<G>(fp: &xr::raw::PassthroughFB, session: &xr::Session<G>) -> Result<Self, String> {
        let mut feature = sys::PassthroughFB::NULL;
        let info = sys::PassthroughCreateInfoFB {
            ty: sys::PassthroughCreateInfoFB::TYPE,
            next: std::ptr::null(),
            flags: xr::PassthroughFlagsFB::EMPTY,
        };
        // SAFETY: the extension's function on this live session, with a
        // valid structure and out handle.
        check("create", unsafe {
            (fp.create_passthrough)(session.as_raw(), &info, &mut feature)
        })?;
        let mut layer = sys::PassthroughLayerFB::NULL;
        let info = sys::PassthroughLayerCreateInfoFB {
            ty: sys::PassthroughLayerCreateInfoFB::TYPE,
            next: std::ptr::null(),
            passthrough: feature,
            flags: xr::PassthroughFlagsFB::EMPTY,
            purpose: sys::PassthroughLayerPurposeFB::RECONSTRUCTION,
        };
        // SAFETY: as above, for the feature just made.
        let made = check("create layer", unsafe {
            (fp.create_passthrough_layer)(session.as_raw(), &info, &mut layer)
        });
        if let Err(e) = made {
            // SAFETY: the feature made above, used nowhere else.
            unsafe { (fp.destroy_passthrough)(feature) };
            return Err(e);
        }
        Ok(Self {
            feature,
            layer,
            running: false,
        })
    }

    /// Start the feature and resume its layer (`on`), or pause both.
    fn run(&mut self, fp: &xr::raw::PassthroughFB, on: bool) -> Result<(), String> {
        if self.running == on {
            return Ok(());
        }
        // SAFETY: the extension's functions on handles this owns.
        unsafe {
            if on {
                check("start", (fp.passthrough_start)(self.feature))?;
                check("resume layer", (fp.passthrough_layer_resume)(self.layer))?;
            } else {
                check("pause layer", (fp.passthrough_layer_pause)(self.layer))?;
                check("pause", (fp.passthrough_pause)(self.feature))?;
            }
        }
        self.running = on;
        Ok(())
    }

    fn destroy(self, fp: &xr::raw::PassthroughFB) {
        // SAFETY: handles this owns, the layer before its feature; neither
        // is used again.
        unsafe {
            (fp.destroy_passthrough_layer)(self.layer);
            (fp.destroy_passthrough)(self.feature);
        }
    }
}

/// An extension call's result, as an error naming the call.
fn check(what: &str, result: sys::Result) -> Result<(), String> {
    if result.into_raw() < 0 {
        Err(format!("XR_FB_passthrough {what}: {result:?}"))
    } else {
        Ok(())
    }
}

/// `XrSystemPassthroughPropertiesFB::supportsPassthrough`: the extension can
/// be present on a headset without the cameras for it.
fn system_supports(instance: &xr::Instance, system: xr::SystemId) -> bool {
    let mut passthrough = sys::SystemPassthroughPropertiesFB {
        ty: sys::SystemPassthroughPropertiesFB::TYPE,
        next: std::ptr::null(),
        supports_passthrough: sys::FALSE,
    };
    // SAFETY: zeroes are valid for every field of this plain C structure.
    let mut properties = sys::SystemProperties {
        ty: sys::SystemProperties::TYPE,
        next: (&mut passthrough as *mut sys::SystemPassthroughPropertiesFB).cast(),
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: the instance's own function, with a chain of two valid
    // structures that outlive the call.
    let got = unsafe {
        (instance.fp().get_system_properties)(instance.as_raw(), system, &mut properties)
    };
    got.into_raw() >= 0 && passthrough.supports_passthrough != sys::FALSE
}

/// A raw composition layer as the frame's end takes it.
///
/// # Safety
/// `layer` starts as every composition layer does (`XrCompositionLayerBaseHeader`)
/// and is valid for the frame it is submitted with.
pub(crate) unsafe fn as_layer<G: xr::Graphics>(
    layer: &sys::CompositionLayerPassthroughFB,
) -> &xr::CompositionLayerBase<'_, G> {
    // SAFETY: `CompositionLayerBase` is a transparent wrapper of the base
    // header, which this structure begins with (the caller's contract).
    unsafe { &*(layer as *const sys::CompositionLayerPassthroughFB).cast() }
}

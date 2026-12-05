//! The app's page in the headset (`docs/quest.md`, "The page on a panel"): a
//! quad layer over the frame, whose picture Android draws into the surface
//! `XR_KHR_android_surface_swapchain` gives (`Immersive.kt`).

use crate::java;
use crate::platform::log;
use crate::pointer::{Face, Place, Point, Pointer};
use crate::script::XrInput;
use openxr as xr;
use xr::sys::{self, Handle as _};

/// The page's size, pixels: 1280 by 720 CSS pixels on a Quest 3, at [`SHARP`]
/// times its display's density. The headset's own window (4128x2208 at that
/// density) would make text far too small to read on a panel.
const PAGE: (i32, i32) = (3200, 1800);

/// The page's density, in the display's. At 2 a panel 1.5 m wide and as far
/// away has 60 of the page's pixels a degree, and one 23 cm wide at arm's
/// length 50, where a Quest 3 shows 25. The compositor then takes the page
/// down to the display and never up, which keeps small text sharp
/// (<https://developers.meta.com/horizon/documentation/native/android/os-compositor-layers/>).
/// Measured on a Quest 3: at 1 the same text is soft, and 2.5 shows no more.
const SHARP: f32 = 2.0;

/// A Quest 3's display where it is densest, pixels a radian (25 a degree).
const DISPLAY: f32 = 1432.0;

/// The page's pixels to one of the display's past which the compositor is
/// asked to supersample, and those at which it is asked no longer. Up to two
/// to one its own filter takes every pixel in and is the sharper; past that
/// it skips some, and edges break up (measured on a Quest 3).
const DOWN: [f32; 2] = [2.2, 1.9];

/// The frames a panel taken away is still submitted. Android leaves its surface
/// clear, and the runtime takes that picture only from a surface it shows:
/// else the panel would come back with the old one.
const LINGERS: u8 = 4;

/// The frames the runtime may refuse with the panel before the panel is given
/// up: a refusal or two may be the moment's, and more are the panel's.
const REFUSALS: u32 = 3;

/// What the canvas hears once its page is on a panel. It answers where it wants
/// it ([`Place::parse`]; `exact_gpu::haptics::XR_PREFIX`).
const HERE: &str = r#"exact:xr {"page":true}"#;

pub(crate) struct Panel {
    swapchain: xr::Swapchain<xr::Vulkan>,
    /// What asks the compositor to supersample the panel, where a layer can
    /// (`XR_FB_composition_layer_settings`), and whether this frame's does.
    supersampling: Option<sys::CompositionLayerSettingsFB>,
    supersampled: bool,
    pointer: Pointer,
    /// What the page was last told.
    point: Option<Point>,
    /// Where the canvas wants the page, if anywhere.
    place: Option<Place>,
    /// What this frame shows: where it was as the frame began, or was last
    /// ([`LINGERS`]), and the panel there.
    placed: Option<Place>,
    lingers: u8,
    pub(crate) face: Face,
    /// The session shows.
    visible: bool,
    announced: bool,
    /// The frames the runtime refused with the panel.
    refused: u32,
}

impl Panel {
    /// What the canvas hears when the panel is given up: its page shows
    /// nowhere, so the menus are the canvas's own to draw.
    pub(crate) const GONE: &'static str = r#"exact:xr {"page":false}"#;

    /// The panel, with Android drawing the page into it from now on.
    pub(crate) fn new(session: &xr::Session<xr::Vulkan>) -> Result<Self, String> {
        let exts = session.instance().exts();
        let Some(fp) = exts.khr_android_surface_swapchain else {
            return Err("the runtime has no XR_KHR_android_surface_swapchain".into());
        };
        // The extension requires zero for the members left out of the size
        // and usage.
        let info = sys::SwapchainCreateInfo {
            ty: sys::SwapchainCreateInfo::TYPE,
            next: std::ptr::null(),
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format: 0,
            sample_count: 0,
            width: PAGE.0 as u32,
            height: PAGE.1 as u32,
            face_count: 0,
            array_size: 0,
            mip_count: 0,
        };
        let mut handle = sys::Swapchain::NULL;
        let mut surface = std::ptr::null_mut();
        // The runtime may answer with a local reference, so the thread stays
        // attached until Java has the surface.
        let _attached = java::attach()?;
        // SAFETY: the extension's function on this live session, with a valid
        // structure and out pointers.
        let made = unsafe {
            (fp.create_swapchain_android_surface)(
                session.as_raw(),
                &info,
                &mut handle,
                &mut surface,
            )
        };
        if made.into_raw() < 0 {
            return Err(format!("surface swapchain: {made:?}"));
        }
        // SAFETY: the swapchain just made on this session, owned here alone.
        let swapchain = unsafe { xr::Swapchain::from_raw(session.clone(), handle) };
        // SAFETY: the `android.view.Surface` the runtime just answered with.
        unsafe { java::draw_page(surface.cast(), PAGE, SHARP) }?;
        let supersampling =
            exts.fb_composition_layer_settings
                .map(|_| sys::CompositionLayerSettingsFB {
                    ty: sys::CompositionLayerSettingsFB::TYPE,
                    next: std::ptr::null(),
                    layer_flags: sys::CompositionLayerSettingsFlagsFB::NORMAL_SUPER_SAMPLING,
                });
        log(
            false,
            &format!(
                "page panel: {}x{} on a quad layer{}",
                PAGE.0,
                PAGE.1,
                if supersampling.is_some() {
                    ", supersampled where it is far"
                } else {
                    ""
                },
            ),
        );
        let panel = Self {
            swapchain,
            supersampling,
            supersampled: false,
            pointer: Pointer::default(),
            point: None,
            place: Some(Place::default()),
            placed: None,
            lingers: 0,
            face: Place::default().face(PAGE, &XrInput::default()),
            visible: true,
            announced: false,
            refused: 0,
        };
        panel.draws();
        Ok(panel)
    }

    /// What to tell the canvas, once: its page is on a panel.
    pub(crate) fn announce(&mut self) -> Option<&'static str> {
        (!std::mem::replace(&mut self.announced, true)).then_some(HERE)
    }

    /// The canvas's `request`, when it is about the page.
    pub(crate) fn asked(&mut self, request: &str) -> bool {
        let Some(place) = Place::parse(request) else {
            return false;
        };
        let was = std::mem::replace(&mut self.place, place);
        if was.map(|p| p.hand) != place.map(|p| p.hand) {
            self.pointer = Pointer::default();
        }
        let part = |place: Option<Place>| place.map(|p| p.rect(PAGE));
        if part(was) != part(place) {
            self.draws();
        }
        true
    }

    /// Whether the session shows.
    pub(crate) fn session(&mut self, visible: bool) {
        self.visible = visible;
        self.draws();
    }

    /// Android draws what the panel shows of the page, and no more.
    fn draws(&self) {
        let place = self.place.filter(|_| self.visible);
        java::page_shows(place.map(|place| place.rect(PAGE)));
    }

    /// The runtime refused a frame with the panel. False once it has refused
    /// [`REFUSALS`]: the panel is to go.
    pub(crate) fn refused(&mut self) -> bool {
        self.refused += 1;
        self.refused < REFUSALS
    }

    /// The panel is seen from `eye` this frame: how far the compositor takes
    /// the page down there says whether it is asked to supersample ([`DOWN`]).
    pub(crate) fn seen(&mut self, eye: [f32; 3]) {
        let Some(place) = self.placed else {
            return;
        };
        let away = [0, 1, 2].map(|i| eye[i] - self.face.middle[i]);
        let far = away.iter().map(|d| d * d).sum::<f32>().sqrt();
        let down = PAGE.0 as f32 * place.part[0] / self.face.size[0] * far / DISPLAY;
        self.supersampled = down > DOWN[usize::from(self.supersampled)];
    }

    /// The hands as a finger on the page. `input` keeps what is the canvas's.
    pub(crate) fn point(&mut self, input: &mut XrInput) {
        if self.place.is_some() {
            (self.placed, self.lingers) = (self.place, LINGERS);
        } else if self.lingers == 0 {
            self.placed = None;
        } else {
            self.lingers -= 1;
        }
        let Place { from, part, .. } = self.place.unwrap_or_default();
        let point = self.place.and_then(|place| {
            self.face = place.face(PAGE, input);
            self.pointer.frame(&self.face, input)
        });
        if point == self.point {
            return;
        }
        self.point = point;
        java::page_point(point.map(|p| {
            let at = [
                (from[0] + p.at[0] * part[0]) * PAGE.0 as f32,
                (from[1] + p.at[1] * part[1]) * PAGE.1 as f32,
            ];
            (at, p.pressed, p.push)
        }));
    }

    /// The panel as this frame's layer, where the canvas wants it. Android's
    /// pictures are premultiplied.
    pub(crate) fn layer<'a>(
        &'a self,
        space: &'a xr::Space,
    ) -> Option<xr::CompositionLayerQuad<'a, xr::Vulkan>> {
        let [x, y, width, height] = self.placed?.rect(PAGE);
        let image = xr::Rect2Di {
            offset: xr::Offset2Di { x, y },
            extent: xr::Extent2Di { width, height },
        };
        let ([x, y, z, w], at) = (self.face.turn, self.face.middle);
        let mut layer = xr::CompositionLayerQuad::new()
            .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
            .space(space)
            .eye_visibility(xr::EyeVisibility::BOTH)
            .sub_image(
                xr::SwapchainSubImage::new()
                    .swapchain(&self.swapchain)
                    .image_rect(image),
            )
            .pose(xr::Posef {
                orientation: xr::Quaternionf { x, y, z, w },
                position: xr::Vector3f {
                    x: at[0],
                    y: at[1],
                    z: at[2],
                },
            })
            .size(xr::Extent2Df {
                width: self.face.size[0],
                height: self.face.size[1],
            })
            .into_raw();
        if let Some(more) = self.supersampling.as_ref().filter(|_| self.supersampled) {
            layer.next = std::ptr::from_ref(more).cast();
        }
        // SAFETY: a quad layer whose handles the builder set, extended by a
        // structure that lives as long as it does.
        Some(unsafe { xr::CompositionLayerQuad::from_raw(layer) })
    }
}

impl Drop for Panel {
    /// Nothing may draw into the surface once its swapchain goes.
    fn drop(&mut self) {
        java::page_shows(None);
    }
}

//! The app's page in the headset (`docs/quest.md`, "The page on a panel"): a
//! quad layer over the frame, whose picture Android draws into the surface
//! `XR_KHR_android_surface_swapchain` gives (`Immersive.kt`).

use crate::java;
use crate::platform::log;
use crate::pointer::{lands, Face, Place, Point, Pointer};
use crate::pose::rotate;
use crate::script::{button, XrInput};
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

/// The side of the pointer's picture, pixels, and how large it shows, in the
/// page's: resting, and while it presses.
const DOT: i32 = 64;
const DOT_SHOWS: [f32; 2] = [46.0, 33.0];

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
    /// (`XR_FB_composition_layer_settings`).
    supersampling: Option<sys::CompositionLayerSettingsFB>,
    pointer: Pointer,
    /// What the page was last told.
    point: Option<Point>,
    /// The pointer's picture. It is a layer of its own, placed as the frame
    /// is: the page need not be drawn again as a hand moves over it, and the
    /// pointer is where the hand points now.
    dot: xr::Swapchain<xr::Vulkan>,
    /// Where it is this frame, if anywhere.
    dotted: Option<Dot>,
    /// Where the canvas wants the page, or parts of it, if anywhere, as its
    /// world's last tick asked; and as the tick before it did.
    places: Vec<Place>,
    before: Vec<Place>,
    /// The canvas asked this frame; the world's last tick a frame drew.
    asked_now: bool,
    tick: u64,
    /// The hands' grips this frame.
    grips: [[f32; 3]; 2],
    /// What this frame shows: where it was as the frame began, or was last
    /// ([`LINGERS`]).
    shown: Vec<Shown>,
    lingers: u8,
    /// The session shows.
    visible: bool,
    announced: bool,
    /// The frames the runtime refused with the panel.
    refused: u32,
}

/// The pointer this frame: its middle, its turn and its side, metres.
#[derive(Clone, Copy)]
struct Dot {
    middle: [f32; 3],
    turn: [f32; 4],
    side: f32,
}

/// One panel this frame, and whether it is supersampled.
#[derive(Debug)]
struct Shown {
    place: Place,
    face: Face,
    supersampled: bool,
}

impl Panel {
    /// What the canvas hears when the panel is given up: its page shows
    /// nowhere, so the menus are the canvas's own to draw.
    pub(crate) const GONE: &'static str = r#"exact:xr {"page":false}"#;

    /// A picture Android draws: `size` pixels, and the `android.view.Surface`
    /// it draws into, for a thread attached to Java.
    fn picture(
        session: &xr::Session<xr::Vulkan>,
        size: (i32, i32),
    ) -> Result<(xr::Swapchain<xr::Vulkan>, jni_sys::jobject), String> {
        let Some(fp) = session.instance().exts().khr_android_surface_swapchain else {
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
            width: size.0 as u32,
            height: size.1 as u32,
            face_count: 0,
            array_size: 0,
            mip_count: 0,
        };
        let mut handle = sys::Swapchain::NULL;
        let mut surface = std::ptr::null_mut();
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
        Ok((swapchain, surface.cast()))
    }

    /// The panel, with Android drawing the page into it from now on.
    pub(crate) fn new(session: &xr::Session<xr::Vulkan>) -> Result<Self, String> {
        // The runtime may answer with a local reference, so the thread stays
        // attached until Java has the surfaces.
        let _attached = java::attach()?;
        let (swapchain, page) = Self::picture(session, PAGE)?;
        let (dot, pointer) = Self::picture(session, (DOT, DOT))?;
        // SAFETY: the surfaces the runtime just answered with.
        unsafe {
            java::draw_page(page, PAGE, SHARP)?;
            java::draw_pointer(pointer, DOT)?;
        }
        let exts = session.instance().exts();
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
            pointer: Pointer::default(),
            point: None,
            dot,
            dotted: None,
            places: vec![Place::default()],
            before: Vec::new(),
            asked_now: false,
            tick: 0,
            grips: [[0.0; 3]; 2],
            shown: Vec::new(),
            lingers: 0,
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
        let Some(places) = Place::parse(request) else {
            return false;
        };
        let was = std::mem::replace(&mut self.places, places);
        self.before.clone_from(&was);
        self.asked_now = true;
        let now = &self.places;
        let same = |a: &Place, b: &Place| (a.hand, a.touch) == (b.hand, b.touch);
        if was.len() != now.len() || !was.iter().zip(now).all(|(a, b)| same(a, b)) {
            self.pointer.others();
        }
        if part(&was) != part(now) {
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
        java::page_shows(part(&self.places).filter(|_| self.visible));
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
        for shown in &mut self.shown {
            let away = [0, 1, 2].map(|i| eye[i] - shown.face.middle[i]);
            let far = away.iter().map(|d| d * d).sum::<f32>().sqrt();
            let pixels = PAGE.0 as f32 * shown.place.part[0] / shown.face.size[0];
            let down = pixels * far / DISPLAY;
            shown.supersampled = down > DOWN[usize::from(shown.supersampled)];
        }
    }

    /// What the runtime is asked to show, for the log.
    pub(crate) fn shows(&self) -> String {
        format!("{:?}", self.shown)
    }

    /// The hands as a finger on the page. `input` keeps what is the canvas's.
    pub(crate) fn point(&mut self, input: &mut XrInput) {
        self.grips = [0, 1].map(|i| input.hands[i].grip.position);
        let faces: Vec<Face> = self.places.iter().map(|p| p.face(PAGE, input)).collect();
        if !faces.is_empty() {
            let was = std::mem::take(&mut self.shown);
            let each = self.places.iter().zip(&faces).enumerate();
            self.shown = each
                .map(|(i, (place, face))| Shown {
                    place: *place,
                    face: *face,
                    supersampled: was.get(i).is_some_and(|was| was.supersampled),
                })
                .collect();
            self.lingers = LINGERS;
        } else if self.lingers == 0 {
            self.shown.clear();
        } else {
            self.lingers -= 1;
        }
        let point = self.pointer.frame(&faces, input);
        // The pointer shows on a picture too, whose trigger is the canvas's.
        let dot = point.map(|(face, p)| (face, p.at, p.pressed)).or_else(|| {
            [1, 0].iter().find_map(|i| {
                let hand = &input.hands[*i];
                let (face, at) = lands(&faces, *i, hand)?;
                Some((face, at, hand.buttons & button::TRIGGER != 0))
            })
        });
        self.dotted = dot.map(|(k, at, pressed)| {
            let (face, shows) = (&faces[k], self.places[k].part[0]);
            let [x, y] = [at[0] - 0.5, 0.5 - at[1]];
            // (In front of the panel by a hair.)
            let from = rotate(face.turn, [x * face.size[0], y * face.size[1], 0.0005]);
            let pixel = face.size[0] / (shows * PAGE.0 as f32);
            Dot {
                middle: [0, 1, 2].map(|i| face.middle[i] + from[i]),
                turn: face.turn,
                side: DOT_SHOWS[usize::from(pressed)] * pixel,
            }
        });
        // Where on the page it is, pixels.
        let point = point.map(|(face, mut p)| {
            let Place { from, part, .. } = self.places[face];
            p.at = [
                (from[0] + p.at[0] * part[0]) * PAGE.0 as f32,
                (from[1] + p.at[1] * part[1]) * PAGE.1 as f32,
            ];
            p
        });
        // The page hears what a finger does, and not where it hovers.
        let rests = |p: Option<Point>| p.is_none_or(|p| !p.pressed && p.push == [0.0; 2]);
        if point != self.point && !(rests(point) && rests(self.point)) {
            java::page_point(point.map(|p| (p.at, p.pressed, p.push)));
        }
        self.point = point;
    }

    /// The panels as this frame shows them, once the canvas has drawn it:
    /// where its world's last tick asked, and as far back toward where the
    /// tick before it asked as the frame drew the world between them
    /// (`drawn`: that tick, and how far past the one before). A place moves
    /// at every frame, as what the world draws does, rather than at its
    /// ticks, which a headset's display outruns.
    pub(crate) fn tween(&mut self, drawn: Option<(u64, f32)>) {
        let asked = std::mem::take(&mut self.asked_now);
        let Some((tick, alpha)) = drawn else {
            return;
        };
        // Ticks that asked nothing new: the places stood still through them.
        if !asked && tick != self.tick {
            self.before.clone_from(&self.places);
        }
        self.tick = tick;
        if self.places.is_empty() || self.lingers != LINGERS {
            return;
        }
        let was = std::mem::take(&mut self.shown);
        self.shown = (self.places.iter().enumerate())
            .map(|(i, now)| {
                let before = self.before.get(i).filter(|b| b.moved(now));
                let place = before.map_or(*now, |b| b.toward(now, alpha));
                Shown {
                    place,
                    face: place.face_from(PAGE, self.grips),
                    supersampled: was.get(i).is_some_and(|was| was.supersampled),
                }
            })
            .collect();
    }

    /// The panels this frame that stand under the canvas's frame, each a
    /// rectangle's corners in the reference space, in order round its edge
    /// (`StereoTarget::windows`). None while a panel taken away lingers.
    pub(crate) fn windows(&self) -> Vec<[[f32; 3]; 4]> {
        let fresh = self.lingers == LINGERS;
        let under = self.shown.iter().filter(|shown| fresh && shown.place.under);
        under
            .map(|shown| {
                let Face {
                    middle, turn, size, ..
                } = shown.face;
                let [x, y] = [size[0] / 2.0, size[1] / 2.0];
                [[-x, -y], [x, -y], [x, y], [-x, y]].map(|[x, y]| {
                    let from = rotate(turn, [x, y, 0.0]);
                    [0, 1, 2].map(|i| middle[i] + from[i])
                })
            })
            .collect()
    }

    /// The panels as this frame's layers, where the canvas wants them, and the
    /// pointer over them: those under the canvas's frame, where it left their
    /// windows clear (`windowed`), and those over it.
    pub(crate) fn layers<'a>(
        &'a self,
        space: &'a xr::Space,
        windowed: bool,
    ) -> [Vec<xr::CompositionLayerQuad<'a, xr::Vulkan>>; 2] {
        let fresh = self.lingers == LINGERS;
        let under = |shown: &&Shown| windowed && fresh && shown.place.under;
        let panels = |below: bool| {
            let shown = self.shown.iter().filter(move |shown| under(shown) == below);
            shown.map(|shown| self.layer(shown, space))
        };
        let dot = self.dotted.map(|dot| {
            let all = [0, 0, DOT, DOT];
            quad(space, &self.dot, all, dot.middle, dot.turn, [dot.side; 2])
        });
        [panels(true).collect(), panels(false).chain(dot).collect()]
    }

    fn layer<'a>(
        &'a self,
        shown: &Shown,
        space: &'a xr::Space,
    ) -> xr::CompositionLayerQuad<'a, xr::Vulkan> {
        let Face {
            middle, turn, size, ..
        } = shown.face;
        let part = shown.place.rect(PAGE);
        let mut layer = quad(space, &self.swapchain, part, middle, turn, size).into_raw();
        let supersampling = self.supersampling.as_ref();
        if let Some(more) = supersampling.filter(|_| shown.supersampled) {
            layer.next = std::ptr::from_ref(more).cast();
        }
        // SAFETY: a quad layer whose handles the builder set, extended by a
        // structure that lives as long as it does.
        unsafe { xr::CompositionLayerQuad::from_raw(layer) }
    }
}

/// The part of `swapchain`'s picture at `[left, top, width, height]`, facing
/// `turn`'s +Z in `space`. Android's pictures are premultiplied.
fn quad<'a>(
    space: &'a xr::Space,
    swapchain: &'a xr::Swapchain<xr::Vulkan>,
    [left, top, width, height]: [i32; 4],
    [x, y, z]: [f32; 3],
    turn: [f32; 4],
    size: [f32; 2],
) -> xr::CompositionLayerQuad<'a, xr::Vulkan> {
    let image = xr::Rect2Di {
        offset: xr::Offset2Di { x: left, y: top },
        extent: xr::Extent2Di { width, height },
    };
    xr::CompositionLayerQuad::new()
        .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
        .space(space)
        .eye_visibility(xr::EyeVisibility::BOTH)
        .sub_image(
            xr::SwapchainSubImage::new()
                .swapchain(swapchain)
                .image_rect(image),
        )
        .pose(xr::Posef {
            orientation: xr::Quaternionf {
                x: turn[0],
                y: turn[1],
                z: turn[2],
                w: turn[3],
            },
            position: xr::Vector3f { x, y, z },
        })
        .size(xr::Extent2Df {
            width: size[0],
            height: size[1],
        })
}

/// The part of the page all of `places` show: its left and top, its width and
/// height, pixels.
fn part(places: &[Place]) -> Option<[i32; 4]> {
    let each = places.iter().map(|p| p.rect(PAGE));
    each.reduce(|a, b| {
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        let right = (a[0] + a[2]).max(b[0] + b[2]);
        let bottom = (a[1] + a[3]).max(b[1] + b[3]);
        [x, y, right - x, bottom - y]
    })
}

impl Drop for Panel {
    /// Nothing may draw into the surface once its swapchain goes.
    fn drop(&mut self) {
        java::page_shows(None);
    }
}

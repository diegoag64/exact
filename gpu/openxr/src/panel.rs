//! The app's page in the headset (`docs/quest.md`, "The page on a panel"): a
//! quad layer over the frame. On a Quest, Android draws its picture into the
//! surface `XR_KHR_android_surface_swapchain` gives (`Immersive.kt`); on
//! Windows, the painted host paints the page into an ordinary swapchain's
//! next image, on the GPU module's own device ([`Panel::target`]), or hands
//! the picture here to be copied into it (`page.rs`, [`Panel::picture`]).

#[cfg(target_os = "android")]
use crate::java;
#[cfg(windows)]
use crate::module::{Module, PictureTarget};
use crate::page;
use crate::platform::log;
use crate::pointer::{lands, Face, Place, Point, Pointer};
use crate::pose::rotate;
use crate::script::{button, XrInput};
use openxr as xr;
use xr::sys;
#[cfg(target_os = "android")]
use xr::sys::Handle as _;

/// The page's size, pixels: 1280 by 720 CSS pixels on a Quest 3, at [`SHARP`]
/// times its display's density. The headset's own window (4128x2208 at that
/// density) would make text far too small to read on a panel.
#[cfg(target_os = "android")]
const PAGE: (i32, i32) = (3200, 1800);

/// On Windows, the page's size in CSS pixels, as a Quest 3's: the host lays
/// it out so, and paints it at [`scale`] pixels a CSS pixel.
#[cfg(windows)]
const CSS: (f32, f32) = (1280.0, 720.0);

/// The page's density, in the display's. At 2 a panel 1.5 m wide and as far
/// away has 60 of the page's pixels a degree, and one 23 cm wide at arm's
/// length 50, where a Quest 3 shows 25. The compositor then takes the page
/// down to the display and never up, which keeps small text sharp
/// (<https://developers.meta.com/horizon/documentation/native/android/os-compositor-layers/>).
/// Measured on a Quest 3: at 1 the same text is soft, and 2.5 shows no more.
#[cfg(target_os = "android")]
const SHARP: f32 = 2.0;

/// On Windows, how many of the page's pixels a CSS pixel is: 2, so 2560 by
/// 1440 (`docs/quest.md`, "The page on a panel", has what was measured).
/// `page-scale-<k>` (`xr-debug`) makes it `k`, 1 to 3, for a comparison.
#[cfg(windows)]
fn scale() -> f32 {
    static SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SCALE.get_or_init(|| debug_number("page-scale-", 1.0..=3.0).unwrap_or(2.0))
}

/// The number after `prefix` in the first debug switch that begins with it,
/// where it is within `range`.
#[cfg(windows)]
fn debug_number(prefix: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    let mut words = crate::platform::debug_switches().split_whitespace();
    let number = words.find_map(|w| w.strip_prefix(prefix)?.parse::<f32>().ok());
    number.filter(|k| range.contains(k))
}

/// The page's size, pixels.
#[cfg(target_os = "android")]
fn page() -> (i32, i32) {
    PAGE
}

/// The page's size, pixels: [`CSS`] at [`scale`].
#[cfg(windows)]
fn page() -> (i32, i32) {
    let k = scale();
    ((CSS.0 * k).round() as i32, (CSS.1 * k).round() as i32)
}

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
    /// On Windows, the swapchains' images and their `VkFormat`: the page's,
    /// then the pointer's.
    #[cfg(windows)]
    images: [Vec<u64>; 2],
    #[cfg(windows)]
    format: u32,
    /// The pictures the host has painted or handed over, and whether one is
    /// in the page's swapchain yet: a quad layer of a swapchain with no image
    /// released is refused.
    #[cfg(windows)]
    pictures: u64,
    #[cfg(windows)]
    filled: bool,
    /// The host holds the page's next image ([`Panel::target`]).
    #[cfg(windows)]
    lent: bool,
    /// The page's picture keeps each colour apart from its alpha
    /// ([`Panel::picture`]): its layers say so, and the runtime multiplies.
    #[cfg(windows)]
    straight: bool,
}

/// The page's next image, lent to the host to paint the part shown into
/// ([`Panel::target`]): a `VkImage` of the GPU module's device, in
/// `COLOR_ATTACHMENT_OPTIMAL` and handed back so.
#[cfg(windows)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct PageTarget {
    pub image: u64,
    /// Its `VkFormat`.
    pub format: u32,
    /// Its size, pixels.
    pub size: (u32, u32),
    /// The part the panels show: its left and top, its width and height.
    pub part: [u32; 4],
    /// `page-shot` wants this picture back ([`shot`]).
    pub shot: bool,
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
    #[cfg(target_os = "android")]
    fn surface(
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
    #[cfg(target_os = "android")]
    pub(crate) fn new(session: &xr::Session<xr::Vulkan>) -> Result<Self, String> {
        // The runtime may answer with a local reference, so the thread stays
        // attached until Java has the surfaces.
        let _attached = java::attach()?;
        let (swapchain, page) = Self::surface(session, PAGE)?;
        let (dot, pointer) = Self::surface(session, (DOT, DOT))?;
        // SAFETY: the surfaces the runtime just answered with.
        unsafe {
            java::draw_page(page, PAGE, SHARP)?;
            java::draw_pointer(pointer, DOT)?;
        }
        Ok(Self::made(session, swapchain, dot))
    }

    /// The panel, with the pointer's picture in it and the page wanted of the
    /// host from now on ([`Panel::target`], [`Panel::picture`]).
    #[cfg(windows)]
    pub(crate) fn new(session: &xr::Session<xr::Vulkan>, module: &Module) -> Result<Self, String> {
        let formats = session
            .enumerate_swapchain_formats()
            .map_err(|e| format!("formats: {e}"))?;
        let format = [R8G8B8A8_SRGB, B8G8R8A8_SRGB]
            .into_iter()
            .find(|f| formats.contains(f))
            .ok_or_else(|| format!("no 8-bit sRGB colour format among {formats:?}"))?;
        // A colour target for the host's paint, a copy's destination for a
        // picture handed over, and a copy's source for `page-shot`.
        let make = |(width, height): (i32, i32)| {
            let swapchain = session
                .create_swapchain(&xr::SwapchainCreateInfo {
                    create_flags: xr::SwapchainCreateFlags::EMPTY,
                    usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                        | xr::SwapchainUsageFlags::TRANSFER_SRC
                        | xr::SwapchainUsageFlags::TRANSFER_DST
                        | xr::SwapchainUsageFlags::SAMPLED,
                    format,
                    sample_count: 1,
                    width: width as u32,
                    height: height as u32,
                    face_count: 1,
                    array_size: 1,
                    mip_count: 1,
                })
                .map_err(|e| format!("picture swapchain: {e}"))?;
            let images = swapchain
                .enumerate_images()
                .map_err(|e| format!("picture images: {e}"))?;
            Ok::<_, String>((swapchain, images))
        };
        let size = page();
        let (swapchain, page_images) = make(size)?;
        let (dot, dot_images) = make((DOT, DOT))?;
        let mut panel = Self::made(session, swapchain, dot);
        panel.images = [page_images, dot_images];
        panel.format = format;
        let pointer = pointer_picture(DOT);
        let side = DOT as u32;
        fill(&mut panel.dot, &panel.images[1], format, (side, side), module, [0, 0, side, side], &pointer, side * 4)?;
        page::want(size, scale());
        panel.draws();
        Ok(panel)
    }

    /// The part of the page the panels show now, within the page: its left
    /// and top, its width and height, pixels. None while none shows.
    #[cfg(windows)]
    fn shown_part(&self) -> Option<[u32; 4]> {
        let [left, top, width, height] = part(&self.places).filter(|_| self.visible)?;
        let (wide, tall) = page();
        let left = left.clamp(0, wide) as u32;
        let top = top.clamp(0, tall) as u32;
        let width = (width.max(0) as u32).min(wide as u32 - left);
        let height = (height.max(0) as u32).min(tall as u32 - top);
        (width > 0 && height > 0).then_some([left, top, width, height])
    }

    /// The page's next image, for the host to paint the part shown into on
    /// the GPU module's device; [`Panel::filled`] hands it back, and the
    /// runtime shows it from the next frame. None while no panel shows, so
    /// nothing is to be painted. Every image gets the whole part shown, so
    /// it does not matter which comes next.
    #[cfg(windows)]
    pub(crate) fn target(&mut self) -> Result<Option<PageTarget>, String> {
        if self.lent {
            return Err("the page's last image was not handed back".into());
        }
        let Some(part) = self.shown_part() else {
            return Ok(None);
        };
        let index = self.swapchain.acquire_image().map_err(|e| format!("acquire: {e}"))?;
        self.lent = true;
        let waited = self.swapchain.wait_image(xr::Duration::INFINITE);
        let image = waited
            .map_err(|e| format!("wait: {e}"))
            .and_then(|()| Ok(*self.images[0].get(index as usize).ok_or("no such image")?));
        let image = match image {
            Ok(image) => image,
            Err(e) => {
                let _ = self.filled(false);
                return Err(e);
            }
        };
        self.pictures += 1;
        // What the host paints there is premultiplied in linear light.
        self.straight = false;
        let (wide, tall) = page();
        if self.pictures == 1 {
            log(false, &format!("page panel: the host paints it, {wide}x{tall}, on the headset's device"));
        }
        Ok(Some(PageTarget {
            image,
            format: self.format,
            size: (wide as u32, tall as u32),
            part,
            // `page-shot` (`xr-debug`): the 60th picture, the page settled
            // into its headset look.
            shot: self.pictures == 60 && crate::platform::debug_switch("page-shot"),
        }))
    }

    /// The host is done with the image [`Panel::target`] lent it, and
    /// whether it painted it.
    #[cfg(windows)]
    pub(crate) fn filled(&mut self, painted: bool) -> Result<(), String> {
        if !std::mem::take(&mut self.lent) {
            return Ok(());
        }
        self.swapchain.release_image().map_err(|e| format!("release: {e}"))?;
        if painted && !std::mem::replace(&mut self.filled, true) {
            log(false, "page panel: first picture in");
        }
        Ok(())
    }

    /// The page's picture as the host painted it, `size` pixels, rows `stride`
    /// bytes apart, 8-bit RGBA as sRGB values, premultiplied or, where
    /// `straight`, each colour apart from its alpha: what the panels show of
    /// it goes into the next of the page's images, which the runtime shows
    /// from the next frame. For a host that cannot paint on the GPU module's
    /// device ([`Panel::target`]).
    #[cfg(windows)]
    pub(crate) fn picture(
        &mut self,
        module: &Module,
        pixels: &[u8],
        size: (u32, u32),
        stride: u32,
        straight: bool,
    ) -> Result<(), String> {
        self.straight = straight;
        let (wide, tall) = page();
        let page_size = (wide as u32, tall as u32);
        if size != page_size {
            return Err(format!("a picture {}x{}, not the page's {wide}x{tall}", size.0, size.1));
        }
        self.pictures += 1;
        if self.pictures == 1 {
            log(false, &format!("page panel: the host's first picture, {}x{}", size.0, size.1));
        }
        if self.pictures == 60 && crate::platform::debug_switch("page-shot") {
            let alpha = if straight { Alpha::Straight } else { Alpha::Premultiplied };
            shot(pixels, size, stride, alpha);
        }
        let Some([left, top, width, height]) = self.shown_part() else {
            return Ok(());
        };
        let from = top as usize * stride as usize + left as usize * 4;
        let rows = pixels.get(from..).ok_or("a picture shorter than the page")?;
        let swapped;
        let (rows, row_bytes) = if self.format == B8G8R8A8_SRGB {
            let mut out = Vec::with_capacity(width as usize * height as usize * 4);
            for y in 0..height as usize {
                let row = rows
                    .get(y * stride as usize..y * stride as usize + width as usize * 4)
                    .ok_or("a picture shorter than the page")?;
                for p in row.chunks_exact(4) {
                    out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
            swapped = out;
            (&swapped[..], width * 4)
        } else {
            (rows, stride)
        };
        let started = std::time::Instant::now();
        let filled = fill(
            &mut self.swapchain,
            &self.images[0],
            self.format,
            page_size,
            module,
            [left, top, width, height],
            rows,
            row_bytes,
        );
        if filled.is_ok() && !std::mem::replace(&mut self.filled, true) {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            log(false, &format!("page panel: first picture in, {width}x{height} in {ms:.1} ms"));
        }
        filled
    }

    /// Whether the page's swapchain has a picture to show.
    fn has_picture(&self) -> bool {
        #[cfg(windows)]
        return self.filled;
        #[cfg(not(windows))]
        true
    }

    /// The panel made from its pictures' swapchains.
    fn made(
        session: &xr::Session<xr::Vulkan>,
        swapchain: xr::Swapchain<xr::Vulkan>,
        dot: xr::Swapchain<xr::Vulkan>,
    ) -> Self {
        let exts = session.instance().exts();
        let supersampling =
            exts.fb_composition_layer_settings
                .map(|_| sys::CompositionLayerSettingsFB {
                    ty: sys::CompositionLayerSettingsFB::TYPE,
                    next: std::ptr::null(),
                    layer_flags: sys::CompositionLayerSettingsFlagsFB::NORMAL_SUPER_SAMPLING,
                });
        let (wide, tall) = page();
        log(
            false,
            &format!(
                "page panel: {wide}x{tall} on a quad layer{}",
                if supersampling.is_some() {
                    ", supersampled where it is far"
                } else {
                    ""
                },
            ),
        );
        Self {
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
            #[cfg(windows)]
            images: [Vec::new(), Vec::new()],
            #[cfg(windows)]
            format: 0,
            #[cfg(windows)]
            pictures: 0,
            #[cfg(windows)]
            filled: false,
            #[cfg(windows)]
            lent: false,
            #[cfg(windows)]
            straight: false,
        }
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
        page::shows(part(&self.places).filter(|_| self.visible));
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
            let pixels = page().0 as f32 * shown.place.part[0] / shown.face.size[0];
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
        let faces: Vec<Face> = self.places.iter().map(|p| p.face(page(), input)).collect();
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
            let pixel = face.size[0] / (shows * page().0 as f32);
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
                (from[0] + p.at[0] * part[0]) * page().0 as f32,
                (from[1] + p.at[1] * part[1]) * page().1 as f32,
            ];
            p
        });
        // The page hears what a finger does, and not where it hovers.
        let rests = |p: Option<Point>| p.is_none_or(|p| !p.pressed && p.push == [0.0; 2]);
        if point != self.point && !(rests(point) && rests(self.point)) {
            page::point(point.map(|p| (p.at, p.pressed, p.push)));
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
                    face: place.face_from(page(), self.grips),
                    supersampled: was.get(i).is_some_and(|was| was.supersampled),
                }
            })
            .collect();
    }

    /// The panels this frame that stand under the canvas's frame, each a
    /// rectangle's corners in the reference space, in order round its edge
    /// (`StereoTarget::windows`). None while a panel taken away lingers.
    pub(crate) fn windows(&self) -> Vec<[[f32; 3]; 4]> {
        let fresh = self.lingers == LINGERS && self.has_picture();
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
        let pictured = self.has_picture();
        let panels = |below: bool| {
            let shown = self.shown.iter().filter(move |shown| pictured && under(shown) == below);
            shown.map(|shown| self.layer(shown, space))
        };
        let dot = self.dotted.map(|dot| {
            let all = [0, 0, DOT, DOT];
            quad(space, &self.dot, all, dot.middle, dot.turn, [dot.side; 2], false)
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
        let part = shown.place.rect(page());
        #[cfg(windows)]
        let straight = self.straight;
        #[cfg(not(windows))]
        let straight = false;
        let mut layer = quad(space, &self.swapchain, part, middle, turn, size, straight).into_raw();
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
/// `turn`'s +Z in `space`. Android's pictures are premultiplied; one that is
/// `straight` keeps each colour apart from its alpha.
fn quad<'a>(
    space: &'a xr::Space,
    swapchain: &'a xr::Swapchain<xr::Vulkan>,
    [left, top, width, height]: [i32; 4],
    [x, y, z]: [f32; 3],
    turn: [f32; 4],
    size: [f32; 2],
    straight: bool,
) -> xr::CompositionLayerQuad<'a, xr::Vulkan> {
    let image = xr::Rect2Di {
        offset: xr::Offset2Di { x: left, y: top },
        extent: xr::Extent2Di { width, height },
    };
    let mut flags = xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA;
    if straight {
        flags |= xr::CompositionLayerFlags::UNPREMULTIPLIED_ALPHA;
    }
    xr::CompositionLayerQuad::new()
        .layer_flags(flags)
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
    let each = places.iter().map(|p| p.rect(page()));
    each.reduce(|a, b| {
        let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
        let right = (a[0] + a[2]).max(b[0] + b[2]);
        let bottom = (a[1] + a[3]).max(b[1] + b[3]);
        [x, y, right - x, bottom - y]
    })
}

/// `VK_FORMAT_R8G8B8A8_SRGB` and `VK_FORMAT_B8G8R8A8_SRGB`.
#[cfg(windows)]
const R8G8B8A8_SRGB: u32 = 43;
#[cfg(windows)]
const B8G8R8A8_SRGB: u32 = 50;

/// `rect` of the next image of `swapchain` (`images`, `size` pixels, in
/// `format`) filled from `pixels`, rows `stride` bytes apart: acquired,
/// filled by the GPU module, and released whatever happened.
#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn fill(
    swapchain: &mut xr::Swapchain<xr::Vulkan>,
    images: &[u64],
    format: u32,
    (width, height): (u32, u32),
    module: &Module,
    rect: [u32; 4],
    pixels: &[u8],
    stride: u32,
) -> Result<(), String> {
    let index = swapchain.acquire_image().map_err(|e| format!("acquire: {e}"))?;
    let filled = swapchain
        .wait_image(xr::Duration::INFINITE)
        .map_err(|e| format!("wait: {e}"))
        .and_then(|()| {
            let image = *images.get(index as usize).ok_or("no such image")?;
            let target = PictureTarget {
                image,
                format,
                width,
                height,
            };
            module.xr_upload(&target, rect, pixels, stride)
        });
    swapchain.release_image().map_err(|e| format!("release: {e}"))?;
    filled
}

/// How a picture's colours stand to its alpha.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Alpha {
    /// Premultiplied in linear light and then encoded, as the host paints
    /// them on the device and as the compositor blends them.
    Linear,
    /// Premultiplied as sRGB values, as a CPU painter's are.
    Premultiplied,
    /// Apart from it, as vello's are: the runtime multiplies them.
    Straight,
}

/// A page's picture as `page.png` in the files directory, as the compositor
/// would show it over magenta: 8-bit RGBA, `size` pixels, rows `stride`
/// bytes apart, its colours to its alpha as `alpha` says.
#[cfg(windows)]
pub(crate) fn shot(pixels: &[u8], (width, height): (u32, u32), stride: u32, alpha: Alpha) {
    let decode: Vec<f32> = (0..256).map(|v| srgb_decode(v as f32 / 255.0)).collect();
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height as usize {
        let Some(row) = pixels.get(y * stride as usize..).and_then(|r| r.get(..width as usize * 4)) else {
            log(true, "page panel: a picture shorter than its size");
            return;
        };
        for p in row.chunks_exact(4) {
            let clear = 255 - u16::from(p[3]);
            let over = |c: u8, m: u16| -> u8 {
                let behind = f32::from(clear) / 255.0 * f32::from(m);
                let light = match alpha {
                    Alpha::Linear => decode[c as usize] + behind,
                    Alpha::Straight => decode[c as usize] * f32::from(p[3]) / 255.0 + behind,
                    Alpha::Premultiplied => return (u16::from(c) + clear * m).min(255) as u8,
                };
                (srgb_encode(light.min(1.0)) * 255.0).round() as u8
            };
            rgb.extend_from_slice(&[over(p[0], 1), over(p[1], 0), over(p[2], 1)]);
        }
    }
    let Some(dir) = crate::platform::files_dir() else { return };
    let path = dir.join("page.png");
    match std::fs::write(&path, crate::pose::png_rgb(width, height, &rgb)) {
        Ok(()) => log(false, &format!("page panel: wrote {}", path.display())),
        Err(e) => log(true, &format!("page panel: {}: {e}", path.display())),
    }
}

/// An sRGB value as linear light, and back, 0 to 1.
#[cfg(windows)]
fn srgb_decode(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(windows)]
fn srgb_encode(light: f32) -> f32 {
    if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    }
}

/// The pointer's picture: a white dot with a dark rim, `size` pixels a side,
/// its edges smoothed, premultiplied in linear light as the compositor
/// blends it. Grey, so the same in RGBA and BGRA.
#[cfg(windows)]
fn pointer_picture(size: i32) -> Vec<u8> {
    let half = size as f32 / 2.0;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - half).powi(2) + (y as f32 + 0.5 - half).powi(2)).sqrt();
            let cover = |r: f32| (half * r - d + 0.5).clamp(0.0, 1.0);
            let (rim, inner) = (cover(0.96), cover(0.72));
            // The white inside over the dark rim.
            let grey = srgb_decode(0x20 as f32 / 255.0);
            let light = inner + (rim - inner).max(0.0) * grey;
            let [v, a] = [srgb_encode(light), rim].map(|c| (c * 255.0).round() as u8);
            out.extend_from_slice(&[v, v, v, a]);
        }
    }
    out
}

impl Drop for Panel {
    /// Nothing may draw into the surface once its swapchain goes.
    fn drop(&mut self) {
        page::shows(None);
        #[cfg(windows)]
        page::gone();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn an_srgb_value_is_the_same_after_its_way_to_light_and_back() {
        for v in 0..=255u8 {
            let light = srgb_decode(f32::from(v) / 255.0);
            assert_eq!((srgb_encode(light) * 255.0).round() as u8, v);
        }
        assert!((srgb_decode(0.5) - 0.214).abs() < 0.001);
    }

    #[test]
    fn the_pointers_dot_is_white_inside_a_dark_rim_and_clear_outside() {
        let dot = pointer_picture(DOT);
        let at = |x: i32, y: i32| {
            let i = ((y * DOT + x) * 4) as usize;
            [dot[i], dot[i + 1], dot[i + 2], dot[i + 3]]
        };
        let middle = DOT / 2;
        assert_eq!(at(middle, middle), [255; 4]);
        assert_eq!(at(middle + 27, middle), [0x20, 0x20, 0x20, 255]);
        assert_eq!(at(0, 0), [0; 4]);
    }
}

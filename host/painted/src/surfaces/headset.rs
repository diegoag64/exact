//! A headset app's OpenXR artifact (`gpu/openxr`, `docs/quest.md`): the APK
//! of a Quest app packages `libexact_openxr.so` beside its GPU module, and
//! no other APK does. Where it is there, the host loads it once, before the
//! primary GPU module makes its device, and hands it that module ([`attach`]);
//! each frame the artifact draws the headset's canvas instead of the module's
//! `gpu_render` ([`render`]).
//!
//! On Windows (`docs/quest.md`, "PC VR on Windows") a PC VR package carries
//! `exact_openxr.dll` beside the executable, and the host loads it only when
//! VR is asked for ([`requested`]: `--vr`, or `EXACT_XR=1`); otherwise the
//! game is the ordinary flat one. When the runtime has no headset the person
//! is told why, and may try again or play in the window. While a session
//! exists the window's event loop drives the headset's frames
//! (`Presenter::headset_frame`), the window shows the page around the
//! canvas, and the canvas's lifecycle follows the headset, not the window.
#![allow(unsafe_code)]
use libloading::Library;
use std::{path::Path, sync::OnceLock};

#[cfg(target_os = "android")]
const ARTIFACT: &str = "libexact_openxr.so";
#[cfg(windows)]
const ARTIFACT: &str = "exact_openxr.dll";

struct Headset {
    /// Kept loaded for the process, as an initialized artifact is.
    _library: Library,
    render: unsafe extern "C" fn(u32, f64) -> i32,
    #[cfg(windows)]
    state: unsafe extern "C" fn() -> u32,
    #[cfg(windows)]
    status: unsafe extern "C" fn(*mut u8, usize) -> usize,
    /// The page on the headset's panels (`gpu/openxr/src/page.rs`); None
    /// from an artifact without them.
    #[cfg(windows)]
    page: Option<PageExports>,
}

/// The artifact's exports for the page on its panels.
#[cfg(windows)]
struct PageExports {
    wanted: unsafe extern "C" fn(*mut i32, *mut f32) -> u32,
    points: unsafe extern "C" fn(*mut f32, usize) -> usize,
    picture: unsafe extern "C" fn(*const u8, u32, u32, u32, u32) -> u32,
    /// The page painted on the headset's own device (`gpu/panels.rs`); None
    /// from an artifact that only takes pictures.
    device: Option<DeviceExports>,
}

/// The artifact's exports for a page painted into its swapchain's images.
#[cfg(windows)]
struct DeviceExports {
    device: unsafe extern "C" fn(*mut u64, *mut u8, usize) -> usize,
    target: unsafe extern "C" fn(*mut u64) -> u32,
    filled: unsafe extern "C" fn(u32) -> u32,
    shot: unsafe extern "C" fn(*const u8, u32, u32, u32),
}

/// The page a headset's panel wants (PC VR, `docs/quest.md`, "The page on a
/// panel"): its size, pixels, how many of them a CSS pixel is, and the part
/// the panels show, if any.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelPage {
    /// The page's size, pixels.
    pub size: (u32, u32),
    /// How many of them a CSS pixel is.
    pub scale: f32,
    /// The part the panels show (`[left, top, width, height]`, pixels).
    pub part: Option<[i32; 4]>,
}

/// What a controller did on the page since the host last asked: whether it
/// is on the page, whether its trigger presses, where (the page's pixels),
/// and how its thumbstick pushes (right and down, each at most 1).
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PanelPoint {
    on: bool,
    pressed: bool,
    at: (f32, f32),
    push: (f32, f32),
}

/// None where the APK has no artifact, or its runtime did not answer.
static HEADSET: OnceLock<Option<Headset>> = OnceLock::new();

fn log(line: &str) {
    #[cfg(target_os = "android")]
    crate::android::log(line);
    #[cfg(windows)]
    eprintln!("exact-windows: {line}");
}

/// Load the artifact where the APK packages it and give it the primary GPU
/// module (`artifact` empty), opened and initialized from `module`, before
/// that module makes its device; on Windows only when VR was asked for
/// ([`requested`]). Once a process; a failure is logged and the app draws to
/// its window.
pub(super) fn attach(artifact: &str, module: &Path) {
    if !artifact.is_empty() {
        return;
    }
    #[cfg(windows)]
    if !requested() {
        return;
    }
    HEADSET.get_or_init(|| match open(module) {
        Ok(headset) => headset,
        Err(e) => {
            log(&format!("{ARTIFACT}: {e}; the app draws to its window"));
            None
        }
    });
}

/// Whether this launch asked for VR: `--vr` among the arguments, or
/// `EXACT_XR=1` in the environment.
#[cfg(windows)]
pub(crate) fn requested() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        std::env::args().skip(1).any(|a| a == "--vr")
            || std::env::var("EXACT_XR").is_ok_and(|v| v == "1")
    })
}

#[cfg(target_os = "android")]
fn library() -> Result<Option<Library>, String> {
    // SAFETY: the APK's own artifact, by its name in the app's library
    // directory; its constructors do nothing.
    Ok(match unsafe { Library::new(ARTIFACT) } {
        Ok(library) => Some(library),
        Err(_) => match std::env::var_os("EXACT_NATIVE_LIBS") {
            Some(dir) => unsafe { Library::new(Path::new(&dir).join(ARTIFACT)) }.ok(),
            None => None,
        },
    })
}

#[cfg(windows)]
fn library() -> Result<Option<Library>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = exe
        .parent()
        .ok_or("the executable has no directory")?
        .join(ARTIFACT);
    if !path.exists() {
        let why = format!(
            "this build has no {ARTIFACT} beside {} (build the PC VR package: app.json \
             \"host\": {{\"windows\": {{\"xr\": \"openxr\"}}}})",
            exe.display()
        );
        tell(&format!(
            "VR could not start: {why}.\n\nThe game opens in its window instead."
        ));
        return Err(why);
    }
    // SAFETY: the package's own artifact beside the executable; its
    // constructors do nothing.
    unsafe { Library::new(&path) }
        .map(Some)
        .map_err(|e| format!("{} did not load: {e}", path.display()))
}

fn open(module: &Path) -> Result<Option<Headset>, String> {
    let Some(library) = library()? else {
        return Ok(None);
    };
    // SAFETY: the artifact's declared signatures (gpu/openxr/src/lib.rs).
    let (open, render) = unsafe {
        (
            std::mem::transmute::<*const (), unsafe extern "C" fn(*const u8, usize) -> u32>(
                symbol(&library, b"xr_open")?,
            ),
            std::mem::transmute::<*const (), unsafe extern "C" fn(u32, f64) -> i32>(symbol(
                &library,
                b"xr_render",
            )?),
        )
    };
    #[cfg(target_os = "android")]
    {
        // SAFETY: as above.
        let init = unsafe {
            std::mem::transmute::<*const (), super::android_init::Entry>(symbol(
                &library,
                b"xr_android_init",
            )?)
        };
        match super::android_init::call(init, || Ok(()))? {
            Ok(0) => {}
            Ok(_) => return Err("its Android initialization failed".into()),
            Err(threw) => return Err(format!("its Android initialization: {threw}")),
        }
    }
    #[cfg(windows)]
    // SAFETY: as above.
    let (state, status) = unsafe {
        (
            std::mem::transmute::<*const (), unsafe extern "C" fn() -> u32>(symbol(
                &library,
                b"xr_state",
            )?),
            std::mem::transmute::<*const (), unsafe extern "C" fn(*mut u8, usize) -> usize>(
                symbol(&library, b"xr_status")?,
            ),
        )
    };
    let path = module.to_string_lossy();
    // SAFETY: `path.len()` readable bytes. The artifact logs why it opened
    // no session.
    #[cfg(target_os = "android")]
    if unsafe { open(path.as_ptr(), path.len()) } != 0 {
        return Ok(None);
    }
    // On a PC, a runtime with no headset yet (Virtual Desktop not
    // connected) is asked again while the person chooses to.
    #[cfg(windows)]
    while unsafe { open(path.as_ptr(), path.len()) } != 0 {
        let why = read_status(status);
        log(&format!("VR: {why}"));
        if !retry(&why) {
            return Err(why);
        }
    }
    // SAFETY: the artifact's declared signatures (gpu/openxr/src/lib.rs); an
    // artifact from before the page's panels has none of them.
    #[cfg(windows)]
    let page = unsafe {
        match (
            symbol(&library, b"xr_page"),
            symbol(&library, b"xr_page_points"),
            symbol(&library, b"xr_page_picture"),
        ) {
            (Ok(wanted), Ok(points), Ok(picture)) => Some(PageExports {
                wanted: std::mem::transmute::<*const (), unsafe extern "C" fn(*mut i32, *mut f32) -> u32>(wanted),
                points: std::mem::transmute::<*const (), unsafe extern "C" fn(*mut f32, usize) -> usize>(points),
                picture: std::mem::transmute::<*const (), unsafe extern "C" fn(*const u8, u32, u32, u32, u32) -> u32>(
                    picture,
                ),
                device: match (
                    symbol(&library, b"xr_page_device"),
                    symbol(&library, b"xr_page_target"),
                    symbol(&library, b"xr_page_filled"),
                    symbol(&library, b"xr_page_shot"),
                ) {
                    (Ok(device), Ok(target), Ok(filled), Ok(shot)) => Some(DeviceExports {
                        device: std::mem::transmute::<*const (), unsafe extern "C" fn(*mut u64, *mut u8, usize) -> usize>(
                            device,
                        ),
                        target: std::mem::transmute::<*const (), unsafe extern "C" fn(*mut u64) -> u32>(target),
                        filled: std::mem::transmute::<*const (), unsafe extern "C" fn(u32) -> u32>(filled),
                        shot: std::mem::transmute::<*const (), unsafe extern "C" fn(*const u8, u32, u32, u32)>(shot),
                    }),
                    _ => None,
                },
            }),
            _ => None,
        }
    };
    Ok(Some(Headset {
        _library: library,
        render,
        #[cfg(windows)]
        state,
        #[cfg(windows)]
        status,
        #[cfg(windows)]
        page,
    }))
}

#[cfg(windows)]
fn page_exports() -> Option<&'static PageExports> {
    HEADSET.get()?.as_ref()?.page.as_ref()
}

/// The page a headset's panel wants now, if any.
#[cfg(windows)]
pub(crate) fn panel_page() -> Option<PanelPage> {
    let exports = page_exports()?;
    let mut out = [0i32; 6];
    let mut scale = 0f32;
    // SAFETY: six writable numbers and one.
    if unsafe { (exports.wanted)(out.as_mut_ptr(), &mut scale) } != 1 {
        return None;
    }
    let [w, h, x, y, pw, ph] = out;
    if w <= 0 || h <= 0 || !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    Some(PanelPage {
        size: (w as u32, h as u32),
        scale,
        part: (pw > 0 && ph > 0).then_some([x, y, pw, ph]),
    })
}

/// What the controllers did on the page since the host last asked, oldest
/// first.
#[cfg(windows)]
pub(crate) fn panel_points() -> Vec<PanelPoint> {
    let Some(exports) = page_exports() else {
        return Vec::new();
    };
    let mut flat = vec![0f32; 6 * 64];
    // SAFETY: `flat.len()` writable numbers.
    let n = unsafe { (exports.points)(flat.as_mut_ptr(), flat.len()) }.min(flat.len());
    flat[..n - n % 6]
        .chunks_exact(6)
        .map(|p| PanelPoint {
            on: p[0] != 0.0,
            pressed: p[1] != 0.0,
            at: (p[2], p[3]),
            push: (p[4], p[5]),
        })
        .collect()
}

/// The page's new picture to the headset's panels: RGBA as sRGB values,
/// premultiplied or, where `straight`, each colour apart from its alpha.
/// Whether the artifact took it (it logs why not).
#[cfg(windows)]
pub(crate) fn panel_picture(frame: &tiny_skia::Pixmap, straight: bool) -> bool {
    let Some(exports) = page_exports() else {
        return false;
    };
    let (w, h) = (frame.width(), frame.height());
    // SAFETY: `w * 4 * h` readable bytes, the pixmap's own.
    unsafe { (exports.picture)(frame.data().as_ptr(), w, h, w * 4, u32::from(straight)) == 0 }
}

#[cfg(windows)]
fn device_exports() -> Option<&'static DeviceExports> {
    page_exports()?.device.as_ref()
}

/// The Vulkan device the page can be painted on, the headset's own
/// (`xr_page_device`), where the artifact names one.
#[cfg(windows)]
fn panel_device() -> Option<crate::gpu::Handles> {
    let exports = device_exports()?;
    let mut numbers = [0u64; 6];
    let mut names = vec![0u8; 4096];
    // SAFETY: six writable numbers and `names.len()` writable bytes.
    let len = unsafe { (exports.device)(numbers.as_mut_ptr(), names.as_mut_ptr(), names.len()) };
    if len == 0 || len > names.len() {
        return None;
    }
    let names = String::from_utf8_lossy(&names[..len]);
    Some(crate::gpu::Handles::parse(numbers, &names))
}

/// The page's next image, lent by the artifact until [`panel_filled`]
/// (`xr_page_target`); None when nothing is to be painted.
#[cfg(windows)]
fn panel_target() -> Option<crate::gpu::PanelTarget> {
    let exports = device_exports()?;
    let mut out = [0u64; 9];
    // SAFETY: nine writable numbers.
    if unsafe { (exports.target)(out.as_mut_ptr()) } != 1 {
        return None;
    }
    let [image, format, width, height, left, top, part_width, part_height, shot] = out;
    Some(crate::gpu::PanelTarget {
        image,
        format: format as u32,
        size: (width as u32, height as u32),
        part: [left, top, part_width, part_height].map(|n| n as u32),
        shot: shot == 1,
    })
}

/// The image [`panel_target`] lent, handed back, and whether it was painted.
#[cfg(windows)]
fn panel_filled(painted: bool) {
    if let Some(exports) = device_exports() {
        // SAFETY: the artifact's export, loaded for the process.
        unsafe { (exports.filled)(u32::from(painted)) };
    }
}

/// A picture the artifact wanted back (`xr_page_shot`).
#[cfg(windows)]
fn panel_shot(pixels: &[u8], width: u32, height: u32, stride: u32) {
    let Some(exports) = device_exports() else { return };
    if pixels.len() >= stride as usize * height as usize {
        // SAFETY: `stride * height` readable bytes.
        unsafe { (exports.shot)(pixels.as_ptr(), width, height, stride) };
    }
}

/// # Safety
/// `library` is the artifact, loaded.
unsafe fn symbol(library: &Library, name: &[u8]) -> Result<*const (), String> {
    // SAFETY: the caller's contract.
    unsafe { library.get::<*const ()>(name) }
        .map(|at| *at)
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn read_status(status: unsafe extern "C" fn(*mut u8, usize) -> usize) -> String {
    let mut buffer = vec![0u8; 1024];
    // SAFETY: `buffer.len()` writable bytes.
    let n = unsafe { status(buffer.as_mut_ptr(), buffer.len()) }.min(buffer.len());
    String::from_utf8_lossy(&buffer[..n]).into_owned()
}

#[cfg(windows)]
fn message_box(
    text: &str,
    buttons: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) -> i32 {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_SETFOREGROUND, MB_TOPMOST};
    let title: Vec<u16> = "VR".encode_utf16().chain([0]).collect();
    let body: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: two NUL-terminated wide strings; no owner window.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            buttons | MB_SETFOREGROUND | MB_TOPMOST,
        )
    }
    .0
}

/// Ask whether to try the runtime again. Under an agent's drive (no person
/// to answer) nothing is asked.
#[cfg(windows)]
fn retry(why: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IDRETRY, MB_ICONWARNING, MB_RETRYCANCEL};
    if std::env::var("EXACT_AGENT").as_deref() == Ok("1") {
        return false;
    }
    message_box(
        &format!(
            "VR could not start: {why}.\n\nRetry once the headset is connected, or Cancel to \
             play in the window."
        ),
        MB_RETRYCANCEL | MB_ICONWARNING,
    ) == IDRETRY.0
}

#[cfg(windows)]
fn tell(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};
    if std::env::var("EXACT_AGENT").as_deref() == Ok("1") {
        return;
    }
    message_box(text, MB_OK | MB_ICONWARNING);
}

/// Canvas `id`'s frame while a headset session draws: `gpu_render`'s result,
/// or None to render it as usual.
pub(crate) fn render(id: u32, now: f64) -> Option<u32> {
    let headset = HEADSET.get()?.as_ref()?;
    // SAFETY: the artifact's export, loaded for the process.
    let code = unsafe { (headset.render)(id, now) };
    u32::try_from(code).ok()
}

/// The runtime made the primary module's device (whether or not its session
/// still runs): the window cannot present that device's frames itself, so
/// it shows the page on the CPU.
#[cfg(windows)]
pub(crate) fn attached() -> bool {
    state() != 0
}

/// After the primary module (`artifact` empty) made its device: where the
/// runtime answered but made no session (its Vulkan device or session
/// refused), the module made its ordinary device and the person is told why
/// the game is flat.
#[cfg(windows)]
pub(super) fn device_made(artifact: &str) {
    if artifact.is_empty() && matches!(HEADSET.get(), Some(Some(_))) && state() == 0 {
        let why = status()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "the runtime made no session".into());
        log(&format!("VR: {why}; the app draws to its window"));
        tell(&format!(
            "VR could not start: {why}.\n\nThe game opens in its window instead."
        ));
    }
}

/// The session's state (`xr_state`): 0 none, 1 made, 2 running, 3 focused,
/// 4 ended.
#[cfg(windows)]
pub(crate) fn state() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SAID: AtomicU32 = AtomicU32::new(0);
    let state = match HEADSET.get() {
        // SAFETY: the artifact's export, loaded for the process.
        Some(Some(headset)) => unsafe { (headset.state)() },
        _ => 0,
    };
    // Each change once, on standard error, with what it means.
    if SAID.swap(state, Ordering::Relaxed) != state {
        let name = ["none", "made", "running", "focused", "ended"]
            .get(state as usize)
            .copied()
            .unwrap_or("unknown");
        log(&format!(
            "VR session {name}: {}",
            status().unwrap_or_default()
        ));
    }
    state
}

/// A session exists and the headset, not the window, draws the primary
/// module's canvas.
#[cfg(windows)]
pub(crate) fn drawing() -> bool {
    (1..=3).contains(&state())
}

/// What the session last said a person should know.
#[cfg(windows)]
pub(crate) fn status() -> Option<String> {
    match HEADSET.get() {
        Some(Some(headset)) => Some(read_status(headset.status)),
        _ => None,
    }
}

/// The window's lifecycle, given back to the canvas the headset's session
/// drew once that session ends.
#[cfg(windows)]
impl super::Surfaces {
    pub(crate) fn restore_desktop_canvas_lifecycle(&self) {
        for canvas in self.canvases.values().filter(|c| c.artifact.is_empty()) {
            let abi = &self.abis[&canvas.artifact];
            abi.lifecycle(canvas.id, u32::from(!self.hidden));
            abi.lifecycle(canvas.id, if self.interrupted { 2 } else { 3 });
        }
    }
}

/// What the window loop asks of a Windows headset session.
#[cfg(windows)]
impl<D: exact_runner::DataSource> crate::Presenter<D> {
    /// The headset's frame (`surfaces/headset.rs`, "PC VR on Windows"):
    /// while a session exists, the primary module's canvas draws one frame
    /// in the headset (which paces the call) and what it published and
    /// posted reaches the page, whether or not the window shows. Some(whether
    /// the canvas wants another frame), or None when no session draws.
    pub fn headset_frame(&mut self) -> Option<bool> {
        if !crate::surfaces::headset::drawing() {
            return None;
        }
        let id = self.surfaces.headset_canvas()?;
        let code = crate::surfaces::headset::render(id, self.host.now());
        if !crate::surfaces::headset::drawing() {
            self.surfaces.restore_desktop_canvas_lifecycle();
            self.repaint();
        }
        self.sync_surfaces();
        code.map(|code| code == 1)
    }

    /// Whether the runtime currently gives this game headset input.
    pub fn headset_focused(&self) -> bool {
        self.surfaces.headset_canvas().is_some() && crate::surfaces::headset::state() == 3
    }

    /// The page on the headset's panels (`docs/quest.md`, "The page on a
    /// panel"), while a panel wants it: laid out at the panel's size, as a
    /// Quest lays its window out (1280 by 720 CSS pixels), and what the
    /// controllers did on it since the last turn given to it as a finger: the
    /// trigger presses, the thumbstick scrolls what is under it. The window
    /// loop then runs the page's frame and, when it changed, hands its picture
    /// over ([`Presenter::headset_page_picture`]). None while no panel wants
    /// the page.
    pub fn headset_page(&mut self, now: f64) -> Result<Option<PanelPage>, String> {
        let Some(page) = panel_page() else {
            PANEL_INPUT.with(|input| *input.borrow_mut() = PanelInput::default());
            return Ok(None);
        };
        let scale = page.scale;
        let viewport = (page.size.0 as f32 / scale, page.size.1 as f32 / scale);
        if self.viewport() != viewport || self.brush.scale != scale {
            static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3 {
                log(&format!(
                    "page panel: laid out at {viewport:?} x{scale} (was {:?} x{})",
                    self.viewport(),
                    self.brush.scale
                ));
            }
            if let Some(error) = self.person_resized(now, viewport, scale) {
                return Err(error);
            }
        }
        let points = panel_points();
        let mut input = PANEL_INPUT.with(|input| *input.borrow());
        for point in points {
            let (x, y) = (point.at.0 / scale, point.at.1 / scale);
            if point.on {
                input.at = (x, y);
            }
            input.push = point.push;
            let (x, y) = input.at;
            match (point.pressed, input.pressing) {
                (true, false) => {
                    self.pointer_down(x, y, now)?;
                }
                (true, true) => {
                    self.pointer_move(x, y, now)?;
                }
                (false, true) if point.on => {
                    self.pointer_up(x, y, now)?;
                }
                (false, true) => self.pointer_cancel(now)?,
                (false, false) => {}
            }
            input.pressing = point.pressed;
        }
        // A thumbstick pushed all the way scrolls 600 CSS pixels a second, as
        // on a Quest, a step each turn (a late turn makes up for at most 50 ms).
        let (across, down) = input.push;
        if across != 0.0 || down != 0.0 {
            let since = input.scrolled_at.map_or(0.0, |at| (now - at).clamp(0.0, 50.0));
            let far = 600.0 * since as f32 / 1000.0;
            if far > 0.0 {
                self.wheel_at(input.at.0, input.at.1, across * far, down * far);
            }
            input.scrolled_at = Some(now);
        } else {
            input.scrolled_at = None;
        }
        PANEL_INPUT.with(|cell| *cell.borrow_mut() = input);
        Ok(Some(page))
    }

    /// Paint the page for the headset's panels. A painter on the headset's
    /// own device draws it into the page's image; any other's frame is read
    /// back and handed over as a picture. Whether the panels have it.
    pub fn headset_page_picture(&mut self) -> bool {
        use crate::paint::FrameTarget;
        let causes = self.dirty_causes();
        let started = std::time::Instant::now();
        // A window's frame is what a painter on the headset's device draws
        // into the panels' image; any other painter is asked for pixels.
        let drawn = PANEL_INPUT.with(|input| input.borrow().drawn);
        let target = if drawn { FrameTarget::Window } else { FrameTarget::Pixels };
        let frame = self.frame_with_canvas_tick(target, false);
        let painted = started.elapsed().as_secs_f64() * 1000.0;
        if !self.last_frame_succeeded() {
            return false;
        }
        let Some(frame) = frame else {
            // Drawn there by the painter: of the time, vello's render and
            // the draw into the image.
            let (render, draw) = self.brush.last_frame_ms().unwrap_or_default();
            let walk = (painted - render - draw).max(0.0);
            PANEL_INPUT.with(|input| {
                let costs = &mut input.borrow_mut().pictures;
                costs.add(true, walk, render + draw, causes);
            });
            return true;
        };
        let taken = panel_picture(&frame, self.straight_frames());
        let handed = started.elapsed().as_secs_f64() * 1000.0 - painted;
        self.recycle_frame(frame);
        PANEL_INPUT.with(|input| {
            let costs = &mut input.borrow_mut().pictures;
            costs.add(false, painted, handed, causes);
        });
        taken
    }

    /// While a panel wants the page: the window's frames, and the page's
    /// pictures, clear where the page paints nothing ([`Painter::clear_page`]),
    /// painted whole the next time it changes. A vello painter moves to the
    /// headset's own device the first time, where it can, and draws its
    /// frames into the panels' images from there.
    pub fn headset_page_clear(&mut self, clear: bool) {
        if self.brush.clear_page == clear {
            return;
        }
        self.brush.clear_page = clear;
        let sink = crate::gpu::PanelSink {
            target: panel_target,
            filled: panel_filled,
            shot: panel_shot,
        };
        let drawn = clear
            && (self.brush.panel_sink(Some(sink))
                || (self.paint_on_headset_device() && self.brush.panel_sink(Some(sink))));
        if !clear {
            self.brush.panel_sink(None);
        }
        PANEL_INPUT.with(|input| input.borrow_mut().drawn = drawn);
        // A picture handed over need not wait for the GPU, on the headset's
        // thread; the window's frames do.
        self.brush.latent_readback(clear && !drawn);
        if clear {
            log(if drawn {
                "page panel: the painter draws the page into the headset's images"
            } else {
                "page panel: the page is painted on another device, read back and handed over"
            });
        }
        self.repaint();
    }

    /// Move a vello painter to the headset's own Vulkan device
    /// (`gpu/shared.rs`): there its frames go to the panels with no
    /// read-back. Whether it moved. A painter someone chose otherwise
    /// (`EXACT_PAINTER`) stays, and so does this one once the device could
    /// not be wrapped.
    fn paint_on_headset_device(&mut self) -> bool {
        use std::sync::atomic::{AtomicBool, Ordering};
        static REFUSED: AtomicBool = AtomicBool::new(false);
        if self.brush.backend() != "gpu" || REFUSED.load(Ordering::Relaxed) {
            return false;
        }
        let Some(handles) = panel_device() else {
            log("page panel: the headset names no device to paint on");
            REFUSED.store(true, Ordering::Relaxed);
            return false;
        };
        // SAFETY: the headset's instance and device live for the process
        // (`gpu/src/vulkan.rs`), and this thread alone draws on its queue:
        // the headset's frames and the page's pictures, in turn.
        match unsafe { crate::gpu::Gpu::shared(&handles) } {
            Ok(gpu) => {
                self.painter = crate::presenter::PainterInfo {
                    name: "gpu",
                    adapter: Some(format!("{} ({}, the headset's device)", gpu.adapter, gpu.api)),
                    api: Some(gpu.api.clone()),
                    device_ms: gpu.device_ms,
                    shaders_ms: gpu.shaders_ms,
                    cached: gpu.cached,
                };
                log(&format!(
                    "page panel: the painter is on the headset's device ({:.0} ms, its shaders {:.0} ms{})",
                    gpu.device_ms,
                    gpu.shaders_ms,
                    if gpu.cached { ", cached" } else { "" }
                ));
                self.brush.replace_backend(Box::new(gpu));
                true
            }
            Err(e) => {
                log(&format!("page panel: the headset's device was not wrapped ({e})"));
                REFUSED.store(true, Ordering::Relaxed);
                false
            }
        }
    }

    /// A picture the GPU finished since the last one handed over, to the
    /// headset's panels, without painting: the last change's own picture,
    /// which its paint did not wait for. Whether there was one.
    pub fn headset_page_collect(&mut self) -> bool {
        let straight = self.straight_frames();
        match self.brush.latent_collect() {
            Some(pixels) => panel_picture(&pixels, straight),
            None => false,
        }
    }

    /// Whether the painter's frames keep each colour apart from its alpha:
    /// vello's do (its `fine.wgsl` stores `rgb / a`). They are the same as
    /// premultiplied ones wherever the page is opaque, as in a window.
    fn straight_frames(&self) -> bool {
        self.brush.backend() == "gpu"
    }
}

/// The finger the controllers make on a headset's page, between turns, and
/// what its pictures cost.
#[cfg(windows)]
#[derive(Clone, Copy, Default)]
struct PanelInput {
    pictures: PictureCosts,
    /// The painter draws the page into the headset's images itself
    /// (`gpu/panels.rs`); else its frames are read back and handed over.
    drawn: bool,
    pressing: bool,
    /// Where it last was on the page, CSS pixels.
    at: (f32, f32),
    push: (f32, f32),
    scrolled_at: Option<f64>,
}

/// The page's pictures over five seconds, said on standard error: how many,
/// and the milliseconds they took on the headset's thread. For a picture the
/// painter drew into the headset's image, the page's walk, then vello's
/// render and the draw; for one read back, the paint with its read-back,
/// then handing it over.
#[cfg(windows)]
#[derive(Clone, Copy, Default)]
struct PictureCosts {
    since: Option<std::time::Instant>,
    count: u32,
    drawn: bool,
    paint: [f64; 2],
    hand: [f64; 2],
    /// How often each of `Presenter::dirty_causes` held.
    causes: [u32; 7],
}

#[cfg(windows)]
impl PictureCosts {
    fn add(&mut self, drawn: bool, paint: f64, hand: f64, causes: u8) {
        let since = *self.since.get_or_insert_with(std::time::Instant::now);
        self.drawn = drawn;
        self.count += 1;
        for (i, n) in self.causes.iter_mut().enumerate() {
            *n += u32::from(causes >> i & 1);
        }
        self.paint = [self.paint[0] + paint, self.paint[1].max(paint)];
        self.hand = [self.hand[0] + hand, self.hand[1].max(hand)];
        if since.elapsed().as_secs_f64() >= 5.0 {
            let n = f64::from(self.count);
            let (first, second) = if self.drawn {
                ("drawn into the headset's images: walk", "render and draw")
            } else {
                ("read back: paint", "to the headset")
            };
            log(&format!(
                "page panel: {} pictures in {:.1} s, {first} {:.2} ms (max {:.1}), {second} {:.2} ms (max {:.1}); because of change/picture/capture/readback/hold/press/canvas2d {:?}",
                self.count,
                since.elapsed().as_secs_f64(),
                self.paint[0] / n,
                self.paint[1],
                self.hand[0] / n,
                self.hand[1],
                self.causes,
            ));
            *self = Self::default();
        }
    }
}

#[cfg(windows)]
thread_local! {
    static PANEL_INPUT: std::cell::RefCell<PanelInput> = std::cell::RefCell::default();
}

use super::{Rect, Snapshot, Still};
use exact_grants::{GrantSet, Operation};
use std::thread::{self, JoinHandle};
use windows::{
    core::{factory, w, Error, Result, BOOL},
    Graphics::Capture::{GraphicsCaptureItem, GraphicsCaptureSession},
    Win32::{
        Foundation::{E_ABORT, E_ACCESSDENIED, E_FAIL, LPARAM, POINT, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        System::WinRT::{
            Graphics::Capture::IGraphicsCaptureItemInterop, RoInitialize, RoUninitialize,
            RO_INIT_MULTITHREADED,
        },
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

mod frame;

fn grant(grants: &GrantSet) -> Result<()> {
    if grants.permits(&Operation::NativeModule {
        module: "screen-capture".into(),
        op: "captureScreens".into(),
    }) {
        Ok(())
    } else {
        Err(Error::new(
            E_ACCESSDENIED,
            "Grant screen-capture.captureScreens before requesting a still",
        ))
    }
}

/// Keep in the requesting session until its next capture action or teardown.
pub struct Consent(());

impl Consent {
    pub fn request(grants: &GrantSet) -> Result<Self> {
        Self::authorize(grants, || unsafe {
            MessageBoxW(
                None,
                w!("Allow this app to take one screenshot of every display and read the pointer position on your next capture action?"),
                w!("Capture all displays"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
            ) == IDYES
        })
    }

    fn authorize(grants: &GrantSet, confirm: impl FnOnce() -> bool) -> Result<Self> {
        grant(grants)?;
        confirm()
            .then_some(Self(()))
            .ok_or_else(|| Error::new(E_ACCESSDENIED, "Screen capture declined"))
    }

    /// Call on the capture action. Present the overlay only after the worker succeeds.
    /// `wanted` answers on the worker whether the requesting session still lives.
    pub fn capture(
        self,
        current: &GrantSet,
        wanted: impl Fn() -> bool + Send + 'static,
    ) -> Result<JoinHandle<Result<Snapshot>>> {
        self.start(current, move || desktop(&wanted))
    }

    fn start(
        self,
        current: &GrantSet,
        worker: impl FnOnce() -> Result<Snapshot> + Send + 'static,
    ) -> Result<JoinHandle<Result<Snapshot>>> {
        grant(current)?;
        thread::Builder::new()
            .spawn(move || {
                unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
                let result = worker();
                unsafe { RoUninitialize() };
                result
            })
            .map_err(|_| Error::new(E_FAIL, "Could not start the screen capture worker"))
    }
}

#[derive(PartialEq)]
struct Monitor {
    handle: HMONITOR,
    bounds: Rect,
    dpi: u32,
}

fn monitors() -> Result<Vec<Monitor>> {
    unsafe extern "system" fn visit(
        handle: HMONITOR,
        _: HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // EnumDisplayMonitors calls synchronously with the vector borrowed below.
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let RECT {
            left,
            top,
            right,
            bottom,
        } = unsafe { *rect };
        let mut dpi = 0;
        let mut vertical = 0;
        if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical) }.is_err()
            || dpi == 0
            || left >= right
            || top >= bottom
        {
            return BOOL(0);
        }
        list.push(Monitor {
            handle,
            bounds: Rect {
                left,
                top,
                right,
                bottom,
            },
            dpi,
        });
        BOOL(1)
    }
    let mut list = Vec::<Monitor>::new();
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(visit),
            LPARAM(&mut list as *mut _ as isize),
        )
    }
    .ok()?;
    if list.is_empty() {
        return Err(Error::new(E_FAIL, "Connect a display and retry capture"));
    }
    Ok(list)
}

fn desktop(wanted: &dyn Fn() -> bool) -> Result<Snapshot> {
    // This worker exits after one request. Never change the UI thread's DPI context.
    if unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .0
        .is_null()
        || !GraphicsCaptureSession::IsSupported()?
    {
        return Err(Error::new(
            E_FAIL,
            "Per-monitor Windows Graphics Capture unavailable",
        ));
    }
    let monitors_before = monitors()?;
    let mut cursor = POINT::default();
    unsafe { GetPhysicalCursorPos(&mut cursor)? };
    let pointer = (cursor.x, cursor.y);
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let device = frame::device()?;
    let displays = freeze(
        &monitors_before,
        wanted,
        |monitor| {
            let item = unsafe { interop.CreateForMonitor(monitor.handle)? };
            frame::Pending::start(&device, item, monitor.bounds)
        },
        frame::Pending::read,
    )?;
    validate_layout(&monitors_before, &monitors()?, pointer)?;
    Ok(Snapshot { pointer, displays })
}

fn validate_layout(before: &[Monitor], after: &[Monitor], pointer: (i32, i32)) -> Result<()> {
    if before != after
        || !after
            .iter()
            .any(|m| m.bounds.pixel(pointer.0, pointer.1).is_some())
    {
        return Err(Error::new(E_FAIL, "Display layout changed. Retry capture"));
    }
    Ok(())
}

fn freeze<T>(
    monitors: &[Monitor],
    wanted: &dyn Fn() -> bool,
    mut start: impl FnMut(&Monitor) -> Result<T>,
    mut read: impl FnMut(T) -> Result<Vec<u8>>,
) -> Result<Vec<Still>> {
    let pending = monitors
        .iter()
        .map(|monitor| {
            wanted()
                .then(|| start(monitor))
                .unwrap_or_else(|| Err(Error::new(E_ABORT, "The capture request ended")))
        })
        .collect::<Result<Vec<_>>>()?;
    monitors
        .iter()
        .zip(pending)
        .map(|(monitor, frame)| {
            Ok(Still {
                bounds: monitor.bounds,
                dpi: monitor.dpi,
                bgra: read(frame)?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;

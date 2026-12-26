//! The C interface of an app's `surface.so`, as `game/surface/linux/src/ffi.rs` defines it.
use super::thread::Inbox;
use std::{ffi::c_void, path::Path, ptr, sync::Arc};

type Handle = *mut c_void;

#[repr(C)]
struct Host {
    context: *mut c_void,
    signal: extern "C" fn(*mut c_void),
    release: extern "C" fn(*mut c_void),
}

macro_rules! library {
    ($($name:ident = $symbol:literal($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Library {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }
        impl Library {
            fn open(file: &Path) -> Result<Self, libloading::Error> {
                // SAFETY: The digest in the package says that the app's own build wrote this
                // file, which exports these functions with these types.
                unsafe {
                    let library = libloading::Library::new(file)?;
                    let read = Self { $($name: *library.get($symbol)?,)* };
                    // A thread that the app started can still run its code.
                    std::mem::forget(library);
                    Ok(read)
                }
            }
        }
    };
}
library! {
    open = b"exact_linux_surface_open_v1\0"(*const u8, usize, Host) -> Handle;
    pass = b"exact_linux_surface_pass_v1\0"(Handle, u64, u8, *const u8, usize);
    point = b"exact_linux_surface_point_v1\0"(Handle, u64, u8, u8, u8, u8, u8, f32, f32, f32, f32);
    state = b"exact_linux_surface_state_v1\0"(Handle, u64, u8);
    frame = b"exact_linux_surface_frame_v1\0"(Handle, u32, u32, f32, u64, u64, *mut *const u8) -> u64;
    take = b"exact_linux_surface_take_v1\0"(Handle, u8, *mut *const u8, *mut usize) -> bool;
    close = b"exact_linux_surface_close_v1\0"(Handle);
}

/// What the library passes on, each with its number there.
#[derive(Clone, Copy)]
pub(super) enum Text {
    Args = 0,
    Message = 1,
    KeyDown = 2,
    KeyUp = 3,
}
#[derive(Clone, Copy)]
pub(super) enum Told {
    Message = 0,
    Record = 1,
    Description = 2,
    Error = 3,
}

/// When to ask for the next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Again {
    Rest,
    Frame,
    At(u64),
}

/// A pointer (0), a turn of the wheel (1) or a pinch (2), in the numbers of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Point {
    pub kind: u8,
    pub phase: u8,
    pub contact: u8,
    pub button: u8,
    pub flags: u8,
    pub at: [f32; 2],
    pub delta: [f32; 2],
}

extern "C" fn signal(context: *mut c_void) {
    // SAFETY: `Session::open` made the context, and the library has not released it.
    unsafe { &*context.cast::<Inbox>() }.wake();
}
extern "C" fn release(context: *mut c_void) {
    // SAFETY: `Session::open` made it with `Arc::into_raw`. The library releases it once.
    drop(unsafe { Arc::from_raw(context.cast::<Inbox>()) });
}

/// An open surface. The thread that opened it makes every call.
pub(super) struct Session {
    library: Library,
    handle: Handle,
}
// SAFETY, for each call below: `handle` is open until the drop, and it is not `Send`, so this is
// the thread that opened it. The library reads what a call lends only during that call.
impl Session {
    pub fn open(file: &Path, name: &str, inbox: Arc<Inbox>) -> Result<Self, String> {
        let library = Library::open(file).map_err(|e| e.to_string())?;
        let host = Host {
            context: Arc::into_raw(inbox).cast_mut().cast(),
            signal,
            release,
        };
        let handle = unsafe { (library.open)(name.as_ptr(), name.len(), host) };
        Ok(Self { library, handle })
    }
    pub fn pass(&mut self, at: u64, kind: Text, bytes: &[u8]) {
        let (ptr, len) = (bytes.as_ptr(), bytes.len());
        unsafe { (self.library.pass)(self.handle, at, kind as u8, ptr, len) }
    }
    pub fn point(&mut self, at: u64, p: Point) {
        let ([x, y], [dx, dy]) = (p.at, p.delta);
        let point = self.library.point;
        unsafe {
            point(
                self.handle,
                at,
                p.kind,
                p.phase,
                p.contact,
                p.button,
                p.flags,
                x,
                y,
                dx,
                dy,
            )
        }
    }
    pub fn focus(&mut self, at: u64, focused: bool) {
        unsafe { (self.library.state)(self.handle, at, focused.into()) }
    }
    pub fn show(&mut self, at: u64, shown: bool) {
        unsafe { (self.library.state)(self.handle, at, 2 + u8::from(shown)) }
    }
    /// The rows of a new picture in RGBA8, or none while the last one stays.
    pub fn frame(
        &mut self,
        [width, height]: [u32; 2],
        scale: f32,
        at: u64,
        period: u64,
    ) -> (Option<&[u8]>, Again) {
        let mut rgba = ptr::null();
        let frame = self.library.frame;
        let next = unsafe { frame(self.handle, width, height, scale, at, period, &mut rgba) };
        let again = match next {
            0 => Again::Rest,
            1 => Again::Frame,
            at => Again::At(at),
        };
        let len = width as usize * height as usize * 4;
        let picture = (!rgba.is_null()).then(|| unsafe { std::slice::from_raw_parts(rgba, len) });
        (picture, again)
    }
    pub fn take(&mut self, told: Told) -> Option<String> {
        let (mut ptr, mut len) = (ptr::null(), 0);
        let found = unsafe { (self.library.take)(self.handle, told as u8, &mut ptr, &mut len) };
        found.then(|| {
            let text = unsafe { std::slice::from_raw_parts(ptr, len) };
            String::from_utf8_lossy(text).into_owned()
        })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe { (self.library.close)(self.handle) }
    }
}

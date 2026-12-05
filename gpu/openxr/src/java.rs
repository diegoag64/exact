//! The Java side of the session: the process's VM and application
//! `Context` (kept by `xr_android_init`), the activity the runtime is given,
//! the app's external files directory (where the debug files are), and the
//! log (logcat, tag `exact-xr`).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

// ---------------------------------------------------------------- logging

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// One line to logcat under the tag `exact-xr` (info), or warn.
pub fn log(warn: bool, line: &str) {
    let text = CString::new(line.replace('\0', " ")).unwrap_or_default();
    // SAFETY: two NUL-terminated strings.
    unsafe {
        __android_log_write(
            if warn { 5 } else { 4 },
            c"exact-xr".as_ptr(),
            text.as_ptr(),
        )
    };
}

// ---------------------------------------------------------------- Java

/// The process's Java VM and a global reference to the application
/// `Context`, which [`android_init`] keeps.
pub(crate) struct Java {
    pub(crate) vm: *mut jni_sys::JavaVM,
    context: jni_sys::jobject,
}
// SAFETY: a JavaVM pointer and a global reference are valid on every thread.
unsafe impl Send for Java {}
unsafe impl Sync for Java {}
pub(crate) static JAVA: OnceLock<Java> = OnceLock::new();

/// `xr_android_init`: keep the VM and the application's `Context` for the
/// session made later.
///
/// # Safety
/// `env` is the calling thread's live `JNIEnv*` and `context` a live
/// reference to the application `Context`.
pub(crate) unsafe fn android_init(
    vm: *mut c_void,
    env: *mut c_void,
    context: *mut c_void,
) -> Result<(), String> {
    let env = env as *mut jni_sys::JNIEnv;
    // SAFETY: the caller's contract.
    let context = unsafe {
        ((**env).NewGlobalRef.ok_or("no NewGlobalRef")?)(env, context as jni_sys::jobject)
    };
    if context.is_null() {
        return Err("no global reference to the application Context".into());
    }
    let _ = JAVA.set(Java {
        vm: vm as *mut jni_sys::JavaVM,
        context,
    });
    Ok(())
}

/// This thread attached to the VM for the guard's life (detached after, if
/// it was not attached before).
pub(crate) struct Attached {
    vm: *mut jni_sys::JavaVM,
    pub(crate) env: *mut jni_sys::JNIEnv,
    detach: bool,
}

impl Attached {
    pub(crate) fn new(vm: *mut jni_sys::JavaVM) -> Result<Self, String> {
        let mut env: *mut c_void = std::ptr::null_mut();
        // SAFETY: a live VM.
        unsafe {
            let invoke = &**vm;
            if (invoke.GetEnv.unwrap())(vm, &mut env, jni_sys::JNI_VERSION_1_6) == jni_sys::JNI_OK {
                return Ok(Self {
                    vm,
                    env: env.cast(),
                    detach: false,
                });
            }
            if (invoke.AttachCurrentThread.unwrap())(vm, &mut env, std::ptr::null_mut())
                != jni_sys::JNI_OK
            {
                return Err("could not attach this thread to the Java VM".into());
            }
        }
        Ok(Self {
            vm,
            env: env.cast(),
            detach: true,
        })
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        if self.detach {
            // SAFETY: attached by `new` on this thread.
            unsafe { ((**self.vm).DetachCurrentThread.unwrap())(self.vm) };
        }
    }
}

/// Whether the last JNI call threw; the exception is cleared.
///
/// # Safety
/// `env` is the calling thread's live `JNIEnv*`.
unsafe fn threw(env: *mut jni_sys::JNIEnv) -> bool {
    // SAFETY: the caller's contract.
    unsafe {
        let e = &**env;
        let threw = (e.ExceptionCheck.unwrap())(env) != 0;
        if threw {
            (e.ExceptionClear.unwrap())(env);
        }
        threw
    }
}

/// The app's `dev.exact.canvas.Immersive`, by the app's own class loader (a
/// native thread's `FindClass` knows only the system's).
fn immersive(java: &Java, env: *mut jni_sys::JNIEnv) -> Option<jni_sys::jclass> {
    // SAFETY: JNI calls on an attached thread with live references; every
    // exception is cleared before the next call.
    unsafe {
        let e = &**env;
        let class = (e.GetObjectClass.unwrap())(env, java.context);
        let get_loader = (e.GetMethodID.unwrap())(
            env,
            class,
            c"getClassLoader".as_ptr(),
            c"()Ljava/lang/ClassLoader;".as_ptr(),
        );
        let loader =
            (e.CallObjectMethodA.unwrap())(env, java.context, get_loader, std::ptr::null());
        if threw(env) || loader.is_null() {
            return None;
        }
        let loader_class = (e.GetObjectClass.unwrap())(env, loader);
        let load = (e.GetMethodID.unwrap())(
            env,
            loader_class,
            c"loadClass".as_ptr(),
            c"(Ljava/lang/String;)Ljava/lang/Class;".as_ptr(),
        );
        let name = (e.NewStringUTF.unwrap())(env, c"dev.exact.canvas.Immersive".as_ptr());
        let args = [jni_sys::jvalue { l: name }];
        let immersive = (e.CallObjectMethodA.unwrap())(env, loader, load, args.as_ptr());
        (!threw(env) && !immersive.is_null()).then_some(immersive)
    }
}

/// The activity the reader registered (`dev.exact.canvas.Immersive.activity`),
/// as a global reference, else the application Context.
pub(crate) fn activity(java: &Java, env: *mut jni_sys::JNIEnv) -> jni_sys::jobject {
    let Some(immersive) = immersive(java, env) else {
        log(
            true,
            "no dev.exact.canvas.Immersive: the session is given the application Context",
        );
        return java.context;
    };
    // SAFETY: JNI calls on an attached thread with live references; every
    // exception is cleared before the next call.
    unsafe {
        let e = &**env;
        let field = (e.GetStaticFieldID.unwrap())(
            env,
            immersive,
            c"activity".as_ptr(),
            c"Landroid/app/Activity;".as_ptr(),
        );
        if threw(env) || field.is_null() {
            return java.context;
        }
        // The activity is made before the host boots; give it a moment.
        for _ in 0..200 {
            let activity = (e.GetStaticObjectField.unwrap())(env, immersive, field);
            if !activity.is_null() {
                return (e.NewGlobalRef.unwrap())(env, activity);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        log(
            true,
            "no activity registered: the session is given the application Context",
        );
        java.context
    }
}

/// This thread attached to the app's VM.
pub(crate) fn attach() -> Result<Attached, String> {
    Attached::new(JAVA.get().ok_or("no Java VM")?.vm)
}

/// A static method of `Immersive`, called by `call` on this thread.
///
/// # Safety
/// `signature` is `name`'s, and `call` calls it as the kind it is.
unsafe fn call_immersive<T>(
    name: &CStr,
    signature: &CStr,
    call: impl FnOnce(*mut jni_sys::JNIEnv, jni_sys::jclass, jni_sys::jmethodID) -> T,
) -> Result<T, String> {
    let java = JAVA.get().ok_or("no Java VM")?;
    let attached = attach()?;
    let env = attached.env;
    let class = immersive(java, env).ok_or("no dev.exact.canvas.Immersive")?;
    // SAFETY: JNI calls on an attached thread with live references, and the
    // caller's contract.
    unsafe {
        let method =
            ((**env).GetStaticMethodID.unwrap())(env, class, name.as_ptr(), signature.as_ptr());
        if threw(env) || method.is_null() {
            return Err(format!("no Immersive.{}", name.to_string_lossy()));
        }
        let value = call(env, class, method);
        if threw(env) {
            return Err(format!("Immersive.{} threw", name.to_string_lossy()));
        }
        Ok(value)
    }
}

/// Android lays the app's page out at `width` by `height` pixels, `scale`
/// times the display's density, and draws it into `surface` from now on
/// (`Immersive.drawPage`). An error where the app has no page to draw.
///
/// # Safety
/// `surface` is a live reference to an `android.view.Surface`.
pub(crate) unsafe fn draw_page(
    surface: jni_sys::jobject,
    (width, height): (i32, i32),
    scale: f32,
) -> Result<(), String> {
    let args = [
        jni_sys::jvalue { l: surface },
        jni_sys::jvalue { i: width },
        jni_sys::jvalue { i: height },
        jni_sys::jvalue { f: scale },
    ];
    // SAFETY: `static boolean drawPage(Surface, int, int, float)`, and the
    // caller's contract.
    let drawn = unsafe {
        call_immersive(
            c"drawPage",
            c"(Landroid/view/Surface;IIF)Z",
            |env, class, method| {
                ((**env).CallStaticBooleanMethodA.unwrap())(env, class, method, args.as_ptr())
            },
        )
    }?;
    if drawn != 0 {
        Ok(())
    } else {
        Err("the activity has no page to draw".into())
    }
}

/// Android draws the pointer into `surface`, `size` pixels a side, once
/// (`Immersive.drawPointer`).
///
/// # Safety
/// `surface` is a live reference to an `android.view.Surface`.
pub(crate) unsafe fn draw_pointer(surface: jni_sys::jobject, size: i32) -> Result<(), String> {
    let args = [jni_sys::jvalue { l: surface }, jni_sys::jvalue { i: size }];
    // SAFETY: `static void drawPointer(Surface, int)`, and the caller's contract.
    unsafe {
        call_immersive(
            c"drawPointer",
            c"(Landroid/view/Surface;I)V",
            |env, class, method| {
                ((**env).CallStaticVoidMethodA.unwrap())(env, class, method, args.as_ptr())
            },
        )
    }
}

/// A frame is done: Android draws the page's next picture now, if it has
/// changed (`Immersive.pageFrame`).
pub(crate) fn page_frame() {
    // SAFETY: `static void pageFrame()`.
    let told = unsafe {
        call_immersive(c"pageFrame", c"()V", |env, class, method| {
            ((**env).CallStaticVoidMethodA.unwrap())(env, class, method, std::ptr::null())
        })
    };
    if let Err(e) = told {
        log(true, &format!("page panel: {e}"));
    }
}

/// Where the hands point on the page, in its pixels, whether they press there,
/// and how a thumbstick pushes it (`Immersive.pagePoint`); None nowhere.
pub(crate) fn page_point(point: Option<([f32; 2], bool, [f32; 2])>) {
    let ([x, y], pressed, [across, down]) = point.unwrap_or_default();
    let args = [
        jni_sys::jvalue {
            z: point.is_some().into(),
        },
        jni_sys::jvalue { z: pressed.into() },
        jni_sys::jvalue { f: x },
        jni_sys::jvalue { f: y },
        jni_sys::jvalue { f: across },
        jni_sys::jvalue { f: down },
    ];
    // SAFETY: `static void pagePoint(boolean, boolean, float, float, float, float)`.
    let told = unsafe {
        call_immersive(c"pagePoint", c"(ZZFFFF)V", |env, class, method| {
            ((**env).CallStaticVoidMethodA.unwrap())(env, class, method, args.as_ptr())
        })
    };
    if let Err(e) = told {
        log(true, &format!("page panel: {e}"));
    }
}

/// The part of the page Android draws into its surface now: its left and top,
/// its width and height, in pixels (`Immersive.pageShows`). Once this returns
/// from None, nothing draws there.
pub(crate) fn page_shows(part: Option<[i32; 4]>) {
    let args = part.unwrap_or_default().map(|i| jni_sys::jvalue { i });
    // SAFETY: `static void pageShows(int, int, int, int)`.
    let told = unsafe {
        call_immersive(c"pageShows", c"(IIII)V", |env, class, method| {
            ((**env).CallStaticVoidMethodA.unwrap())(env, class, method, args.as_ptr())
        })
    };
    if let Err(e) = told {
        log(true, &format!("page panel: {e}"));
    }
}

/// The application's external files directory
/// (`Context.getExternalFilesDir(null)`, made if missing): where `adb` reads
/// and writes a debug build's and a release build's files alike.
fn external_files_dir(java: &Java) -> Option<PathBuf> {
    let attached = Attached::new(java.vm).ok()?;
    let env = attached.env;
    // SAFETY: JNI calls on an attached thread with live references; every
    // exception is cleared before the next call.
    unsafe {
        let e = &**env;
        let failed = || {
            if (e.ExceptionCheck.unwrap())(env) != 0 {
                (e.ExceptionClear.unwrap())(env);
                true
            } else {
                false
            }
        };
        let class = (e.GetObjectClass.unwrap())(env, java.context);
        let method = (e.GetMethodID.unwrap())(
            env,
            class,
            c"getExternalFilesDir".as_ptr(),
            c"(Ljava/lang/String;)Ljava/io/File;".as_ptr(),
        );
        if failed() || method.is_null() {
            return None;
        }
        let args = [jni_sys::jvalue {
            l: std::ptr::null_mut(),
        }];
        let file = (e.CallObjectMethodA.unwrap())(env, java.context, method, args.as_ptr());
        if failed() || file.is_null() {
            return None;
        }
        let file_class = (e.GetObjectClass.unwrap())(env, file);
        let path = (e.GetMethodID.unwrap())(
            env,
            file_class,
            c"getAbsolutePath".as_ptr(),
            c"()Ljava/lang/String;".as_ptr(),
        );
        let text = (e.CallObjectMethodA.unwrap())(env, file, path, std::ptr::null());
        if failed() || text.is_null() {
            return None;
        }
        let chars = (e.GetStringUTFChars.unwrap())(env, text, std::ptr::null_mut());
        if chars.is_null() {
            return None;
        }
        let dir = CStr::from_ptr(chars).to_string_lossy().into_owned();
        (e.ReleaseStringUTFChars.unwrap())(env, text, chars);
        Some(PathBuf::from(dir))
    }
}

/// The app's external files directory, where the debug files are.
pub(crate) fn files_dir() -> Option<PathBuf> {
    JAVA.get().and_then(external_files_dir)
}

/// The debug switches (`docs/quest.md`, "Debug switches"): the `xr-debug`
/// file's words, read once, before the device exists.
pub(crate) fn debug_switches() -> &'static str {
    static WORDS: OnceLock<String> = OnceLock::new();
    WORDS.get_or_init(|| {
        files_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join("xr-debug")).ok())
            .unwrap_or_default()
    })
}

/// Whether debug switch `name` is on.
pub(crate) fn debug_switch(name: &str) -> bool {
    debug_switches().split_whitespace().any(|w| w == name)
}

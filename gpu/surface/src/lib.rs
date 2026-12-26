//! A canvas that an app draws with its own shaders (LLP 1009).
//!
//! The app's crate implements [`Surface`] and names the type under `surfaces` in `app.json`.
//! A host mounts it for the `canvas` that names it, and [`Stage`] runs it in `cargo test`.
#![forbid(unsafe_code)]

mod gpu;
mod input;
mod pipeline;
mod runner;
mod stage;

pub use exact_gpu_device::{
    self as device, BindGroup, BindGroupLayout, Binding, BindingKind, BindingLayout,
    BindingResource, Buffer, Command, Format, Frame, Handle, Stages, Texture, Topology,
    VertexFormat,
};
pub use gpu::{Gpu, Pass, VertexBuffer};
pub use input::{Input, Key, Phase, Pointer};
pub use pipeline::{Blend, Bundle, Pipeline, Shader};
pub use runner::{Answer, Runner};
pub use stage::Stage;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

/// The longest record that [`Cx::publish`] takes, in bytes.
pub const MAX_RECORD_BYTES: usize = 65_536;

/// Why a surface cannot go on. It ends the surface, not the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);
impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Self(why.into())
    }
}
impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Self(why)
    }
}
impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Refusal {}

/// A drawing that lives as long as its `canvas`. Every call is made on the surface's own
/// frame thread, so the type needs no locks and need not be `Send`.
pub trait Surface: Sized {
    /// The arguments that the `canvas` passes. No host passes any yet, so a build refuses a
    /// surface that declares one.
    const ARGS: &'static [Arg] = &[];
    /// Every render pipeline, which the build reads and compiles. Declare the same list for
    /// every target: a [`Pass`] names a pipeline by its place in it.
    const PIPELINES: &'static [Pipeline];

    /// Runs once for each mount, before there is a GPU.
    fn new(cx: &mut Cx) -> Result<Self, Refusal>;
    /// Makes buffers and textures. Runs before the first `draw`, and again after the system
    /// has taken the GPU away, when every handle from before is dead.
    fn device(&mut self, gpu: &mut Gpu<'_>) -> Result<(), Refusal>;
    /// Takes the latest arguments, before the first `draw` and after a change.
    fn args(&mut self, _args: &Args, _cx: &mut Cx) -> Result<(), Refusal> {
        Ok(())
    }
    /// Takes one event. A `draw` follows.
    fn input(&mut self, _input: Input<'_>, _cx: &mut Cx) {}
    /// Draws once after an event, a resize or a wake, and when [`Next`] asked for it.
    /// Without a [`Gpu::pass`] the picture stays as it is.
    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal>;
}

/// When to draw again if nothing else happens first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Only after an event, a resize or a wake. A surface at rest costs no work.
    Rest,
    /// Once [`View::time`] has reached this time.
    At(Duration),
    /// On the display's next update.
    Frame,
}

/// What a `draw` draws into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// Pixels for each point.
    pub scale: f32,
    /// When the display shows this frame, counted from the mount's first frame.
    pub time: Duration,
    /// Whether the surface's window takes input. A surface starts with focus.
    pub focused: bool,
}

/// What a surface says to the app, and how another thread wakes it.
pub struct Cx {
    waker: Waker,
    record: Option<String>,
}
impl Cx {
    /// Gives the app a JSON object, which it reads with `exactSurface(name)`. The app sees the
    /// newest one: an object that it has not read yet is replaced.
    pub fn publish(&mut self, json: impl Into<String>) -> Result<(), Refusal> {
        let json = json.into();
        let text = json.trim();
        if json.len() > MAX_RECORD_BYTES || !text.starts_with('{') || !text.ends_with('}') {
            return Err(
                format!("Publish one JSON object of at most {MAX_RECORD_BYTES} bytes.").into(),
            );
        }
        self.record = Some(json);
        Ok(())
    }
    /// A handle that any thread can keep to ask for a frame.
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }
}

/// Asks for one `draw`, from any thread. Store what the `draw` reads before the call.
#[derive(Clone)]
pub struct Waker(Arc<Wake>);
struct Wake {
    woken: AtomicBool,
    signal: Box<dyn Fn() + Send + Sync>,
}
impl Waker {
    pub(crate) fn new(signal: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(Wake {
            woken: AtomicBool::new(false),
            signal: Box::new(signal),
        }))
    }
    /// Calls before the `draw` begins ask for one `draw` together. A call during a `draw` asks
    /// for one more, and a call after the unmount does nothing.
    pub fn wake(&self) {
        self.0.woken.store(true, SeqCst);
        (self.0.signal)();
    }
    pub(crate) fn take(&self) -> bool {
        self.0.woken.swap(false, SeqCst)
    }
    pub(crate) fn woken(&self) -> bool {
        self.0.woken.load(SeqCst)
    }
}

/// One argument that a `canvas` passes to its surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arg {
    pub name: &'static str,
    pub text: bool,
}
impl Arg {
    pub const fn number(name: &'static str) -> Self {
        Self { name, text: false }
    }
    pub const fn string(name: &'static str) -> Self {
        Self { name, text: true }
    }
}

/// The values of [`Surface::ARGS`], by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    numbers: Vec<(&'static str, f64)>,
    strings: Vec<(&'static str, String)>,
}
impl Args {
    pub fn with_number(mut self, name: &'static str, value: f64) -> Self {
        self.numbers.push((name, value));
        self
    }
    pub fn with_string(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.strings.push((name, value.into()));
        self
    }
    pub fn number(&self, name: &str) -> Result<f64, Refusal> {
        let row = self.numbers.iter().find(|(n, _)| *n == name);
        row.map(|(_, v)| *v).ok_or_else(|| missing(name, "number"))
    }
    pub fn string(&self, name: &str) -> Result<&str, Refusal> {
        let row = self.strings.iter().find(|(n, _)| *n == name);
        row.map(|(_, v)| v.as_str())
            .ok_or_else(|| missing(name, "string"))
    }
}
fn missing(name: &str, kind: &str) -> Refusal {
    format!("The canvas passes no {kind} named {name}. Declare it in ARGS.").into()
}

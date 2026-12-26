use crate::gpu::State;
use crate::{
    Args, Bundle, Cx, Format, Frame, Gpu, Handle, Input, Key, Next, Phase, Pointer, Refusal,
    Surface, Texture, View, Waker,
};
use std::time::Duration;

/// What one frame of a [`Runner`] gives its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The picture to present. None leaves the last one on the display.
    pub picture: Option<Handle<Texture>>,
    /// When to ask again. [`Next::At`] is on the clock that the host passed.
    pub next: Next,
}

/// Holds one surface to the rules of [`Surface`], for a host and for [`Stage`](crate::Stage).
#[doc(hidden)]
pub struct Runner<S> {
    pub surface: S,
    cx: Cx,
    gpu: Option<State>,
    /// Whether the surface has made its resources on this device.
    made: bool,
    size: [u32; 2],
    scale: f32,
    focused: bool,
    hidden: bool,
    start: Option<Duration>,
    next: Next,
    due: bool,
    owed: bool,
    pointer: Option<[f32; 2]>,
    keys: Vec<String>,
}

impl<S: Surface> Runner<S> {
    /// `signal` tells the host's thread that a frame is wanted.
    pub fn new(signal: impl Fn() + Send + Sync + 'static) -> Result<Self, Refusal> {
        let mut cx = Cx {
            waker: Waker::new(signal),
            record: None,
        };
        Ok(Self {
            surface: S::new(&mut cx)?,
            cx,
            gpu: None,
            made: false,
            size: [0; 2],
            scale: 1.0,
            focused: true,
            hidden: false,
            start: None,
            next: Next::Rest,
            due: true,
            owed: false,
            pointer: None,
            keys: Vec::new(),
        })
    }
    /// Starts on a device. Without a bundle the device compiles the WGSL.
    pub fn device(&mut self, generation: u32, format: Format, bundle: Option<&Bundle<'_>>) {
        let keys = bundle.map_or_else(Vec::new, |bundle| bundle.keys.clone());
        self.gpu = Some(State::new(generation, format, keys));
        self.made = false;
        self.due = true;
    }
    pub fn args(&mut self, args: &Args) -> Result<(), Refusal> {
        self.due = true;
        self.surface.args(args, &mut self.cx)
    }
    pub fn resize(&mut self, size: [u32; 2], scale: f32) {
        self.due |= (self.size, self.scale) != (size, scale);
        (self.size, self.scale) = (size, scale);
    }
    /// Delivers one event. A press while the surface is hidden or has no focus is not one,
    /// nor is the move or release of what is not held.
    pub fn input(&mut self, input: Input<'_>) {
        let away = self.hidden || !self.focused;
        match input {
            Input::Pointer(Pointer {
                phase: Phase::Down, ..
            })
            | Input::Key(Key { down: true, .. })
                if away =>
            {
                return;
            }
            Input::Pointer(Pointer { phase, at }) => {
                if (phase == Phase::Down) == self.pointer.is_some() {
                    return;
                }
                self.pointer = matches!(phase, Phase::Down | Phase::Move).then_some(at);
            }
            Input::Key(Key { code, down: true }) => {
                if !self.keys.iter().any(|held| held == code) {
                    self.keys.push(code.into());
                }
            }
            Input::Key(Key { code, down: false }) => {
                let Some(held) = self.keys.iter().position(|held| held == code) else {
                    return;
                };
                self.keys.swap_remove(held);
            }
            Input::Focus(focused) => {
                if focused == self.focused {
                    return;
                }
                self.release();
                self.focused = focused;
            }
            Input::Message(_) => {}
        }
        self.due = true;
        self.surface.input(input, &mut self.cx);
    }
    fn release(&mut self) {
        if let Some(at) = self.pointer {
            let phase = Phase::Cancel;
            self.input(Input::Pointer(Pointer { phase, at }));
        }
        while let Some(code) = self.keys.last().cloned() {
            let code = code.as_str();
            self.input(Input::Key(Key { code, down: false }));
        }
    }
    /// A hidden surface keeps its state and draws nothing.
    pub fn hide(&mut self, hidden: bool) {
        if hidden {
            self.release();
        }
        self.hidden = hidden;
        self.due = true;
    }
    /// The last picture did not reach the display, so the next frame presents it again.
    pub fn skipped(&mut self) {
        self.owed = true;
    }
    /// Whether a frame is wanted now, whatever [`Answer::next`] said.
    pub fn wanted(&self) -> bool {
        !self.hidden && (self.due || self.owed || self.cx.waker.woken())
    }
    /// The object that the surface published since the last call.
    pub fn record(&mut self) -> Option<String> {
        self.cx.record.take()
    }
    /// Draws if anything asks for it. `now` is when the display shows this frame.
    pub fn frame(&mut self, now: Duration, out: &mut Frame) -> Result<Answer, Refusal> {
        let idle = Answer {
            picture: None,
            next: Next::Rest,
        };
        let Some(gpu) = self
            .gpu
            .as_mut()
            .filter(|_| !self.hidden && !self.size.contains(&0))
        else {
            return Ok(idle);
        };
        if !self.made {
            let mut gpu = Gpu::new(gpu, out, S::PIPELINES, None);
            gpu.declare()?;
            self.surface.device(&mut gpu)?;
            gpu.finish()?;
            self.made = true;
        }
        let start = *self.start.get_or_insert(now);
        let time = now.saturating_sub(start);
        let asked = match self.next {
            Next::Rest => false,
            Next::At(at) => time >= at,
            Next::Frame => true,
        };
        // The flag clears before the draw, so a wake during it asks for one more.
        let woken = self.cx.waker.take();
        let mut shows = std::mem::take(&mut self.owed);
        if std::mem::take(&mut self.due) || woken || asked {
            let view = View {
                size: self.size,
                scale: self.scale,
                time,
                focused: self.focused,
            };
            let mut gpu = Gpu::new(gpu, out, S::PIPELINES, Some(self.size));
            self.next = self.surface.draw(&view, &mut gpu)?;
            gpu.finish()?;
            shows |= gpu.drawn;
        }
        let target = gpu
            .target
            .filter(|target| shows && target.size == self.size);
        Ok(Answer {
            picture: target.map(|target| target.texture),
            next: match self.next {
                _ if self.cx.waker.woken() => Next::Frame,
                Next::At(at) => Next::At(start.saturating_add(at)),
                next => next,
            },
        })
    }
}

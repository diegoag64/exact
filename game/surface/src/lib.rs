//! Hosts an app's `Surface` as a [`World`] on any host that mounts one (LLP 1009).
#![forbid(unsafe_code)]

use exact_game_host::{
    pressure_max_hz, Counts, Event, Failed, Format, Frame, FrameAnswer, FrameClock, HostTime,
    Input, Level, Made, Next, Occupancy, Origin, RecordAnswer, Refusal, RegisterBundle, Reply,
    ViewFacts, WallTime, World, MAX_RECORD_BYTES,
};
use exact_gpu_device::{NoticeWake, Presentation, ReplyBody};
use exact_gpu_surface::{self as surface, Bundle, Runner, Surface};
use std::{num::NonZeroU32, time::Duration};

const MAX_HZ: NonZeroU32 = NonZeroU32::new(120).unwrap();

/// What a host's device event means to a surface. None is an event it does not hear.
pub trait HostEvent {
    fn input(&self) -> Option<surface::Input<'_>>;
}

/// Mounts `S` with the shaders that the build baked for it. `wake` is the one that the
/// mount's channel signals.
pub fn make<S, E>(bundle: Option<&'static [u8]>, wake: NoticeWake) -> Result<Made<E>, Refusal>
where
    S: Surface + 'static,
    E: HostEvent,
{
    let signal = wake.clone();
    Ok(Made::Ready {
        world: Box::new(Hosted::<S> {
            runner: Runner::new(move || signal.request_draw()).map_err(refusal)?,
            bundle,
            wake,
            generation: 0,
            admitted: 0,
            hidden: false,
            interrupted: false,
            pressure: (Level::Nominal, Level::Nominal),
            origin: Origin::App,
            published: Origin::App,
            record: String::new(),
            sequence: 0,
            refused: None,
        }),
        occupancy: Occupancy::default(),
    })
}

fn refusal(why: surface::Refusal) -> Refusal {
    Refusal(why.0)
}

struct Hosted<S> {
    runner: Runner<S>,
    bundle: Option<&'static [u8]>,
    wake: NoticeWake,
    generation: u32,
    /// Inputs taken since the last frame. The surface hears each at once, so none waits.
    admitted: usize,
    hidden: bool,
    interrupted: bool,
    pressure: (Level, Level),
    /// The least privileged cause of a post so far, which later records carry.
    origin: Origin,
    published: Origin,
    record: String,
    sequence: u64,
    /// Commands that the device refused. The same ones would be refused after a recovery.
    refused: Option<Refusal>,
}

impl<S: Surface, E: HostEvent> World<E> for Hosted<S> {
    fn shaders(
        &mut self,
        format: Format,
        generation: u32,
        register: &mut RegisterBundle<'_>,
    ) -> Result<(), Refusal> {
        let bundle = self
            .bundle
            .map(|bytes| Bundle::decode(bytes, S::PIPELINES.len()))
            .transpose()
            .map_err(refusal)?;
        if let Some(bundle) = &bundle {
            register(bundle.manifest).map_err(Refusal)?;
        }
        self.generation = generation;
        self.runner.device(generation, format, bundle.as_ref());
        Ok(())
    }
    fn view(&mut self, facts: ViewFacts) -> Result<[u32; 2], Refusal> {
        let pixels = facts.pixels()?;
        self.runner.resize(pixels, facts.scale);
        Ok(pixels)
    }
    fn admit(&mut self, input: Input<'_, E>) -> Result<(), Refusal> {
        match input {
            Input::Device { event, .. } => {
                if let Some(input) = event.input() {
                    self.runner.input(input);
                }
            }
            Input::Post { text, .. } => {
                let (origin, text) = Origin::read(text);
                self.origin = self.origin.min(origin);
                self.runner.input(surface::Input::Message(text));
            }
            Input::Focus { focused, .. } => self.runner.input(surface::Input::Focus(focused)),
        }
        self.admitted += 1;
        Ok(())
    }
    fn frame(&mut self, clock: FrameClock, out: &mut Frame) -> Result<FrameAnswer, Failed> {
        let shown = Duration::from_nanos(clock.target.0);
        let answer = self.runner.frame(shown, out).map_err(refusal)?;
        let (memory, thermal) = self.pressure;
        Ok(FrameAnswer {
            next: match answer.next {
                surface::Next::Rest => Next::Rest,
                surface::Next::At(at) => {
                    Next::Sleep(HostTime(at.as_nanos().try_into().unwrap_or(u64::MAX)))
                }
                surface::Next::Frame => Next::Frame,
            },
            inputs: Counts {
                admitted: std::mem::take(&mut self.admitted),
                clamped: 0,
            },
            occupancy: Occupancy::default(),
            picture: answer.picture,
            max_hz: pressure_max_hz(memory, thermal, MAX_HZ),
        })
    }
    fn record(&mut self, out: &mut String) -> Result<RecordAnswer, Refusal> {
        let new = self.runner.record();
        let marks = self.origin != self.published && !self.record.is_empty();
        if new.is_none() && !marks {
            return Ok(RecordAnswer::default());
        }
        if let Some(record) = new {
            self.record = record;
        }
        // Set before the refusal, so that a record which is too long is refused once.
        self.published = self.origin;
        let record = self.origin.mark(&self.record);
        if record.len() > MAX_RECORD_BYTES {
            return Err(Refusal(format!(
                "The surface published more than {MAX_RECORD_BYTES} bytes with its mark."
            )));
        }
        out.push_str(&record);
        self.sequence += 1;
        Ok(RecordAnswer {
            sequence: Some(self.sequence),
            refused: Vec::new(),
        })
    }
    fn state(&mut self, event: Event, _at: WallTime) -> Result<(), Refusal> {
        match event {
            Event::Hide => self.hidden = true,
            Event::Show => self.hidden = false,
            Event::Interrupt => self.interrupted = true,
            Event::Restore => self.interrupted = false,
            Event::Recover => return self.refused.take().map_or(Ok(()), Err),
            _ => return Ok(()),
        }
        self.runner.hide(self.hidden || self.interrupted);
        Ok(())
    }
    fn pressure(&mut self, memory: Level, thermal: Level) {
        self.pressure = (memory, thermal);
    }
    fn replies(&mut self, replies: &[Reply]) {
        for reply in replies.iter().filter(|r| r.generation == self.generation) {
            if let ReplyBody::Refused(why) = &reply.body {
                let why = format!("command {}: {}", why.command_index, why.reason);
                self.refused = Some(Refusal(why));
            } else if matches!(reply.body, ReplyBody::Fault { .. })
                || reply.body.presentation_outcome() == Some(Presentation::PresentSkipped)
            {
                self.runner.skipped();
                self.wake.request_draw();
            }
        }
    }
    fn save(&mut self, _at: WallTime) -> Result<Vec<u8>, Refusal> {
        Ok(Vec::new())
    }
}

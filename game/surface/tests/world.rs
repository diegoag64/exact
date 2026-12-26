//! The adapter's side of a mount: what a host sees of an app's `Surface` (LLP 1009).
use exact_game_host::{
    Event, Format, Frame, FrameAnswer, FrameClock, HostTime, Input, Level, Made, Next, ViewFacts,
    WallTime, World,
};
use exact_game_surface::{make, HostEvent};
use exact_gpu_device::{NoticeWake, Refusal as Refused, Reply, ReplyBody, SubmissionId, SurfaceId};
use exact_gpu_surface::{
    self as surface, Cx, Gpu, Phase, Pipeline, Pointer, Refusal, Surface, View,
};

struct Tap;
impl HostEvent for Tap {
    fn input(&self) -> Option<surface::Input<'_>> {
        let (phase, at) = (Phase::Down, [0.0; 2]);
        Some(surface::Input::Pointer(Pointer { phase, at }))
    }
}

/// Publishes how often it drew, and wakes itself when told to.
struct Counter {
    waker: surface::Waker,
    draws: usize,
}
impl Surface for Counter {
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(cx: &mut Cx) -> Result<Self, Refusal> {
        let waker = cx.waker();
        Ok(Self { waker, draws: 0 })
    }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }
    fn input(&mut self, input: surface::Input<'_>, cx: &mut Cx) {
        match input {
            surface::Input::Message("wake") => self.waker.wake(),
            surface::Input::Message("fill") => {
                let pad = "x".repeat(surface::MAX_RECORD_BYTES - 8);
                cx.publish(format!("{{\"a\":\"{pad}\"}}")).unwrap();
            }
            _ => cx.publish(format!("{{\"draws\":{}}}", self.draws)).unwrap(),
        }
    }
    fn draw(&mut self, _view: &View, gpu: &mut Gpu<'_>) -> Result<surface::Next, Refusal> {
        self.draws += 1;
        gpu.pass([1.0; 4], |_| {})?;
        Ok(surface::Next::Rest)
    }
}

struct Host {
    world: Box<dyn World<Tap>>,
    wake: NoticeWake,
    frame: Frame,
    at: u64,
}
impl Host {
    fn new() -> Self {
        let wake = NoticeWake::default();
        let Ok(Made::Ready { mut world, .. }) = make::<Counter, Tap>(None, wake.clone()) else {
            panic!("a surface keeps nothing to set aside");
        };
        let register = &mut |_: &[u8]| Ok(());
        world.shaders(Format::Bgra8Unorm, 0, register).unwrap();
        let (points, scale, safe) = ([8.0; 2], 2.0, [0.0; 4]);
        let size = world.view(ViewFacts {
            points,
            scale,
            safe,
        });
        assert_eq!(size, Ok([16; 2]));
        let (commands, bytes) = (vec![], vec![]);
        let frame = Frame { commands, bytes };
        Self {
            world,
            wake,
            frame,
            at: 0,
        }
    }
    fn frame(&mut self) -> FrameAnswer {
        self.at += 1;
        self.frame.commands.clear();
        let clock = FrameClock {
            began: HostTime(self.at),
            target: HostTime(self.at),
            period: 1,
        };
        self.world.frame(clock, &mut self.frame).unwrap()
    }
    fn record(&mut self) -> Option<String> {
        let mut out = String::new();
        let answer = self.world.record(&mut out).unwrap();
        answer.sequence.map(|_| out)
    }
    fn post(&mut self, text: &str) {
        let at = HostTime(self.at);
        self.world.admit(Input::Post { at, text }).unwrap();
    }
    fn reply(&mut self, body: ReplyBody) {
        self.world.replies(&[Reply {
            submission: SubmissionId(1),
            generation: 0,
            body,
        }]);
    }
}

#[test]
fn each_input_is_counted_once_and_leaves_the_queue_empty() {
    let mut host = Host::new();
    let event = Tap;
    let at = HostTime(0);
    host.world.admit(Input::Device { at, event }).unwrap();
    host.post("hello");
    let answer = host.frame();
    assert_eq!((answer.inputs.admitted, answer.occupancy.entries), (2, 0));
    assert_eq!(host.frame().inputs.admitted, 0);
}

#[test]
fn a_skipped_picture_is_presented_again_without_a_draw() {
    let mut host = Host::new();
    let picture = host.frame().picture;
    assert!(picture.is_some());
    assert_eq!(host.frame().picture, None);
    let surface = SurfaceId(0);
    host.reply(ReplyBody::PresentSkipped { surface });
    assert!(host.wake.take_draw());
    assert_eq!(host.frame().picture, picture);
    assert!(host.frame.commands.is_empty());
    host.post("");
    assert_eq!(host.record().unwrap(), "{\"draws\":1}");
}

#[test]
fn a_wake_asks_the_mount_for_a_frame() {
    let mut host = Host::new();
    assert_eq!(host.frame().next, Next::Rest);
    host.post("wake");
    assert!(host.wake.take_draw());
    assert!(host.frame().picture.is_some());
}

#[test]
fn refused_commands_end_the_surface_at_recovery() {
    let mut host = Host::new();
    let reason = "missing buffer".to_string();
    host.reply(ReplyBody::Refused(Refused {
        command_index: 3,
        reason,
    }));
    host.world.state(Event::Lose, WallTime(0)).unwrap();
    let why = host.world.state(Event::Recover, WallTime(0)).unwrap_err();
    assert_eq!(why.0, "command 3: missing buffer");
}

#[test]
fn a_record_carries_the_least_privileged_post() {
    let mut host = Host::new();
    host.post("");
    assert_eq!(host.record().unwrap(), "{\"draws\":0}");
    host.post("\u{1}origin:tool\u{1}wake");
    let marked = "{\"_origin\":\"tool\",\"draws\":0}";
    assert_eq!(host.record().unwrap(), marked);
    assert_eq!(host.record(), None);
}

#[test]
fn a_record_that_is_too_long_with_its_mark_is_refused_once() {
    let mut host = Host::new();
    host.post("fill");
    assert_eq!(host.record().unwrap().len(), surface::MAX_RECORD_BYTES);
    host.post("\u{1}origin:tool\u{1}wake");
    let why = host.world.record(&mut String::new()).unwrap_err();
    assert!(why.0.contains("with its mark"), "{why:?}");
    assert_eq!(host.record(), None);
    host.post("");
    let marked = "{\"_origin\":\"tool\",\"draws\":0}";
    assert_eq!(host.record().unwrap(), marked);
}

#[test]
fn a_surface_runs_at_120_hz_and_keeps_nothing() {
    let mut host = Host::new();
    assert_eq!(host.frame().max_hz.get(), 120);
    host.world.pressure(Level::Nominal, Level::Serious);
    assert_eq!(host.frame().max_hz.get(), 30);
    assert_eq!(host.world.save(WallTime(0)), Ok(Vec::new()));
}

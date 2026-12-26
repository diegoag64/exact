//! The thread that owns an open surface. It sleeps until the window, the app or a wake of the
//! surface asks for something.
use super::library::{Again, Point, Session, Text, Told};
use super::{Action, Event, Key, Said, Shown};
use futures_channel::mpsc::UnboundedSender;
use gtk4::{gdk, glib, prelude::*};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{mpsc::Sender, Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// The most messages that wait in either direction, and the bytes of those from the app.
const MESSAGES: usize = 64;
const MESSAGE_BYTES: usize = 65_536;
/// Beyond this many inputs a busy surface misses moves, but no press, key or message.
const INPUTS: usize = 1024;

/// Monotonic nanoseconds, as each input and frame carries them.
pub(super) fn now() -> u64 {
    glib::monotonic_time().unsigned_abs() * 1000
}

pub(super) enum Input {
    Args(Vec<u8>),
    Message(String),
    Key { code: &'static str, down: bool },
    Point(Point),
    Focus(bool),
    Show(bool),
}
impl Input {
    fn passing(&self) -> bool {
        matches!(self, Self::Point(p) if p.phase == 1 || p.phase == super::input::HOVER)
    }
}

/// The size in pixels, and the pixels of a point.
type Size = ([u32; 2], f32);

#[derive(Default)]
struct State {
    inputs: VecDeque<(u64, Input)>,
    messages: (usize, usize),
    size: Option<Size>,
    period: u64,
    asked: bool,
    closed: bool,
    /// The window has yet to paint the last picture.
    unpainted: bool,
    /// Messages that the app has yet to hear.
    said: usize,
}

/// What the window and the surface's thread pass each other.
#[derive(Default)]
pub(super) struct Inbox {
    state: Mutex<State>,
    changed: Condvar,
}

/// The place of a message among those that the app has yet to hear.
struct Place(Arc<Inbox>);
impl Drop for Place {
    fn drop(&mut self) {
        self.0.change(|state| {
            // More can wait in the surface when no place was left.
            state.asked |= state.said == MESSAGES;
            state.said -= 1;
        });
    }
}

struct Turn {
    inputs: VecDeque<(u64, Input)>,
    /// Set when the surface can draw.
    draw: Option<(Size, u64)>,
}

impl Inbox {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let value = change(&mut self.state());
        self.changed.notify_one();
        value
    }
    pub fn wake(&self) {
        self.change(|state| state.asked = true);
    }
    pub fn close(&self) {
        self.change(|state| state.closed = true);
    }
    pub fn push(&self, input: Input) {
        self.change(|state| {
            if let Input::Message(text) = &input {
                let (count, bytes) = (state.messages.0 + 1, state.messages.1 + text.len());
                if count > MESSAGES || bytes > MESSAGE_BYTES {
                    eprintln!("exact: The surface is busy and misses a message of postMessage.");
                    return;
                }
                state.messages = (count, bytes);
            }
            if state.inputs.len() < INPUTS || !input.passing() {
                state.inputs.push_back((now(), input));
            }
        });
    }
    pub fn resize(&self, size: Size) {
        if self.state().size != Some(size) {
            self.change(|state| (state.size, state.asked) = (Some(size), true));
        }
    }
    /// The window has painted the last picture, or will not.
    pub fn painted(&self, period: u64) {
        self.change(|state| (state.unpainted, state.period) = (false, period));
    }

    /// Sleeps until there is something to do, or until `due` when the surface can draw then.
    fn wait(&self, due: Option<u64>) -> Option<Turn> {
        let mut state = self.state();
        loop {
            if state.closed {
                return None;
            }
            let can = state.size.filter(|_| !state.unpainted);
            let left = due.map(|due| due.saturating_sub(now()));
            let draws = can.is_some() && (state.asked || left == Some(0));
            if draws || !state.inputs.is_empty() {
                let inputs = std::mem::take(&mut state.inputs);
                state.messages = (0, 0);
                // Whatever came in can ask for a draw.
                state.asked = can.is_none();
                let draw = can.map(|size| (size, state.period));
                return Some(Turn { inputs, draw });
            }
            state = match left.filter(|_| can.is_some()) {
                Some(left) => {
                    let wait = Duration::from_nanos(left);
                    let woken = self.changed.wait_timeout(state, wait);
                    woken.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let woken = self.changed.wait(state);
                    woken.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }
}

/// Where the surface's words and pictures go.
pub(super) struct Out {
    pub key: Key,
    pub name: Arc<str>,
    pub app: Sender<Action>,
    pub window: UnboundedSender<Shown>,
}
impl Out {
    pub fn say(&self, said: Said) {
        let (key, name) = (self.key, self.name.clone());
        let _ = self
            .app
            .send(Action::Drawn(Box::new(Event { key, name, said })));
    }
}

pub(super) struct Message {
    pub text: String,
    _place: Place,
}

pub(super) fn run(
    file: &Path,
    sha: impl FnOnce() -> Result<(), String>,
    inbox: Arc<Inbox>,
    out: Out,
) {
    let opened = sha().and_then(|()| Session::open(file, &out.name, inbox.clone()));
    let mut session = match opened {
        Ok(session) => session,
        Err(why) => return out.say(Said::Failed(why)),
    };
    let mut due = Some(0);
    while let Some(turn) = inbox.wait(due) {
        for (at, input) in turn.inputs {
            match input {
                Input::Args(args) => session.pass(at, Text::Args, &args),
                Input::Message(text) => session.pass(at, Text::Message, text.as_bytes()),
                Input::Key { code, down } => {
                    let kind = if down { Text::KeyDown } else { Text::KeyUp };
                    session.pass(at, kind, code.as_bytes());
                }
                Input::Point(point) => session.point(at, point),
                Input::Focus(focused) => session.focus(at, focused),
                Input::Show(shown) => session.show(at, shown),
            }
        }
        if let Some((([w, h], scale), period)) = turn.draw {
            let began = now();
            let (picture, again) = session.frame([w, h], scale, began, period);
            due = match again {
                Again::Rest => None,
                Again::At(at) => Some(at),
                // After a picture, the paint of it is the next update.
                Again::Frame if picture.is_some() => Some(0),
                Again::Frame => Some(began + period),
            };
            if let Some(rgba) = picture {
                let bytes = glib::Bytes::from(rgba);
                let (format, stride) = (gdk::MemoryFormat::R8g8b8x8, w as usize * 4);
                let picture = gdk::MemoryTexture::new(w as i32, h as i32, format, &bytes, stride);
                inbox.state().unpainted = true;
                let _ = out.window.unbounded_send(Shown::Picture(picture.upcast()));
            }
        }
        if let Some(record) = session.take(Told::Record) {
            out.say(Said::Record(record));
        }
        if let Some(text) = session.take(Told::Description) {
            let _ = out.window.unbounded_send(Shown::Description(text));
        }
        while inbox.state().said < MESSAGES {
            let Some(text) = session.take(Told::Message) else {
                // The reason comes after every message.
                if let Some(why) = session.take(Told::Error) {
                    return out.say(Said::Failed(why));
                }
                break;
            };
            inbox.state().said += 1;
            let _place = Place(inbox.clone());
            out.say(Said::Message(Message { text, _place }));
        }
    }
}

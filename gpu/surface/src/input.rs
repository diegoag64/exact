/// One event for a surface. Later versions add kinds, so a `match` needs a `_` arm.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Input<'a> {
    Pointer(Pointer),
    Key(Key<'a>),
    /// Whether the surface's window takes input now. Before a loss, a held pointer is cancelled
    /// and every held key is released.
    Focus(bool),
    /// The text of a `postMessage` to this surface.
    Message(&'a str),
}

/// The one pointer that a surface hears: a finger, or the mouse while its button is down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    pub phase: Phase,
    /// Points from the canvas's top left corner.
    pub at: [f32; 2],
}

/// `Down` comes first and `Up` or `Cancel` last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

/// A physical key. A held key repeats its press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key<'a> {
    /// The [`KeyboardEvent.code`](https://www.w3.org/TR/uievents-code/) name, such as `KeyA`.
    pub code: &'a str,
    pub down: bool,
}

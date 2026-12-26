//! Rows of the world table that an app's `Surface` draws (LLP 1009).
use crate::{AppleDeviceEvent, Sides};
use exact_game_core::PointerPhase;
use exact_game_host::{Made, Refusal, WallTime};
use exact_game_surface::HostEvent;
pub use exact_gpu_surface::Surface;
use exact_gpu_surface::{Input, Key, Phase, Pointer};

impl HostEvent for AppleDeviceEvent {
    fn input(&self) -> Option<Input<'_>> {
        match self {
            Self::Pointer { phase, at } => Some(Input::Pointer(Pointer {
                phase: match phase {
                    PointerPhase::Down => Phase::Down,
                    PointerPhase::Move => Phase::Move,
                    PointerPhase::Up => Phase::Up,
                    PointerPhase::Cancel => Phase::Cancel,
                },
                at: at.map(|v| v as f32),
            })),
            Self::Action { name, down } => Some(Input::Key(Key {
                code: name,
                down: *down,
            })),
            _ => None,
        }
    }
}

/// The [`WorldMake`](crate::WorldMake) of a surface, which keeps nothing.
pub fn make<S: Surface + 'static>(
    _args: &str,
    _kept: Option<&[u8]>,
    _at: WallTime,
    sides: Sides,
) -> Result<Made<AppleDeviceEvent>, Refusal> {
    exact_game_surface::make::<S, _>(sides.shaders, sides.draw)
}

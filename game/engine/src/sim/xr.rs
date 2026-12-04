use super::*;

impl<G: Game> Sim<G> {
    /// Queue a headset's head and controllers at the current clock, as a
    /// headset host reports them each frame (`Input::xr`).
    pub fn xr(&mut self, input: crate::XrInput) {
        self.input(InputEvent::Xr {
            input,
            at_ms: self.last_us.unwrap_or(0) as f64 / 1000.0,
            player: 0,
        });
    }

    /// The headset's newest report, one no tick has read yet included: what a
    /// frame draws [`crate::XrHeld`] entities by. None before the first.
    /// Never read by a tick, saved or hashed.
    pub fn frame_xr(&self) -> Option<crate::XrInput> {
        let queued = self.queue.iter().rev().find_map(|e| match &e.event {
            InputEvent::Xr { input, .. } => Some(*input),
            _ => None,
        });
        queued.or_else(|| self.world.try_resource::<crate::XrInput>().map(|x| *x))
    }
}

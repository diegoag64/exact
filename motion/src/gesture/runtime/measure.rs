//! The knee of a swipe as a percentage of its element's layout width.
use super::{GestureRuntime, RegisteredProgram};
use crate::gesture::program::{GestureProgram, ReleaseRule, SingleProgram, TransferBounds};

impl GestureRuntime {
    /// Give the layout width of `node`, before a contact begins on it. A knee in percent keeps
    /// the distance of that width while a contact belongs to its recognizer.
    pub fn measure(&mut self, node: u64, width: f64) {
        for registered in self.programs.values_mut() {
            if let RegisteredProgram::Single {
                gesture_id,
                program,
                ..
            } = registered
            {
                if program.node == node && !self.arena.holds_contact(*gesture_id) {
                    program.measure(width);
                }
            }
        }
    }
}

impl SingleProgram {
    /// Take the knee of a swipe from the layout width that the element has now.
    fn measure(&mut self, width: f64) {
        let (
            Some(percent),
            ReleaseRule::CommitThreshold {
                direction,
                committed_target,
                ..
            },
            TransferBounds::RubberBand { resistance, .. },
        ) = (self.knee_percent, &self.release, self.bounds)
        else {
            return;
        };
        if !(width.is_finite() && width > 0.0) {
            return;
        }
        let swipe = GestureProgram::swipe(
            self.node,
            *direction,
            percent * width / 100.0,
            resistance,
            *committed_target,
        );
        if let GestureProgram::Single(swipe) = swipe {
            self.bounds = swipe.bounds;
            self.release = swipe.release;
            for (cue, at) in self.haptics.iter_mut().zip(swipe.haptics) {
                cue.value = at.value;
            }
        }
    }
}

//! The window's lifecycle, as its canvases hear it.
use super::*;

impl Surfaces {
    pub(super) fn lifecycle(&mut self, hidden: bool, interrupted: bool) {
        // The headset's session, not the window, pauses and resumes its canvas (`gpu/openxr/src/session.rs`).
        for canvas in self.canvases.values().filter(|c| !Self::in_headset(c)) {
            let abi = &self.abis[&canvas.artifact];
            if self.hidden != hidden {
                abi.lifecycle(canvas.id, u32::from(!hidden));
            }
            if self.interrupted != interrupted {
                abi.lifecycle(canvas.id, if interrupted { 2 } else { 3 });
            }
        }
        self.hidden = hidden;
        self.interrupted = interrupted;
    }

    pub(super) fn initial_lifecycle(&self, abi: &Abi, id: u32) {
        if self.hidden {
            abi.lifecycle(id, 0);
        }
        if self.interrupted {
            abi.lifecycle(id, 2);
        }
    }
}

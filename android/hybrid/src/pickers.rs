//! The inputs whose pickers `showPicker` opens once this scene is applied, after the requests of
//! `captureScreenshot`.
use crate::{delta::push_u32, Session};
use exact_core_engine::HostCommand::ShowPicker;

/// `"EXSP"` as a little-endian word, before the number of inputs.
pub const PICKER_TAIL_MAGIC: u32 = 0x4558_5350;

impl Session {
    /// Append the node of each input, in the order of the action.
    pub(crate) fn encode_pickers(&mut self, buf: &mut Vec<u8>) {
        let mut inputs = Vec::new();
        self.host_commands.retain(|command| {
            let ShowPicker { id, .. } = command else {
                return true;
            };
            inputs.push(*id);
            false
        });
        if !inputs.is_empty() {
            push_u32(buf, PICKER_TAIL_MAGIC);
            push_u32(buf, inputs.len() as u32);
            inputs.into_iter().for_each(|id| push_u32(buf, id));
        }
    }
}

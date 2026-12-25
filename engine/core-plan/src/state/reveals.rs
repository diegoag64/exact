//! The actions that wait for the end of a reveal (LLP 1070.000 §1).
use super::*;
use alloc::rc::{Rc, Weak};

/// The rows and components around a call that own state, from the inside out. A new mount in the
/// same place is another one.
pub(super) type Around = Vec<Weak<str>>;

struct Reveal {
    ticket: u32,
    command: String,
    held: Vec<Value>,
    around: Around,
    row: Option<RowPlace>,
    /// Whether its host has set off for the row.
    began: bool,
}

/// A row's list, its identity there and its top.
pub(super) type RowPlace = (SlotId, Rc<str>, f64);

#[derive(Default)]
pub(super) struct Waiting {
    last: u32,
    reveals: Vec<Reveal>,
}

impl Waiting {
    /// Answers the ticket of this reveal. No ticket is used twice.
    pub(super) fn wait(&mut self, command: &str, held: Vec<Value>, around: Around) -> u32 {
        self.last += 1;
        self.reveals.push(Reveal {
            ticket: self.last,
            command: command.into(),
            held,
            around,
            row: None,
            began: false,
        });
        self.last
    }
}

/// The action that a reveal names, and the slots that it changed.
pub type RevealAction = (ActionsId, Result<Vec<SlotsId>, ActionError>);

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Note the row of a windowed list that a reveal goes to and where it stands, first when the
    /// app asks and again when the host sets off for it.
    pub fn aim_reveal(&mut self, ticket: u32, row: SlotId, began: bool) {
        let place = self.row_place(row);
        let waiting = self.state.as_mut().map(|s| &mut s.reveals.reveals);
        if let Some(reveal) = waiting.and_then(|w| w.iter_mut().find(|r| r.ticket == ticket)) {
            (reveal.row, reveal.began) = (place, began);
        }
    }

    /// Run the action that waits for `ticket`. A second answer finds nothing to run. Neither does
    /// an answer whose action needs the state of a row or component that is gone.
    pub fn finish_reveal(
        &mut self,
        ticket: u64,
        outcome: &str,
        now: Option<f64>,
    ) -> Option<RevealAction> {
        let state = self.state.as_mut()?;
        let waiting = &mut state.reveals.reveals;
        let at = waiting.iter().position(|r| u64::from(r.ticket) == ticket)?;
        let reveal = waiting.remove(at);
        let action = self.plan.reveal_action(&reveal.command)?;
        // The host went to where the row stood. Whether the row still stands there.
        let stands = reveal.row.map(|(list, key, top): RowPlace| {
            let at = self.list_item_top(list, &key)??;
            Some((at - top).abs() < 1.)
        });
        let outcome = match (outcome, stands) {
            ("aimed", Some(Some(true))) => "arrived",
            ("aimed", Some(Some(false))) => "interrupted",
            ("aimed", _) | ("interrupted", Some(None)) => "removed",
            // A later reveal took the list elsewhere before the host could set off.
            ("removed", Some(Some(_))) if !reveal.began => "superseded",
            _ => outcome,
        };
        let state = self.state.as_mut()?;
        let mut args = reveal.held;
        args.push(Value::str(outcome));
        let context = {
            let lives = timers::instance_lives::<SELECT>(state, None);
            let mounted = |at| lives.iter().find_map(|live| live.mounted_context(at));
            reveal.around.iter().find_map(mounted).unwrap_or_default()
        };
        let result = self.sampled(now, ActionError::UnknownAction(action), |s| {
            s.invoke(action, &args, context, |_, _| Ok(()))
        });
        let gone = matches!(result, Err(ActionError::Trap(Trap::BadScope { .. })));
        (!gone).then_some((action, result))
    }
}

#[cfg(test)]
#[path = "reveals_tests.rs"]
mod tests;

//! Runs the action that a reveal names with `then=` once its host says how the scroll ended
//! (LLP 1070.000 §1).
use super::*;

/// How a reveal can end. The session replaces `aimed` before its action receives it.
const OUTCOMES: [&str; 6] = [
    "aimed",
    "arrived",
    "unchanged",
    "interrupted",
    "superseded",
    "removed",
];

/// The ticket that a command after a reveal carries.
pub(super) fn ticket(command: &str, args: &[Value]) -> Option<u32> {
    let ticket = args.first()?.as_number()?;
    command
        .starts_with(exact_plan::REVEAL_THEN)
        .then_some(ticket as u32)
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Run the action of one reveal, unless it has run or can no longer run.
    pub(super) fn finish_reveal(
        &mut self,
        ticket: u64,
        outcome: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if !OUTCOMES.contains(&outcome) {
            return Verdict::AppRefused;
        }
        let Some(&root) = self.view.sites.roots.first() else {
            return Verdict::Dropped;
        };
        let now = self.prepare_input();
        let session = self.session.as_mut().expect("open session");
        let Some((action, result)) = session.finish_reveal(ticket, outcome, now) else {
            return Verdict::Dropped;
        };
        self.finish_input(root, EventKind::Scrollend, Some(action), result, writes)
    }
}

#[cfg(all(test, exact_native, any(exact_host_appkit, target_os = "ios")))]
#[path = "reveal_results_tests.rs"]
mod tests;

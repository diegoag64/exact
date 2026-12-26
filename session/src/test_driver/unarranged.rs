//! Observed send refusals and unexpected failures have independent readers.
use super::call;
use crate::api::{Answer, Commit, Op, Range, TestFailure};
use crate::client::Client;
use crate::test_faults::{import_fetch, Faults, Hit};
use exact_engine_api::Reply;

#[derive(Debug, Default)]
pub(crate) struct Unarranged {
    checkpoint: Option<String>,
    last_refusal: Option<u64>,
    first_hit: usize,
    arrived: Vec<String>,
    /// Why the app could not use a reply, unless `expect no failures` said it.
    pub(crate) unusable: Vec<String>,
    refused: std::collections::BTreeSet<String>,
}

impl Unarranged {
    /// Turn and ticket numbers start over. Unreported failures belong to the whole test.
    pub(crate) fn reload(&mut self, first_hit: usize) {
        self.checkpoint = None;
        self.last_refusal = None;
        self.first_hit = first_hit;
    }

    pub(super) fn observe(&mut self, client: &Client, faults: &Faults) -> Result<(), String> {
        let Answer::TestFailures(failed) = call(client, Op::TestFailures)? else {
            return Err("the session did not return its failures".into());
        };
        let failed = failed.map(|failed| self.failed(failed, faults));

        for turn in super::recorded(client, Range::Since(self.checkpoint.clone()))? {
            self.checkpoint = Some(turn.checkpoint);
            let (Commit::Refused { cause } | Commit::ReplyRefused { cause }) = &turn.commit else {
                continue;
            };
            // Refused inputs can share a checkpoint, so the range can repeat a turn.
            if self.last_refusal.is_none_or(|seen| turn.turn > seen) {
                self.last_refusal = Some(turn.turn);
                self.unusable.extend(turn.completed.map(|_| cause.clone()));
                let (index, input, commit) = (turn.turn, &turn.input, &turn.commit);
                self.arrived
                    .push(format!("turn {index} (`{input}`): {commit}"));
            }
        }
        failed
    }

    /// Take the replies that failed a resource or a send, in the order they landed.
    pub(crate) fn failed(&mut self, failures: Vec<TestFailure>, faults: &Faults) {
        for failure in failures {
            // The case arranged this refusal: its store holds no secret to sign with.
            let table = faults.lock();
            let unsigned = table.unsigned.contains(&failure.ticket);
            if !unsigned && !arranged(&table.hits[self.first_hit..], &failure) {
                let kind = if failure.send { "send" } else { "resource" };
                let (target, message) = (&failure.target, &failure.message);
                let remedy = import_fetch(message);
                if message.contains("the answer does not fit its type") {
                    self.unusable.push(message.clone());
                }
                self.arrived
                    .push(format!("{kind} {target} failed: {message}{remedy}"));
            }
            // A supplied error is expected, but still proves the send failed.
            if failure.send {
                self.refused.insert(failure.target);
            }
        }
    }

    /// The app refused a turn.
    pub(crate) fn turn(&mut self, refusal: String) {
        self.arrived.push(refusal);
    }

    pub(crate) fn refusal(&mut self, target: &str) -> Option<String> {
        (!self.refused.remove(target))
            .then(|| format!("expected a new refused send for {target:?}"))
    }

    pub(crate) fn report(&mut self, mut fail: impl FnMut(String)) {
        self.unusable.clear();
        for failure in self.arrived.drain(..) {
            fail(format!("expected no failures, but {failure}"));
        }
    }
}

/// A successful response that the app could not decode still counts as an app failure.
/// A TypeScript call can make several requests under its one ticket. Its last reply explains
/// the failure, or an earlier one whose error the function threw again.
fn arranged(hits: &[Hit], failure: &TestFailure) -> bool {
    let mut replies = hits
        .iter()
        .filter(|hit| hit.work.capability.ticket == failure.ticket)
        .map(|hit| &hit.reply);
    let last = replies
        .clone()
        .next_back()
        .is_some_and(|reply| match reply {
            Reply::Failed { .. } | Reply::Called(Err(_)) => true,
            Reply::Response { status, .. } => !(200..300).contains(status),
            _ => false,
        });
    last || replies.any(
        |reply| matches!(reply, Reply::Failed { message, .. } if failure.message.contains(message)),
    )
}

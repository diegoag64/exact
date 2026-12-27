//! The streams that `event_streams` in app.json declares (LLP 1016.000 D11).
use super::{App, Plan, Provider};
use exact_plan::{bytecode::instructions, FetchesRow, Opcode};

/// Ends the protocol of a presenter that links the stream reader.
pub const STREAMS: &str = "+streams";

pub const STREAMS_REPAIR: &str = "This presenter was built without streams. Install it again with the `event-streams` Cargo feature.";

const REFUSAL: &str = "This Linux window reads no stream. An app reads none with sample rows, app.ts, a collection, an account, Rust packages or queries, live activities, build facts, signed updates, server regions or a game. Leave one of them out on Linux, or remove event_streams.";

/// The declared resources, one on each line.
pub(super) fn names(manifest: &serde_json::Value) -> String {
    let streams = manifest["event_streams"].as_object();
    let names: Vec<_> = streams
        .into_iter()
        .flat_map(|s| s.keys().cloned())
        .collect();
    names.join("\n")
}

pub(super) fn admit(app: &App, presenter: Provider) -> Result<(), String> {
    use Provider::*;
    if app.streams.is_empty() {
        return Ok(());
    }
    if !matches!(
        presenter.base(),
        Reads | Sends | ReadsCommands | SendsCommands
    ) {
        return Err(REFUSAL.into());
    }
    if cfg!(not(feature = "event-streams")) {
        return Err(STREAMS_REPAIR.into());
    }
    Ok(())
}

/// Whether only `streams` use this source. The reader of a stream sends its headers. No other
/// request of a desktop window has any, and none can replace a secret.
pub fn sends_headers(streams: &str, plan: &Plan, request: &FetchesRow) -> bool {
    let Some(source) = plan.sources.get(request.source.0 as usize) else {
        return false;
    };
    let mut readers = plan
        .resources
        .iter()
        .filter(|r| r.source == source.name)
        .peekable();
    let streamed = |name: &str| {
        let mut rows = streams.lines().filter_map(|row| row.split(' ').next());
        rows.any(|row| row == name)
    };
    let sent = plan.actions.iter().any(|action| {
        instructions(&plan.code_at(action.body))
            .flatten()
            .any(|i| i.op == Opcode::Send && i.args[1] == u64::from(source.name.0))
    });
    let mut headers = plan.fetch_parts(request.headers);
    readers.peek().is_some()
        && readers.all(|r| streamed(plan.str(r.name)))
        && !sent
        && headers.all(|(_, value)| !value.contains("{secret:"))
}

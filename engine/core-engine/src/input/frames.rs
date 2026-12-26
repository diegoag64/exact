//! What an `iframe` reports of its page (LLP 1020.002 D2).
use super::*;
use exact_plan::Value;
#[cfg(all(exact_native, exact_android_frames))]
use exact_scene::NativeEvent;

/// A `FrameNavigation`. `state` says whether the page can go back, can go forward and is loading.
pub(crate) fn navigation(state: [bool; 3], texts: [&str; 5]) -> Value {
    let [url, destination, title, error, message] = texts.map(Value::str);
    let [back, forward, loading] = state.map(Value::Bool);
    Value::record(vec![
        url,
        destination,
        Value::Number(0.),
        Value::str(""),
        title,
        Value::list(vec![]),
        back,
        forward,
        loading,
        Value::Bool(false),
        Value::str(""),
        error,
        message,
        Value::Bool(false),
    ])
}

#[cfg(all(exact_native, exact_android_frames))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Deliver a page's report. `None` leaves every other native event to its own receiver.
    pub(super) fn frame_event(
        &mut self,
        target: Target,
        kind: NativeEvent,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        if kind != NativeEvent::Navigate {
            return None;
        }
        let session = self.view.scene.session();
        let (slot, _) = self.webview_target(session, target)?;
        let Some((event, source, record)) = report(value) else {
            return Some(Verdict::AppRefused);
        };
        let listens = |s: &Session<DATA, SELECT>| s.handler(slot, event).is_some();
        if !self.webview_source_matches(session, target, source)
            || !self.session.as_ref().is_some_and(listens)
        {
            return Some(Verdict::Dropped);
        }
        Some(self.deliver_action(slot, event, Some(record), writes))
    }
}

/// Eight lines: the row of `FRAME_EVENTS`, the state bits, the address, the destination, the
/// title, the error, its message and the declared source, which can hold line breaks.
#[cfg(all(exact_native, exact_android_frames))]
fn report(value: &str) -> Option<(EventKind, &str, Value)> {
    let mut lines = value.splitn(8, '\n');
    let mut line = || lines.next();
    let event = *exact_core_plan::FRAME_EVENTS.get(line()?.parse::<usize>().ok()?)?;
    let state: u8 = line()?.parse().ok()?;
    let [url, destination, title, error, message] = [line()?, line()?, line()?, line()?, line()?];
    let source = line()?;
    let state = [1, 2, 4].map(|bit| state & bit != 0);
    let record = navigation(state, [url, destination, title, error, message]);
    Some((event, source, record))
}

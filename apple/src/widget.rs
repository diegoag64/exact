//! What the widget extension reads of a session (LLP 1126.000 D5).
use crate::Session;
use exact_plan::{SlotsId, SlotsRow, Value};
use std::ffi::c_void;

/// A `time` that ticks: 1 for `relative`, 2 for `timer` and 3 for `countdown`, with its instant
/// in `unix_ms`. Zero for any other node, whose text the scene holds.
///
/// # Safety
/// The session is live and exclusive, and `unix_ms` is writable.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_time(raw: *mut c_void, node: u32, unix_ms: *mut f64) -> u32 {
    let session = &mut *raw.cast::<Session>();
    let time = session
        .engine()
        .ok()
        .and_then(|loaded| loaded.engine.live_time(node));
    let Some((instant, format)) = time else {
        return 0;
    };
    *unix_ms = instant;
    match format {
        "relative" => 1,
        "timer" => 2,
        "countdown" => 3,
        _ => 0,
    }
}

/// The state in `text` for the plan of an activity, or none for the plan of a widget.
#[cfg(any(exact_activities, test))]
fn activity_state(
    plan: &exact_plan::Plan,
    text: &[u8],
) -> Option<Result<(SlotsId, exact_plan::Value), String>> {
    use exact_js_value::{from_json_text, Shape};
    let mut slots = plan.slots.iter();
    let index = slots.position(|slot| plan.str(slot.name) == "snapshot_state")?;
    let id = SlotsId(index as u32);
    let text = std::str::from_utf8(text).ok();
    let shape = Shape::from_plan(plan, plan.slot(id).ty).ok();
    let value = text
        .zip(shape)
        .and_then(|(text, shape)| from_json_text(text, &shape).ok());
    Some(
        value
            .map(|value| (id, value))
            .ok_or("the state has another shape".into()),
    )
}

/// Show the props in `bytes`, one entry that the app saved, or the state of a Live Activity as
/// JSON. False when they have another shape, as those of another version of the app.
///
/// # Safety
/// The session is live, open and exclusive. `bytes` is readable for `len`.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_settle(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let text = std::slice::from_raw_parts(bytes, len);
    crate::watch_state::settle(session, |plan| {
        #[cfg(any(exact_activities, test))]
        if let Some(state) = activity_state(plan, text) {
            return Ok(vec![state?]);
        }
        let mut slots = plan.slots.iter();
        let props = |slot: &SlotsRow| plan.str(slot.name) == "snapshot_props";
        let index = slots.position(props).ok_or("the plan is no widget")?;
        let id = SlotsId(index as u32);
        let value = exact_plan_observe::restore(plan, plan.slot(id).ty, text);
        Ok(vec![(
            id,
            value.ok_or("the saved props have another shape")?,
        )])
    })
}

/// Show the widget with the choices in `bytes`, each a parameter's name and its value separated
/// by NUL. A value that this version of the app does not offer leaves the default.
///
/// # Safety
/// The session is live, open and exclusive. `bytes` is readable for `len`.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_choose(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let text = crate::captured_session::read(bytes, len);
    crate::watch_state::settle(session, |plan| {
        let choices: Vec<_> = text?.split('\0').collect();
        let mut slots = plan.slots.iter();
        let index = slots.position(|slot| plan.str(slot.name) == "snapshot_configuration");
        let id = SlotsId(index.ok_or("the plan has no choices")? as u32);
        let fields = &plan.type_(plan.slot(id).ty).fields;
        let fields = fields.iter().map(|field| {
            // The first member is the default.
            let field = plan.field(field);
            let offered = plan.type_(field.ty).fields.iter();
            let mut offered = offered.map(|member| plan.str(plan.field(member).name));
            let default = offered.next().unwrap_or_default();
            let mut choices = choices.chunks_exact(2);
            let chosen = choices.find(|choice| choice[0] == plan.str(field.name));
            let chosen = chosen.and_then(|choice| offered.find(|value| *value == choice[1]));
            Value::str(chosen.unwrap_or(default))
        });
        Ok(vec![(id, Value::Record(fields.collect()))])
    })
}

#[cfg(test)]
#[path = "widget_tests.rs"]
mod tests;

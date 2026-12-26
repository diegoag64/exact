//! What the widget extension reads of a session (LLP 1126.000 D5).
use crate::Session;
use exact_plan::{SlotsId, SlotsRow};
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

/// Show the props in `bytes`, one entry that the app saved. False when they have another shape,
/// as those of another version of the app.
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

#[cfg(test)]
#[path = "widget_tests.rs"]
mod tests;

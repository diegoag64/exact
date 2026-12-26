//! What ActivityKit tells the app in `exactActivities()` (LLP 1126.001 WP9).
use crate::Session;

/// `json` holds the fields of `exactActivities()`. Answers 1 when the session has something to
/// take, 0 when nothing it reads changed or it is not open yet, and -1 with the session's error
/// when it refuses.
///
/// # Safety
/// The caller exclusively owns this live session for the turn. `json` is readable for `len`.
#[no_mangle]
pub unsafe extern "C" fn exact_session_activities(
    raw: *mut core::ffi::c_void,
    json: *const u8,
    len: usize,
) -> i32 {
    let session = &mut *raw.cast::<Session>();
    let json = crate::read(json, len);
    let result = json.and_then(|json| {
        let engine = &mut session.engine()?.engine;
        let changed = engine.try_update_host_facts(|facts| {
            facts.activities_json = Some(json.into());
            Ok(())
        });
        Ok(changed.map_err(|_| "the activity facts were refused")? && engine.is_open())
    });
    let changed = result == Ok(true);
    if session.record(result.map(drop)) && (!changed || session.run()) {
        changed.into()
    } else {
        -1
    }
}

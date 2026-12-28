//! Whether an update skips the transitions it would start.
use super::*;

/// # Safety
/// The revision remains borrowed until release.
#[no_mangle]
pub unsafe extern "C" fn exact_revision_still(revision: *const c_void) -> bool {
    (*revision.cast::<Revision>()).still_transitions
}

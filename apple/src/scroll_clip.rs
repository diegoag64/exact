use super::*;
use core::mem::{offset_of, size_of};
use exact_scene::ScrollClip;

// ExactScrollClip in the selected host header.
const _: () = assert!(
    size_of::<ScrollClip>() == 12
        && offset_of!(ScrollClip, node) == 0
        && offset_of!(ScrollClip, x) == 4
        && offset_of!(ScrollClip, y) == 8
);

/// # Safety
/// The snapshot must remain live while the caller reads the row.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_scroll_clip(
    raw: *const c_void,
    node: u32,
) -> *const ScrollClip {
    (*raw.cast::<snapshot::Held>())
        .scene
        .row::<ScrollClip>(node)
        .map_or(core::ptr::null(), |(row, _)| row)
}

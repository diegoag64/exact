//! The keyboard role of the mounted editor.
use super::*;

/// # Safety
/// The snapshot and count are live. The bytes last until the next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_snapshot_keyboard_context(
    raw: *const c_void,
    node: u32,
    count: *mut usize,
) -> *const u8 {
    let scene = &(*raw.cast::<snapshot::Held>()).scene;
    let text = scene
        .row::<exact_scene::KeyboardContext>(node)
        .map_or("", |(_, s)| s.as_str());
    *count = text.len();
    text.as_ptr()
}

//! Rows of the sparse scene tables that a build carries only when its app uses them.

use exact_scene::Snapshot;

#[cfg(any(
    exact_text_language,
    not(any(target_os = "android", exact_no_scene_colours))
))]
pub(super) fn text_language(snapshot: &Snapshot, id: u32) -> &str {
    snapshot
        .row::<exact_scene::TextLanguage>(id)
        .map_or("", |(_, tag)| tag)
}

#[cfg(not(any(
    exact_text_language,
    not(any(target_os = "android", exact_no_scene_colours))
)))]
pub(super) fn text_language(_: &Snapshot, _: u32) -> &str {
    ""
}

#[cfg(any(
    exact_scroll_clip,
    not(any(target_os = "android", exact_no_scene_colours))
))]
pub(super) fn scroll_clip(snapshot: &Snapshot, id: u32) -> Option<[f32; 2]> {
    let row = snapshot.row::<exact_scene::ScrollClip>(id)?;
    Some([row.0.x, row.0.y])
}

#[cfg(not(any(
    exact_scroll_clip,
    not(any(target_os = "android", exact_no_scene_colours))
)))]
pub(super) fn scroll_clip(_: &Snapshot, _: u32) -> Option<[f32; 2]> {
    None
}

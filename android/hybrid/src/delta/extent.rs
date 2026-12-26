//! How far the content of a scroller reaches.

use exact_scene::{flag, Snapshot};

pub(super) fn scroll_extent(snap: &Snapshot, item: &exact_scene::Item) -> (f32, f32) {
    let (w, h) = snap
        .row::<exact_scene::ScrollExtent>(item.node.node)
        .map_or((0., 0.), |(e, _)| (e.width, e.height));
    if w > 0. && h > 0. {
        return (w, h);
    }
    let (iw, ih) = child_extent(snap, &item.children, 0., 0.);
    (if w > 0. { w } else { iw }, if h > 0. { h } else { ih })
}

fn child_extent(snap: &Snapshot, ids: &[u32], ox: f32, oy: f32) -> (f32, f32) {
    let mut mw = 0.0f32;
    let mut mh = 0.0f32;
    for &id in ids {
        let Some(item) = snap.item(id) else {
            continue;
        };
        let x = ox + item.node.x;
        let y = oy + item.node.y;
        mw = mw.max(x + item.node.width);
        mh = mh.max(y + item.node.height);
        if item.node.flags & flag::SCROLLS == 0 && !item.children.is_empty() {
            let (iw, ih) = child_extent(snap, &item.children, x, y);
            mw = mw.max(iw);
            mh = mh.max(ih);
        }
    }
    (mw, mh)
}

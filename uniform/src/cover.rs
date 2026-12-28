//! What a window system need not draw of the layers of a page.
use crate::{Layer, Shows, Tile};

/// How far, in device pixels, a colour goes on under what covers the rest of it. A host can draw the
/// layers scaled, and then their edges do not meet on whole pixels.
const UNDER: i32 = 2;

/// Takes from each layer what one over it hides, so that the GPU fills no pixel twice for nothing. A
/// layer hides all that is under its clip when opaque tiles fill that.
pub fn uncover(layers: &mut [Layer]) {
    let shows = |tile: &Tile, offset: [i32; 2], clip| {
        within(std::array::from_fn(|i| tile.edges[i] + offset[i % 2]), clip)
    };
    for at in 1..layers.len() {
        let (under, over) = layers.split_at_mut(at);
        let Layer { offset, clip, .. } = over[0];
        let opaque = over[0].tiles.iter().filter(|tile| tile.opaque);
        let filled: i64 = opaque.map(|tile| area(shows(tile, offset, clip))).sum();
        if over[0].round.is_some() || filled < area(clip) {
            continue;
        }
        for layer in under {
            layer.tiles.retain_mut(|tile| {
                let seen = shows(tile, layer.offset, layer.clip);
                let rest = beside(seen, clip);
                // A picture is drawn whole or not at all.
                if rest != seen && matches!(tile.shows, Shows::Colour(_)) {
                    tile.edges = std::array::from_fn(|i| rest[i] - layer.offset[i % 2]);
                }
                area(rest) > 0 || area(seen) == 0
            });
        }
    }
}

fn within(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    std::array::from_fn(|i| {
        if i < 2 {
            a[i].max(b[i])
        } else {
            a[i].min(b[i])
        }
    })
}

fn area([left, top, right, bottom]: [i32; 4]) -> i64 {
    i64::from((right - left).max(0)) * i64::from((bottom - top).max(0))
}

/// What is left of a box beside `cover`, where that is one box. If not, all of it.
fn beside(mut from: [i32; 4], cover: [i32; 4]) -> [i32; 4] {
    if area(within(from, cover)) == 0 {
        return from;
    }
    for axis in 0..2 {
        let (start, end, across) = (axis, axis + 2, 1 - axis);
        if cover[across] > from[across] || cover[across + 2] < from[across + 2] {
            continue;
        }
        if cover[start] <= from[start] {
            let covered = cover[end] >= from[end];
            from[start] = if covered {
                from[end]
            } else {
                from[start].max(cover[end] - UNDER)
            };
        } else if cover[end] >= from[end] {
            from[end] = from[end].min(cover[start] + UNDER);
        }
        break;
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LayerKey;
    use exact_gpu_device::Handle;

    fn layer(clip: [i32; 4], offset: [i32; 2], tiles: &[([i32; 4], bool)]) -> Layer {
        let tile = |&(edges, opaque): &([i32; 4], bool)| Tile {
            at: [0; 2],
            edges,
            opaque,
            shows: match opaque {
                true => Shows::Colour([255; 3]),
                false => Shows::Drawn(Handle::new(1, 1)),
            },
        };
        Layer {
            key: LayerKey { node: 0, nth: 0 },
            offset,
            clip,
            over: 0,
            round: None,
            tiles: tiles.iter().map(tile).collect(),
        }
    }

    const SCREEN: [i32; 4] = [0, 0, 100, 200];

    /// What is left of the screen's own tiles under a page between two bars, whose tiles are moved.
    fn left(page: &[([i32; 4], bool)]) -> Vec<[i32; 4]> {
        let own = [
            ([0, 0, 100, 60], true),
            ([0, 60, 100, 120], true),
            ([0, 120, 100, 200], true),
        ];
        let mut layers = [
            layer(SCREEN, [0; 2], &own),
            layer([0, 20, 100, 180], [0, -30], page),
        ];
        uncover(&mut layers);
        layers[0].tiles.iter().map(|tile| tile.edges).collect()
    }

    #[test]
    fn a_page_of_opaque_tiles_leaves_the_bars_beside_it() {
        let page = [([0, 0, 100, 100], true), ([0, 100, 100, 260], true)];
        assert_eq!(left(&page), [[0, 0, 100, 22], [0, 178, 100, 200]]);
    }

    #[test]
    fn a_page_that_shows_what_is_behind_it_hides_nothing() {
        let page = [([0, 0, 100, 100], true), ([0, 100, 100, 260], false)];
        assert_eq!(left(&page).len(), 3);
        // Its tiles end before what shows does.
        assert_eq!(left(&[([0, 0, 100, 180], true)]).len(), 3);
    }

    #[test]
    fn a_picture_is_kept_whole_or_taken_whole() {
        let page = layer([0, 20, 100, 200], [0; 2], &[(SCREEN, true)]);
        let own = [([0, 0, 100, 60], false), ([0, 60, 100, 200], false)];
        let mut layers = [layer(SCREEN, [0; 2], &own), page];
        uncover(&mut layers);
        let left: Vec<_> = layers[0].tiles.iter().map(|tile| tile.edges).collect();
        assert_eq!(left, [[0, 0, 100, 60]]);
    }
}

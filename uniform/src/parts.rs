//! Which of the page's shaders draws which pixels, and in what order.
//!
//! The exact shader takes a GPU several times as long for a pixel as the small one, and a GPU that
//! draws the screen in parts changes from one shader to the other in each of them. So the small one
//! draws all whole pixels, and what is left waits until something is drawn over it.
use crate::{
    lower::{Corners, Group, Placed, Quad, Shape},
    render::{DRAWN, Draws, NO_MASK, Texels},
};
use std::ops::Range;

/// Which pixels of an instance only the exact shader can draw, if nothing cuts it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Needs {
    None,
    /// Those at its edges.
    Edges,
    /// All that it shows, which is a box.
    Box,
    /// All that it shows, which has a mask of its own.
    All,
}

impl Needs {
    pub fn of(Quad { outer, hole, .. }: &Quad, mask: u32) -> Self {
        let whole = outer.edges.iter().all(|edge| edge.fract() == 0.);
        match *hole == Shape::default() && mask != DRAWN {
            true if whole && outer.corners == Corners::default() => Needs::None,
            true => Needs::Edges,
            false if mask == NO_MASK => Needs::Box,
            false => Needs::All,
        }
    }
}

/// The part of its instances that a draw shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Part {
    All,
    /// The whole pixels of those with no corners.
    Whole,
    /// Those of the others.
    Core,
    /// What is left of boxes and pictures.
    Edge,
    /// And of the rest.
    Mixed,
}

impl Part {
    /// The vertex shader and fragment shader of each pipeline, in the order of their handles.
    pub const ENTRIES: [[&str; 2]; 4] = [
        ["vs_main", "fs_main"],
        ["vs_core", "fs_core"],
        ["vs_edge", "fs_box"],
        ["vs_edge", "fs_main"],
    ];

    /// Its pipeline, and how many vertices that makes of an instance.
    pub fn drawn(self) -> (u32, u32) {
        match self {
            Part::All => (0, 4),
            Part::Whole => (1, 4),
            Part::Core => (1, 14),
            Part::Edge => (2, 26),
            Part::Mixed => (3, 26),
        }
    }
}

type Edges = [f32; 4];

fn past(edges: Edges, i: usize, edge: f32) -> bool {
    match i {
        0 | 1 => edges[i] < edge,
        _ => edges[i] > edge,
    }
}

fn is_within(a: Edges, b: Edges) -> bool {
    (0..4).all(|i| !past(a, i, b[i]))
}

/// The rounded boxes that cut a group, each by the rows between its corners.
fn rows<'a>(
    groups: &'a [Group],
    placed: &'a [Placed],
    group: usize,
) -> impl Iterator<Item = Edges> + 'a {
    let rounds =
        std::iter::successors(Some(placed[group].round), |round| Some(placed[*round].next));
    rounds.take_while(|round| *round != 0).map(|round| {
        let ([left, top, right, bottom], y) = (placed[round].edges, groups[round].corners.y);
        [left, top + y[0].max(y[1]), right, bottom - y[2].max(y[3])]
    })
}

/// Whether a clip may cut what has these edges in a group elsewhere than between two pixels.
pub(crate) fn splits_pixels(
    groups: &[Group],
    placed: &[Placed],
    group: usize,
    edges: Edges,
) -> bool {
    let Placed { offset, clip, .. } = placed[group];
    let edges = std::array::from_fn(|i| edges[i] + offset[i % 2]);
    (0..4).any(|i| clip[i].fract() != 0. && past(edges, i, clip[i]))
        || rows(groups, placed, group).any(|rows| !is_within(edges, rows))
}

/// What the small shader draws of an instance, as `page.wgsl` finds it, or the inside of a hole:
/// the whole pixels in the rows between its corners and those in the columns between them.
#[derive(Clone, Copy)]
pub(crate) struct Cross {
    /// The pixels that the instance touches.
    hull: Edges,
    rows: Edges,
    columns: Edges,
}

impl Cross {
    /// That of nothing, in what shows between these edges.
    pub fn none(shown: Edges) -> Self {
        let hull: Edges = std::array::from_fn(|i| match i {
            0 | 1 => shown[i].floor(),
            _ => shown[i].ceil(),
        });
        let [x, y, ..] = hull;
        Self {
            hull,
            rows: [x, y, x, y],
            columns: [x, y, x, y],
        }
    }

    /// That of a shape in a group.
    pub fn of(
        shape: &Shape,
        (groups, placed, group): (&[Group], &[Placed], usize),
        shown: Edges,
    ) -> Self {
        let Self { hull, .. } = Self::none(shown);
        let Placed { offset, clip, .. } = placed[group];
        let limit = rows(groups, placed, group).fold(clip, |limit, rows| {
            std::array::from_fn(|i| match i {
                0 | 1 => limit[i].max(rows[i]),
                _ => limit[i].min(rows[i]),
            })
        });
        let Corners { x: rx, y: ry } = shape.corners;
        let axis = |axis: usize, corners: [f32; 2]| {
            let [from, to] = [axis, axis + 2].map(|i| shape.edges[i] + offset[axis]);
            let start = from
                .max(limit[axis])
                .ceil()
                .clamp(hull[axis], hull[axis + 2]);
            let end = to.min(limit[axis + 2]).floor().clamp(start, hull[axis + 2]);
            let narrow = (from + corners[0]).ceil().clamp(start, end);
            [
                start,
                narrow,
                (to - corners[1]).floor().clamp(narrow, end),
                end,
            ]
        };
        let x = axis(0, [rx[0].max(rx[3]), rx[1].max(rx[2])]);
        let y = axis(1, [ry[0].max(ry[1]), ry[2].max(ry[3])]);
        Self {
            hull,
            rows: [x[0], y[1], x[3], y[2]],
            columns: [x[1], y[0], x[2], y[3]],
        }
    }

    /// Whether none of the hull's other pixels is between these edges.
    fn has(&self, edges: Edges) -> bool {
        let apart = (0..2).any(|i| edges[i] >= self.hull[i + 2] || self.hull[i] >= edges[i + 2]);
        apart || is_within(edges, self.rows) || is_within(edges, self.columns)
    }
}

/// How many draws wait at most. Each draw looks at them all.
const WAITING: usize = 64;

/// The draws of a target while they are made.
#[derive(Default)]
pub(crate) struct Making {
    draws: Draws,
    /// What the exact shader draws once something is drawn over it, or at the end.
    waiting: Vec<(Cross, Texels, Part, Range<u32>)>,
}

fn push(draws: &mut Draws, texels: Texels, part: Part, instances: Range<u32>) {
    match draws.last_mut() {
        Some((last, of, range))
            if (*last, *of) == (texels, part) && range.end == instances.start =>
        {
            range.end = instances.end;
        }
        _ => draws.push((texels, part, instances)),
    }
}

impl Making {
    /// Instances that show `cross`.
    pub fn draw(&mut self, texels: Texels, part: Part, instances: Range<u32>, cross: &Cross) {
        let shows = match part {
            Part::Edge | Part::Mixed => {
                if self.waiting.len() == WAITING {
                    self.draw_waiting();
                }
                self.waiting.push((*cross, texels, part, instances));
                return;
            }
            Part::All | Part::Whole => [cross.hull; 2],
            Part::Core => [cross.rows, cross.columns],
        };
        if !self
            .waiting
            .iter()
            .all(|(under, ..)| shows.iter().all(|shows| under.has(*shows)))
        {
            self.draw_waiting();
        }
        push(&mut self.draws, texels, part, instances);
    }

    fn draw_waiting(&mut self) {
        for (_, texels, part, instances) in self.waiting.drain(..) {
            push(&mut self.draws, texels, part, instances);
        }
    }

    pub fn finish(mut self) -> Draws {
        self.draw_waiting();
        self.draws
    }
}

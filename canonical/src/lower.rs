use exact_painted::{Clip, Drawing};
use exact_scene::Paint;

/// Which of the scene's two colour columns is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// The horizontal and vertical radii of a box's corners, each in the order top-left,
/// top-right, bottom-right, bottom-left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub x: [f32; 4],
    pub y: [f32; 4],
}

/// A box with rounded corners: its left, top, right and bottom edges in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub edges: [f32; 4],
    pub corners: Corners,
}

/// One fill: `outer` less `hole`, inside `clip`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub outer: Shape,
    /// The padding box when the fill is a border. Empty for a background.
    pub hole: Shape,
    pub clip: [f32; 4],
    /// Red, green, blue and alpha, not premultiplied.
    pub colour: [u8; 4],
}

/// Clips nothing. Finite, so that arithmetic on it is defined on every GPU.
const UNCLIPPED: [f32; 4] = [-16_777_216., -16_777_216., 16_777_216., 16_777_216.];

impl Shape {
    /// The scene's box in device pixels. Radii that overlap are reduced together
    /// (CSS Backgrounds 3 §5.5).
    fn border_box((x, y, w, h): exact_painted::Frame, p: &Paint, scale: f32) -> Self {
        let mut corners = Corners {
            x: [
                p.top_left_x,
                p.top_right_x,
                p.bottom_right_x,
                p.bottom_left_x,
            ],
            y: [
                p.top_left_y,
                p.top_right_y,
                p.bottom_right_y,
                p.bottom_left_y,
            ],
        };
        let (rx, ry) = (corners.x, corners.y);
        let fit = [
            (w, rx[0] + rx[1]),
            (w, rx[3] + rx[2]),
            (h, ry[0] + ry[3]),
            (h, ry[1] + ry[2]),
        ]
        .into_iter()
        .filter(|(side, radii)| radii > side)
        .fold(1f32, |fit, (side, radii)| fit.min(side / radii));
        for radius in corners.x.iter_mut().chain(&mut corners.y) {
            *radius *= fit * scale;
        }
        Self {
            edges: [x, y, x + w, y + h].map(|edge| edge * scale),
            corners,
        }
    }

    /// The box inside borders of these widths (top, right, bottom, left): each radius less
    /// the width beside it (CSS Backgrounds 3 §5.2).
    fn inset(self, [top, right, bottom, left]: [f32; 4]) -> Self {
        let less = |radii: [f32; 4], widths: [f32; 4]| {
            std::array::from_fn(|i| (radii[i] - widths[i]).max(0.))
        };
        let [l, t, r, b] = self.edges;
        let (l, t) = (l + left, t + top);
        Self {
            edges: [l, t, (r - right).max(l), (b - bottom).max(t)],
            corners: Corners {
                x: less(self.corners.x, [left, right, right, left]),
                y: less(self.corners.y, [top, top, bottom, bottom]),
            },
        }
    }

    fn is_empty(&self) -> bool {
        let [l, t, r, b] = self.edges;
        r <= l || b <= t
    }
}

/// The fills of a display list in paint order, at `scale` device pixels a point.
///
/// Refuses, by node, what this renderer does not draw yet, so that no page is drawn with a
/// part silently missing.
pub fn lower(list: &[Drawing], scheme: Scheme, scale: f32) -> Result<Vec<Quad>, String> {
    let mut out = Vec::new();
    for drawing in list {
        // Every field is named, so a new fact in the list fails to compile here.
        let Drawing {
            node,
            rectangle,
            paint,
            patterns,
            text,
            font: _,
            heading: _,
            colour: _,
            drawn_by_role,
            clip,
        } = drawing;
        let refuse = |what: &str| {
            Err(format!(
                "node {node}: the canonical renderer does not draw {what} yet; \
                 fix: draw this page with the platform's renderer"
            ))
        };
        if text.as_ref().is_some_and(|text| !text.is_empty()) {
            return refuse("text");
        }
        if let Some(control) = drawn_by_role {
            return refuse(&format!("a control ({:?})", control.role));
        }
        let clip = match *clip {
            Clip::Unclipped => UNCLIPPED,
            Clip::Rectangle((x, y, w, h)) => [x, y, x + w, y + h].map(|edge| edge * scale),
            Clip::Unspecified => return refuse("inside a clip the scene does not state"),
        };
        let Some(paint) = paint else { continue };
        let outer = Shape::border_box(*rectangle, paint, scale);
        if outer.is_empty() {
            continue;
        }
        let (background, sides) = match scheme {
            Scheme::Light => (
                paint.background_light,
                [
                    paint.top_light,
                    paint.right_light,
                    paint.bottom_light,
                    paint.left_light,
                ],
            ),
            Scheme::Dark => (
                paint.background_dark,
                [
                    paint.top_dark,
                    paint.right_dark,
                    paint.bottom_dark,
                    paint.left_dark,
                ],
            ),
        };
        let mut fill = |hole: Shape, colour: u32| {
            if colour & 0xff != 0 {
                out.push(Quad {
                    outer,
                    hole,
                    clip,
                    colour: colour.to_be_bytes(),
                });
            }
        };
        fill(Shape::default(), background);
        let widths = [paint.top, paint.right, paint.bottom, paint.left];
        let mut drawn = (0..4)
            .filter(|&side| widths[side] > 0.)
            .map(|side| sides[side]);
        let Some(colour) = drawn.next() else { continue };
        if *patterns != 0 {
            return refuse("a dashed or dotted border");
        }
        if drawn.any(|side| side != colour) {
            return refuse("a border whose sides differ in colour");
        }
        fill(outer.inset(widths.map(|width| width * scale)), colour);
    }
    Ok(out)
}

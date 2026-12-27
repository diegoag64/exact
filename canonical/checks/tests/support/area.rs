//! Quads drawn on the CPU by the exact area each covers of a pixel, in f64: what the
//! shader approximates. Nothing here is shared with the shader.
use exact_canonical::{Quad, Shape};

/// Rows a pixel is cut into. Across a row the area is exact.
const ROWS: u32 = 256;

/// How far the box's side stands in at height `y`, given the corners above and below it.
fn inset(y: f64, [top, bottom]: [f64; 2], above: [f32; 2], below: [f32; 2]) -> f64 {
    let curve = |reach: f64, [rx, ry]: [f32; 2]| {
        let (rx, ry) = (f64::from(rx), f64::from(ry));
        let part = if reach > 0. && ry > 0. {
            (reach / ry).min(1.)
        } else {
            0.
        };
        rx * (1. - (1. - part * part).sqrt())
    };
    curve(top + f64::from(above[1]) - y, above).max(curve(y - bottom + f64::from(below[1]), below))
}

pub fn covered(shape: &Shape, x: u32, y: u32) -> f64 {
    let [left, top, right, bottom] = shape.edges.map(f64::from);
    let (rx, ry) = (shape.corners.x, shape.corners.y);
    let corner = |i: usize| [rx[i], ry[i]];
    let (start, end) = (f64::from(y).max(top), f64::from(y + 1).min(bottom));
    let (from, to) = (f64::from(x), f64::from(x + 1));
    if end <= start || to <= left || from >= right {
        return 0.;
    }
    let most = |radii: [f32; 4]| f64::from(radii.into_iter().fold(0., f32::max));
    let (wide, tall) = (most(rx), most(ry));
    if (from >= left + wide && to <= right - wide) || (start >= top + tall && end <= bottom - tall)
    {
        return (to.min(right) - from.max(left)) * (end - start);
    }
    let row = |i: u32| {
        let at = start + (end - start) * (f64::from(i) + 0.5) / f64::from(ROWS);
        let left = left + inset(at, [top, bottom], corner(0), corner(3));
        let right = right - inset(at, [top, bottom], corner(1), corner(2));
        (to.min(right) - from.max(left)).max(0.)
    };
    (0..ROWS).map(row).sum::<f64>() / f64::from(ROWS) * (end - start)
}

/// The page, blended a quad at a time into 8-bit channels, as a GPU's target holds it.
pub fn draw(width: u32, height: u32, page: [u8; 3], quads: &[Quad]) -> Vec<u8> {
    let mut out = [page[0], page[1], page[2], 255].repeat((width * height) as usize);
    for quad in quads {
        let clip = Shape {
            edges: quad.clip,
            ..Shape::default()
        };
        for y in 0..height {
            for x in 0..width {
                let shape = covered(&quad.outer, x, y) - covered(&quad.hole, x, y);
                let alpha = f64::from(quad.colour[3]) / 255. * shape * covered(&clip, x, y);
                let pixel = &mut out[((y * width + x) * 4) as usize..][..4];
                for (channel, colour) in
                    pixel
                        .iter_mut()
                        .zip([quad.colour[0], quad.colour[1], quad.colour[2], 255])
                {
                    let mixed = f64::from(*channel) * (1. - alpha) + f64::from(colour) * alpha;
                    *channel = mixed.round() as u8;
                }
            }
        }
    }
    out
}

/// Whether an edge of a quad or of its clip passes through the pixel.
pub fn on_an_edge(quads: &[Quad], x: u32, y: u32) -> bool {
    let partly = |shape: &Shape| (1e-6..1. - 1e-6).contains(&covered(shape, x, y));
    quads.iter().any(|quad| {
        let clip = Shape {
            edges: quad.clip,
            ..Shape::default()
        };
        partly(&quad.outer) || partly(&quad.hole) || partly(&clip)
    })
}

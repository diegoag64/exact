// Every value a fragment reads is flat or the pixel's own centre. Nothing is interpolated,
// because devices interpolate with different precision (LLP 1172.023.007 D3).
@group(0) @binding(0) var<uniform> viewport: vec4f;

struct Quad {
    // Edges are left, top, right, bottom; corners start at the top-left, clockwise.
    @location(0) outer: vec4f,
    @location(1) outer_x: vec4f,
    @location(2) outer_y: vec4f,
    @location(3) hole: vec4f,
    @location(4) hole_x: vec4f,
    @location(5) hole_y: vec4f,
    @location(6) clip: vec4f,
    @location(7) colour: vec4f,
}

struct Fragment {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) outer: vec4f,
    @location(1) @interpolate(flat) outer_x: vec4f,
    @location(2) @interpolate(flat) outer_y: vec4f,
    @location(3) @interpolate(flat) hole: vec4f,
    @location(4) @interpolate(flat) hole_x: vec4f,
    @location(5) @interpolate(flat) hole_y: vec4f,
    @location(6) @interpolate(flat) clip: vec4f,
    @location(7) @interpolate(flat) colour: vec4f,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, quad: Quad) -> Fragment {
    // Whole pixels, so that no pixel's centre is near an edge of the triangles.
    let start = floor(max(max(quad.outer.xy, quad.clip.xy), vec2f(0.0)));
    let end = max(ceil(min(min(quad.outer.zw, quad.clip.zw), viewport.xy)), start);
    let pixel = select(start, end, vec2<bool>((vertex & 1u) == 1u, vertex >= 2u));
    var out: Fragment;
    out.position = vec4f(pixel / viewport.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.outer = quad.outer;
    out.outer_x = quad.outer_x;
    out.outer_y = quad.outer_y;
    out.hole = quad.hole;
    out.hole_x = quad.hole_x;
    out.hole_y = quad.hole_y;
    out.clip = quad.clip;
    out.colour = quad.colour;
    return out;
}

// The part of the pixel around `centre` inside the box: exact, as its sides are axis-aligned.
fn box_coverage(centre: vec2f, box: vec4f) -> f32 {
    let inside = min(centre + 0.5, box.zw) - max(centre - 0.5, box.xy);
    let part = clamp(inside, vec2f(0.0), vec2f(1.0));
    return part.x * part.y;
}

// How far a side stands in, `reach` past the centre of a corner's curve toward its end.
fn inset(reach: f32, across: f32, along: f32) -> f32 {
    if reach <= 0.0 || along <= 0.0 { return 0.0; }
    let part = min(reach / along, 1.0);
    return across * (1.0 - sqrt(1.0 - part * part));
}

// The covered part of the pixel by Gauss's four-point rule over y. Each sample's extent in x
// is exact. It is accurate where a side's inset changes slowly with y: a side nearer upright
// than level.
fn strips(centre: vec2f, box: vec4f, rx: vec4f, ry: vec4f) -> f32 {
    let top = max(centre.y - 0.5, box.y);
    let height = min(centre.y + 0.5, box.w) - top;
    if height <= 0.0 { return 0.0; }
    var at = array<f32, 4>(0.069431844, 0.330009478, 0.669990522, 0.930568156);
    var weight = array<f32, 4>(0.173927423, 0.326072577, 0.326072577, 0.173927423);
    var area = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let y = top + height * at[i];
        let left = box.x + max(inset(box.y + ry.x - y, rx.x, ry.x), inset(y - box.w + ry.w, rx.w, ry.w));
        let right = box.z - max(inset(box.y + ry.y - y, rx.y, ry.y), inset(y - box.w + ry.z, rx.z, ry.z));
        area += weight[i] * clamp(min(centre.x + 0.5, right) - max(centre.x - 0.5, left), 0.0, 1.0);
    }
    return area * height;
}

fn coverage(centre: vec2f, box: vec4f, rx: vec4f, ry: vec4f) -> f32 {
    // From each corner's centre of curvature toward the corner, to the pixel's far side.
    let x = vec4f(box.x + rx.x - centre.x, centre.x - box.z + rx.y,
                  centre.x - box.z + rx.z, box.x + rx.w - centre.x) + 0.5;
    let y = vec4f(box.y + ry.x - centre.y, box.y + ry.y - centre.y,
                  centre.y - box.w + ry.z, centre.y - box.w + ry.w) + 0.5;
    let near = (x > vec4f(0.0)) & (y > vec4f(0.0)) & (rx > vec4f(0.0)) & (ry > vec4f(0.0));
    if !any(near) { return box_coverage(centre, box); }
    // The curve's normal, from the gradient of its ellipse: strips cross the side it faces.
    let across = select(vec4f(1.0), rx, near);
    let along = select(vec4f(1.0), ry, near);
    let slope_x = dot(select(vec4f(0.0), x / (across * across), near), vec4f(1.0));
    let slope_y = dot(select(vec4f(0.0), y / (along * along), near), vec4f(1.0));
    if slope_x >= slope_y { return strips(centre, box, rx, ry); }
    return strips(centre.yx, box.yxwz, ry.xwzy, rx.xwzy);
}

@fragment
fn fs_main(in: Fragment) -> @location(0) vec4f {
    let centre = in.position.xy;
    let hole = coverage(centre, in.hole, in.hole_x, in.hole_y);
    let shape = max(coverage(centre, in.outer, in.outer_x, in.outer_y) - hole, 0.0);
    let part = in.colour.a * shape * box_coverage(centre, in.clip);
    // Whole steps of 1/255, premultiplied in integers. A blend of whole steps is a multiple of
    // 1/255 of a step, and 255 is odd, so no device has a tie to round its own way. The bias
    // keeps the common coverages, such as a half, off a tie here.
    let alpha = u32(part * 255.0 + 0.501953125);
    let colour = vec3<u32>(in.colour.rgb * 255.0 + 0.5) * alpha;
    return vec4f(vec3f((colour + 127u) / 255u), f32(alpha)) / 255.0;
}

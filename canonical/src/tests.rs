use crate::*;
use exact_gpu_device::*;
use exact_painted::{Clip, Drawing};
use exact_scene::{Paint, Role};

fn boxed(paint: Paint) -> Drawing {
    Drawing {
        node: 7,
        rectangle: (10., 20., 100., 40.),
        paint: Some(paint),
        patterns: 0,
        text: None,
        font: None,
        heading: None,
        colour: None,
        drawn_by_role: None,
        clip: Clip::Unclipped,
    }
}

fn filled() -> Paint {
    Paint {
        background_light: 0x11223344,
        background_dark: 0x55667788,
        ..Paint::default()
    }
}

/// Uniform borders of one colour.
fn bordered(width: f32) -> Paint {
    let colour = 0x000000ff;
    Paint {
        top: width,
        right: width,
        bottom: width,
        left: width,
        top_light: colour,
        right_light: colour,
        bottom_light: colour,
        left_light: colour,
        ..Paint::default()
    }
}

fn one(drawing: Drawing, scheme: Scheme) -> Quad {
    let quads = lower(&[drawing], scheme, 2.).unwrap();
    assert_eq!(quads.len(), 1);
    quads[0]
}

#[test]
fn a_box_is_in_device_pixels_and_in_its_schemes_colour() {
    let light = one(boxed(filled()), Scheme::Light);
    assert_eq!(light.outer.edges, [20., 40., 220., 120.]);
    assert_eq!(light.colour, [0x11, 0x22, 0x33, 0x44]);
    assert_eq!(
        one(boxed(filled()), Scheme::Dark).colour,
        [0x55, 0x66, 0x77, 0x88]
    );
}

#[test]
fn radii_that_overlap_are_reduced_together() {
    // CSS Backgrounds 3 §5.5: 60 and 20 on a side of 40 halve, and so does every radius.
    let paint = Paint {
        top_left_x: 10.,
        top_left_y: 60.,
        bottom_left_y: 20.,
        ..filled()
    };
    let corners = one(boxed(paint), Scheme::Light).outer.corners;
    assert_eq!(
        (corners.x, corners.y),
        ([10., 0., 0., 0.], [60., 0., 0., 20.])
    );
}

#[test]
fn a_borders_inner_radii_are_less_its_widths() {
    let paint = Paint {
        top_left_x: 9.,
        top_left_y: 3.,
        ..bordered(4.)
    };
    let hole = one(boxed(paint), Scheme::Light).hole;
    assert_eq!(hole.edges, [28., 48., 212., 112.]);
    assert_eq!((hole.corners.x[0], hole.corners.y[0]), (10., 0.));
}

#[test]
fn borders_wider_than_the_box_leave_no_hole() {
    let hole = one(boxed(bordered(30.)), Scheme::Light).hole;
    assert_eq!(hole.edges[3] - hole.edges[1], 0.);
}

#[test]
fn seeded_undrawn_parts_are_refused_by_name() {
    let refused = |change: &dyn Fn(&mut Drawing), part: &str| {
        let mut drawing = boxed(bordered(4.));
        change(&mut drawing);
        let why = lower(&[drawing], Scheme::Light, 1.).unwrap_err();
        assert!(
            why.starts_with("node 7: ") && why.contains(part) && why.contains("fix: "),
            "{why}"
        );
    };
    refused(&|d| d.text = Some("Hello".into()), "text");
    refused(&|d| d.patterns = 1, "dashed");
    refused(&|d| d.clip = Clip::Unspecified, "clip");
    refused(
        &|d| d.paint.as_mut().unwrap().left_light = 0xff0000ff,
        "differ in colour",
    );
    let control = exact_painted::RoleDrawing {
        role: Role::Checkbox,
        flags: 0,
    };
    refused(&|d| d.drawn_by_role = Some(control), "control");
}

struct Host {
    table: ResourceTable,
    renderer: Renderer,
}

impl Host {
    const VIEW: Handle<TextureView> = Handle::new(90, 1);

    fn new() -> Self {
        let mut table = ResourceTable::new(1, Capabilities::default());
        let size = Size {
            width: 64,
            height: 64,
        };
        let texture = Handle::new(90, 1);
        let target = TextureDesc {
            size,
            format: Format::Rgba8Unorm,
            usage: TextureUsage::RENDER_ATTACHMENT,
            samples: SampleCount::One,
            layers: 0,
        };
        let commands = vec![
            Command::CreateTexture(texture, target),
            Command::CreateTextureView(Self::VIEW, texture),
        ];
        table.commit(
            validate(
                &Frame {
                    commands,
                    bytes: vec![],
                },
                &table,
            )
            .unwrap(),
        );
        Self {
            table,
            renderer: Renderer::new(ShaderKey([0; 32]), Format::Rgba8Unorm, 1),
        }
    }

    /// Draws `count` boxes in a frame the device layer accepts.
    fn draw(&mut self, count: usize) -> Frame {
        let quads = vec![one(boxed(filled()), Scheme::Light); count];
        let size = Size {
            width: 64,
            height: 64,
        };
        let frame = self.renderer.draw(Self::VIEW, size, [255; 3], &quads);
        self.table
            .commit(validate_native(&frame, &self.table, |_, _| Ok(())).unwrap());
        frame
    }
}

fn count(frame: &Frame, what: impl Fn(&Command) -> bool) -> usize {
    frame
        .commands
        .iter()
        .filter(|command| what(command))
        .count()
}

#[test]
fn a_later_frame_makes_nothing_and_draws_once() {
    for quads in [10, 1000] {
        let mut host = Host::new();
        host.draw(quads);
        let frame = host.draw(quads);
        // Two writes: the viewport and the quads.
        assert_eq!(
            count(&frame, |c| matches!(c, Command::WriteBuffer { .. })),
            2
        );
        assert_eq!(count(&frame, |c| matches!(c, Command::Draw(..))), 1);
        assert_eq!(frame.commands.len(), 8);
        assert_eq!(frame.bytes.len(), 16 + quads * 116);
    }
}

#[test]
fn a_growing_page_replaces_its_buffer_and_an_empty_one_only_clears() {
    let mut host = Host::new();
    let empty = host.draw(0);
    assert_eq!(count(&empty, |c| matches!(c, Command::Draw(..))), 0);
    for quads in [1, 65, 64, 5000] {
        host.draw(quads);
    }
}

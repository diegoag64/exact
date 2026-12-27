//! Pages drawn on this machine's GPU. `canonical/README.md` says how to run it.
#![cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "support/area.rs"]
mod area;
#[path = "support/device.rs"]
mod device;
#[path = "../../../painted/tests/support/mod.rs"]
mod support;

use device::Screen;
use exact_canonical::{Quad, Scheme, lower};
use exact_painted::Drawing;
use std::path::{Path, PathBuf};

const PAGE: [u8; 3] = [255; 3];
/// The pages of `painted`'s pixel check that are boxes with solid borders.
const PAGES: [&str; 5] = ["border", "overlap", "clip", "round-clip", "hidden"];
/// How far a channel may be from the exact covered area.
const AREA: u8 = 3;

type Image = (u32, u32, Vec<u8>);

/// Read when the test runs, so that a built test can be carried to another machine.
fn directory(path: &str) -> PathBuf {
    Path::new(&std::env::var_os("CARGO_MANIFEST_DIR").expect("run by Cargo")).join(path)
}

fn list(name: &str) -> Vec<Drawing> {
    let path = directory("../../painted/tests/pixels").join(format!("{name}.contract"));
    let page = std::fs::read_to_string(path).unwrap();
    exact_painted::read(support::source(&page).snapshot())
        .unwrap()
        .display
}

fn read(path: &Path) -> Image {
    let file = std::fs::File::open(path).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    (info.width, info.height, pixels)
}

fn write(path: &Path, (width, height, pixels): &Image) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, *width, *height);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(pixels)
        .unwrap();
}

/// exact2's image of a page, whose size every other image of it has.
fn exact2(name: &str, scale: u32) -> Image {
    read(&directory("../../painted/tests/pixels").join(format!("{name}-{scale}x.png")))
}

fn quads(list: &[Drawing], scale: u32) -> Vec<Quad> {
    lower(list, Scheme::Light, scale as f32).unwrap()
}

/// The pixels that differ by more than `within` in some channel: where, and by how much.
fn differing(a: &[u8], b: &[u8], width: u32, within: u8) -> Vec<((u32, u32), u8)> {
    assert_eq!(a.len(), b.len());
    let most = |(a, b): (&[u8], &[u8])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let by = a.chunks(4).zip(b.chunks(4)).map(|pair| most(pair).unwrap());
    (0..)
        .zip(by)
        .filter(|(_, by)| *by > within)
        .map(|(i, by)| ((i % width, i / width), by))
        .collect()
}

/// Every page at both scales, on one device.
fn each(mut check: impl FnMut(&mut Screen, &str, u32) -> Result<(), String>) {
    let mut screen = Screen::open();
    let mut failures = vec![];
    for name in PAGES {
        for scale in [1, 2] {
            if let Err(why) = check(&mut screen, name, scale) {
                failures.push(format!("{name}@{scale}x: {why}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn every_pixel_holds_its_covered_area() {
    each(|screen, name, scale| {
        let quads = quads(&list(name), scale);
        let (width, height, _) = exact2(name, scale);
        let drawn = screen.draw(width, height, PAGE, &quads);
        match differing(
            &drawn,
            &area::draw(width, height, PAGE, &quads),
            width,
            AREA,
        )[..]
        {
            [] => Ok(()),
            [first, ..] => Err(format!("differs from the covered area first at {first:?}")),
        }
    });
}

/// exact2 is the oracle for what is drawn where. Its edges are not compared: its rasterizer
/// is up to 31/255 from the area an edge covers.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn pixels_away_from_an_edge_are_exact2s() {
    each(|screen, name, scale| {
        let quads = quads(&list(name), scale);
        let (width, height, expected) = exact2(name, scale);
        let drawn = screen.draw(width, height, PAGE, &quads);
        let stray = differing(&drawn, &expected, width, 0)
            .into_iter()
            .find(|((x, y), _)| {
                // The scene states no radii for a clip, so a rounded scroller's content is
                // square there (`painted/tests/pixels.rs`, AWAITED).
                let (px, py) = (*x as f32 / scale as f32, *y as f32 / scale as f32);
                let awaited =
                    name == "round-clip" && (12. ..52.).contains(&px) && (12. ..40.).contains(&py);
                !awaited && !area::on_an_edge(&quads, *x, *y)
            });
        stray.map_or(Ok(()), |stray| {
            Err(format!("differs from exact2 at {stray:?}"))
        })
    });
}

/// Compares with a stored picture, or with `EXACT_CANONICAL_WRITE=1` stores this one. The
/// stored pictures were drawn by the pinned software Vulkan driver.
fn stored(
    name: &str,
    image: Image,
    differs: impl Fn((u32, u32), u8) -> bool,
) -> Result<(), String> {
    let path = directory("tests/pictures").join(format!("{name}.png"));
    if std::env::var_os("EXACT_CANONICAL_WRITE").is_some() {
        write(&path, &image);
        return Ok(());
    }
    let mut differing = differing(&image.2, &read(&path).2, image.0, 0);
    let rounded = differing.len();
    differing.retain(|(at, by)| differs(*at, *by));
    eprintln!(
        "{name}: {rounded} pixels differ, {} of them wrongly",
        differing.len()
    );
    let first = differing.first();
    first.map_or(Ok(()), |first| {
        Err(format!(
            "{} pixels differ, first at {first:?}",
            differing.len()
        ))
    })
}

/// The same picture on every device, but for the last step of an antialiased edge, where
/// devices round a blend differently (LLP 1172.023.007 D3).
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn every_device_draws_the_stored_picture() {
    each(|screen, name, scale| {
        let (width, height, _) = exact2(name, scale);
        let quads = quads(&list(name), scale);
        let drawn = screen.draw(width, height, PAGE, &quads);
        stored(
            &format!("{name}-{scale}x"),
            (width, height, drawn),
            |(x, y), by| by > 1 || !area::on_an_edge(&quads, x, y),
        )
    });
}

/// Coverage is the same number on every device. White over black shows it: that blend has
/// nothing to round.
#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn every_device_covers_the_same_part_of_each_pixel() {
    each(|screen, name, scale| {
        let (width, height, _) = exact2(name, scale);
        let mut all = vec![0; (width * height * 4) as usize];
        for quad in quads(&list(name), scale).into_iter().skip(1) {
            let drawn = screen.draw(
                width,
                height,
                [0; 3],
                &[Quad {
                    colour: [255; 4],
                    ..quad
                }],
            );
            all.iter_mut()
                .zip(drawn)
                .for_each(|(most, drawn)| *most = drawn.max(*most));
        }
        stored(
            &format!("{name}-{scale}x-coverage"),
            (width, height, all),
            |_, _| true,
        )
    });
}

/// A page drawn wrongly must fail the check that the right one passes.
fn refused(name: &str, wrong: impl Fn(&mut Vec<Drawing>), fault: impl Fn(&mut Vec<Quad>)) {
    let mut screen = Screen::open();
    for scale in [1, 2] {
        let (width, height, _) = exact2(name, scale);
        let right = area::draw(width, height, PAGE, &quads(&list(name), scale));
        let mut list = list(name);
        wrong(&mut list);
        let mut quads = quads(&list, scale);
        fault(&mut quads);
        let drawn = screen.draw(width, height, PAGE, &quads);
        assert!(
            !differing(&drawn, &right, width, AREA).is_empty(),
            "{name}@{scale}x passed"
        );
    }
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_boxes_out_of_order_are_refused() {
    refused("overlap", |list| list.swap(1, 2), |_| ());
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_inner_curve_with_the_outer_radii_is_refused() {
    let fault = |quads: &mut Vec<Quad>| {
        let border = quads
            .iter_mut()
            .find(|quad| quad.hole != Default::default())
            .unwrap();
        border.hole.corners = border.outer.corners;
    };
    refused("border", |_| (), fault);
}

#[test]
#[ignore = "requires a GPU and its shader compiler"]
fn seeded_clip_against_the_scrollers_own_box_is_refused() {
    let wrong =
        |list: &mut Vec<Drawing>| list[2].clip = exact_painted::Clip::Rectangle(list[1].rectangle);
    refused("clip", wrong, |_| ());
}

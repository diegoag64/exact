//! Containers as wide as an image and a box beside it. The boxes are Chromium's.
use super::implicit_column::assert_cold_with_flex;
use super::unread_ratios::host_image;
use super::*;

/// The image, 40 by 20 by nature, and a box of 50 by 10 in the container, which is as wide as
/// the two where a column of the width does not stretch it.
fn fitted(width: f32, direction: FlexDirection, image: &BoxStyle) -> Node {
    let mut container = style(Display::Flex);
    container.flex_direction = direction;
    let mut beside = style(Display::Block);
    beside.size = [px(50.), px(10.)];
    beside.flex_shrink = 0.;
    let content = node(
        container,
        vec![host_image(image.clone()), node(beside, vec![])],
    );
    let mut around = style(Display::Flex);
    around.flex_direction = FlexDirection::Column;
    around.align_items = AlignItems::FlexStart;
    around.size[0] = px(width);
    node(around, vec![content])
}

#[test]
fn a_container_is_as_wide_as_the_image_in_it() {
    let [row, column] = [FlexDirection::Row, FlexDirection::Column];
    let all = LengthValue::Percent(1.);
    type Shape = (FlexDirection, fn(&mut BoxStyle), [[f32; 3]; 2]);
    // The widths of the container, then the width and the height of the image, in a column of
    // no width and in one of 320.
    let shapes: [Shape; 15] = [
        (row, |s| s.size[0] = px(80.), [[130., 80., 40.]; 2]),
        (
            row,
            |s| (s.size[0], s.max_size[0]) = (px(80.), px(60.)),
            [[110., 60., 30.]; 2],
        ),
        (
            row,
            |s| (s.size, s.min_size[0]) = ([px(20.); 2], px(44.)),
            [[94., 44., 20.]; 2],
        ),
        (row, |s| s.size[1] = px(10.), [[70., 20., 10.]; 2]),
        (
            row,
            |s| {
                s.box_sizing = BoxSizing::BorderBox;
                (s.size[1], s.padding[0], s.padding[3]) = (px(10.), px(4.), px(6.));
            },
            [[68., 18., 10.]; 2],
        ),
        (row, |_| {}, [[90., 40., 20.]; 2]),
        (row, |s| s.max_size[0] = px(30.), [[80., 30., 15.]; 2]),
        (column, |s| s.size[1] = px(10.), [[50., 50., 10.]; 2]),
        (column, |_| {}, [[50., 50., 25.]; 2]),
        // A basis is a height here.
        (
            column,
            |s| {
                (s.size[1], s.flex_basis) = (px(30.), px(5.));
                s.align_self = AlignSelf::Center;
            },
            [[60., 40., 20.]; 2],
        ),
        // A percentage lets the image shrink to its minimum (CSS Sizing 3 §5.2.2), but not one
        // that keeps its flex base size.
        (
            row,
            |s| (s.size[0], s.min_size[0]) = (px(80.), px(30.)),
            [[80., 30., 15.], [130., 80., 40.]],
        ),
        (
            row,
            |s| (s.size[0], s.flex_shrink) = (px(80.), 0.),
            [[130., 80., 40.]; 2],
        ),
        // Without a width to refer to, a percentage basis is the content, and not the width.
        (
            row,
            |s| {
                (s.size[0], s.flex_shrink) = (px(80.), 0.);
                s.flex_basis = LengthValue::Percent(0.1);
            },
            [[50., 40., 20.], [130., 40., 20.]],
        ),
        (
            row,
            |s| {
                (s.size[0], s.min_size[0], s.flex_shrink) = (px(80.), px(30.), 0.);
                s.flex_basis = LengthValue::Percent(0.1);
            },
            [[80., 30., 15.], [130., 30., 15.]],
        ),
        (
            column,
            |s| s.size[0] = px(80.),
            [[50., 50., 25.], [80., 80., 40.]],
        ),
    ];
    for (which, (direction, edit, expected)) in shapes.into_iter().enumerate() {
        let mut image = style(Display::Block);
        if direction == row {
            image.align_self = AlignSelf::FlexStart;
        }
        edit(&mut image);
        if which >= 10 {
            image.max_size[0] = all;
        }
        for (width, expected) in [0., 320.].into_iter().zip(expected) {
            let root = fitted(width, direction, &image);
            for layout in LAYOUTS {
                let boxes = boxes(&layout(&root));
                let [_, _, w, h] = boxes[2];
                assert_eq!([boxes[1][2], w, h], expected, "{which} in {width}");
            }
            // The fast path leaves the layout of these images with a flex basis.
            if image.flex_basis == LengthValue::Auto {
                assert_cold_with_flex(&root);
            }
        }
    }
}

/// A row of a definite height gives it to a column, whose content width still counts an image with
/// its natural width, also where the height shrinks the image to nothing. The boxes are Chromium's
/// and Firefox's.
#[test]
fn a_column_is_as_wide_as_an_image_that_its_height_shrinks() {
    for (height, image) in [(10., [0., 0.]), (12., [4., 2.]), (40., [60., 30.])] {
        let mut grows = style(Display::Block);
        grows.flex_grow = 1.;
        grows.align_self = AlignSelf::Start;
        grows.overflow = [Overflow::Hidden; 2];
        let mut rigid = style(Display::Block);
        rigid.flex_shrink = 0.;
        rigid.size[0] = px(20.);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let mut row = style(Display::Flex);
        row.size[1] = px(height);
        let content = node(column, vec![host_image(grows), host_image(rigid)]);
        let root = node(style(Display::Block), vec![node(row, vec![content])]);
        for layout in LAYOUTS {
            let boxes = boxes(&layout(&root));
            let [_, _, w, h] = boxes[3];
            assert_eq!((boxes[2][2], [w, h]), (40., image), "at {height}");
        }
    }
}

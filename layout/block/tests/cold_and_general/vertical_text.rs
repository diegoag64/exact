//! Vertical text in boxes of a limited height. The boxes are Chromium's and Firefox's.
use super::*;

/// Five words of 40 by 16 whose lines run down the page.
fn vertical(edit: impl Fn(&mut BoxStyle)) -> Node {
    let mut words = style(Display::Block);
    words.writing.mode = WritingMode::VerticalRl;
    edit(&mut words);
    text(words)
}

fn column() -> BoxStyle {
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column
}

/// The box and its contents in a row, which is as wide as it needs.
fn assert_in_row(limit: impl Fn(&mut BoxStyle), of: &BoxStyle, item: Node, expected: &[[f32; 4]]) {
    let mut row = style(Display::Flex);
    row.align_items = AlignItems::FlexStart;
    let mut limited = of.clone();
    limit(&mut limited);
    let root = node(row, vec![node(limited, vec![item])]);
    let height = expected[0][3];
    let all: Vec<_> = [[0., 0., 320., height]]
        .iter()
        .chain(expected)
        .copied()
        .collect();
    assert_boxes(root, &all);
}

/// A given height or a maximum holds two words a line. A larger minimum holds three.
#[test]
fn a_limited_height_counts_the_lines_of_vertical_text() {
    for of in [column(), style(Display::Block), style(Display::Flex)] {
        let two = [[0., 0., 48., 100.]; 2];
        let three = [[0., 0., 32., 150.]; 2];
        assert_in_row(|s| s.size[1] = px(100.), &of, vertical(|_| {}), &two);
        assert_in_row(|s| s.max_size[1] = px(100.), &of, vertical(|_| {}), &two);
        let raised = |s: &mut BoxStyle| {
            s.max_size[1] = px(100.);
            s.min_size[1] = px(150.);
        };
        assert_in_row(raised, &of, vertical(|_| {}), &three);
        let below = [[0., 0., 48., 100.], [0., 15., 48., 85.]];
        let apart = || vertical(|s| s.margin[0] = px(15.));
        assert_in_row(|s| s.size[1] = px(100.), &of, apart(), &below);
        assert_in_row(|s| s.max_size[1] = px(100.), &of, apart(), &below);
    }
}

/// A block takes both margins off the room, also where they adjoin its own.
#[test]
fn margins_take_room_from_vertical_text_in_a_block() {
    let block = |top: f32, bottom: f32| {
        let mut limited = style(Display::Block);
        limited.max_size[1] = px(100.);
        let words = vertical(|s| (s.margin[0], s.margin[2]) = (px(top), px(bottom)));
        let mut page = style(Display::Block);
        page.padding[0] = px(1.);
        node(page, vec![node(limited, vec![words])])
    };
    let boxes = |height, limited: [f32; 2], text: [f32; 2]| {
        let [y, h] = limited;
        [
            [0., 0., 320., height],
            [0., y, 320., h],
            [0., 0., text[0], text[1]],
        ]
    };
    assert_boxes(block(15., 0.), &boxes(101., [16., 85.], [48., 85.]));
    assert_boxes(block(15., 15.), &boxes(101., [16., 70.], [80., 70.]));
    assert_boxes(block(120., 0.), &boxes(161., [121., 40.], [80., 40.]));
    assert_boxes(block(-60., 0.), &boxes(41., [-59., 100.], [32., 160.]));
}

/// A block of automatic height in a column does not pass the column's height on.
#[test]
fn a_block_between_keeps_vertical_text_in_one_line() {
    let boxes = [
        [0., 0., 16., 100.],
        [0., 0., 16., 200.],
        [0., 0., 16., 200.],
    ];
    let block = || node(style(Display::Block), vec![vertical(|_| {})]);
    for of in [column(), style(Display::Block)] {
        assert_in_row(|s| s.size[1] = px(100.), &of, block(), &boxes);
        assert_in_row(|s| s.max_size[1] = px(100.), &of, block(), &boxes);
    }
}

/// A maximum does not bound the rows of a grid.
#[test]
fn a_grid_with_a_maximum_keeps_vertical_text_in_one_line() {
    let boxes = [[0., 0., 16., 100.]; 2];
    let grid = style(Display::Grid);
    assert_in_row(
        |s| s.max_size[1] = px(100.),
        &grid,
        vertical(|_| {}),
        &boxes,
    );
}

/// A column measures an item without its maximum, but the text in it wraps there: the item then
/// shrinks from 80, as much as the box beside it. The boxes are Chromium's.
#[test]
fn an_item_shrinks_from_the_height_its_maximum_gives_vertical_text() {
    for display in [Display::Block, Display::Flex] {
        let mut limited = style(display);
        limited.max_size[1] = px(80.);
        limited.min_size[1] = px(0.);
        let mut beside = style(Display::Block);
        beside.size = [px(10.), px(80.)];
        let mut page = column();
        page.size[1] = px(100.);
        let items = vec![node(limited, vec![vertical(|_| {})]), node(beside, vec![])];
        assert_boxes(
            node(page, items),
            &[
                [0., 0., 320., 100.],
                [0., 0., 320., 50.],
                [0., 0., 80., 50.],
                [0., 50., 10., 50.],
            ],
        );
    }
}

/// A vertical grid is as tall as its content in a block of a limited height.
#[test]
fn a_vertical_grid_fits_its_content_to_a_limited_height() {
    for given in [true, false] {
        let mut grid = style(Display::Grid);
        grid.writing.mode = WritingMode::VerticalRl;
        let mut limited = style(Display::Block);
        let limit = if given {
            &mut limited.size
        } else {
            &mut limited.max_size
        };
        limit[1] = px(130.);
        let line = [0., 0., 200., 16.];
        assert_boxes(
            node(limited, vec![node(grid, vec![text(style(Display::Block))])]),
            &[[0., 0., 320., if given { 130. } else { 16. }], line, line],
        );
    }
}

/// A percentage maximum around vertical text gives its lines no room: the box is as wide as the
/// one line, also where the percentage limits its height. The text's own percentage counts
/// against the room that a maximum in pixels gives.
#[test]
fn percentages_and_the_room_of_vertical_text() {
    let percent = LengthValue::Percent(0.5);
    for display in [Display::Block, Display::Flex] {
        let mut limited = style(display);
        limited.max_size[1] = percent;
        let mut page = style(Display::Flex);
        page.size[1] = px(80.);
        page.align_items = AlignItems::FlexStart;
        let line = if display == Display::Flex { 40. } else { 200. };
        assert_boxes(
            node(page, vec![node(limited, vec![vertical(|_| {})])]),
            &[[0., 0., 320., 80.], [0., 0., 16., 40.], [0., 0., 16., line]],
        );
        let mut limited = style(display);
        limited.max_size[1] = px(80.);
        assert_boxes(
            node(limited, vec![vertical(|text| text.size[0] = percent)]),
            &[[0., 0., 320., 40.], [0., 0., 80., 40.]],
        );
    }
    // The percentage is of the maximum, not of the lower height that the column comes to.
    let mut limited = column();
    limited.max_size[1] = px(400.);
    limited.align_items = AlignItems::FlexStart;
    let mut page = column();
    page.align_items = AlignItems::FlexStart;
    let words = vertical(|text| text.max_size[0] = percent);
    assert_boxes(
        node(page, vec![node(limited, vec![words])]),
        &[
            [0., 0., 320., 200.],
            [0., 0., 16., 200.],
            [0., 0., 16., 200.],
        ],
    );
}

/// A percentage height of vertical text is of the maximum of the box around it, not of the height
/// that a column or a row gives that box from its content.
#[test]
fn a_percentage_of_vertical_text_is_not_of_its_own_height() {
    let half = |words: &mut BoxStyle| words.size[0] = LengthValue::Percent(0.5);
    let page = |item: Node, height, of: [f32; 2]| {
        let [width, room] = of;
        let boxes = [
            [0., 0., 320., height],
            [0., 0., width, height],
            [0., 0., 80., room],
        ];
        assert_boxes(node(column(), vec![item]), &boxes);
    };
    let limited = |limit: f32| {
        let mut limited = style(Display::Block);
        limited.max_size[1] = px(limit);
        limited
    };
    page(node(limited(50.), vec![vertical(half)]), 25., [320., 25.]);
    let mut full = limited(50.);
    full.size[1] = LengthValue::Percent(1.);
    page(node(full, vec![vertical(half)]), 25., [320., 25.]);
    let mut grows = limited(50.);
    grows.flex_grow = 1.;
    page(node(grows, vec![vertical(half)]), 25., [320., 25.]);
    let no_more = |words: &mut BoxStyle| words.max_size[0] = LengthValue::Percent(0.5);
    page(
        node(limited(100.), vec![vertical(no_more)]),
        50.,
        [320., 50.],
    );

    // A row that a column gives a height does not pass it on.
    let mut row = style(Display::Flex);
    row.align_items = AlignItems::FlexStart;
    let mut tall = style(Display::Block);
    tall.size = [px(10.), px(60.)];
    let items = vec![node(limited(50.), vec![vertical(half)]), node(tall, vec![])];
    assert_boxes(
        node(column(), vec![node(row, items)]),
        &[
            [0., 0., 320., 60.],
            [0., 0., 320., 60.],
            [0., 0., 80., 25.],
            [0., 0., 80., 25.],
            [80., 0., 10., 60.],
        ],
    );
}

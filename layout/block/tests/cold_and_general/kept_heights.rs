//! Items around an answer of the general solver, laid out at their content height and then given
//! that height.
use super::*;

fn flex(direction: FlexDirection) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.flex_direction = direction;
    s.flex_shrink = 0.;
    s
}

/// A row that the fast path leaves to the general solver.
fn declined() -> Node {
    let mut row = flex(FlexDirection::Row);
    row.flex_wrap = FlexWrap::WrapReverse;
    let item = |width| {
        let mut s = style(Display::Block);
        s.size = [px(width), px(60.)];
        node(s, vec![])
    };
    node(row, [40., 120.].map(item).into())
}

/// The item keeps its layout, also around a box with a minimum height, as in a page at least as
/// high as the window, a box as high as the one around it, or a grid whose row takes what is left.
#[test]
fn an_item_given_its_content_height_is_laid_out_once() {
    let column = |edit: fn(&mut BoxStyle)| {
        let mut s = flex(FlexDirection::Column);
        edit(&mut s);
        node(s, vec![declined()])
    };
    let grid = {
        let mut s = columns(Display::Grid, &[200.]);
        s.grid.rows = vec![GridTrackSize::Fr(1.)].into();
        node(style(Display::Block), vec![node(s, vec![declined()])])
    };
    // The work with `depth` columns around the box, in a page lower than what it holds.
    let cost = |inside: &Node, depth| {
        let mut page = flex(FlexDirection::Column);
        page.size = [px(300.), px(30.)];
        let around = |inside, _| node(flex(FlexDirection::Column), vec![inside]);
        let page = node(page, vec![(0..depth).fold(copy(inside), around)]);
        let (tree, charges) = solve_and_charge(&page, u32::MAX);
        assert_eq!(boxes(&tree), boxes(&solve(&page, 1)));
        charges
    };
    let plain = cost(&column(|_| {}), 3);
    let least = column(|s| s.min_size[1] = px(40.));
    assert_eq!(cost(&least, 3), plain);
    let full = column(|s| s.size[1] = LengthValue::Percent(1.));
    assert_eq!(cost(&full, 3), plain);
    let added = |inside| cost(inside, 4) - cost(inside, 3);
    assert_eq!(added(&grid), added(&declined()));
}

/// Each column is measured at its content height and laid out again at the height it takes, which
/// asks for the columns inside at their content height once more. An item around a general answer
/// keeps that layout for them, or each column would add more work than the one around it.
#[test]
fn an_item_measured_once_answers_when_the_columns_around_it_are_laid_out_again() {
    let held = || node(flex(FlexDirection::Column), vec![declined()]);
    let cost = |depth| {
        let mut page = flex(FlexDirection::Column);
        page.size = [px(300.), px(400.)];
        let around = |inside, _| {
            let mut column = flex(FlexDirection::Column);
            (column.flex_grow, column.flex_basis) = (1., LengthValue::Percent(0.));
            node(column, vec![inside, held()])
        };
        let page = node(page, vec![(0..depth).fold(held(), around)]);
        let (tree, charges) = solve_and_charge(&page, u32::MAX);
        assert_eq!(boxes(&tree), boxes(&solve(&page, 1)));
        charges
    };
    let costs = [2, 3, 4, 5].map(cost);
    let added = [1, 2, 3].map(|i| costs[i] - costs[i - 1]);
    assert_eq!(added, [added[0]; 3]);
}

fn copy(Node(s, measured, children): &Node) -> Node {
    Node(s.clone(), *measured, children.iter().map(copy).collect())
}

/// A line of vertical text has a padding of a part of its height, which is definite only once the
/// row has stretched the text.
#[test]
fn an_item_that_reads_the_height_it_is_given_is_laid_out_again() {
    let mut vertical = flex(FlexDirection::Column);
    vertical.writing.mode = WritingMode::VerticalRl;
    let mut padded = style(Display::Block);
    padded.padding[3] = LengthValue::Percent(0.05);
    let words = node(style(Display::Block), vec![text(style(Display::Block))]);
    let row = node(
        flex(FlexDirection::Row),
        vec![node(vertical, vec![node(padded, vec![]), words])],
    );
    let page = node(flex(FlexDirection::Column), vec![row]);
    let root = node(style(Display::Block), vec![page]);
    let general = boxes(&solve(&root, 1));
    for layout in LAYOUTS {
        assert_eq!(boxes(&layout(&root)), general);
    }
}

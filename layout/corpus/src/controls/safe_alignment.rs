//! `safe` alignment starts a box that overflows at the start edge of the writing direction,
//! which a reversed or right-to-left axis has at its far end (CSS Align 3 §4.4), and leaves a
//! box that fits where the position puts it. The pinned browser's readings of a flex
//! container's main axis, cross axis and lines, a grid's tracks and items, a block's content,
//! and positioned boxes without insets, for which the container's own `safe` does not count. A
//! block's content is safe unless it says `unsafe`.
use super::{
    read::{read, read_with},
    tests::{browser_captures, captures_for, ledger_for},
    Control, C,
};
use crate::property::{
    Breadth, Extent, Factor, Justify, Place, Property as P, Size, Template, Track,
};
use exact_layout::{
    AlignContent, AlignItems, AlignSelf, Direction, Display, FlexDirection, FlexWrap,
    JustifyContent, Overflow, Position,
};

const FILE: &str = "controls-safe-alignment.tsv";
/// The container is 78 px, 4,992 units, each way: an item that fits and one that overflows, each
/// by an odd number of units.
const SIZES: [u16; 2] = [3_201, 7_869];
const JUSTIFY: [JustifyContent; 4] = [
    JustifyContent::SafeCenter,
    JustifyContent::SafeEnd,
    JustifyContent::SafeFlexStart,
    JustifyContent::SafeFlexEnd,
];
const ITEMS: [AlignItems; 4] = [
    AlignItems::SafeCenter,
    AlignItems::SafeEnd,
    AlignItems::SafeFlexStart,
    AlignItems::SafeFlexEnd,
];
const SELVES: [AlignSelf; 4] = [
    AlignSelf::SafeCenter,
    AlignSelf::SafeEnd,
    AlignSelf::SafeFlexStart,
    AlignSelf::SafeFlexEnd,
];
const CONTENT: [AlignContent; 4] = [
    AlignContent::SafeCenter,
    AlignContent::SafeEnd,
    AlignContent::SafeFlexStart,
    AlignContent::SafeFlexEnd,
];

fn item(width: u16, height: u16) -> C {
    C::div()
        .p(P::Width(Size::Units(width)))
        .p(P::Height(Size::Units(height)))
        .p(P::FlexShrink(Factor(0)))
}

fn port(display: Display, direction: Direction) -> C {
    C::div()
        .p(P::Display(display))
        .p(P::Direction(direction))
        .p(P::Position(Position::Relative))
        .p(P::Width(Size::Px(78)))
        .p(P::Height(Size::Px(78)))
}

fn cases() -> Vec<Control> {
    let mut out = Vec::new();
    let mut push = |name: String, container: C| {
        for overflow in [Overflow::Visible, Overflow::Auto] {
            out.push(Control {
                family: "safe-alignment",
                name: format!("{name} {overflow:?}"),
                root: container.clone().p(P::Overflow(overflow)),
                job_root: false,
            });
        }
    };
    for direction in [Direction::Ltr, Direction::Rtl] {
        for size in SIZES {
            for at in 0..4 {
                let named = |what: &str| format!("{direction:?} {what} {:?} {size}u", ITEMS[at]);
                for flow in [
                    FlexDirection::Row,
                    FlexDirection::RowReverse,
                    FlexDirection::Column,
                    FlexDirection::ColumnReverse,
                ] {
                    let flex = port(Display::Flex, direction).p(P::FlexDirection(flow));
                    let (main, cross) = if flow.is_column() {
                        ((640, size), (size, 640))
                    } else {
                        ((size, 640), (640, size))
                    };
                    let main = item(main.0, main.1);
                    let cross = item(cross.0, cross.1);
                    push(
                        named(&format!("{flow:?} justify-content")),
                        flex.clone().p(P::JustifyContent(JUSTIFY[at])).child(main),
                    );
                    push(
                        named(&format!("{flow:?} align-items")),
                        flex.clone()
                            .p(P::AlignItems(ITEMS[at]))
                            .child(cross.clone()),
                    );
                    push(
                        named(&format!("{flow:?} align-self")),
                        flex.child(cross.p(P::AlignSelf(SELVES[at]))),
                    );
                }
                for wrap in [FlexWrap::Wrap, FlexWrap::WrapReverse] {
                    let line = item(3_200, size / 2);
                    push(
                        named(&format!("{wrap:?} align-content")),
                        port(Display::Flex, direction)
                            .p(P::FlexWrap(wrap))
                            .p(P::AlignContent(CONTENT[at]))
                            .children([line.clone(), line]),
                    );
                }
                let track = Track::Breadth(Breadth::length(Extent::Units(size)));
                let tracks = |tracks: Vec<Track>| {
                    port(Display::Grid, direction)
                        .p(P::GridColumns(Template::tracks(tracks.clone())))
                        .p(P::GridRows(Template::tracks(tracks)))
                };
                let packed = |grid: C| {
                    grid.p(P::JustifyContent(JUSTIFY[at]))
                        .p(P::AlignContent(CONTENT[at]))
                };
                push(
                    named("grid one track"),
                    packed(tracks(vec![track])).child(C::div()),
                );
                let half = Track::Breadth(Breadth::length(Extent::Units(size / 2)));
                push(
                    named("grid two tracks"),
                    packed(tracks(vec![half, half])).children([C::div(), C::div(), C::div()]),
                );
                let place = [Place::Center, Place::End, Place::FlexStart, Place::FlexEnd][at];
                let cell = Track::Breadth(Breadth::length(Extent::Units(4_992)));
                let justified =
                    tracks(vec![cell]).p(P::JustifyItems(Justify::Position { place, safe: true }));
                push(
                    named("grid items"),
                    justified
                        .clone()
                        .p(P::AlignItems(ITEMS[at]))
                        .child(item(size, size)),
                );
                push(
                    named("grid align-self"),
                    justified.child(item(size, size).p(P::AlignSelf(SELVES[at]))),
                );
                for display in [Display::Flex, Display::Grid] {
                    let positioned = item(size, size).p(P::Position(Position::Absolute));
                    push(
                        named(&format!("{display:?} positioned, own")),
                        port(display, direction)
                            .child(positioned.clone().p(P::AlignSelf(SELVES[at]))),
                    );
                    push(
                        named(&format!("{display:?} positioned, container's")),
                        port(display, direction)
                            .p(P::AlignItems(ITEMS[at]))
                            .p(P::JustifyContent(JUSTIFY[at]))
                            .child(positioned),
                    );
                }
            }
            for align in CONTENT.into_iter().chain([
                AlignContent::UnsafeCenter,
                AlignContent::UnsafeEnd,
                AlignContent::UnsafeFlexEnd,
            ]) {
                let name = format!("{direction:?} block {align:?} {size}u");
                push(
                    name,
                    port(Display::Block, direction)
                        .p(P::AlignContent(align))
                        .children([item(640, size / 2), item(640, size / 2)]),
                );
            }
        }
    }
    out
}

#[test]
#[ignore = "requires the pinned browser and font"]
fn browser_safe_alignment_matches_its_capture() {
    browser_captures(FILE, &cases());
}

#[test]
fn safe_alignment_matches_the_browser() {
    let cases = cases();
    let stored = captures_for(FILE);
    let general = |control: &Control| read_with(control, exact_layout_flex::general_flex_factory);
    for readings in [
        cases.iter().map(read).collect::<Vec<_>>(),
        cases.iter().map(general).collect(),
    ] {
        assert_eq!(
            ledger_for(&cases, &readings, &stored),
            format!(
                "# family\tcontrols\tdiffering\n# safe-alignment\t{}\t0\n",
                cases.len()
            )
        );
    }
}

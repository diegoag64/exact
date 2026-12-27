//! Vertical text with a percentage height, edited and fresh.
use super::*;
use exact_core::style_ir::literal::{value, Literal};

type Page = Vec<(Option<usize>, &'static str, &'static str)>;

const TEXT: &str = "writing-mode: vertical-rl; height: 50%";
const COLUMN: &str = "display: flex; flex-direction: column";
const WORDS: &str = "one two six ten all";

fn css(declarations: &str) -> StyleSite {
    let rules: Vec<_> = declarations
        .split(';')
        .filter_map(|line| line.split_once(':'))
        .map(|(name, of)| {
            let property = match name.trim() {
                "align-items" => StylePropId::ALIGN,
                "display" => StylePropId::DISPLAY,
                "flex-direction" => StylePropId::FLEX_DIRECTION,
                "flex-grow" => StylePropId::FLEX_GROW,
                "height" => StylePropId::HEIGHT,
                "max-height" => StylePropId::MAX_HEIGHT,
                "max-width" => StylePropId::MAX_WIDTH,
                "width" => StylePropId::WIDTH,
                "writing-mode" => StylePropId::WRITING_MODE,
                name => panic!("{name}"),
            };
            let of = of.trim();
            let literal = of.parse().map_or(Literal::Str(of), Literal::Number);
            (property, value(property, literal).unwrap())
        })
        .collect();
    site(&rules)
}

fn boxes(s: &CoreSession, ids: &[SlotId]) -> Vec<Rect> {
    ids.iter().map(|&id| rect(s, id)).collect()
}

fn lay_out(page: &Page) -> (CoreSession, Vec<SlotId>) {
    let mut s = session();
    let ids = s
        .turn(|t| {
            let mut ids: Vec<SlotId> = Vec::new();
            for &(parent, text, style) in page {
                let (kind, space) = match (parent, text) {
                    (None, _) => (LayoutKind::Container, Constraints::new(320 * 64, 480 * 64)),
                    (_, "") => (LayoutKind::Container, NONE),
                    _ => (LayoutKind::Text, NONE),
                };
                let parent = parent.map(|p| ids[p]);
                ids.push(t.layout_node(text, parent, kind, space, css(style))?);
            }
            Ok(ids)
        })
        .unwrap();
    (s, ids)
}

/// The boxes of the page after `edits`, each a turn, which are those of a fresh layout.
fn edited(mut page: Page, edits: &[(usize, &'static str, &'static str)]) -> Vec<Rect> {
    let (mut s, ids) = lay_out(&page);
    for &(at, text, style) in edits {
        s.turn(|t| {
            if page[at].1 != text {
                t.set_text(ids[at], text)?;
            }
            t.set_layout_style(ids[at], css(style))
        })
        .unwrap();
        (page[at].1, page[at].2) = (text, style);
        let (fresh, fresh_ids) = lay_out(&page);
        assert_eq!(boxes(&s, &ids), boxes(&fresh, &fresh_ids), "{page:?}");
    }
    boxes(&s, &ids)
}

/// A stretched block has a definite height for the text, and loses it again.
#[test]
fn a_row_that_stretches_a_block_changes_its_vertical_text() {
    let [start, stretch] = [
        "display: flex; align-items: flex-start",
        "display: flex; align-items: stretch",
    ];
    let page = vec![
        (None, "", ""),
        (Some(0), "", start),
        (Some(1), "", "width: 100px"),
        (Some(2), "one", TEXT),
    ];
    edited(page, &[(1, "", stretch), (1, "", start), (1, "", stretch)]);
}

/// Half of the block's maximum, in a row and in a column: 25px in Chromium and Firefox.
#[test]
fn vertical_text_keeps_half_of_a_maximum_when_a_row_becomes_a_column() {
    let page = vec![
        (None, "", COLUMN),
        (Some(0), "", ""),
        (Some(1), "", "display: flex; width: 50%"),
        (
            Some(2),
            "",
            "height: 100%; max-width: 25%; max-height: 50px",
        ),
        (Some(3), WORDS, TEXT),
    ];
    let column = "display: flex; flex-direction: column; max-width: 50%";
    let after = edited(page, &[(2, "", column)]);
    assert_eq!(after[4].height, 25 * 64);
}

/// A row with a height from its content gives none to the text.
#[test]
fn vertical_text_follows_the_text_beside_it_that_makes_the_row() {
    let page = vec![
        (None, "", COLUMN),
        (Some(0), "", "display: flex"),
        (Some(1), "", "width: 100px; height: 25%"),
        (Some(2), "one", TEXT),
        (Some(2), WORDS, ""),
    ];
    edited(page, &[(4, "one", ""), (4, WORDS, "")]);
}

/// A column's height from its content is no basis either, so the page shrinks with the text.
#[test]
fn a_column_shrinks_with_the_vertical_text_in_it() {
    let page = vec![
        (None, "", ""),
        (Some(0), "", COLUMN),
        (Some(1), "", "flex-grow: 1"),
        (Some(2), "one", TEXT),
    ];
    let first = lay_out(&page);
    let before = boxes(&first.0, &first.1);
    let after = edited(page, &[(3, WORDS, TEXT), (3, "one", TEXT)]);
    assert_eq!(after, before);
    assert_eq!(after[3].height, after[2].height);
}

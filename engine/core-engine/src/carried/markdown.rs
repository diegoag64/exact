//! AppKit measures and displays the same resolved Markdown runs (LLP 1186.005 D1).
use exact_core::layout_seam::{font_size, run_decorations, LayoutKind, OwnedTextRun};
use exact_core::style_ir::ComputedStyle;

pub(crate) fn runs(text: &str, style: &ComputedStyle) -> Vec<OwnedTextRun> {
    let font = font_size(LayoutKind::Text, style);
    exact_markdown::pieces(text)
        .into_iter()
        .map(|piece| {
            let mut face = font.face;
            if piece.mono {
                face.family = 6;
            }
            if piece.italic {
                face.slant = 1;
            }
            OwnedTextRun {
                text: piece.text,
                // Match the minimum point size in resolveMacFont.
                size: (font.points() * piece.scale).max(1.0),
                weight: if piece.weight == 0 {
                    font.weight
                } else {
                    piece.weight
                },
                face,
                leading: font.leading(),
                whitespace: exact_schema::WhiteSpace::Pre as u8,
                letter_spacing: f32::from_bits(style.typography().spacing),
                decorations: run_decorations(style) | if piece.strike { 2 } else { 0 },
                color_rgba: 0,
            }
        })
        .collect()
}

pub(crate) fn publish(
    source: &str,
    style: &ComputedStyle,
    node: u32,
    sides: &mut exact_scene::Sides,
) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    let mut wire = String::from("[");
    let hyphens = crate::viewport::paragraph_hyphens(style.typography().hyphens);
    for run in runs(source, style) {
        let shown = hyphens.shown(run.text.into());
        if shown.is_empty() {
            continue;
        }
        if !text.is_empty() {
            wire.push(',');
        }
        write!(wire, r#"{{"length":{},"size":{},"weight":{},"family":{},"slant":{},"numeric":{},"decoration":{}}}"#,
            shown.encode_utf16().count(), run.size, run.weight, run.face.family, run.face.slant,
            run.face.numeric, run.decorations).unwrap();
        text.push_str(&shown);
    }
    wire.push(']');
    crate::publication::insert(sides, exact_scene::MarkdownRuns::new(node), wire);
    text
}

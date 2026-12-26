//! What the iPhone's widget extension draws (LLP 1126.000 D4). The general admission also serves
//! drivers that draw more.
use super::{entry::reached, *};
use crate::{sources, Manifest, PreflightDiagnostic};
use std::{collections::BTreeMap, path::Path};

const FONTS: [&str; 8] = [
    "system-ui",
    "ui-sans-serif",
    "sans-serif",
    "ui-serif",
    "serif",
    "ui-monospace",
    "monospace",
    "ui-rounded",
];
const LEFT_OUT: &str = "the iPhone widget does not draw it; remove it";

/// The edit that replaces an element without a drawing.
fn element(tag: &str) -> Option<&'static str> {
    match tag {
        "image" => Some("use `text`"),
        "link" => Some("use a `column`; a tap opens the app"),
        "progress" => Some("show the value as `text`, such as \"3 of 5\""),
        "hr" => Some("use a `view` with a height and a `background-color`"),
        _ => None,
    }
}

/// The edit that a style on `tag` needs, if the extension does not draw it.
fn style(tag: &str, row: StyleId, value: &Expr) -> Option<&'static str> {
    let name = row.name();
    let text = matches!(tag, "text" | "time");
    match name {
        _ if text && (name.starts_with("padding_") || name.starts_with("border_")) => {
            Some("put it on a `column` around the text")
        }
        "font_family" => (!values::words(value, &FONTS)).then_some(
            "the iPhone widget has only the system's fonts: write system-ui, ui-serif, ui-rounded or ui-monospace",
        ),
        "overflow_x" | "overflow_y" => (!values::words(value, &["visible"])).then_some("the iPhone widget does not cut a box; remove it"),
        "white_space" => (!values::words(value, &["normal", "nowrap"])).then_some("write normal or nowrap"),
        _ if name.starts_with("border_style_") => {
            (!values::words(value, &["solid", "none", "hidden"])).then_some("the iPhone widget draws a solid border")
        }
        "opacity" | "clip_path" | "background_image" | "text_indent" | "hyphens"
        | "text_box_trim" | "text_box_edge" | "text_wrap_style" | "font_stretch"
        | "font_variation_settings" | "font_optical_sizing" | "border_spacing" | "overflow_wrap" => {
            Some(LEFT_OUT)
        }
        _ => None,
    }
}

fn attributes<'a>(
    tag: &str,
    attrs: impl IntoIterator<Item = &'a Attr>,
    out: &mut Vec<CompileError>,
) {
    for attr in attrs {
        let rows = contract_lower::style_values(&attr.name, &attr.value).unwrap_or_default();
        if let Some(edit) = rows.iter().find_map(|(row, value)| style(tag, *row, value)) {
            let message = format!("`{}` on `{tag}`: {edit}", attr.name);
            out.push(refusal("snapshot-undrawn", message, attr.span));
        }
    }
}

fn component(file: &File, view: &[Node], out: &mut Vec<CompileError>) {
    for node in Node::walk(view) {
        let (tag, attrs, children, span) = match node {
            Node::Element {
                tag,
                attrs,
                children,
                span,
                ..
            } => (tag, attrs, children, span),
            Node::WithStyle { attrs, .. } => {
                attributes("with style", attrs, out);
                continue;
            }
            Node::Section { attrs, .. } => {
                attributes("section", attrs, out);
                continue;
            }
            _ => continue,
        };
        if let Some(edit) = element(tag) {
            let message = format!("the iPhone widget does not draw `{tag}`; {edit}");
            out.push(refusal("snapshot-undrawn", message, *span));
            continue;
        }
        let nested = |n: &&Node| matches!(n, Node::Element { .. });
        if matches!(tag.as_str(), "text" | "time") {
            if let Some(Node::Element { span, .. }) = Node::walk(children).find(nested) {
                let message = "the iPhone widget draws a `text` in one style; put the pieces beside each other in a `row`";
                out.push(refusal("snapshot-undrawn", message, *span));
            }
        }
        attributes(tag, attrs, out);
        for class in attrs.iter().filter(|a| a.name == "class") {
            // The general admission reports a class that it cannot read.
            let names = contract_syntax::class::alternatives(&class.value).unwrap_or_default();
            for name in names.into_iter().flatten() {
                let named = file.styles.iter().filter(|s| s.name == name);
                attributes(tag, named.flat_map(|s| &s.attrs), out);
            }
        }
    }
}

/// Compile the app's widgets, and refuse at its place in the source what the extension does not draw.
pub fn compile_drawn(
    app: &Path,
    manifest: &Manifest,
) -> Result<BTreeMap<String, Entry>, Vec<CompileError>> {
    if manifest.json["widgets"].get(0).is_none() {
        return Ok(BTreeMap::new());
    }
    let mut entries = compile_entries(app, manifest)?;
    entries.retain(|_, entry| matches!(entry.declaration, Declaration::Widget(_)));
    let located = |all: Vec<PreflightDiagnostic>| {
        all.into_iter()
            .map(PreflightDiagnostic::compile_error)
            .collect::<Vec<_>>()
    };
    let (_, loaded) =
        sources::load_snapshot_entries(app, None, None, Some(manifest)).map_err(located)?;
    let (file, sources) = loaded?;
    let mut errors = Vec::new();
    for entry in entries.values() {
        let Declaration::Widget(widget) = &entry.declaration else {
            continue;
        };
        if widget.families.iter().any(|f| f == "accessoryCorner") {
            let message = format!(
                "widget {}: `accessoryCorner` is a family of the watch; move it to `watchFamilies`",
                widget.kind
            );
            errors.push(refusal("snapshot-family", message, Span::default()));
        }
        let kind = contract_syntax::scope::Kind::Component;
        let names = reached(&file, sources.entry_name(kind, &widget.component));
        for part in file.components.iter().filter(|c| names.contains(&c.name)) {
            component(&file, &part.view, &mut errors);
        }
    }
    // Two widgets can share a component, and two elements a style.
    let mut seen = HashSet::new();
    errors.retain(|e| seen.insert((e.span, e.message.clone())));
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(errors.into_iter().map(|e| sources.resolve(e)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusals of a widget with `view`, whose first line is line 6 of the file.
    fn refusals(view: &str) -> Vec<(u32, String)> {
        let view = view.replace('\n', "\n    ");
        let source = format!("component Card\n  props\n    title: string\n    at: number\n  view\n    {view}\nstyle Faint\n  opacity=0.5\ntype Props = {{ title: string, at: number }}\ncomponent App\n  view\n    text \"App\"\n");
        let manifest = serde_json::json!({
            "app": {"id": "example.card", "name": "Card"},
            "widgets": [{"kind": "card", "families": ["systemSmall"], "component": "Card",
                "props": "Props", "refresh": "card", "preview": {"title": "Card", "at": 0}}]
        });
        let files = [
            ("app.contract", &*source),
            ("app.json", &manifest.to_string()),
        ];
        let app = crate::watch::tests::App::new(&files);
        let manifest = Manifest::read(&app.0).unwrap();
        let errors = compile_drawn(&app.0, &manifest).err().unwrap_or_default();
        errors
            .into_iter()
            .map(|e| (e.span.line, e.message))
            .collect()
    }

    #[test]
    fn what_the_extension_draws_is_admitted() {
        for view in [
            "column gap=8 padding=6 border=\"1px solid red\" border-radius=8 background-color=\"light-dark(white, black)\"\n  text title font-weight=600 font-family=\"ui-rounded\" line-clamp=2",
            "time datetime=at format=\"countdown\" font-variant-numeric=\"tabular-nums\"",
            "text title font-family=(at > 0 ? \"system-ui\" : \"ui-rounded\")",
        ] {
            assert_eq!(refusals(view), [], "{view}");
        }
    }

    #[test]
    fn what_the_extension_does_not_draw_is_refused_at_its_line() {
        for (view, line, said) in [
            (
                "column\n  video \"clip.mp4\"",
                7,
                "`video` has no snapshot drawing",
            ),
            (
                "column\n  progress value=1 max=2",
                7,
                "show the value as `text`",
            ),
            (
                "column\n  image \"symbol:sf/train\" width=20 height=20",
                7,
                "does not draw `image`",
            ),
            (
                "column\n  text title\n    text \"bold\" font-weight=700",
                8,
                "in a `row`",
            ),
            ("text title class=Faint", 8, "`opacity` on `text`"),
            (
                "text title padding=4",
                6,
                "put it on a `column` around the text",
            ),
            ("text title font-family=\"Papyrus\"", 6, "system's fonts"),
            (
                "with style(font-family=\"Papyrus\")\n  text title",
                6,
                "system's fonts",
            ),
            (
                "column overflow=\"hidden\"\n  text title",
                6,
                "does not cut a box",
            ),
        ] {
            let found = refusals(view);
            assert!(
                matches!(&found[..], [(at, message)] if *at == line && message.contains(said)),
                "{view}: {found:?}"
            );
        }
    }
}

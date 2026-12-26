//! What a host refuses in the source, before the view is lowered.

use super::*;

/// The attribute's value if it is a literal string.
fn word<'a>(attrs: &'a [contract_syntax::Attr], name: &str) -> Option<&'a str> {
    match &attrs.iter().rev().find(|a| a.name == name)?.value {
        contract_syntax::Expr::Str(s, _) => Some(s),
        _ => None,
    }
}

/// A host pairs a selection action with the editor before it, because the scene carries no authored
/// ids (LLP 1253.001 D1).
pub(super) fn selection_actions(
    file: &File,
    host: Option<&str>,
) -> Result<(), contract_lower::LowerError> {
    use contract_syntax::{Expr, Node};
    let edits_plain_text = |tag: &str, attrs: &[contract_syntax::Attr]| {
        let kind = attrs.iter().rev().find(|a| a.name == "type");
        contract_syntax::edits_text(contract_syntax::payload_control(tag, attrs))
            && kind.is_none_or(|a| {
                matches!(&a.value, Expr::Str(s, _)
                    if !["search", "password"].iter().any(|k| s.eq_ignore_ascii_case(k)))
            })
            && (attrs.iter().rev().find(|a| a.name == "multiple"))
                .is_none_or(|a| matches!(a.value, Expr::Bool(false, _)))
    };
    for component in &file.components {
        let root = component.view.as_slice();
        for siblings in std::iter::once(root).chain(Node::walk(root).flat_map(Node::child_lists)) {
            let mut editor = None;
            for node in siblings {
                let Node::Element { tag, attrs, .. } = node else {
                    editor = None;
                    continue;
                };
                if tag != "button" || word(attrs, "-exact-menu") != Some("selection") {
                    editor = word(attrs, "id").filter(|_| edits_plain_text(tag, attrs));
                    continue;
                }
                let fix = if !matches!(host, None | Some("ios" | "macos")) {
                    "requires iOS or macOS. Omit it and keep the button beside the field."
                } else if editor.is_none() || word(attrs, "aria-controls") != editor {
                    "needs the plain `input` or `textarea` that it acts on directly before it. Give that field a literal id and set the button's aria-controls to it."
                } else {
                    continue;
                };
                return Err(contract_lower::LowerError {
                    id: "lower-menu-placement",
                    message: format!(r#"`-exact-menu="selection"` {fix}"#),
                    span: attrs
                        .iter()
                        .rev()
                        .find(|a| a.name == "-exact-menu")
                        .map_or(node.span(), |a| a.span),
                });
            }
        }
    }
    Ok(())
}

/// A host without a native sidebar refuses the literal placement. A value that follows
/// `page.platform` can name it for another host.
pub(super) fn sidebar_tabs(
    file: &File,
    host: Option<&str>,
) -> Result<(), contract_lower::LowerError> {
    use contract_syntax::Node;
    for node in (file.components.iter()).flat_map(|c| Node::walk(&c.view)) {
        let Node::Element { attrs, .. } = node else {
            continue;
        };
        if word(attrs, "toolbarPlacement") != Some("sidebar-adaptable") {
            continue;
        }
        let fix = if word(attrs, "role") != Some("tablist") {
            r#"needs the root `row role="tablist"`"#
        } else if !matches!(host, None | Some("ios" | "macos")) {
            r#"requires iOS or macOS. Write toolbarPlacement=(page.platform == "ios" || page.platform == "macos" ? "sidebar-adaptable" : ""). Here the tablist stays a row; show ordinary links to the tabs beside the page in a wide window."#
        } else {
            continue;
        };
        return Err(contract_lower::LowerError {
            id: "lower-attr-value",
            message: format!(r#"toolbarPlacement="sidebar-adaptable" {fix}"#),
            span: (attrs.iter().rev())
                .find(|a| a.name == "toolbarPlacement")
                .map_or(node.span(), |a| a.span),
        });
    }
    Ok(())
}

pub(super) fn search_controls(
    file: &File,
    host: Option<&str>,
) -> Result<(), contract_lower::LowerError> {
    use contract_syntax::{Expr, Node};
    fn may_be_search(value: &Expr) -> bool {
        match value {
            Expr::Str(s, _) => s == "search",
            Expr::Ternary(_, yes, no, _) => may_be_search(yes) || may_be_search(no),
            _ => true,
        }
    }
    for component in &file.components {
        let root = component.view.as_slice();
        for siblings in std::iter::once(root).chain(Node::walk(root).flat_map(Node::child_lists)) {
            let mut placed = false;
            for node in siblings {
                let Node::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } = node
                else {
                    continue;
                };
                let Some(request) = attrs.iter().rev().find(|a| a.name == "toolbarPlacement")
                else {
                    continue;
                };
                let refuse = |fix: &str| contract_lower::LowerError {
                    id: "lower-attr-value",
                    message: format!(r#"toolbarPlacement="search" {fix}"#),
                    span: request.span,
                };
                if !may_be_search(&request.value) {
                    continue;
                }
                if !matches!(request.value, Expr::Str(..)) {
                    return Err(refuse(
                        "must be literal. Set toolbarPlacement to a fixed string or omit it.",
                    ));
                }
                if !matches!(host, None | Some("ios" | "macos")) {
                    return Err(refuse("requires iOS or macOS. Omit the placement and put the control beside the field."));
                }
                let has = |name| attrs.iter().any(|a| a.name == name);
                match tag.as_str() {
                    "button" if has("aria-pressed") && has("press") => {}
                    "select" if has("value") && has("change") && !has("multiple") => {
                        let mut values = std::collections::HashSet::new();
                        if children.is_empty() || !children.iter().all(|child| {
                            matches!(child, Node::Element {tag, attrs, ..} if tag == "option"
                                && !attrs.iter().any(|a| a.name == "disabled")
                                && word(attrs, "value").is_some_and(|v| values.insert(v)))
                        }) {
                            return Err(refuse("needs enabled options with distinct literal values. Give each option its own value."));
                        }
                    }
                    _ => return Err(refuse("needs a button with aria-pressed and press or a single select with value and change.")),
                }
                let owner = word(attrs, "aria-controls").filter(|id| !id.trim().is_empty());
                let mut fields = siblings.iter().filter_map(|n| match n {
                    Node::Element { tag, attrs, .. }
                        if tag == "input" && word(attrs, "type") == Some("search") =>
                    {
                        Some(attrs)
                    }
                    _ => None,
                });
                if placed
                    || owner.is_none()
                    || fields.next().and_then(|a| word(a, "id")) != owner
                    || fields.next().is_some()
                {
                    return Err(refuse(
                        r#"needs one control beside one input type="search". Set aria-controls to that input's id."#,
                    ));
                }
                placed = true;
            }
        }
    }
    Ok(())
}

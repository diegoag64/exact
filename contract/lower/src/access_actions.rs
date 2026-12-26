//! `aria-actions` names the buttons whose presses assistive technology offers on an element
//! (LLP 1114.008). A host has no name for a button that is not mounted, so every id is checked here.

use crate::menu_rows::{literal, HintIds};
use crate::{err, LowerError};
use contract_syntax::{Attr, Expr, Node, Span};
use exact_kernel_style::NodeType;
use std::collections::BTreeMap;

const NAME: &str = "aria-actions";

/// The conditions and loops around an element, outermost first.
#[derive(Clone, PartialEq)]
struct Branch {
    at: Span,
    arm: usize,
    repeats: bool,
}

struct Target {
    path: Vec<Branch>,
    presses: bool,
}

struct Owner<'a> {
    path: Vec<Branch>,
    instance: u32,
    attr: &'a Attr,
}

/// Check every `aria-actions` in the expanded view and return the first. An id that several
/// component instances use is qualified by its instance.
pub(crate) fn check(view: &[Node], ids: &mut HintIds) -> Result<Option<Span>, LowerError> {
    let written =
        |n: &Node| matches!(n, Node::Element { attrs, .. } if attrs.iter().any(|a| a.name == NAME));
    if !Node::walk(view).any(written) {
        return Ok(None);
    }
    ids.declare(view);
    let mut targets = BTreeMap::<(u32, &str), Vec<Target>>::new();
    let mut references = Vec::new();
    let mut owners = Vec::new();
    let mut pending: Vec<_> = view.iter().map(|n| (n, Vec::new(), false)).collect();
    while let Some((node, path, inside)) = pending.pop() {
        let mut spoken = inside;
        if let Node::Element {
            tag,
            attrs,
            instance,
            ..
        } = node
        {
            let text = crate::tags::tag(tag).is_some_and(|t| t.node_type == NodeType::Text);
            if let Some(id) = literal(attrs, "id") {
                targets.entry((*instance, id)).or_default().push(Target {
                    path: path.clone(),
                    presses: tag == "button" && attrs.iter().any(|a| a.name == "press"),
                });
            }
            references.extend(attrs.iter().filter_map(|a| match &a.value {
                Expr::Str(value, _) if crate::menu_rows::names_ids(&a.name) => {
                    Some((*instance, value, a.span))
                }
                _ => None,
            }));
            if let Some(attr) = attrs.iter().find(|a| a.name == NAME) {
                let control = !matches!(tag.as_str(), "input" | "textarea" | "select" | "option")
                    && crate::warnings::names::kind(tag, attrs).is_some();
                if inside || !(text || control) {
                    return err(
                        "lower-attr-tag",
                        "Put `aria-actions` on a `text` that stands on its own, a `button`, a `link` or an element with a widget role such as `role=\"spinbutton\"`. A screen reader does not stop on this element by itself.",
                        attr.span,
                    );
                }
                owners.push(Owner {
                    path: path.clone(),
                    instance: *instance,
                    attr,
                });
            }
            spoken |= text || matches!(tag.as_str(), "button" | "link");
        }
        let branch = match node {
            Node::Each { span, .. } => Some((*span, true)),
            Node::When { span, .. } | Node::Match { span, .. } | Node::MatchArms { span, .. } => {
                Some((*span, false))
            }
            _ => None,
        };
        for (arm, list) in node.child_lists().enumerate() {
            let mut path = path.clone();
            path.extend(branch.map(|(at, repeats)| Branch { at, arm, repeats }));
            pending.extend(list.iter().map(|n| (n, path.clone(), spoken)));
        }
    }
    let mut first: Option<Span> = None;
    for Owner {
        path,
        instance,
        attr,
    } in owners
    {
        let names = match &attr.value {
            Expr::Str(value, _) => value.as_str(),
            _ => "",
        };
        if names.trim().is_empty() {
            return err(
                "lower-attr-value",
                "`aria-actions` takes one or more literal button ids, separated by spaces, as in `aria-actions=\"play share\"`.",
                attr.span,
            );
        }
        for name in names.split_ascii_whitespace() {
            let found = targets
                .get(&(instance, name))
                .map_or(&[][..], Vec::as_slice);
            let reachable = |t: &Target| {
                let rows = t.path.iter().rposition(|b| b.repeats).map_or(0, |i| i + 1);
                t.presses && path.starts_with(&t.path[..rows])
            };
            if found.is_empty() || !found.iter().all(reachable) {
                return err(
                    "lower-attr-value",
                    format!("`aria-actions` names `{name}`, and no `button` with `press` has `id=\"{name}\"` here. Put the button in the same component. A button in a `for` has to share the row with this element."),
                    attr.span,
                );
            }
            let together = found
                .iter()
                .enumerate()
                .any(|(i, a)| found[..i].iter().any(|b| !exclusive(&a.path, &b.path)));
            if together {
                return err(
                    "lower-attr-value",
                    format!("`aria-actions` names `{name}`, and two buttons can have that id at once. Give each its own id."),
                    attr.span,
                );
            }
            if ids.repeated(name) {
                for &(_, _, span) in references.iter().filter(|(other, value, _)| {
                    *other == instance && value.split_ascii_whitespace().any(|word| word == name)
                }) {
                    ids.qualify(span, name, false);
                }
            }
        }
        first = Some(first.map_or(attr.span, |span| span.min(attr.span)));
    }
    Ok(first)
}

/// Two arms of one condition never show together.
fn exclusive(a: &[Branch], b: &[Branch]) -> bool {
    let split = a.iter().zip(b).find(|(a, b)| a != b);
    split.is_some_and(|(a, b)| a.at == b.at && a.arm != b.arm)
}

//! HTML's `details` and its `summary`. State holds `open`, so the summary is a pressable that
//! runs the `toggle` action with the event's record. A browser hides the content of a closed
//! disclosure itself. Elsewhere a column that `open` displays holds the content, which stays
//! mounted while it is closed, as in HTML, and the summary shows the platform's symbol.

use super::*;

const FORM: &str = "write `details open=expanded toggle=changed:` with `summary \"…\"` as its first child, and set the state with `expanded = e.newState == \"open\"` in `action changed(e: ToggleEvent)`";

const EXPANDED: &str = "aria-expanded";

fn refuse<T>(message: String, span: Span) -> Result<T, LowerError> {
    err("lower-details", message, span)
}

/// Whether the node is a summary, or a condition or loop that holds one.
fn holds_summary(node: &Node) -> bool {
    match node {
        Node::Element { tag, .. } => tag == "summary",
        Node::Use { .. } => false,
        _ => node.children().any(holds_summary),
    }
}

fn attr(name: &str, value: Expr, span: Span) -> Attr {
    Attr {
        name: name.into(),
        value,
        span,
        written: false,
    }
}

/// Whether the platform draws the indicator after the label, at the far edge.
fn trails(host: Option<&str>) -> bool {
    host == Some("ios")
}

/// The platform's indicator: a chevron that points along the line and turns down when the
/// content shows. The symbol mirrors by writing direction. As in a browser, a summary that its
/// author lays out with `display` shows none.
fn indicator(host: Option<&str>, open: &Expr, gap: f64, span: Span, instance: u32) -> Node {
    let word = |s: &str| Expr::Str(s.into(), span);
    let number = |name: &str, value| attr(name, Expr::Number(value, span), span);
    let mut attrs = vec![
        attr("alt", word(""), span),
        attr("object-fit", word("contain"), span),
        number("flex-shrink", 0.0),
        number("font-weight", 600.0),
    ];
    attrs.extend(if trails(host) {
        // UICellAccessory.outlineDisclosure: a cell's chevron in the secondary colour.
        vec![
            attr("width", word("0.82em"), span),
            attr("height", word("0.82em"), span),
            attr("margin-inline-start", word("auto"), span),
            attr("color", word("-exact-secondary-label"), span),
        ]
    } else {
        // AppKit's form: the label starts 2 points after the symbol, closer than the row's `gap`.
        vec![
            number("width", 11.0),
            number("height", 11.0),
            number("font-size", 10.0),
            number("margin-inline-end", 2.0 - gap),
            attr("color", word("-exact-tertiary-label"), span),
        ]
    });
    let symbol = Expr::Ternary(
        Box::new(open.clone()),
        Box::new(word("symbol:sf/chevron.down")),
        Box::new(word("symbol:sf/chevron.forward")),
        span,
    );
    Node::Element {
        tag: "image".into(),
        positional: vec![symbol],
        attrs,
        children: Vec::new(),
        span,
        instance,
    }
}

/// What `a` is on the disclosure itself: nothing where the summary carries it, and the
/// expanded state in a browser, which draws from it.
pub(super) fn own(tag: &str, a: &Attr, native: bool) -> Option<Option<Attr>> {
    match a.name.as_str() {
        _ if tag != "details" => None,
        "open" if !native => Some(Some(Attr {
            name: EXPANDED.into(),
            ..a.clone()
        })),
        "open" | "toggle" => Some(None),
        _ => None,
    }
}

impl Lowerer<'_> {
    /// The disclosure's children, with the state and its action on the summary.
    pub(super) fn disclosure(
        &self,
        (tag, parent): (&str, Option<&str>),
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
        (span, instance): (Span, u32),
    ) -> Result<Option<Vec<Node>>, LowerError> {
        if tag == "summary" && parent != Some("details") {
            return refuse("Put `summary` directly inside a `details`.".into(), span);
        }
        if tag != "details" {
            return Ok(None);
        }
        let host = self.cx.shortcut_platform;
        if self.profile == Profile::Terminal
            || host.is_some_and(|host| !matches!(host, "web" | "macos" | "ios"))
        {
            return refuse(
                "This host has no `details`. Keep `open` in state, toggle it from a `button` with `aria-expanded=open`, show the content `if open`, and call `focus(\"id\")` for the button when it closes.".into(),
                span,
            );
        }
        let Some((Node::Element { attrs: label, .. }, content)) = children
            .split_first()
            .filter(|(first, _)| holds_summary(first))
        else {
            return refuse(
                format!(
                    "A `details` starts with its `summary`, which names it and opens it: {FORM}."
                ),
                children.first().map_or(span, Node::span),
            );
        };
        if let Some(second) = content.iter().find(|n| holds_summary(n)) {
            return refuse("A `details` has one `summary`.".into(), second.span());
        }
        if let Some(a) = label.iter().find(|a| a.name == "press") {
            return refuse(
                "A `summary` runs the `toggle` of its `details`. Move the action there.".into(),
                a.span,
            );
        }
        if let Some(a) = attrs.iter().chain(label).find(|a| a.name == EXPANDED) {
            return refuse(
                format!("A `details` tells by itself whether it is open. Remove `{EXPANDED}`."),
                a.span,
            );
        }
        let last = |name: &str| attrs.iter().rev().find(|a| a.name == name);
        let (open, toggle) = match (last("open"), last("toggle")) {
            (Some(open), Some(toggle)) => (open, toggle),
            (None, None) if matches!(host, None | Some("web")) => return Ok(None),
            (None, None) => {
                return refuse(
                    format!("Only a browser keeps the state of a `details`. Here the app holds it: {FORM}."),
                    span,
                )
            }
            (open, toggle) => {
                return refuse(
                    format!("`open` and `toggle` of a `details` come together, so that state follows the disclosure: {FORM}."),
                    open.or(toggle).map_or(span, |a| a.span),
                )
            }
        };
        let ty = contract_types::infer(&open.value, scope, &self.types.shapes);
        if let Some(ty) = ty.ok().filter(|ty| *ty != Ty::Bool) {
            return refuse(
                format!("`open` of a `details` is true or false; this is `{ty}`."),
                open.span,
            );
        }
        let (name, args, _, params) = self.handler_target(toggle)?;
        let mut args = args.to_vec();
        if args.len() < params.len() {
            let state = |now: &str, other: &str| {
                let word = |s: &str| Box::new(Expr::Str(s.into(), toggle.span));
                let open = Box::new(open.value.clone());
                Box::new(Expr::Ternary(open, word(now), word(other), toggle.span))
            };
            let field = |name: &str, value| Expr::NamedArg(name.into(), value, toggle.span);
            args.push(Expr::Call(
                "ToggleEvent".into(),
                vec![
                    field("oldState", state("open", "closed")),
                    field("newState", state("closed", "open")),
                ],
                toggle.span,
            ));
        }
        let expanded = attr(EXPANDED, open.value.clone(), open.span);
        let press = Expr::Call(name.to_owned(), args, toggle.span);
        let class = self.class_rows(label)?;
        let mut own = class.iter().flat_map(|(_, rows)| rows).chain(label);
        let laid_out = own.any(|a| a.name == "display");
        let mut children = children.to_vec();
        if let Node::Element { attrs, .. } = &mut children[0] {
            attrs.push(expanded);
            attrs.push(attr("press", press, toggle.span));
        }
        if self.cx.native_scene {
            if let Node::Element {
                attrs, children, ..
            } = &mut children[0]
            {
                attrs.push(attr("role", Expr::Str("button".into(), span), span));
                if host == Some("macos") {
                    // As in a browser, Return opens it too. AppKit leaves Return to the window.
                    let itself = Expr::Str("descendants".into(), span);
                    attrs.push(attr("-exact-return-presses", itself, span));
                }
                let drawn = host.is_some_and(|h| h != "web") && !laid_out;
                let gap = grouped::summary(attrs, drawn, span);
                if drawn {
                    let chevron = indicator(host, &open.value, gap, open.span, instance);
                    let at = if trails(host) { children.len() } else { 0 };
                    children.insert(at, chevron);
                }
            }
            let word = |s: &str| Box::new(Expr::Str(s.into(), span));
            let shown = Expr::Ternary(
                Box::new(open.value.clone()),
                word("flex"),
                word("none"),
                span,
            );
            let content = children.split_off(1);
            children.push(Node::Element {
                tag: "column".into(),
                positional: Vec::new(),
                attrs: vec![attr("display", shown, span)],
                children: content,
                span,
                instance,
            });
        }
        Ok(Some(children))
    }
}

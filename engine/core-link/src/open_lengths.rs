use super::lengths::{open_results, Source, Text};
use super::{
    calc, in_column, is_length, math, needs_link, BindingKey, BindingsRow, Column, Declaration,
    Plan, StyleId, StyleValue, Value,
};
use std::borrow::Cow;

#[derive(Default)]
pub(crate) struct OpenLengths<'a> {
    pub fixed: Vec<(Value, Declaration)>,
    pub terms: Vec<(String, String, math::Source)>,
    pub unread: Vec<(Cow<'a, str>, Missing<'a>)>,
}

pub(crate) enum Missing<'a> {
    Invalid,
    Whole,
    Part,
    Partial(&'a str),
    Template(&'a str),
}

/// Whether a text that can reach the `translate` of `binding` holds a percentage. `unknown` is the
/// answer for a text that the plan does not write.
pub(crate) fn moves_by_percent(
    plan: &Plan,
    index: usize,
    binding: &BindingsRow,
    unknown: bool,
) -> bool {
    let id = StyleId::TranslatePercent;
    if !binding.is_style(id) {
        return false;
    }
    let mut percent = false;
    let closed = exact_core_plan::binding_closed_values(plan, binding, |value| {
        percent |= value.as_str().is_some_and(|text| text.contains('%'));
        Some(())
    });
    if closed.is_some() {
        return percent;
    }
    open_results(plan, binding.expr, index, id, |_, _| false)
        .into_iter()
        .any(|(source, _)| match source {
            Source::Literal(id) | Source::Part(id) => plan.str(id).contains('%'),
            Source::Other => unknown,
            _ => false,
        })
}

/// A choice can return a complete literal on one arm and a live calculation
/// on another. Check and emit both with the same readers.
pub(crate) fn open_lengths<'a>(
    plan: &'a Plan,
    binding: &BindingsRow,
    index: usize,
    parse: exact_core_plan::StyleLink,
) -> OpenLengths<'a> {
    let mut out = OpenLengths::default();
    let Some(id) = binding.style_id().filter(|&id| is_length(id)) else {
        return out;
    };
    if let Some(pair) = fixed_length(plan, binding, parse) {
        out.fixed.push(pair);
        return out;
    }
    let live = crate::style_operand(id).is_some_and(|p| p.accepts_math_input());
    let whole = |text: &str| {
        let value = Value::str(text);
        let decl = parse(plan, binding, &value).filter(lowers)?;
        matches!(decl, Declaration::Set(_)).then_some((value, decl))
    };
    let term = |prefix: &str, suffix: &str| {
        let tree = if id == StyleId::FontSize {
            calc::font_size_template(prefix, suffix)
        } else {
            math::link_segments();
            calc::box_template(prefix, suffix)
        };
        let term = math::Source::Template(tree.filter(|_| live)?);
        term.lower(&mut Vec::new())?;
        Some((prefix.into(), suffix.into(), term))
    };
    let sources = open_results(plan, binding.expr, index, id, |texts, kept| {
        let found = (out.fixed.len(), out.terms.len());
        let mut read = std::collections::BTreeSet::new();
        let mut missed = Vec::new();
        let mut function = false;
        for Text { head, tail, form } in texts {
            let sample = match tail {
                Some(tail) => format!("{head}1{tail}"),
                None => head.clone(),
            };
            let before = (out.fixed.len(), out.terms.len());
            let needed = needs_link(plan, binding, &Value::str(&sample));
            match tail {
                _ if !needed => {}
                // A live number can bring the sign that stands before it.
                Some(tail) => out
                    .terms
                    .extend(term(head, tail).or_else(|| term(head.strip_suffix('-')?, tail))),
                None => out.fixed.extend(whole(head)),
            }
            if !needed || before != (out.fixed.len(), out.terms.len()) {
                read.insert(form);
            } else {
                function |= names_function(&sample);
                missed.push((head, form));
            }
        }
        if !missed.is_empty() && !function {
            // The readers of the parts answer instead.
            out.fixed.truncate(found.0);
            out.terms.truncate(found.1);
            return false;
        }
        // A guard excuses a calculation that it supplies, or one with another text to choose.
        let refused =
            |(_, form): &&(&String, &String)| !kept && names_function(form) && !read.contains(form);
        if let Some((head, _)) = missed.iter().find(refused) {
            out.unread
                .push((Cow::Owned(head.to_string()), Missing::Invalid));
        }
        true
    });
    for (source, kept) in sources {
        let (text, suffix) = match source {
            Source::Literal(id) => {
                let text = plan.str(id);
                let value = Value::str(text);
                if !needs_link(plan, binding, &value) {
                    continue;
                }
                if let Some(pair) = whole(text) {
                    out.fixed.push(pair);
                    continue;
                }
                if !names_function(text) && in_column(plan, binding, &value, Column::Web).is_none()
                {
                    continue;
                }
                (text, Missing::Whole)
            }
            Source::Template(head, tail) => {
                let (prefix, suffix) = (plan.str(head), plan.str(tail));
                if let Some(term) = term(prefix, suffix) {
                    out.terms.push(term);
                    continue;
                }
                (prefix, Missing::Template(suffix))
            }
            // The rest of a shared numeric reader's template must be fixed.
            Source::Partial(head, _, true) if live => (plan.str(head), Missing::Invalid),
            Source::Partial(head, tail, _) => (plan.str(head), Missing::Partial(plan.str(tail))),
            Source::Invalid(head) => (plan.str(head), Missing::Invalid),
            Source::Part(id) => {
                let text = plan.str(id);
                if !names_function(text) {
                    let value = Value::str(&format!("1{text}"));
                    if !needs_link(plan, binding, &value)
                        || !matches!(parse(plan, binding, &value), Some(Declaration::Set(_)))
                    {
                        continue;
                    }
                }
                (text, Missing::Part)
            }
            _ => continue,
        };
        if !kept {
            out.unread.push((Cow::Borrowed(text), suffix));
        }
    }
    out
}

/// Whether the math table of a product can hold the value.
pub(crate) fn lowers(value: &Declaration) -> bool {
    let Declaration::Set(StyleValue::Math(id)) = value else {
        return true;
    };
    let source = math::Source::Dimension(*id);
    source.lower(&mut Vec::new()).is_some()
}

/// The calculation a helper returns for constant arguments, when a product links it whole.
fn fixed_length(
    plan: &Plan,
    binding: &BindingsRow,
    parse: exact_core_plan::StyleLink,
) -> Option<(Value, Declaration)> {
    let value = exact_core_plan::fixed_template(plan, binding)?;
    let decl = parse(plan, binding, &value).filter(lowers)?;
    let whole = matches!(
        decl,
        Declaration::Set(StyleValue::Math(_) | StyleValue::Inset(_))
    );
    (whole
        || binding.is_style(StyleId::LineHeight)
        || value.as_str().and_then(calc::math_function).is_some())
    .then_some((value, decl))
}

/// Whether the first parenthesis in `text` opens a CSS length function.
fn names_function(text: &str) -> bool {
    let name = text
        .split_once('(')
        .and_then(|(before, _)| before.rsplit(|c: char| !c.is_ascii_alphanumeric()).next());
    name.is_some_and(|name| {
        ["calc", "min", "max", "clamp", "env", "var"]
            .iter()
            .any(|function| function.eq_ignore_ascii_case(name))
    })
}

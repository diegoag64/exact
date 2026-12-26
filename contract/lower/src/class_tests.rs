use super::*;

fn attr(name: &str, value: Expr) -> Attr {
    Attr {
        name: name.into(),
        value,
        span: Span::default(),
        written: true,
    }
}

fn lit(value: &str) -> Expr {
    Expr::Str(value.into(), Span::default())
}

#[test]
fn default_axes_follows_computed_vertical_overflow() {
    let cond = Expr::Ident("wide".into(), Span::default());
    let both_clipped = Expr::Ternary(
        Box::new(cond.clone()),
        Box::new(lit("hidden")),
        Box::new(lit("clip")),
        Span::default(),
    );
    let mixed = Expr::Ternary(
        Box::new(cond),
        Box::new(lit("hidden")),
        Box::new(lit("auto")),
        Span::default(),
    );
    assert!(default_axes(&[], &[]));
    assert!(default_axes(&[attr("overflow-x", lit("hidden"))], &[]));
    assert!(default_axes(&[attr("overflow-y", lit("auto"))], &[]));
    assert!(default_axes(&[attr("overflow-x", both_clipped)], &[]));
    assert!(default_axes(
        &[
            attr("overflow-x", lit("scroll")),
            attr("overflow", lit("hidden auto")),
        ],
        &[]
    ));
    assert!(default_axes(
        &[attr("overflow-x", lit("hidden"))],
        &[attr("overflow", lit("auto"))],
    ));
    assert!(!default_axes(&[attr("overflow-y", lit("hidden"))], &[]));
    assert!(!default_axes(&[attr("overflow", lit("hidden"))], &[]));
    assert!(!default_axes(&[attr("overflow-x", mixed)], &[]));
    assert!(!default_axes(
        &[attr("overflow-x", lit("auto"))],
        &[attr("overflow", lit("hidden auto"))],
    ));
}

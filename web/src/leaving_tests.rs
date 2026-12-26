#[test]
fn only_a_page_with_state_in_an_element_that_leaves_holds_it() {
    let holds = |source: &str| {
        let html = crate::expr_tests::build(source).unwrap();
        html.contains("let gone=new Map()")
    };
    let build = |inside: &str, after: &str| {
        let source = format!(
            "component App:\n  state open = true\n  state draft = \"\"\n  action edit(v: string):\n    draft = v\n  action close:\n    open = false\n  view:\n    column:\n      button \"Close\" press=close\n      if open:\n        {inside}\n      text draft\n{after}"
        );
        holds(&source)
    };
    let field = "input value=draft input=edit aria-label=\"Draft\"";
    assert!(build(field, ""));
    assert!(build(
        "column height=40 overflow-y=\"scroll\":\n          text \"Long\"",
        &format!("      {field}\n")
    ));
    assert!(!build("text \"Open\"", ""));
    assert!(!build("text \"Open\"", &format!("      {field}\n")));
    assert!(build(
        "column popover=\"manual\":\n          text \"Tip\"",
        ""
    ));
    // These rows never change, and a windowed list drops its own at once.
    let fixed = format!("      for name in [\"a\", \"b\"] key=name:\n        {field}\n");
    assert!(!build("text \"Open\"", &fixed));
    let window = |after: &str| {
        holds(&format!(
            "component App:\n  state size = 90\n  state draft = \"\"\n  action edit(v: string):\n    draft = v\n  action close:\n    size = 2\n  view:\n    column:\n      button \"Close\" press=close\n      list virtualized=true estimated-item-height=40 display=\"block\" height=120 overflow-y=\"auto\":\n        for i in range(size) key=i:\n          column height=40:\n            {field}\n{after}"
        ))
    };
    assert!(!window(""));
    assert!(window(&format!("      if size > 2:\n        {field}\n")));
}

#[test]
fn an_option_that_leaves_a_viewport_page_retires_first() {
    let source = include_str!("../tests/commit-windows/leaving-viewport/app.contract");
    let html = crate::expr_tests::build(source).unwrap();
    assert!(html.contains("localName==='select'){viewportRetire(node);node.remove();}else "));
}

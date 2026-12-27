//! iOS warns when UIKit cannot arrange the panes and leaves the authored layout in place.

const APP: &str = r#"type Page = { platform: string }
routes nav:
  home "/"
component App:
  resource page = exactPage() as shape Page
  state open = false
  state words = ["a"]
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          column hatch="arranged-panes" data-pane-layout=LAYOUT flex=1:
PANES
component Words:
  slot
  view:
    scroll flex=1:
      children
component Notes:
  view:
    column flex=2:
      text "Notes"
"#;

/// The line that each warning about the panes shows, and its text.
fn told(layout: &str, panes: &str, host: Option<&str>) -> Vec<(String, String)> {
    let app = super::diagnostics::App::new(&format!("panes-{:?}", std::thread::current().id()));
    let manifest = r#"{"app":{"id":"org.example.panes","name":"Panes"},"host":{"ios":{},"web":{}},"hatches":{"arranged-panes":["ios"]},"data":["pane-layout"]}"#;
    app.write("app.json", manifest);
    let panes: Vec<_> = (panes.lines())
        .map(|line| format!("            {line}"))
        .collect();
    let source = APP
        .replace("LAYOUT", layout)
        .replace("PANES", &panes.join("\n"));
    let path = app.write("app.contract", &source);
    let mut session = contract::CompileSession::new();
    let mut report = session.check_path_source_for_target(&path, &source, host);
    assert!(report.ok, "{:?}", report.diagnostics);
    if host.is_some() {
        let admitted = session.check_target(&path, host, &mut Default::default());
        assert!(admitted.is_ok(), "{:?}", admitted.err());
    }
    session.add_target_warnings(&path, &mut report);
    (report.diagnostics.into_iter())
        .filter(|d| d.error.id == "analyze-arranged-panes")
        .map(|d| {
            assert_eq!(d.error.pass, "warning");
            let line = source.lines().nth(d.error.span.line as usize - 1).unwrap();
            (line.trim().to_owned(), d.error.message)
        })
        .collect()
}

const TWO: &str = "scroll flex=1:\n  text \"A\"\nWords():\n  text \"B\"";

#[test]
fn a_layout_that_the_system_does_not_know_names_the_nearest() {
    let near = told(r#""overaly""#, TWO, Some("ios"));
    let [(line, message)] = near.as_slice() else {
        panic!("{near:?}")
    };
    assert!(
        line.starts_with("column hatch=")
            && message.contains(r#"`data-pane-layout="overaly"`"#)
            && message.ends_with("Did you mean `overlay`?"),
        "{message}"
    );
    // One arm of a choice, and a word that is near to none.
    let far = told(r#"(open ? "split" : "sideways")"#, TWO, Some("ios"));
    let [(_, message)] = far.as_slice() else {
        panic!("{far:?}")
    };
    assert!(
        message.contains("Use one of automatic, split, split fit,"),
        "{message}"
    );
    let arms = r#"(match words.at(0) { case some(word) => (word == "a" ? "split" : "stackd"), case none => "overaly" })"#;
    let near = told(arms, TWO, Some("ios"));
    assert_eq!(near.len(), 2, "{near:?}");
    for layout in exact_core_plan::presentation::PANE_LAYOUTS {
        assert_eq!(
            told(&format!("\"{layout}\""), TWO, Some("ios")),
            [],
            "{layout}"
        );
    }
}

#[test]
fn panes_that_the_system_cannot_arrange_are_told() {
    let split = r#"(open ? "split" : "css")"#;
    for (panes, line, part) in [
        (
            "scroll flex=1:\n  text \"A\"\ncolumn:\n  text \"B\"",
            "column:",
            "this one is a `column`",
        ),
        (
            "scroll flex=1:\n  text \"A\"\nNotes()",
            "column flex=2:",
            "this one is a `column`",
        ),
        (
            "scroll flex=1:\n  text \"A\"",
            "column hatch=",
            "this box has 1,",
        ),
        (
            "Words()\nWords()\nif open:\n  Words()\nWords()",
            "column hatch=",
            "this box has 3 to 4,",
        ),
    ] {
        let found = told(split, panes, Some("ios"));
        assert!(
            matches!(found.as_slice(), [(at, message)] if at.starts_with(line) && message.contains(part)),
            "{panes}: {found:?}"
        );
        assert_eq!(told(split, panes, None), found);
        assert_eq!(told(split, panes, Some("web")), []);
        assert_eq!(told(r#""css""#, panes, Some("ios")), []);
    }
}

/// What a condition or a list decides at run time is the app's.
#[test]
fn panes_that_can_be_two_are_quiet() {
    for panes in [
        TWO,
        "Words()\nif open:\n  Words()",
        "Words()\nif open:\n  Words()\nelse:\n  scroll flex=1:\n    text \"B\"",
        "for word in words key=word:\n  scroll flex=1:\n    text word",
    ] {
        assert_eq!(
            told(r#""overlay horizontal""#, panes, Some("ios")),
            [],
            "{panes}"
        );
    }
    // The other panes can belong to the app's own layout.
    let own = "if open:\n  scroll flex=1:\n    text \"A\"\n  Words()\nelse:\n  Notes()";
    for layout in [r#"(open ? "split" : "css")"#, r#"(words.at(0) ?? "css")"#] {
        assert_eq!(told(layout, own, Some("ios")), [], "{layout}");
    }
    assert_eq!(told(r#""split""#, own, Some("ios")).len(), 1);
}

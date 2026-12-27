use super::{finding, run};

#[test]
fn android_and_ios_hear_a_pointer_except_where_another_view_or_paragraph_takes_it() {
    let check = |host: &str, body: &str| {
        let source = format!(
            "component App:\n  state talking = false\n  action start(e: PointerEvent):\n    talking = e.buttons == 1\n  action discard(e: PointerEvent):\n    talking = false\n  view:\n    column:\n      {body}\n"
        );
        run(
            &format!("exact check {host}"),
            &[
                (
                    "app.json",
                    br#"{"app":{"id":"example.talk","name":"Talk"}}"#,
                ),
                ("app.contract", source.as_bytes()),
            ],
        )
        .0
    };
    let handlers = "pointerdown=start pointermove=start pointerup=discard pointercancel=discard";
    let talk = format!("button \"Talk\" {handlers}");
    let range = format!("input type=\"range\" aria-label=\"Level\" {handlers}");
    let text = format!("text \"Talk\" {handlers}");
    for host in ["web", "android", "ios"] {
        for body in [&talk, &range, &text] {
            let out = check(host, body);
            assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
        }
    }
    for host in ["ios", "android"] {
        for body in [
            "input aria-label=\"Name\" pointerdown=start",
            "iframe src=\"https://example.test\" title=\"Page\" height=100 pointerup=discard",
            "text:\n        text \"Hold \"\n        text \"this\" pointermove=start",
        ] {
            let out = check(host, body);
            let found = finding(&out, "handlers.pointer-source")
                .unwrap_or_else(|| panic!("{body}: {:?}", out.findings));
            let hint = found.expected.as_deref().unwrap();
            assert!(hint.contains("on the outer `text`"), "{hint}");
            assert!(found.range.is_some(), "{body}");
        }
    }
}

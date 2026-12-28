use super::*;

fn copy_example(ws: &Path) -> String {
    fs::read_to_string(ws.join("apps/apple-gestures/app.contract"))
        .unwrap()
        .replace(
            "onSingleDrop(item: string, before: string?):",
            "onSingleDrop(original: string, before: string?, e: ReorderEvent):",
        )
        .replace(
            "    let without = singleItems.slice(0, 32).filter(k => k != item)",
            r#"    let item = e.dropEffect == "copy" ? original + "-copy" : original
    let without = singleItems.slice(0, 40).filter(k => k != item)"#,
        )
        .replace("without.slice(idx, 32)", "without.slice(idx, 40)")
}

#[test]
#[ignore = "drives the virtual list in an offscreen AppKit window"]
fn reorder_virtual_rows_by_key() {
    let ws = workspace_root();
    let app = tempfile::tempdir().unwrap();
    let source = copy_example(&ws);
    // Keep t2 move-only so Option on its grip still exercises the default.
    let grip = r#"column reorderFor="single-list""#;
    let mixed = source.replace(grip, &format!(r#"if item == "t1":
                box reorderFor="single-list" dataTransfer=DataTransfer(effectAllowed="copyMove") testId="single-grip-t1" touch-action="none" width=34 height=30
              else:
                {grip}"#)).replace(r#"                text "::" font-size=13"#, r#"                  text "::" font-size=13"#);
    fs::write(app.path().join("app.contract"), mixed).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"AppleGestures","id":"org.example.tasks"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &ws.join("target/macos-reorder"),
        "AppleGestures",
        include_str!("Window.swift"),
        false,
    );
}

#[test]
#[ignore = "moves a row beyond its mounted window on the direct AppKit session"]
fn reorder_past_recycled_rows() {
    let ws = workspace_root();
    let app = tempfile::tempdir().unwrap();
    // The example's twelve rows can fit in the reserve on either side of the clip.
    let more = (13..=32)
        .map(|i| format!(r#", "t{i}""#))
        .collect::<String>();
    let source = copy_example(&ws);
    fs::write(
        app.path().join("app.contract"),
        source
            .replace(r#""t12"]"#, &format!(r#""t12"{more}]"#))
            .replace("  action showGestures:", r#"  state selected = ""
  state pointer = ""
  action start(e: PointerEvent):
    pointer = "down"
  action moving(e: PointerEvent):
    pointer = pointer + "-move"
  action finish(e: PointerEvent):
    pointer = pointer + "-up"
  action pick(item: string):
    selected = selected == item ? "" : item

  action showGestures:"#)
            .replace("2. Group Board", "${pointer} Group Board")
            .replace(
                "reorderdrop=onSingleDrop",
                r#"reorderdrop=onSingleDrop reorderGroup=(selected == "t3" ? "board" : "")"#,
            )
            .replace(
                r#"column reorderFor="single-list""#,
                r#"button reorderFor="single-list" dataTransfer=DataTransfer(effectAllowed="copyMove") cursor="crosshair" pointerdown=start pointermove=moving pointerup=finish press=pick(item) aria-selected=(selected == item) disabled=(item == "t2" && selected == "t1")"#,
            ),
    )
    .unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Tasks","id":"org.example.tasks"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &ws.join("target/macos-reorder-direct"),
        "Tasks",
        include_str!("Window.swift"),
        false,
    );
}

#[test]
#[ignore = "lifts the selected rows of a list in an offscreen AppKit window"]
fn a_grip_lifts_the_selected_rows_together() {
    let ws = workspace_root();
    let app = tempfile::tempdir().unwrap();
    let source = ws.join("apple/tool/tests/gestures/lift-selection/app.contract");
    fs::copy(source, app.path().join("app.contract")).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Tasks","id":"org.example.tasks"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &ws.join("target/macos-reorder-selection"),
        "Tasks",
        include_str!("Selection.swift"),
        false,
    );
}

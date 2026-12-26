//! Drags, drops and reorders link only what the app uses.
use super::*;

fn check_drag_hooks(plan: &exact_plan::Plan, drag: bool, drop: bool) {
    let mut links = String::new();
    SwiftHooks {
        hrefs: crate::selection::hrefs(plan),
        drag_links: crate::selection::drag_links(plan),
        local_drops: crate::selection::local_drops(plan),
        appearance: true,
        ..Default::default()
    }
    .emit(&mut links);
    assert_eq!(links.contains("UIDragInteractionDelegate"), drag);
    assert_eq!(links.contains("UIDropInteractionDelegate"), drop);
    assert_eq!(links.contains("struct DropPath"), drop);
    assert_eq!(links.contains("func localDropHit("), drop);
}

#[test]
fn draggable_link_is_opt_in() {
    for (attr, expected) in [
        ("", false),
        (
            r#"draggable=true dataTransfer=DataTransfer(text="Lake")"#,
            true,
        ),
        (
            r#"draggable=true dataTransfer=DataTransfer(files=["assets/z.jpg"], names=["Peak"])"#,
            true,
        ),
        (
            r#"draggable=true dataTransfer=DataTransfer(text="Peak", html=`<p>Peak</p><img src="assets/z.jpg">`, pictures=["assets/z.jpg"])"#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    link href=\"/items\" {attr}:\n      text \"Items\"\n"
        ))
        .unwrap();
        check_drag_hooks(&plan, expected, false);
        assert_eq!(
            crate::selection::drag_assets(&plan),
            attr.contains("assets/")
        );
    }
}

#[test]
fn local_drop_requires_a_destination_and_a_source() {
    let source = include_str!("../../tests/gestures/spring-links/app.contract");
    let plan = contract::compile(source).unwrap();
    check_drag_hooks(&plan, true, true);
    let without_offer = contract::compile(
        r#"component App:
  state count = 0
  action add(e: DragEvent):
    count = count + 1
  view:
    view dropAccept="x-exact/landmark" drop=add:
      link href="/detail":
        text `Count ${count}`
"#,
    )
    .unwrap();
    assert!(!crate::selection::local_drops(&without_offer));
    check_drag_hooks(&without_offer, false, false);
    for (extra, expected) in [
        ("", false),
        (r#", type="x-exact/landmark", data="42""#, true),
    ] {
        let observer = contract::compile(&format!(
            r#"component App:
  state count = 0
  action observe(e: DragEvent):
    count = count + 1
  view:
    view dragover=observe:
      link href="/detail" draggable=true dataTransfer=DataTransfer(text="Lake"{extra}):
        text "Lift"
"#
        ))
        .unwrap();
        assert_eq!(crate::selection::local_drops(&observer), expected);
        check_drag_hooks(&observer, true, expected);
    }
}

#[test]
fn spring_link_behavior_is_opt_in() {
    for (attr, expected) in [("", false), ("springload=true", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    link href=\"/items\" {attr}:\n      text \"Items\"\n"
        ))
        .unwrap();
        let hooks = SwiftHooks {
            hrefs: crate::selection::hrefs(&plan),
            spring_links: crate::selection::spring_links(&plan),
            ..Default::default()
        };
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(
            links.contains("UISpringLoadedInteractionBehavior"),
            expected
        );
    }
}

#[test]
fn reorder_reads_applied_credit_only_with_scroll_padding() {
    let src = r#"component App
  state padded = true
  state cards = ["a", "b"]
  view
    main viewport-fit="cover"
      box height="env(safe-area-inset-top)"
      list id="cards" virtualized=true estimated-item-height=40 height=200 padding-top="env(safe-area-inset-top)"
        for card in cards key=card
          column height=40
            box reorderFor="cards" width=24 height=24
            text card
"#;
    let fixed = src.replace(
        r#"padding-top="env(safe-area-inset-top)""#,
        r#"padding-top="64px""#,
    );
    let dynamic = src.replace(
        r#"padding-top="env(safe-area-inset-top)""#,
        r#"padding-top=(padded ? "env(safe-area-inset-top)" : "64px")"#,
    );
    for (gestures, scroll, viewport, padding, handle, fixture) in [
        (true, true, true, true, true, src),
        (true, true, true, true, false, src),
        (false, true, true, true, false, src),
        (true, false, true, true, true, src),
        (true, true, false, true, true, src),
        (true, true, true, false, true, fixed.as_str()),
        (true, true, true, true, true, dynamic.as_str()),
    ] {
        let mut source = fixture.to_owned();
        if !handle {
            source = source.replace(r#"reorderFor="cards""#, "");
        }
        let plan = contract::compile(&source).unwrap();
        for snap in [false, true] {
            let mut out = String::new();
            SwiftHooks {
                owner: super::super::owner_policy(&plan),
                gestures,
                snap,
                scroll,
                viewport,
                ..Default::default()
            }
            .emit(&mut out);
            let active = scroll && viewport && padding && (snap || (gestures && handle));
            assert_eq!(out.contains("struct SnapAreas {"), snap);
            assert_eq!(out.contains("typealias SnapScrollBase = "), snap);
            assert_eq!(out.contains("func reorderCredit("), gestures || snap);
            assert_eq!(out.contains("scrollInsets.applied["), active);
            assert_eq!(out.contains("let edges: UIEdgeInsets"), active);
            assert_eq!(out.contains("struct ReorderClearance:"), scroll && viewport);
        }
    }
}

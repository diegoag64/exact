//! Which texts a person can select, on Android's wire.
#![cfg(all(exact_native, exact_android_canvas))]

mod wire;

use exact_android::{FixedMeasure, Session, FLAG_SELECTABLE};
use exact_engine_api::{SafeAreaInsets, DEFAULT_VIEWPORT};

const NOTES: &str = r#"component App:
  state body = "Copy this note"
  action append():
    body = body + " and this"
  view:
    column:
      text body user-select="text" testId="note"
      text "Plain" testId="plain"
      text user-select="text" testId="runs":
        text "Read "
        text "the guide" font-weight=700
      button "more" press=append testId="more"
"#;

fn boot(source: &str) -> Result<Session, String> {
    Session::boot(
        &contract::compile(source).unwrap().encode(),
        1,
        DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
}

#[test]
fn a_text_says_that_it_can_be_selected() {
    let mut session = boot(NOTES).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let selectable = |scene: &wire::Mirror, name: &str| {
        scene.nodes[&scene.by_test_id(name).unwrap()].flags & FLAG_SELECTABLE != 0
    };
    assert!(selectable(&scene, "note"));
    assert!(!selectable(&scene, "plain"));
    assert!(selectable(&scene, "runs"));

    let more = scene.by_test_id("more").unwrap();
    assert!(session.press(scene.revision, more, scene.nodes[&more].generation, 0));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert!(selectable(&scene, "note"));
}

#[test]
fn other_selections_are_refused() {
    let runs = "text user-select=\"text\":\n      text \"One\" font-weight=700";
    for (view, accepted) in [
        (r#"text "One" user-select="text" line-clamp=2"#, true),
        (r#"text "One" user-select="none""#, true),
        (
            r#"text "One" user-select="text" overflow-wrap="anywhere""#,
            true,
        ),
        (
            r#"text "One" user-select="text" text-align="justify""#,
            true,
        ),
        #[cfg(exact_context_events)]
        (r#"text "One" user-select="text" contextmenu=flip"#, true),
        (runs, true),
        (
            &runs.replace("user-select", "overflow-wrap=\"anywhere\" user-select"),
            true,
        ),
        // A run cannot leave the selection of its paragraph, or have one of its own.
        (&format!("{runs} user-select=\"none\""), false),
        ("text:\n      text \"One\" user-select=\"text\"", false),
        (r#"text "One" user-select="all""#, false),
        ("column user-select=\"text\":\n      text \"One\"", true),
        (
            "button press=flip:\n      text \"One\" user-select=\"text\"",
            false,
        ),
    ] {
        let source = format!(
            "component App:\n  state on = false\n  action flip():\n    on = !on\n  view:\n    {view}\n"
        );
        assert_eq!(boot(&source).is_ok(), accepted, "{view}");
    }
}

#[test]
fn a_group_marks_its_owner_and_exclusions() {
    let mut session = boot(
        r#"component App:
  view:
    column user-select="text" testId="owner":
      text "One" testId="one"
      row user-select="none" testId="omit":
        text "Two"
      text "Three" user-select="none" testId="skip"
"#,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let flags = |name: &str| scene.nodes[&scene.by_test_id(name).unwrap()].flags;
    assert_ne!(flags("owner") & FLAG_SELECTABLE, 0);
    for name in ["omit", "skip"] {
        assert_ne!(flags(name) & exact_android::FLAG_SELECTION_EXCLUDED, 0);
    }
    assert_eq!(flags("one") & FLAG_SELECTABLE, 0);
}

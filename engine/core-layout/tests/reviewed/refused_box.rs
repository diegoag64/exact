use super::*;

/// The turn that would mount the button rolls back, and the refusal still names it.
#[test]
fn a_refused_layout_names_the_box_it_would_have_mounted() {
    let plan = contract::compile(
        r#"component App:
  state show = false
  action reveal:
    show = true
  view:
    column:
      text "Heading" overflow-wrap="anywhere"
      button "Reveal" press=reveal testId="reveal"
      if show:
        row align-items="baseline":
          view display="block":
            button display="flex" position="relative" top=5 overflow="hidden" testId="card" aria-label="Card":
              view height=20
"#,
    )
    .unwrap();
    let mut session = tier2_session(plan);
    let reveal = session.target("reveal").unwrap();
    session
        .dispatch(reveal, exact_plan::EventKind::Press, None)
        .unwrap_err();
    assert!(session.target("card").is_none());
    assert_eq!(
        session.layout_refusal(exact_core::layout_seam::LayoutRefusalKey::Fragmentation),
        "layout.fragmentation on testId \"card\": relative compound control supplying a flex \
         item baseline"
    );
}

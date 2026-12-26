use super::*;
use crate::tests::{presented, Measured};

#[test]
fn a_ticking_time_names_its_instant_and_a_fixed_one_does_not() {
    let source = r#"component App:
  view:
    column:
      time datetime=1700000300000 format="countdown"
      time datetime=1700000300000 format="timer"
      time datetime=1700000300000 format="relative"
      time datetime=1700000300000 format="date-medium"
      time datetime=1700000300000
      text "Plain"
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 905, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let shown = presented(&mut session);
    let texts = shown.texts.iter().map(|row| row.node);
    let raw = std::ptr::from_mut(&mut session).cast();
    let mut read = Vec::new();
    for node in texts {
        let mut instant = 0.;
        let kind = unsafe { exact_widget_time(raw, node, &raw mut instant) };
        read.push((kind, instant));
    }
    let instant = 1_700_000_300_000.;
    assert_eq!(
        read,
        [
            (3, instant),
            (2, instant),
            (1, instant),
            (0, instant),
            (0, instant),
            (0, 0.)
        ]
    );
}

#[test]
fn saved_props_replace_the_preview_and_others_do_not() {
    let source = r#"type Props = { title: string, at: number? }
component App:
  state snapshot_props = Props(title="Preview", at=none)
  view:
    text snapshot_props.title
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 906, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let raw = std::ptr::from_mut(&mut session).cast();
    let mut settle = |saved: &str| {
        let settled = unsafe { exact_widget_settle(raw, saved.as_ptr(), saved.len()) };
        let slot = session
            .engine()
            .unwrap()
            .engine
            .slot_by_name("snapshot_props");
        (settled, format!("{slot:?}"))
    };
    let (settled, tea) = settle(r#"["{title:s,at:?n,}",["Tea",3]]"#);
    assert!(settled && tea.contains("Tea"), "{tea}");
    for other in [r#"["{title:s,}",["Milk"]]"#, "", "[1"] {
        assert_eq!(settle(other), (false, tea.clone()), "{other}");
    }
}

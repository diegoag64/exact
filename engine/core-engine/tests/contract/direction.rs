//! A direction that changes while the app runs.
use super::*;

/// A language that changes while the app runs leaves the scene that an app opened in that
/// language has: the same boxes, and the same direction on every control.
#[test]
fn a_changed_direction_publishes_the_scene_of_a_fixed_one() {
    use exact_engine_api::{Answered, Question};
    let controls = [
        r#"button "Go" text-align="start" width=100"#,
        r#"button "Go" appearance="none" text-align="start" width=100"#,
        "button:\n          image \"symbol:forward-chevron\"\n          text \"Go\"",
        r#"input aria-label="Name" value=name input=rename"#,
        r#"textarea aria-label="Name" value=name input=rename rows=2"#,
        "select aria-label=\"Pick\" value=name change=rename:\n          option \"One\" value=\"one\"",
        r#"progress aria-label="Load" value=0.3"#,
        r#"input type="range" aria-label="Level" value=3 min=0 max=10"#,
        r#"input type="checkbox" role="switch" aria-label="On" checked=true"#,
        r#"a "Go" href="https://example.org" width=100"#,
        r#"text "Plain" width=100"#,
    ];
    let scene = |control: &str, first: bool, turn: bool| {
        let source = format!(
            r#"component App:
  state rtl = {first}
  state name = "one"
  action turn:
    rtl = !rtl
  action rename(v: string):
    name = v
  view:
    column width=300:
      button "Turn" testId="turn" press=turn
      column direction=(rtl ? "rtl" : "ltr"):
        {control}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        if turn {
            let find = Question::Find {
                test_id: "turn".into(),
            };
            let Ok(Answered::Node(Some(node))) = engine.sync(find) else {
                panic!("no button")
            };
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            present(&mut engine, &mut scene);
        }
        let shown = |item: &exact_scene::Item| {
            let style = scene.row::<exact_scene::TextStyle>(item.node.node);
            format!("{:?} {style:?}", item.node)
        };
        scene.tables().items.iter().map(shown).collect::<Vec<_>>()
    };
    for control in controls {
        let (ltr, rtl) = (scene(control, false, false), scene(control, true, false));
        assert_ne!(ltr, rtl, "{control} has no direction");
        assert_eq!(scene(control, false, true), rtl, "{control}");
        assert_eq!(scene(control, true, true), ltr, "{control}");
    }
}

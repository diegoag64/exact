use super::*;
use exact_engine_api::{Engine, Viewport};
use exact_scene::NativeEvent;

fn host() -> HostInputs {
    crate::failure_tests::test_host(Viewport {
        width: 390.0,
        height: 600.0,
        font: 16.0,
    })
}

#[test]
fn reorder_drop_validates_payload_single_and_cross_list_in_core_engine() {
    let src = r#"component App
  state left = ["a", "b", "c"]
  state right = ["d"]
  state log = ""
  action onDrop(item: string, before: option<string>, ev: ReorderEvent)
    let b = match before { case some(v) => v, case none => "end" }
    log = `${item}->${b}:${ev.from}->${ev.to}`
  view
    column
      list id="left" testId="left" virtualized=true reorderGroup="board" reorderdrop=onDrop estimated-item-height=40 height=200
        for row in left key=row
          column height=40
            box reorderFor="left" width=24 height=24
            text row
      list id="right" testId="right" virtualized=true reorderGroup="board" reorderdrop=onDrop estimated-item-height=40 height=200
        for row in right key=row
          column height=40
            box reorderFor="right" width=24 height=24
            text row
      text log testId="log"
"#;
    let plan = alloc::rc::Rc::new(contract::compile(src).expect("compile"));
    let mut engine = CoreEngine::new(&plan, 1, host()).expect("core engine");
    assert!(engine.open("/").is_ok());
    let rev = engine
        .take_revision()
        .expect("take_revision")
        .expect("first rev");
    assert_eq!(
        engine.acknowledge(Acknowledgement::new(
            1,
            rev.header.revision,
            rev.header.generation,
        )),
        Verdict::Accepted
    );
    // Verify Table::Reorder rows were projected for both lists, rows, and handles.
    assert!(rev.reorders.iter().any(|r| r.role == 0 && r.index == 3));
    assert!(rev.reorders.iter().any(|r| r.role == 0 && r.index == 1));
    assert!(rev.reorders.iter().any(|r| r.role == 1));
    assert!(rev.reorders.iter().any(|r| r.role == 2));

    let mut snap = exact_scene::Snapshot::default();
    snap.apply(&rev).unwrap();
    let find = |e: &CoreEngine, s: &exact_scene::Snapshot, tid: &str| {
        let mut found = None;
        e.test_identifiers(None, |_, id, name| {
            if name == tid {
                found = Some(id);
            }
        });
        let id = found.expect(tid);
        Target::new(s.header.revision, id, s.item(id).unwrap().node.generation)
    };
    let post_drop = |e: &mut CoreEngine, target: Target, value: &str| {
        e.post(Event::Native {
            target,
            kind: NativeEvent::ReorderDrop,
            request: 0,
            value: value.into(),
        })
    };
    let left_target = find(&engine, &snap, "left");

    // Malformed payload -> AppRefused pre-queue.
    assert_eq!(
        post_drop(&mut engine, left_target, "{bad"),
        Verdict::AppRefused
    );
    // Self-before -> AppRefused pre-queue.
    assert_eq!(
        post_drop(&mut engine, left_target, r#"["a","a","left","left"]"#),
        Verdict::AppRefused
    );
    // No-op (a is already immediately before b) -> Dropped at commit.
    assert_eq!(
        post_drop(&mut engine, left_target, r#"["a","b","left","left"]"#),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Dropped);

    // Valid single-list reorder: move "c" before "a".
    assert_eq!(
        post_drop(&mut engine, left_target, r#"["c","a","left","left"]"#),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    let rev2 = engine.take_revision().unwrap().unwrap();
    engine.acknowledge(Acknowledgement::new(
        1,
        rev2.header.revision,
        rev2.header.generation,
    ));
    snap.apply(&rev2).unwrap();
    let log_target = find(&engine, &snap, "log");
    assert_eq!(
        snap.tables()
            .sides
            .texts
            .get(&u64::from(log_target.node))
            .map(|(_, s)| s.as_str()),
        Some("c->a:left->left")
    );

    // Valid cross-list move: move "b" from "left" to end of "right".
    let right_target = find(&engine, &snap, "right");
    assert_eq!(
        post_drop(&mut engine, right_target, r#"["b",null,"left","right"]"#),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    let rev3 = engine.take_revision().unwrap().unwrap();
    engine.acknowledge(Acknowledgement::new(
        1,
        rev3.header.revision,
        rev3.header.generation,
    ));
    snap.apply(&rev3).unwrap();
    assert_eq!(
        snap.tables()
            .sides
            .texts
            .get(&u64::from(log_target.node))
            .map(|(_, s)| s.as_str()),
        Some("b->end:left->right")
    );
}

#[test]
// AppKit reorders no grouped list.
#[cfg(not(exact_host_appkit))]
fn a_grouped_section_of_records_reorders_by_the_records_key() {
    let source = include_str!("../../../../contract/tests/fixtures/section-reorder.contract")
        .replace(
            "component App:",
            "type Agent = { id: string }\n\nfn agents(rows: string[]) -> Agent[] = rows.map(r => Agent(id=r))\n\ncomponent App:",
        )
        .replace("list id=\"items\"", "list id=\"items\" testId=\"items\"")
        .replace("name, i in rows key=name", "a, i in agents(rows) key=a.id")
        .replace("${name}", "${a.id}")
        .replace("text name", "text a.id");
    let written = " aria-label=`Reorder ${a.id}`";
    assert_eq!(source.matches(written).count(), 1);
    for label in [written, " aria-label=\" \"", ""] {
        moves_gamma(&source.replace(written, label));
    }
}

#[test]
// AppKit reorders no grouped list.
#[cfg(not(exact_host_appkit))]
fn rows_without_a_grip_stay_beside_the_rows_of_a_grouped_section() {
    let source = include_str!("../../../../contract/tests/fixtures/section-reorder.contract")
        .replace("list id=\"items\"", "list id=\"items\" testId=\"items\"");
    let start = "          for name, i in rows key=name:\n";
    let end = "              text name\n";
    let top = "          row:\n            text \"All\"\n";
    let add = "          if rows.length < 9:\n            button \"Add\" press=add\n";
    let action = "  action add:\n    rows = rows.concat([\"New\"])\n  view:";
    let source = source.replace("  view:", action);
    for (before, after) in [(top, ""), ("", add), (top, add)] {
        moves_gamma(
            &source
                .replace(start, &format!("{before}{start}"))
                .replace(end, &format!("{end}{after}")),
        );
    }
}

fn moves_gamma(source: &str) {
    let plan = alloc::rc::Rc::new(contract::compile(source).unwrap());
    let mut engine = CoreEngine::new(&plan, 1, host()).unwrap();
    engine.open("/").unwrap();
    let mut snap = exact_scene::Snapshot::default();
    let mut read = |engine: &mut CoreEngine| {
        let revision = engine.take_revision().unwrap().unwrap();
        engine.acknowledge(Acknowledgement::new(
            1,
            revision.header.revision,
            revision.header.generation,
        ));
        snap.apply(&revision).unwrap();
        snap.clone()
    };
    let find = |engine: &CoreEngine, wanted: &str| {
        let mut found = None;
        engine.test_identifiers(None, |_, id, name| {
            if name == wanted {
                found = Some(id);
            }
        });
        found.expect(wanted)
    };
    let shown = read(&mut engine);
    let list = find(&engine, "items");
    let grip = find(&engine, "grip-2");
    let labels = &shown.tables().sides.labels;
    assert_eq!(labels[&u64::from(grip)].1, "Reorder Gamma");
    let parts = &shown.tables().sides.reorders;
    assert_eq!(parts[&u64::from(list)].0.index, 3);
    let mut rows: Vec<_> = (parts.values())
        .filter(|(part, _)| part.role == 1)
        .map(|(part, key)| (part.index, key.as_str()))
        .collect();
    rows.sort();
    assert_eq!(rows, [(0, "Alpha"), (1, "Beta"), (2, "Gamma")]);
    let target = Target::new(
        shown.header.revision,
        list,
        shown.item(list).unwrap().node.generation,
    );
    let mut drop = |value: &str| {
        let verdict = engine.post(Event::Native {
            target,
            kind: NativeEvent::ReorderDrop,
            request: 0,
            value: value.into(),
        });
        assert_eq!(verdict, Verdict::Queued);
        engine.run()
    };
    // Gamma is the last row that moves, also when another row stands below it.
    let end = r#"["Gamma",null,"items","items"]"#;
    assert_eq!(drop(end), Verdict::Dropped);
    let before = r#"["Gamma","Alpha","items","items"]"#;
    assert_eq!(drop(before), Verdict::Accepted);
    let shown = read(&mut engine);
    let result = find(&engine, "result");
    assert_eq!(
        shown
            .tables()
            .sides
            .texts
            .get(&u64::from(result))
            .map(|(_, s)| s.as_str()),
        Some("Gamma/Alpha/items/items")
    );
}

#[cfg(exact_list_selection)]
#[test]
fn a_grip_of_a_selected_row_moves_the_selection_in_one_write() {
    let source = r#"component App:
  state rows = ["A", "B", "C", "D", "E"]
  state selected = ["B", "D"]
  state drops = 0
  action move(keys: string[], before: string?, e: ReorderEvent):
    let rest = rows.filter(row => !keys.includes(row))
    let at = match before { case some(row) => rest.indexOf(row), case none => rest.length }
    rows = rest.slice(0, at).concat(keys).concat(rest.slice(at, rest.length))
    drops = drops + 1
  view:
    column:
      list id="rows" testId="rows" virtualized=true bind=selected reorderdrop=move estimated-item-height=40 height=400:
        for row in rows key=row:
          column height=40 testId=row:
            box reorderFor="rows" width=24 height=24
            text row
      text `${rows.join(" ")} ${drops} ${selected.join(" ")}` testId="log"
"#;
    let one = source
        .replace("keys: string[], ", "key: string, ")
        .replace("    let rest", "    let keys = [key]\n    let rest");
    for (source, lifted, log) in [
        (source, "B D", "B D A C E 1 B D"),
        (&one, "", "B A C D E 1 B D"),
    ] {
        let mut inputs = host();
        inputs.column = exact_core_plan::StyleColumn::Ios;
        let plan = alloc::rc::Rc::new(contract::compile(source).expect("compile"));
        let mut host = crate::failure_tests::Host {
            engine: CoreEngine::new(&plan, 1, inputs).unwrap(),
            scene: Default::default(),
            last: None,
        };
        host.engine.open("/").unwrap();
        host.apply(&crate::failure_tests::Op::Present);
        let lifts = |scene: &exact_scene::Snapshot| {
            let tables = scene.tables();
            let rows = tables.sides.reorders.values();
            let rows = rows.filter(|(row, _)| row.role == 1 && row.flags & 2 != 0);
            rows.map(|(_, key)| key.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(lifts(&host.scene), lifted);
        let drop = |host: &mut crate::failure_tests::Host, payload: &str| {
            let list = host.node("rows");
            let generation = host.scene.item(list).unwrap().node.generation;
            let input = Event::Native {
                target: Target::new(host.scene.header.revision, list, generation),
                kind: NativeEvent::ReorderDrop,
                request: 0,
                value: payload.into(),
            };
            assert_eq!(host.engine.post(input), Verdict::Queued);
            let verdict = host.engine.run();
            host.apply(&crate::failure_tests::Op::Present);
            verdict
        };
        let shown = |host: &mut crate::failure_tests::Host| {
            let log = u64::from(host.node("log"));
            host.scene.tables().sides.texts[&log].1.to_string()
        };
        assert_eq!(
            drop(&mut host, r#"["B","A","rows","rows"]"#),
            Verdict::Accepted
        );
        assert_eq!(shown(&mut host), log);
        assert_eq!(lifts(&host.scene), lifted);
        // The rows are where the drop puts them.
        let verdict = drop(&mut host, r#"["B","A","rows","rows"]"#);
        assert_eq!(verdict, Verdict::Dropped);
        assert_eq!(shown(&mut host), log);
    }
}

#[test]
fn grouped_reorder_admission_requires_section_measurement() {
    use exact_core_plan::{AdmissionHost as Host, StyleColumn};
    let plan = contract::compile(include_str!(
        "../../../../contract/tests/fixtures/section-reorder.contract"
    ))
    .unwrap();
    for (host, column, supported) in [
        (Host::UIKit, StyleColumn::Ios, true),
        (Host::Portable, StyleColumn::Web, true),
        (Host::Portable, StyleColumn::Neutral, false),
        (Host::AppKit, StyleColumn::Ios, false),
        (Host::AndroidCanvas, StyleColumn::Web, false),
        (Host::Gtk, StyleColumn::Web, false),
    ] {
        let admission = exact_core_link::dynamic(column)
            .admit_on(host, &plan, |_, _| {})
            .unwrap();
        assert_eq!(
            admission.missing.contains_key("list.section-reorder"),
            !supported,
        );
    }
}

#[cfg(exact_list_selection)]
#[test]
fn a_list_without_a_selection_takes_the_rows_that_another_list_lifts() {
    let source = r#"component App:
  state selected = ["A", "C"]
  action move(keys: string[], before: string?, e: ReorderEvent):
    selected = keys
  view:
    row:
      list id="open" virtualized=true bind=selected reorderGroup="board" reorderdrop=move estimated-item-height=40 height=400 width=100:
        for row in ["A", "B", "C"] key=row:
          text row height=40
      list id="done" virtualized=true reorderGroup="board" reorderdrop=move estimated-item-height=40 height=400 width=100:
        for row in ["X"] key=row:
          text row height=40
"#;
    let plan = alloc::rc::Rc::new(contract::compile(source).expect("compile"));
    let mut inputs = host();
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.open("/").unwrap();
    let first = engine.take_revision().unwrap().unwrap();
    let several = |role| -> Vec<bool> {
        let rows = first.reorders.iter().filter(|r| r.role == role);
        rows.map(|r| r.flags & 2 != 0).collect()
    };
    assert_eq!(several(0), [true, true]);
    assert_eq!(several(1), [true, false, true, false]);
}

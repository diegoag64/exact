use super::*;

#[test]
fn seeded_redirected_errors_stop_until_recovery() {
    let app = tempfile::tempdir().unwrap();
    let mut inputs = InputWatch::new(app.path());
    let mut previous = None;
    let mut emitted = vec![];
    for message in [Some("syntax"), Some("host"), None, Some("host")] {
        inputs.rebuild(true, |_| {
            report(&mut previous, message.map(String::from), |e| {
                emitted.push(e.to_owned());
                assert!(emitted.len() <= 3, "diagnostic feedback loop");
                fs::write(app.path().join("err.log"), emitted.join("\n")).unwrap();
            });
        });
    }
    assert_eq!(emitted, ["syntax", "host", "host"]);
}

#[test]
fn seeded_only_a_changed_accepted_plan_replaces_the_preview() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    let entry = root.join("app.contract");
    let part = root.join(".card.contract");
    fs::write(
        &entry,
        "use { Card } from \"./.card.contract\"\ncomponent App:\n  view:\n    Card()\n",
    )
    .unwrap();
    let card = |text| format!("component Card:\n  view:\n    text \"{text}\"\n");
    fs::write(&part, card("one")).unwrap();
    let mut inputs = InputWatch::new(&root);
    let mut compile = compiler(&root);
    let first = compile(&mut inputs).unwrap();
    let mut current = first.clone();
    let mut attempts = 0;
    let mut errors = Vec::new();
    let mut previous = None;
    let mut scan = |current: &mut Vec<u8>| {
        inputs.rebuild(false, |watch| {
            let result = reload(current, compile(watch), |_| {
                attempts += 1;
                if attempts == 1 {
                    return Err("host refused".into());
                }
                Ok(())
            });
            report(&mut previous, result.err(), |e| errors.push(e.to_owned()));
        });
    };
    scan(&mut current);
    fs::write(&part, "broken").unwrap();
    scan(&mut current);
    assert!(current == first, "compiler error replaced the window");
    fs::write(&part, card("refused")).unwrap();
    scan(&mut current);
    assert!(current == first, "host refusal replaced the window");
    fs::write(&part, card("one")).unwrap();
    scan(&mut current);
    fs::write(&part, card("repaired")).unwrap();
    scan(&mut current);
    assert_ne!(current, first);
    assert_eq!(attempts, 2);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert_eq!(errors[1], "host refused");
}

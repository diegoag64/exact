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
                assert!(emitted.len() <= 4, "diagnostic feedback loop");
                fs::write(app.path().join("err.log"), emitted.join("\n")).unwrap();
            });
        });
    }
    assert_eq!(
        emitted,
        ["syntax", "host", "Windows preview is up to date.", "host"]
    );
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
    let mut messages = Vec::new();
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
            report(&mut previous, result.err(), |e| messages.push(e.to_owned()));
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
    let script = root.join("app.ts");
    fs::write(&script, "").unwrap();
    scan(&mut current);
    fs::remove_file(script).unwrap();
    scan(&mut current);
    assert_eq!(current, first);
    fs::write(&part, card("repaired")).unwrap();
    scan(&mut current);
    assert_ne!(current, first);
    assert_eq!(attempts, 2);
    assert_eq!(messages.len(), 5, "{messages:?}");
    assert_eq!(messages[1], "host refused");
    assert_eq!(messages[2], "Windows preview is up to date.");
    assert!(messages[3].contains("app.ts"));
    assert_eq!(messages[4], messages[2]);
}

#[test]
fn seeded_a_window_closed_during_a_build_ends_the_preview() {
    const CHILD: &str = "EXACT_CLOSED_PREVIEW_CHILD";
    if std::env::var_os(CHILD).is_some() {
        io::copy(&mut io::stdin(), &mut io::sink()).unwrap();
        std::process::exit(7);
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("seeded_a_window_closed_during_a_build_ends_the_preview")
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut open = child.stdin.take();
    let mut window = Window(child);
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let mut inputs = InputWatch::new(app.path());
    let (mut builds, mut reports) = (0, Vec::new());
    let mut scan = |inputs: &mut InputWatch| {
        let build = |_: &mut InputWatch, window: &mut Window| {
            builds += 1;
            assert!(builds <= 2, "a build started after the window closed");
            if builds == 1 {
                return Err("syntax".into());
            }
            // The person closes the window and saves again while this build runs.
            drop(open.take());
            window.0.wait().unwrap();
            fs::write(&entry, "newer edit").unwrap();
            Ok(())
        };
        pass(inputs, &mut window, build, |error| reports.push(error)).unwrap()
    };
    fs::write(app.path().join("card.contract"), "one").unwrap();
    assert!(scan(&mut inputs).is_none());
    fs::write(app.path().join("card.contract"), "repaired").unwrap();
    assert_eq!(scan(&mut inputs).unwrap().code(), Some(7));
    assert!(scan(&mut inputs).is_some());
    assert_eq!(builds, 2);
    assert_eq!(reports, [Some("syntax".to_owned())]);
}

#[test]
fn seeded_preview_ends_when_the_launcher_returns_early() {
    const CHILD: &str = "EXACT_PREVIEW_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        io::copy(&mut io::stdin(), &mut io::sink()).unwrap();
        return;
    }
    // Keep the pipe open so only the launcher can stop the child.
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("seeded_preview_ends_when_the_launcher_returns_early")
        .env(CHILD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(b"running").unwrap();
    drop(Window(child));
    assert!(input.write_all(b"orphan").is_err());
}

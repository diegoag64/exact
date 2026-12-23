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

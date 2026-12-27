//! What `exact check ios` refuses because the build would drop or refuse it.
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn findings(app: &Path, host: &str) -> Vec<exact_diag::Diagnostic> {
    let out = exact_cli::run(&["check".into(), host.into()], app);
    let errors: Vec<_> = out
        .findings
        .into_iter()
        .filter(|finding| finding.severity == exact_diag::Severity::Error)
        .collect();
    assert_eq!(out.exit_code != 0, !errors.is_empty(), "{errors:?}");
    errors
}

#[test]
fn seeded_background_modes_without_host_code_are_refused_at_their_lines() {
    let app = TempDir::new().unwrap();
    let write = |modes: &str| {
        let text = format!(
            r#"{{
  "app": {{ "id": "org.example.modes", "name": "Modes" }},
  "host": {{ "ios": {{ "backgroundModes": [{modes}] }} }}
}}"#
        );
        fs::write(app.path().join("app.json"), text).unwrap();
    };
    let source = "component App\n  view\n    text \"Modes\"\n";
    fs::write(app.path().join("app.contract"), source).unwrap();
    write("");
    assert!(findings(app.path(), "ios").is_empty());
    write("\n\"fetch\",\n\"voip\",\n\"remote-notification\"");
    let refused = findings(app.path(), "ios");
    assert_eq!(refused.len(), 3, "{refused:?}");
    for (finding, (line, mode, repair)) in refused.iter().zip([
        (4, "fetch", "background_tasks"),
        (5, "voip", "device.calls"),
        (6, "remote-notification", "Only audio works"),
    ]) {
        let range = finding.range.as_ref().unwrap();
        assert_eq!((range.file.as_str(), range.line), ("app.json", line));
        assert!(
            finding.message.contains(&format!("Remove {mode} from"))
                && finding.message.contains(repair),
            "{finding:?}"
        );
    }
}

#[test]
fn seeded_refused_background_modes_hide_no_other_finding() {
    let app = TempDir::new().unwrap();
    let write = |path: &str, text: &str| {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "modules/alarm/module.contract",
        "module:\n  requires media.microphone\n  async ring() -> bool\n",
    );
    write("modules/alarm/ios/Alarm.swift", "");
    let silent = "component App\n  view\n    text \"Silent\"\n";
    let calls = r#"use ring from "local/alarm"
component App
  mutation ringing as shape bool
  action start
    send ringing = ring()
  view
    button "Start" press=start
"#;
    let always = r#""apple":{"permissions":{"NSLocationAlwaysUsageDescription":"Maps"}}"#;
    let microphone = r#""packages":["local/alarm"],"grants":["media.microphone"]"#;
    for (source, modes, setting, hidden) in [
        (
            silent,
            r#""fetch""#,
            always,
            "NSLocationAlwaysUsageDescription",
        ),
        (
            silent,
            r#""fetch""#,
            r#""grants":["app.launch"]"#,
            "app.launch",
        ),
        (
            silent,
            r#""audio","fetch""#,
            r#""grants":[]"#,
            "Remove audio from",
        ),
        (
            calls,
            r#""fetch""#,
            microphone,
            "NSMicrophoneUsageDescription",
        ),
        (
            calls,
            r#""audio","fetch""#,
            microphone,
            "NSMicrophoneUsageDescription",
        ),
    ] {
        write("app.contract", source);
        write(
            "app.json",
            &format!(
                r#"{{"app":{{"id":"org.example.modes","name":"Modes"}},"host":{{"ios":{{"backgroundModes":[{modes}]}}}},{setting}}}"#
            ),
        );
        let refused = findings(app.path(), "ios");
        assert_eq!(refused.len(), 2, "{modes} {setting}: {refused:?}");
        for named in ["Remove fetch from", hidden] {
            assert!(
                refused
                    .iter()
                    .any(|finding| finding.message.contains(named)),
                "{named}: {refused:?}"
            );
        }
    }
}

#[test]
fn seeded_pictures_that_a_native_build_refuses_are_named_by_the_check() {
    let app = TempDir::new().unwrap();
    let write = |path: &str, text: &str| {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "app.json",
        r#"{"app":{"id":"org.example.pictures","name":"Pictures"},"host":{"ios":{},"macos":{}}}"#,
    );
    write(
        "app.contract",
        r#"use Card from "@acme/one"
use Tile from "@acme/two"
component App
  view
    column
      image "assets/plain.svg" alt="Plain"
      image "assets/wide.svg" alt="Wide"
      Card()
      Tile()
"#,
    );
    let drawing = |width: u32| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="9"><path d="M0 0h9v9Z"/></svg>"#
        )
    };
    write("assets/plain.svg", &drawing(4096));
    let icon = |shape: &str| format!(r#"<svg viewBox="0 0 9 9"><path d="{shape}"/></svg>"#);
    for (package, view) in [("one", "Card"), ("two", "Tile")] {
        let file = |name: &str| format!("node_modules/@acme/{package}/{name}");
        write(
            &file("package.json"),
            &format!(r#"{{"name":"@acme/{package}","exports":{{".":"./index.contract"}}}}"#),
        );
        write(
            &file("index.contract"),
            &format!(
                "component {view}\n  view\n    image \"symbol:{package}.star\" alt=\"Star\"\n"
            ),
        );
        write(
            &file(&format!("{package}.forma")),
            &format!("forma {package}\n\nicons\n  {package}.star = icon(svg \"star.svg\")\n"),
        );
    }
    write("node_modules/@acme/one/assets/star.svg", &icon("M0 0h9v9Z"));
    write("node_modules/@acme/two/assets/star.svg", &icon("M0 0h4v4Z"));
    write("assets/other.svg", &icon("M0 0h4v4Z"));
    for (width, icons, expected) in [
        (
            4097,
            "",
            vec![
                vec!["assets/wide.svg", "4096"],
                vec!["one.star", "two.star", "star.svg"],
            ],
        ),
        // Both remedies.
        (
            4096,
            "\nicons\n  two.star = icon(svg \"other.svg\")\n",
            vec![],
        ),
    ] {
        write("assets/wide.svg", &drawing(width));
        write("app.forma", &format!("forma pictures\n{icons}"));
        for host in ["ios", "macos"] {
            let refused = findings(app.path(), host);
            assert_eq!(refused.len(), expected.len(), "{host}: {refused:?}");
            for (finding, names) in refused.iter().zip(&expected) {
                assert!(
                    names.iter().all(|name| finding.message.contains(name)),
                    "{host}: {finding:?}"
                );
            }
        }
    }
}

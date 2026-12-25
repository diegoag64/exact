use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn seeded_persist_requires_the_plain_presenter_to_verify_the_package() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let plain = exact_linux_api::Provider::Plain;
    let presenter = root.join(plain.runner());
    let script = format!(
        r#"#!/bin/sh
case "$1" in
    --protocol) echo '{}' ;;
    --verify) echo 'unsupported settings' >&2; exit 1 ;;
    *) exit 2 ;;
esac
"#,
        plain.protocol()
    );
    fs::write(&presenter, script).unwrap();
    fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"org.example.counter","name":"Counter"}}"#,
    )
    .unwrap();
    let build = |suffix: &str| {
        let source = format!("component App:\n  state n = 0{suffix}\n  view:\n    text `${{n}}`\n");
        fs::write(root.join("app.contract"), source).unwrap();
        Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--json"])
            .output()
            .unwrap()
    };
    assert!(build("").status.success());
    let refused = build(" persist");
    assert!(!refused.status.success());
    let reply: serde_json::Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert!(
        reply["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("unsupported settings"),
        "{reply}"
    );
}

#[test]
fn seeded_a_status_item_needs_a_presenter_that_links_it() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = dir.path();
    let cli = root.join("exact");
    fs::hard_link(env!("CARGO_BIN_EXE_exact"), &cli).unwrap();
    let app = r#"{"app":{"id":"org.example.tray","name":"Tray"}}"#;
    fs::write(root.join("app.json"), app).unwrap();
    let commands = exact_linux_api::Provider::Commands;
    let build = |item: &str, answer: &str| {
        let script = format!("#!/bin/sh\necho '{}{answer}'\n", commands.protocol());
        let presenter = root.join(commands.runner());
        fs::write(&presenter, script).unwrap();
        fs::set_permissions(&presenter, fs::Permissions::from_mode(0o700)).unwrap();
        let source = format!(
            "component App:\n  view:\n    column:\n      button \"Away\" -exact-menu=\"{item}\"\n"
        );
        fs::write(root.join("app.contract"), source).unwrap();
        let output = Command::new(&cli)
            .current_dir(root)
            .args(["build", "linux", "--json"])
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    for (item, answer) in [("file", ""), ("file", "+tray"), ("status", "+tray")] {
        let reply = build(item, answer);
        assert!(reply.contains("exact-linux-commands"), "{reply}");
        assert!(!reply.contains("`tray`"), "{reply}");
    }
    let refused = build("status", "");
    assert!(
        refused.contains("Install it again with the `tray` Cargo feature"),
        "{refused}"
    );
}

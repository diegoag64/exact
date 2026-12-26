//! Features that need a link of their own instead of the shared host.
use super::*;

fn frame_health_app(dir: &Path, mode: &str) {
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.health", "name": "Health"},
        "host": {"ios": {"minimumOS": "18.0"}},
        "frame_health": {"mode": mode}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
}

#[cfg(windows)]
#[test]
fn windows_frame_health_requires_a_mac_for_the_build_only() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    frame_health_app(dir, "core");
    let build = mobile(dir, "build ios --profile Direct", false);
    assert_eq!(build["findings"][0]["id"], "build.host-unavailable");
    let plan = mobile(dir, "build ios --profile Direct --plan", false);
    assert_eq!(plan["exit_code"], 0, "{plan}");
    assert_eq!(plan["result"]["state"], "blocked");
    assert_eq!(
        plan["result"]["blockers"][0],
        build["findings"][0]["message"]
    );

    fs::write(dir.join("app.contract"), "component").unwrap();
    let invalid = mobile(dir, "build ios --plan", false);
    assert_eq!(invalid["exit_code"], 1, "{invalid}");
}

#[test]
fn frame_health_selects_a_standalone_link_only_for_core() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    for mode in ["core", "off"] {
        frame_health_app(dir, mode);
        let build = exact_cli::run(
            &["build", "ios", "--plan", "--sdk", "simulator"].map(String::from),
            dir,
        );
        assert!(build.findings.is_empty(), "{:?}", build.findings);
        assert_eq!(build.result["stampable"], mode == "off");
        if mode == "core" {
            assert_eq!(build.result["build_mode"], "local-xcode");
            let dmg = mobile(dir, "build ios --sdk simulator --dmg", false);
            assert_eq!(dmg["exit_code"], 1, "{dmg}");
            assert_eq!(
                dmg["findings"][0]["fixes"][0]["action"]["argv"],
                dmg["receipt"]["argv"]
            );
            for command in [
                "check --strict",
                "check ios --host-pack pack",
                "check ios --release --profile app-store",
                "build ios --release --profile app-store --plan",
                "build ios --release --profile app-drop --plan",
                #[cfg(not(windows))]
                "build ios --sdk device --sign-identity test --provisioning-profile test.mobileprovision",
            ] {
                let args = command.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
                let out = exact_cli::run(&args, dir);
                assert!(
                    out.findings
                        .iter()
                        .any(|f| f.message.contains("frame_health")
                            && f.message.contains("standalone iOS")
                            && f.message.contains("off")),
                    "{args:?}: {:?}",
                    out.findings
                );
            }
            let err =
                exact_apple_tool::build::resident::Resident::preflight("health", dir).unwrap_err();
            assert!(err.outcome().findings[0].message.contains("frame_health"));
        }
    }
}

#[test]
fn an_account_collection_needs_a_standalone_ios_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    for name in ["app.contract", "app.json"] {
        fs::copy(notes.join(name), dir.join(name)).unwrap();
    }
    let plan = |args: &str| mobile(dir, &format!("build ios --plan {args}"), false);
    for sdk in ["simulator", "device --unsigned"] {
        let build = plan(&format!("--sdk {sdk}"));
        assert_eq!(build["exit_code"], 0, "{build}");
        assert_eq!(build["result"]["build_mode"], "local-xcode");
        assert_eq!(build["findings"], serde_json::json!([]));
    }
    // A plain check also serves a store build, so it asks for no standalone link.
    let checked = mobile(dir, "check ios --sdk device", false);
    assert_eq!(checked["exit_code"], 0, "{checked}");
    // No prebuilt host links sign-in, so naming one is refused before a build.
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    for verb in ["check", "build"] {
        let args = format!("{verb} ios --host-pack pack --sdk simulator");
        let packed = mobile(dir, &args, false);
        assert_eq!(packed["exit_code"], 1, "{packed}");
        let message = packed["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("auth needs a standalone iOS"), "{message}");
    }

    // The app can carry a watch app, which gets no state from it.
    let manifest = fs::read_to_string(dir.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let watch = "component Wrist\n  view\n    text \"Notes\"\n";
    fs::write(dir.join("watch.contract"), watch).unwrap();
    manifest["watch"] = serde_json::json!({"source": "watch.contract", "component": "Wrist"});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let build = plan("--sdk simulator");
    assert_eq!(build["exit_code"], 0, "{build}");
    let mut synced = manifest.clone();
    synced["watch"]["sync"] = serde_json::json!({"state": ["selected"]});
    fs::write(dir.join("app.json"), synced.to_string()).unwrap();
    for refused in [mobile(dir, "check ios", false), plan("--sdk simulator")] {
        assert_eq!(refused["exit_code"], 1, "{refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("remove watch.sync"), "{message}");
    }
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();

    // Without its account partition the app is refused as `exact check ios` refuses it.
    let source = fs::read_to_string(dir.join("app.contract")).unwrap();
    let shared = source.replace("  partition account keep-sealed\n", "");
    assert_ne!(shared, source);
    fs::write(dir.join("app.contract"), shared).unwrap();
    let refused = plan("--sdk simulator");
    assert_eq!(refused["exit_code"], 1, "{refused}");
    let message = refused["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains("account"), "{message}");
}

#[test]
fn an_event_stream_needs_a_standalone_app_without_a_sign_in_or_a_world() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = r#"source updates() -> string:
  url "https://example.test/updates"
component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${count} ${value}`
"#;
    fs::write(dir.join("app.contract"), source).unwrap();
    let write = |key: &str, value: serde_json::Value| {
        let mut manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "event_streams": {"value": {"on_event": "record"}}
        });
        if !key.is_empty() {
            manifest[key] = value;
        }
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    };
    write("", serde_json::Value::Null);
    for command in [
        "check ios",
        "check macos",
        "build ios --plan --sdk simulator",
    ] {
        let run = mobile(dir, command, false);
        assert_eq!(run["exit_code"], 0, "{command}: {run}");
    }
    let refused = |command: &str, why: &str| {
        let run = mobile(dir, command, false);
        assert_eq!(run["exit_code"], 1, "{command}: {run}");
        assert!(
            run["findings"].to_string().contains(why),
            "{command}: {run}"
        );
    };
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    for verb in ["check", "build"] {
        let command = format!("{verb} ios --host-pack pack --sdk simulator");
        refused(&command, "event_streams needs a standalone iOS");
    }
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release/app.json");
    let notes: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(notes).unwrap()).unwrap();
    for (key, value) in [
        ("auth", notes["auth"].clone()),
        (
            "worlds",
            serde_json::json!({"world": "exact-game-plant-life"}),
        ),
    ] {
        write(key, value);
        for host in ["ios", "macos"] {
            refused(
                &format!("check {host}"),
                "event_streams needs a standalone app",
            );
        }
    }
}

#[test]
fn a_module_that_runs_at_launch_needs_a_standalone_ios_link() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures");
    let probe = fixtures.join("track-probe");
    for probe in [&probe, &fixtures.join("sleep-probe")] {
        for sdk in ["simulator", "device --unsigned"] {
            let build = mobile(probe, &format!("build ios --plan --sdk {sdk}"), false);
            assert_eq!(build["result"]["state"], "prepared", "{build}");
        }
        let checked = mobile(probe, "check ios --sdk device", false);
        assert_eq!(checked["exit_code"], 0, "{checked}");
    }
    let pack = TempDir::new().unwrap();
    make_host_pack(pack.path(), SdkTarget::Simulator);
    let args = format!(
        "build ios --host-pack {} --sdk simulator",
        pack.path().display()
    );
    let packed = mobile(&probe, &args, false);
    assert_eq!(packed["exit_code"], 1, "{packed}");
    let message = packed["findings"][0]["message"].as_str().unwrap();
    let expected = "app.launch needs a standalone iOS";
    assert!(message.contains(expected), "{message}");
}

#[test]
fn a_text_share_needs_a_standalone_ios_link_and_a_readable_parameter() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = dir.join("app.contract");
    let original = r#"routes nav:
  home "/"
  share "/share"
  box "/box/:id" render=build pages=["saved"]
  notfound
component App:
  view:
    main:
      text searchParam(top(nav), "score")
"#;
    fs::write(&source, original).unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.league", "name": "League"},
        "share_target": {"action": "/share", "method": "GET", "params": {"text": "score"}}
    });
    let run = |cmd: &str| {
        let args = cmd
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        exact_cli::run(&args, dir)
    };
    let refuses = |cmd: &str, remedy: &str| {
        let out = run(cmd);
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("share_target") && f.message.contains(remedy)),
            "{cmd}: {:?}",
            out.findings
        );
    };
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let cmd = "build ios --plan --sdk simulator";
    let out = run(cmd);
    assert_eq!(
        out.result["build_mode"], "local-xcode",
        "{:?}",
        out.findings
    );
    let release = run("build ios --release --unsigned --plan");
    assert!(release.result["entitlements"]
        .as_str()
        .unwrap()
        .contains("<string>group.org.example.league.share</string>"));
    refuses("check ios --host-pack pack", "standalone");
    for host in ["android", "macos", "windows", "linux"] {
        refuses(&format!("check {host}"), "Remove");
        refuses(&format!("build {host} --plan"), "Remove");
    }
    for profile in ["app-store", "app-drop"] {
        let release = run(&format!("build ios --release --profile {profile} --plan"));
        assert_eq!(release.result["state"], "blocked", "{:?}", release.findings);
        assert_eq!(release.result["profile"], profile);
    }
    assert!(run("check --strict").findings.is_empty());
    assert!(
        exact_apple_tool::build::resident::Resident::preflight("share", dir)
            .unwrap_err()
            .to_string()
            .contains("share_target")
    );
    let mut handled = manifest.clone();
    handled["share_target"]["handle"] = "submitShared".into();
    fs::write(dir.join("app.json"), handled.to_string()).unwrap();
    for command in ["check", "check --strict", "check ios", cmd, "check web"] {
        refuses(command, "share_target.handle");
    }
    refuses("build web", "share_target.handle");
    for host in ["android", "macos", "windows", "linux"] {
        refuses(&format!("check {host}"), "share_target.handle");
        refuses(&format!("build {host} --plan"), "share_target.handle");
    }
    fs::write(
        dir.join("share.ts"),
        "export function submitShared() {return false}",
    )
    .unwrap();
    assert_eq!(run(cmd).result["build_mode"], "local-xcode");
    refuses("check ios", "share.ts");
    refuses("check --strict", "share.ts");
    manifest["worlds"] = serde_json::json!({"world": "exact-game-plant-life"});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "worlds");
    }
    manifest.as_object_mut().unwrap().remove("worlds");
    fs::create_dir(dir.join("data")).unwrap();
    fs::write(dir.join("data/Cargo.toml"), "").unwrap();
    fs::write(
        &source,
        format!("{original}      canvas surface=rectangle(2) width=12 height=12\n"),
    )
    .unwrap();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "Canvas");
    }
    fs::write(source, original).unwrap();
    manifest["share_target"]["params"]["text"] = "unread".into();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "searchParam");
    }
    manifest["share_target"] =
        serde_json::json!({"action": "/box/missing", "params": {"text": "score"}});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    refuses("check ios", "action");
}

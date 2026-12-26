use super::*;
use std::fs;

#[test]
fn a_refused_session_overlay_never_publishes_the_valid_disk_source() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Preview","app":{"id":"test.preview","name":"Preview"}}"#,
    )
    .unwrap();
    let entry = app.join("app.contract");
    let good = "component App\n  view\n    text \"Ready\"\n";
    let bad = "component App\n  view\n    text missing\n";
    fs::write(&entry, good).unwrap();
    let options = Build {
        app,
        out: temp.path().join("site"),
        development: true,
        fragment: None,
    };
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(&entry, bad);
    let refused = build_in_session(&options, &mut session, Measure::RawOnly);
    assert_ne!(refused.exit_code, 0);
    assert!(!options.out.exists());
    fs::write(&entry, bad).unwrap();
    let fresh = build_unmeasured(&options);
    assert_eq!(
        serde_json::to_value(refused.findings).unwrap(),
        serde_json::to_value(fresh.findings).unwrap()
    );
    session.set_contract_overlay(&entry, good);
    let repaired = build_in_session(&options, &mut session, Measure::RawOnly);
    assert_eq!(repaired.exit_code, 0, "{:?}", repaired.findings);
    assert!(fs::read_to_string(options.out.join("index.html"))
        .unwrap()
        .contains("Ready"));
}

/// The publisher checks an arm a use's argument decides never shows
/// before the plan leaves it out.
#[test]
fn a_decided_arm_is_checked_before_the_plan_leaves_it_out() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Arms","app":{"id":"test.arms","name":"Arms"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "source answer() -> number:\n  url \"https://fixture.example/answer\"\ncomponent App\n  resource value = answer() as shape number else empty()\n  view\n    column\n      Button(loading=false)\ncomponent Button(loading: bool)\n  view\n    if loading:\n      column aria-controls=\"absent\":\n        text \"Hidden\"\n    else:\n      text \"go\"\n",
    )
    .unwrap();
    for development in [true, false] {
        let options = Build {
            app: app.clone(),
            out: temp.path().join("site"),
            development,
            fragment: None,
        };
        let refused = build_unmeasured(&options);
        assert!(
            refused
                .findings
                .iter()
                .any(|d| d.message.contains("absent")
                    && d.range.as_ref().is_some_and(|r| r.line == 11)),
            "{development}: {:?}",
            refused.findings
        );
        assert!(!options.out.exists());
    }
}

const HOOKS: [&str; 2] = ["__exactTest", "__exactSourceCall"];

/// Every byte of a publication, so a hook in any asset is found.
fn published(out: &Path) -> String {
    let mut text = String::new();
    let mut dirs = vec![out.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                text.push_str(&String::from_utf8_lossy(&fs::read(path).unwrap()));
            }
        }
    }
    text
}

/// A turn before the opening would start the work of `/`, whatever page the test opens.
#[test]
fn a_tested_page_takes_its_language_without_a_turn() {
    let source = "component App:\n  view:\n    text t(\"hi\")\n";
    let (_dir, request) = crate::regressions_tests::fixture(source);
    let strings = request.app.join("strings");
    fs::create_dir(&strings).unwrap();
    fs::write(strings.join("en.json"), r#"{"hi":"Hello"}"#).unwrap();
    fs::write(strings.join("fr.json"), r#"{"hi":"Bonjour"}"#).unwrap();
    let hooked = build_with_test_hooks(&request);
    assert_eq!(hooked.exit_code, 0, "{:?}", hooked.findings);
    let page = published(&request.out);
    assert!(page.contains("if(globalThis.__exactTest?.staging){s0=l;}else turn("));
}

/// The routes share what their code reaches; a test also reads a state that no code reads.
#[test]
fn a_tested_page_of_routes_exposes_a_state_that_nothing_reads() {
    let source = "routes nav:\n  home \"/\" render=build\n  help \"/help\" render=build\ncomponent App:\n  state opened = 0\n  state shown = 0\n  action open:\n    shown = shown + 1\n  view:\n    column:\n      if top(nav).name == \"home\":\n        button \"Open\" press=open\n        text `${shown}`\n      else:\n        text \"Help\"\n";
    let (_dir, request) = crate::regressions_tests::fixture(source);
    let hooked = build_with_test_hooks(&request);
    assert_eq!(hooked.exit_code, 0, "{:?}", hooked.findings);
    let page = published(&request.out);
    assert!(page.contains("[\"opened\"]:()=>"));
}

#[test]
fn test_hooks_reach_only_the_development_build_that_asks() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/web-fixture/data");
    for name in ["app.contract", "app.ts"] {
        fs::copy(fixture.join(name), app.join(name)).unwrap();
    }
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.exact.fixture.hooks","name":"Hooks"},"modules":["app-sources"]}"#,
    )
    .unwrap();
    let options = |out: &str, development| Build {
        app: app.clone(),
        out: temp.path().join(out),
        development,
        fragment: None,
    };
    let hooked = build_with_test_hooks(&options("hooked", true));
    assert_eq!(hooked.exit_code, 0, "{:?}", hooked.findings);
    let release = build_unmeasured(&options("release", false));
    assert_eq!(release.exit_code, 0, "{:?}", release.findings);
    let dev = build_unmeasured(&options("dev", true));
    assert_eq!(dev.exit_code, 0, "{:?}", dev.findings);
    for out in ["release", "dev"] {
        let text = published(&temp.path().join(out));
        for hook in HOOKS {
            assert!(!text.contains(hook), "{out} carries {hook}");
        }
    }
    let text = published(&temp.path().join("hooked"));
    for hook in HOOKS {
        assert!(text.contains(hook), "the hooked build lacks {hook}");
    }
    let refused = build_with_test_hooks(&options("refused", false));
    assert_eq!(refused.exit_code, 2, "a release build refuses the hooks");
    let mut fragment = options("refused", true);
    fragment.fragment = Some("left".into());
    assert_eq!(build_with_test_hooks(&fragment).exit_code, 2);
    assert!(!fragment.out.exists());
}

/// A stored page would hide the edits of a development session (LLP 1172.011 E13).
#[test]
fn only_a_build_to_publish_installs_the_offline_worker() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Field","app":{"id":"test.field","name":"Field"},"host":{"web":{"offline":true}}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App\n  view\n    text \"Ready\"\n",
    )
    .unwrap();
    let options = |out: &str| Build {
        app: app.clone(),
        out: temp.path().join(out),
        development: true,
        fragment: None,
    };
    let installs = |out: &str| {
        let site = temp.path().join(out);
        let page = fs::read_to_string(site.join("index.html")).unwrap();
        let worker = site.join(crate::offline::WORKER).exists();
        assert_eq!(page.contains("serviceWorker"), worker);
        worker
    };
    assert_eq!(build_unmeasured(&options("built")).exit_code, 0);
    assert!(installs("built"));
    let session = build_dev(&options("dev"), &mut DevSession::default());
    assert_eq!(session.exit_code, 0, "{:?}", session.findings);
    assert!(!installs("dev"));
}

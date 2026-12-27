use super::*;

#[test]
fn an_unattached_filter_does_not_borrow_a_valid_siblings_range() {
    let source = r#"component App:
  view:
    column:
      text "First" filter="blur(65px)"
      text "Second" filter="blur(2px)"
"#;
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    let (mut plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    plan.nodes.to_mut()[1].bindings.len = 0;
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let errors = ios::check_ios_plan(&plan, app.path(), false, true).unwrap_err();
    let [error] = errors.as_slice() else {
        panic!("{errors:?}")
    };
    assert_eq!(error.key.as_deref(), Some("value.style.filter"));
    let ctx = admit::AdmissionContext {
        plan: &plan,
        map: &map,
        cwd: app.path(),
        host: "ios",
    };
    let ranges = admit::refusal_ranges(&ctx, error.key.as_deref(), &error.sites().collect());
    assert!(ranges.is_empty(), "{ranges:?}");
}

#[test]
fn a_shared_filter_keeps_the_repair_on_the_supported_label() {
    use exact_plan::NodesId;
    let mut plan = contract::compile(
        r#"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter=(query.trim())
"#,
    )
    .unwrap();
    let label = NodesId(1);
    let bindings = plan.node(label).bindings;
    plan.nodes.to_mut()[0].bindings = bindings;
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let mut sites = admit::Sites::new();
    let mut missing = exact_core_link::ios_target()
        .admit_on(AdmissionHost::UIKit, &plan, |site, key| {
            sites.entry(key.into()).or_default().insert(site);
        })
        .unwrap()
        .missing;
    let key = "style-binding.computed";
    let AdmissionSite::Binding(id) = *sites[key].first().unwrap() else {
        panic!("{sites:?}");
    };
    let rejected = AdmissionSite::NodeBinding(NodesId(0), id);
    let supported = AdmissionSite::NodeBinding(label, id);
    assert_eq!(sites["value.style.filter"], [rejected].into());
    let mut refusals = Vec::new();
    admit::prefer_style_refusals(&plan, &mut missing, &mut sites, &mut refusals);
    assert_eq!(refusals.len(), 1);
    assert_eq!(refusals[0].sites().collect::<Vec<_>>(), [rejected]);
    assert!(!missing.contains_key("value.style.filter"));
    assert_eq!(missing[key], 1);
    assert_eq!(sites[key], [supported].into());
    let refusal = ios::IosAdmissionRefusal {
        key: Some("host.ios.node.0.style.filter".into()),
        nodes: vec![NodesId(0)],
        binding: Some(id),
        ..Default::default()
    };
    sites.remove("value.style.filter");
    for group in [vec![AdmissionSite::Binding(id)], vec![rejected, supported]] {
        missing.insert(key.into(), group.len());
        sites.insert(key.into(), group.into_iter().collect());
        let mut refusals = vec![refusal.clone()];
        admit::prefer_style_refusals(&plan, &mut missing, &mut sites, &mut refusals);
        assert_eq!(refusals, [refusal.clone()]);
        assert_eq!(missing[key], 1);
        assert_eq!(sites[key], [supported].into());
    }
}

#[test]
fn read_bounded_stdin_enforces_limit() {
    assert_eq!(read_bounded_stdin(&b"ok"[..], 2).unwrap(), "ok");
    let err = read_bounded_stdin(&b"too"[..], 2).expect_err("must reject oversized stdin");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn locale_admission_points_to_the_translation_calls_and_catalog_files() {
    let source = r#"use Caption from "./ui/caption.contract"
component App:
  view:
    column:
      text t("note")
      text "t is a translation function"
      Caption()
      Caption()
"#;
    let child = "component Caption:\n  view:\n    text t(\"save\")\n";
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir(root.join("ui")).unwrap();
    std::fs::create_dir(root.join("strings")).unwrap();
    std::fs::write(root.join("ui/caption.contract"), child).unwrap();
    std::fs::write(
        root.join("strings/en.json"),
        r#"{"note":"Note","save":"Save"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("strings/fr.json"),
        r#"{"note":"Note","save":"Enregistrer"}"#,
    )
    .unwrap();

    // Preview admits translations. Supply the refusals directly to test their locations.
    let check = |entry: &str, calls: &[(&str, usize, usize)]| {
        let path = root.join("app.contract");
        let mut session = contract::CompileSession::new();
        session.set_contract_overlay(&path, entry);
        let Ordinary(plan, map) = session.compile_path_ported(&path).unwrap() else {
            panic!("expected a plan without a collection");
        };
        let ctx = admit::AdmissionContext {
            plan: &plan,
            map: &map,
            cwd: root,
            host: "test",
        };
        let missing = ["stdlib.t", "table.texts", "header.locale", "table.locales"]
            .map(|key| (key.to_string(), 1))
            .into();
        let mut findings = Vec::new();
        admit::push_admission_missing(
            &ctx,
            &missing,
            &admit::Sites::new(),
            |_, _, _| None,
            &mut findings,
        );
        let sites = |key: &str| {
            let finding = findings
                .iter()
                .find(|d| d.actual.as_deref() == Some(key))
                .unwrap();
            finding
                .range
                .iter()
                .chain(finding.related.iter().map(|r| &r.range))
                .map(|r| (r.file.as_str(), r.line, r.column))
                .collect::<Vec<_>>()
        };
        for key in ["stdlib.t", "table.texts"] {
            assert_eq!(sites(key), calls, "{key}");
        }
        for key in ["header.locale", "table.locales"] {
            assert_eq!(
                sites(key),
                [("strings/en.json", 1, 1), ("strings/fr.json", 1, 1)],
                "{key}"
            );
        }
    };
    check(
        source,
        &[("app.contract", 5, 12), ("ui/caption.contract", 3, 10)],
    );
    check("component App:\n  view:\n    text \"Hello\"\n", &[]);
}

#[test]
fn a_watch_app_needs_a_source_build_and_a_profile_of_its_own() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"},
            "watch": {"source": "watch.contract", "component": "Workout"}}"#,
    );
    write("app.contract", "component Gym\n  view\n    text \"Gym\"\n");
    let entry = |view: &str| {
        let text = format!("component Workout\n  view\n    {view}\n");
        write("watch.contract", &text);
    };
    let run = |cmd: &str| {
        let args: Vec<_> = cmd.split_whitespace().map(str::to_string).collect();
        crate::run(&args, app.path())
    };
    entry("text \"Set 1\"");
    assert!(run("check ios --strict").findings.is_empty());
    let plan = run("build ios --plan --sdk simulator");
    assert_eq!(plan.result["build_mode"], "local-xcode", "{plan:?}");
    for (cmd, said) in [
        ("check ios --host-pack pack", "an Exact checkout"),
        (
            "build ios --sdk device --sign-identity me --provisioning-profile gym",
            "`org.example.gym.watchkitapp` needs its own provisioning profile",
        ),
    ] {
        let findings = run(cmd).findings;
        let named = findings.iter().any(|f| f.message.contains(said));
        assert!(named, "{cmd}: {findings:?}");
    }
    entry("progress value=1 max=2");
    assert!(run("check web").findings.is_empty());
    let findings = run("check ios").findings;
    let range = findings[0].range.as_ref().unwrap();
    assert_eq!((range.file.as_str(), range.line), ("watch.contract", 3));
    write(
        "watch.contract",
        "component Rest\n  view\n    text \"Rest\"\n",
    );
    let findings = run("check ios").findings;
    assert!(
        matches!(&findings[..], [one] if one.message.contains("not the first component")),
        "{findings:?}"
    );
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"},
            "background_tasks": [{"id": "refresh", "kind": "refresh", "handler": "refresh"}],
            "watch": {"source": "watch.contract", "component": "Rest", "sync": {"state": ["plan"]}}}"#,
    );
    let findings = run("check ios").findings;
    let named = |f: &Diagnostic| f.message.contains("both background_tasks and watch.sync");
    assert!(findings.iter().any(named), "{findings:?}");
}

const REST: &str = r#"component Rest
  props
    set: string
  view
    view slot="lockScreen"
      text set
    view slot="compactLeading"
      text set
    view slot="compactTrailing"
      text set
    view slot="minimal"
      text set
    view slot="expanded"
      view slot="leading"
        text set
      view slot="trailing"
        text set
      view slot="center"
        text set
      view slot="bottom"
        text set
"#;

#[test]
fn an_empty_widget_bundle_is_refused_by_the_check() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"}, "host": {"ios": {"widgetBundle": "ios"}}}"#,
    );
    write("app.contract", "component Gym\n  view\n    text \"Gym\"\n");
    let args = ["check", "ios"].map(str::to_string);
    let findings = crate::run(&args, app.path()).findings;
    assert!(
        matches!(&findings[..], [one] if one.message.contains("`ios`, which holds no Swift file")),
        "{findings:?}"
    );
}

#[test]
fn a_widget_is_checked_for_the_iphone_and_other_hosts_name_the_build_that_has_it() {
    let app = tempfile::TempDir::new().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app": {"id": "org.example.gym", "name": "Gym"},
            "widgets": [{"kind": "next", "component": "Next", "props": "NextProps", "refresh": "next",
                "families": ["systemSmall"], "preview": {"set": "Set 1"}}]}"#,
    );
    let source = |next: &str, view: &str| {
        let text = format!(
            "type NextProps = {{ set: string }}\ntype Entry = {{ date: number, props: NextProps }}\ncomponent Gym\n  state set = \"Set 1\"\n  {next}\n  view\n    text set\ncomponent Next\n  props\n    set: string\n  view\n    {view}\n"
        );
        write("app.contract", &text);
    };
    let run = |cmd: &str| {
        let args: Vec<_> = cmd.split_whitespace().map(str::to_string).collect();
        crate::run(&args, app.path()).findings
    };
    let next = "derive next = [Entry(date=0, props=NextProps(set=set))]";
    source(next, "text set");
    let findings = run("check ios --strict");
    assert!(findings.is_empty(), "{findings:?}");
    for (cmd, said) in [
        (
            "check android",
            "no effect on android. An iPhone app has them: run `exact build ios`",
        ),
        (
            "check web",
            "no effect on web. An iPhone app has them: run `exact build ios`",
        ),
        (
            "build ios --sdk device --sign-identity me --provisioning-profile gym",
            "widgets needs a standalone iOS development build",
        ),
    ] {
        let findings = run(cmd);
        let named = findings.iter().any(|f| f.message.contains(said));
        assert!(named, "{cmd}: {findings:?}");
    }
    for (next, said) in [
        ("derive other = 1", "it shows only the app's name"),
        (
            "derive next = set",
            "`{ date: number, props: NextProps }[]`",
        ),
    ] {
        source(next, "text set");
        let findings = run("check ios");
        assert!(
            matches!(&findings[..], [one] if one.message.contains(said)),
            "{next}: {findings:?}"
        );
    }
    // These two products link another session, which saves nothing.
    let warned = |collection| {
        let manifest = contract::Manifest::read(app.path()).unwrap();
        let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
        let findings = widgets(app.path(), &manifest, &plan, collection).unwrap();
        findings.into_iter().map(|f| f.message).collect::<String>()
    };
    source(next, "text set");
    assert_eq!(warned(false), "");
    assert!(warned(true).contains("An app with a collection"));
    std::fs::create_dir(app.path().join("data")).unwrap();
    write("data/Cargo.toml", "");
    assert_eq!(warned(false), "");
    let text = std::fs::read_to_string(app.path().join("app.contract")).unwrap();
    let canvas = text.replacen(
        "    text set\n",
        "    canvas surface=tile width=40 height=40\n",
        1,
    );
    write("app.contract", &canvas);
    assert!(warned(false).contains("An app with canvas drawers"));
    // An activity needs the same build, and takes the extension's rules.
    let activity = r#"{"app": {"id": "org.example.gym", "name": "Gym"},
        "live_activities": [{"kind": "rest", "component": "Rest", "state": "NextProps",
            "preview": {"set": "Set 1"}}]}"#;
    let widgets_json = std::fs::read_to_string(app.path().join("app.json")).unwrap();
    write("app.json", activity);
    write("app.contract", &(text + REST));
    let findings = run("check ios --strict");
    assert!(findings.is_empty(), "{findings:?}");
    assert!(warned(true).contains("live activity rest: an iPhone app with a collection"));
    let findings = run("build ios --sdk device --sign-identity me --provisioning-profile gym");
    let said = "live_activities needs a standalone iOS development build";
    assert!(
        findings.iter().any(|f| f.message.contains(said)),
        "{findings:?}"
    );
    write("app.json", &widgets_json);
    source(next, "video \"set.mp4\"");
    let findings = run("check ios");
    let range = findings[0].range.as_ref().unwrap();
    assert_eq!(
        (range.file.as_str(), range.line),
        ("app.contract", 12),
        "{findings:?}"
    );
}

#[test]
fn region_repairs_distinguish_leaf_parents_from_paragraph_runs() {
    use exact_schema::NodeType::*;
    let source = r#"component App:
  state on = true
  view:
    column:
      if on:
        text "Fine"
      view:
        if on:
          image "https://example.com/image.png"
"#;
    let app = tempfile::tempdir().unwrap();
    let path = app.path().join("app.contract");
    let (mut plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    // Source checking normally rejects children of a leaf before admission.
    let parent = plan.regions.iter().last().unwrap().parent.unwrap();
    let repairs = [TextInput, Image, Head, Text].map(|kind| {
        plan.nodes.to_mut()[parent.0 as usize].node_type = kind as u8;
        let mut sites = admit::Sites::new();
        let missing = exact_core_link::ios_target()
            .admit_on(AdmissionHost::UIKit, &plan, |site, key| {
                sites.entry(key.into()).or_default().insert(site);
            })
            .unwrap()
            .missing;
        // Template admission can return only the key. Its common parent also holds a valid region.
        if kind == Head {
            sites.remove("regions.container");
        }
        let ctx = admit::AdmissionContext {
            plan: &plan,
            map: &map,
            cwd: app.path(),
            host: "ios",
        };
        let mut findings = Vec::new();
        admit::push_admission_missing(&ctx, &missing, &sites, |_, _, _| None, &mut findings);
        let issue = findings
            .iter()
            .find(|f| f.actual.as_deref() == Some("regions.container"))
            .unwrap_or_else(|| panic!("{kind:?} {findings:?}"));
        let hint = issue.expected.as_deref().unwrap();
        assert!(
            hint.contains("column") && issue.related.is_empty(),
            "{issue:?}"
        );
        (
            issue.range.as_ref().unwrap().line,
            hint.contains("paragraph"),
        )
    });
    assert_eq!(repairs, [(8, false), (8, false), (8, false), (9, true)]);
}

/// A collection's session hears the person's languages on Linux, and on a Mac unless it signs in.
#[test]
fn a_translated_collection_is_warned_where_it_cannot_follow_the_person() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes");
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    std::fs::create_dir(app.path().join("strings")).unwrap();
    let said = |host: &str| {
        let args = ["check".to_string(), host.to_string()];
        let out = crate::run(&args, app.path());
        assert_eq!(out.result["ok"], true, "{host}: {:?}", out.findings);
        let findings = out.findings.into_iter().map(|f| {
            let file = f.range.map(|range| range.file).unwrap_or_default();
            format!("{file}: {}", f.message)
        });
        findings.collect::<Vec<_>>().join("\n")
    };
    // Each sample with the hosts that open it, and whether they warn about the second table.
    for (sample, hosts) in [
        ("fixtures/local", &[("macos", false), ("linux", false)][..]),
        (
            "release",
            &[("ios", true), ("macos", true), ("linux", false)],
        ),
    ] {
        let read = |name: &str| std::fs::read_to_string(samples.join(sample).join(name)).unwrap();
        let source = read("app.contract");
        let title = |text: &str| {
            let (before, view) = source.split_once("  view:\n    column gap=8:\n").unwrap();
            format!("{before}{text}  view:\n    column gap=8:\n      text t(\"title\")\n{view}")
        };
        write("app.json", &read("app.json"));
        write("app.contract", &title(""));
        write("strings/en.json", r#"{"title":"Notes"}"#);
        write("strings/de.json", r#"{"title":"Notizen"}"#);
        for (host, warned) in hosts {
            let findings = said(host);
            if *warned {
                assert!(findings.starts_with("strings/"), "{sample}: {findings}");
                assert!(findings.contains("`setLocale` works there"), "{findings}");
                // The warning names a file that exists wherever the check runs.
                let parent = app.path().parent().unwrap();
                let path = app.path().join("app.contract").display().to_string();
                let out = crate::run(&["check".into(), host.to_string(), path], parent);
                let file = &out.findings[0].range.as_ref().unwrap().file;
                assert!(parent.join(file).is_file(), "{file}");
            } else {
                assert_eq!(findings, "", "{sample} on {host}");
            }
        }
        let picker = title("  action german:\n    setLocale(\"de\")\n");
        let button = "      button \"Deutsch\" press=german\n";
        let heading = "      text t(\"title\")\n";
        write(
            "app.contract",
            &picker.replacen(heading, &format!("{heading}{button}"), 1),
        );
        for (host, _) in hosts {
            assert_eq!(said(host), "", "{sample} with a picker on {host}");
        }
        write("app.contract", &title(""));
        std::fs::remove_file(app.path().join("strings/de.json")).unwrap();
        for (host, _) in hosts {
            assert_eq!(said(host), "", "{sample} with one table on {host}");
        }
    }
}

/// Whether `exact check <host>` warns about `key` of this `app.json`, or without one.
fn warns(host: &str, key: &str, manifest: Option<Value>) -> bool {
    let app = tempfile::tempdir().unwrap();
    let source = "component App:\n  state units = \"metric\" persist\n  action flip:\n    units = \"imperial\"\n  view:\n    button units press=flip\n";
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    if let Some(manifest) = manifest {
        std::fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    }
    let argv = ["check", host].map(String::from);
    let (op, request) = crate::parse::parse(&crate::grammar(), &argv, app.path()).unwrap();
    let mut findings = (op.handler)(&request).findings.into_iter();
    findings.any(|d| d.actual.as_deref() == Some(key))
}

#[test]
fn a_saved_state_without_an_app_id_is_named_on_macos() {
    let manifest = json!({"app": {"id": "org.example.units", "name": "Units"}});
    assert!(warns("macos", "app.id", None));
    assert!(!warns("macos", "app.id", Some(manifest)));
}

#[test]
fn an_icon_that_ios_does_not_take_is_named() {
    let app = json!({"id": "org.example.units", "name": "Units"});
    let warns = |icons: Value| warns("ios", "icons", Some(json!({"app": app, "icons": icons})));
    let sized = json!({"src": "icon.png", "sizes": "1024x1024"});
    assert!(warns(json!([{"src": "icon.png"}])));
    assert!(warns(json!([{"src": "icon.svg", "sizes": "1024x1024"}])));
    // A picture that cannot be read is the build's to refuse.
    assert!(!warns(json!([{"src": "icon.svg"}, sized])));
    assert!(!warns(json!([])));
}

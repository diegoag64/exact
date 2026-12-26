use super::*;

#[test]
fn an_app_links_only_the_clipboard_calls_that_it_makes() {
    let fixture = root().join("modules/packages/clipboard/tests/paste");
    let source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    assert_eq!(source.matches("send pasted = readText()").count(), 2);
    let writes = source.replace("send pasted = readText()", "writeText(text=\"copied\")");
    let asks = format!(
        r#"use hasProbableWebURL from "{}"
component App:
  mutation linked as shape bool
  action menu:
    send linked = hasProbableWebURL()
  view:
    button "Import" press=menu
"#,
        local::clipboard::PACKAGE_ID
    );
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let compile = |source: &str, target: Target| {
        fs::write(&entry, source).unwrap();
        let compiled = contract::compile_path_ported_for_target(&entry, target.as_str()).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("expected an ordinary app")
        };
        plan
    };
    for target in [Target::Ios, Target::Macos] {
        let manifest = app.path().join("app.json");
        fs::copy(fixture.join("app.json"), &manifest).unwrap();
        let (writer, plan) = (compile(&writes, target), compile(&source, target));
        for plan in [&writer, &plan] {
            assert!(exact_core_plan::clipboard_writer_required(plan));
        }
        assert!(!resolve(&writer, app.path(), target).unwrap().selected());
        let packages = resolve(&plan, app.path(), target).unwrap();
        let [reader] = &packages.providers[..] else {
            panic!("expected one provider")
        };
        let files = |reader: &Provider| -> Vec<_> {
            let names = reader.sources.iter().map(|path| path.file_name().unwrap());
            names
                .map(|name| name.to_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(files(reader), ["Module.swift", "ReadText.swift"]);
        // The generated interface leaves the writes to the host.
        assert!(reader.bindings.contains("readText") && !reader.bindings.contains("writeText"));

        let detector = resolve(&compile(&asks, target), app.path(), target).unwrap();
        let [detector] = &detector.providers[..] else {
            panic!("expected one provider")
        };
        assert_eq!(files(detector), ["Module.swift", "WebURL.swift"]);
        assert!(!detector.bindings.contains("readText"));

        let granted = fs::read_to_string(&manifest).unwrap();
        fs::write(&manifest, granted.replace(r#""clipboard.read", "#, "")).unwrap();
        assert!(resolve(&writer, app.path(), target).is_ok());
        let refusal = resolve(&plan, app.path(), target).err().unwrap();
        assert!(refusal.contains("clipboard.read"), "{refusal}");
    }
    // An app with collections has no Swift that answers a call.
    fs::copy(fixture.join("app.json"), app.path().join("app.json")).unwrap();
    let (writer, plan) = (compile(&writes, Target::Ios), compile(&source, Target::Ios));
    let refuses_the_read = |plan| {
        let refusals = crate::admit_ios_plan(plan, app.path(), true).unwrap_err();
        refusals.iter().any(|r| r.message.contains("readText"))
    };
    assert!(refuses_the_read(&plan) && !refuses_the_read(&writer));
}

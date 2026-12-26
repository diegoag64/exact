use super::*;

/// The bytecode of an `app.ts` that requests under these grants.
pub(in crate::native_views) fn module(grants: &[&str]) -> Vec<u8> {
    let source = "import { fetch } from \"exact:http\";\nfunction ask(url) { return fetch(url); }\nexport { ask };";
    let exports = source.rfind("export {").unwrap()..source.len();
    let ask = [("ask".into(), "ask".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(source, exports.clone(), &ask);
    let input = input.unwrap().with_http();
    let grants: Vec<String> = grants.iter().map(|line| line.to_string()).collect();
    exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(exports))
        .unwrap()
        .with_fetch_grants(&grants)
        .bytes
}

const PLAIN: [&str; 3] = [
    "net.fetch local-network",
    "net.fetch http://[fd00::7]:1400",
    "net.fetch http://127.0.0.1:4173",
];

#[test]
fn seeded_only_a_grant_that_reaches_a_local_address_opens_plain_http() {
    let tree = |attribute: &str| {
        format!("N: android=x\n  E: manifest (line=2)\n      E: application (line=5)\n{attribute}          E: activity (line=6)\n")
    };
    let named = "        A: http://schemas.android.com/apk/res/android:networkSecurityConfig(0x01010527)=@0x7f020000\n";
    let read = |text: String, grants: Option<&str>, attribute, file, all| {
        let module = grants.map(|line| module(&[line]));
        let entries = HashMap::from([(if file { FILE } else { "resources.arsc" }, &b""[..])]);
        verify(&tree(attribute), &entries, module.as_deref(), all, |_| {
            Ok(text)
        })
    };
    let check = |grants, attribute, file, all| read(dump(""), grants, attribute, file, all);
    for grant in PLAIN {
        check(Some(grant), named, true, false).unwrap();
        for (attribute, file) in [("", false), (named, false), ("", true)] {
            let why = check(Some(grant), attribute, file, false).unwrap_err();
            assert!(why.contains("lacks res/xml"), "{grant}: {why}");
        }
        // Local development permits all plain HTTP, which a configuration would take back.
        check(Some(grant), "", false, true).unwrap();
        check(Some(grant), named, true, true).unwrap_err();
    }
    let others = [
        "net.fetch https://api.example.com",
        "net.fetch https://[fd00::7]",
        "net.fetch http://example.com",
        "net.fetch http:",
        // A name without the address that it leads to.
        "net.fetch http://localhost:4173",
    ];
    for grant in others.map(Some).into_iter().chain([None]) {
        check(grant, "", false, false).unwrap();
        for (attribute, file) in [(named, true), (named, false), ("", true)] {
            let why = check(grant, attribute, file, false).unwrap_err();
            assert!(why.contains("does not need"), "{grant:?}: {why}");
        }
    }
    // Another file under the same name, such as one that opens every host.
    for more in [
        "    E: base-config (line=1)\n      A: cleartextTrafficPermitted=true\n",
        "        E: domain (line=1)\n            T: 'example.com'\n",
    ] {
        let why = read(dump(more), Some(PLAIN[0]), named, true, false).unwrap_err();
        assert!(why.contains("is not the one that Exact writes"), "{why}");
    }
}

/// The configuration as `aapt2 dump xmltree` prints it, with more lines at its end.
fn dump(more: &str) -> String {
    format!(
        "E: network-security-config (line=1)
    E: domain-config (line=1)
      A: cleartextTrafficPermitted=true
        E: domain (line=1)
          A: includeSubdomains=true
            T: '{NAME}'
{more}"
    )
}

#[test]
fn an_app_that_calls_nothing_in_its_script_keeps_plain_http_closed() {
    let module = module(&PLAIN);
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.quiet","name":"Quiet"}}"#,
    )
    .unwrap();
    let compiled = contract::compile("component App:\n  view:\n    text \"Quiet\"\n").unwrap();
    let out = folder.path().join("out");
    super::super::stage_hybrid(&compiled, folder.path(), &out, Some(&module)).unwrap();
    assert!(!out.exists());
}

#[test]
fn the_client_sends_plain_http_under_the_name_that_the_configuration_opens() {
    let client = include_str!("../../../../hybrid/app/src/main/java/exact/android/ibex/AppHttp.kt");
    assert!(client.contains(&format!("const val PLAIN_HTTP = \"{NAME}\"")));
    let folder = tempfile::tempdir().unwrap();
    let manifest = stage(
        folder.path(),
        "<manifest><application android:label=\"a\"/></manifest>",
    );
    let named = "<application android:networkSecurityConfig=\"@xml/exact_network\" android:label";
    assert!(manifest.unwrap().contains(named));
    let written = std::fs::read_to_string(folder.path().join("xml/exact_network.xml")).unwrap();
    let config = roxmltree::Document::parse(&written).unwrap();
    let opened: Vec<_> = config
        .descendants()
        .filter(|node| node.attribute("cleartextTrafficPermitted") == Some("true"))
        .collect();
    assert_eq!(opened.len(), 1, "{written}");
    assert!(opened[0].has_tag_name("domain-config"));
    let names = opened[0].descendants().filter(|node| node.is_text());
    assert_eq!(names.map(|n| n.text().unwrap()).collect::<Vec<_>>(), [NAME]);
}

//! A check that names a host says a warning of one host only for that host. A check that names
//! none says it for the hosts under `host` in `app.json`.

const APP: &str = r#"component App:
  state remember = false
  state screen = "one"
  action check(checked: bool):
    remember = checked
  action back:
    screen = "one"
  view:
    column navigationKey="root" navigationBack="close":
      column navigationKey=screen:
        header:
          text "Settings" role="heading"
          text "Account" role="heading"
        input type="checkbox" switch accent-color="-exact-system-green" checked=remember change=check aria-label="Remember"
        image "symbol:sf/bird" alt="Bird"
        text "Note" text-wrap="balance"
        button "Back" id="close" press=back
"#;

/// The same app with an arm for one host, which a check compiles for no host first.
fn compared() -> String {
    let page = "type Page = { platform: string }\ncomponent App:\n  resource page = exactPage() as shape Page\n";
    APP.replace("component App:\n", page).replace(
        "        text \"Note\"",
        "        if page.platform == \"web\":\n          text \"Web\"\n        text \"Note\"",
    )
}

/// The warnings of a check, without the advice that is the same for each host.
fn said(source: &str, ships: &str, host: Option<&str>) -> Vec<String> {
    let name = format!("exact-named-host-{}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app.contract");
    let manifest =
        format!(r#"{{"app":{{"id":"org.example.hosts","name":"Hosts"}},"host":{{{ships}}}}}"#);
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    std::fs::write(&path, source).unwrap();
    let mut session = contract::CompileSession::new();
    let mut report = session.check_path_source_for_target(&path, source, host);
    assert!(report.ok, "{:?}", report.diagnostics);
    if host.is_some() {
        let admitted = session.check_target(&path, host, &mut Default::default());
        assert!(admitted.is_ok(), "{:?}", admitted.err());
    }
    session.add_target_warnings(&path, &mut report);
    std::fs::remove_dir_all(dir).unwrap();
    let mut ids: Vec<_> = report.diagnostics.into_iter().map(|d| d.error.id).collect();
    ids.sort();
    ids
}

/// The hosts that play a file themselves refuse a player with several, but not in a file or an arm
/// that they never load.
#[test]
fn only_the_web_takes_several_files_for_one_player() {
    const CLIP: &str = "component Clip:\n  view:\n    video:\n      source \"assets/a.webm\"\n";
    let dir = std::env::temp_dir().join(format!("exact-clip-sources-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("app.contract");
    let check = |host| {
        let mut session = contract::CompileSession::new();
        let refused = session.check_target(&app, Some(host), &mut Default::default());
        refused.err().map(|errors| errors[0].message.clone())
    };
    let manifest = r#"{"app":{"id":"org.example.clip","name":"Clip"},"host":{"web":{},"ios":{}}}"#;
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    std::fs::write(&app, CLIP).unwrap();
    assert_eq!(check("web"), None);
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let message = check(host).unwrap();
        let want = format!("For {host}, give the `video` one `src`");
        assert!(message.contains(&want), "{message}");
    }
    let whole =
        "use Clip from \"./clip.contract\" by platform\ncomponent App:\n  view:\n    Clip()\n";
    std::fs::write(&app, whole).unwrap();
    std::fs::write(dir.join("clip.contract"), CLIP).unwrap();
    std::fs::write(
        dir.join("clip.ios.contract"),
        "component Clip:\n  view:\n    video \"assets/a.mov\"\n",
    )
    .unwrap();
    assert_eq!((check("web"), check("ios")), (None, None));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_warning_of_one_host_is_said_for_that_host() {
    let all = r#""ios":{},"macos":{},"web":{},"android":{}"#;
    let (ios, symbol) = (
        ["lower-back-twice", "lower-header-no-bar"],
        "lower-symbol-platform",
    );
    for source in [APP.to_owned(), compared()] {
        let declared = said(&source, all, None);
        assert_eq!(
            declared,
            ["forma-unreachable", ios[0], ios[1], symbol].map(String::from)
        );
        assert_eq!(said(&source, all, Some("ios")), ios);
        assert_eq!(said(&source, all, Some("macos")), ["forma-unreachable"]);
        assert_eq!(said(&source, all, Some("web")), [symbol]);
        assert_eq!(said(&source, all, Some("android")), [symbol]);
        assert_eq!(said(&source, r#""macos":{}"#, None), ["forma-unreachable"]);
        assert_eq!(said(&source, r#""web":{}"#, None), [symbol]);
    }
}

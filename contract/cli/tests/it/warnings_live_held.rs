//! `lower-live-held`: more live reads at once than a native app has a server hold
//! (LLP 1016.004 D8).

const APP: &str = r#"api desk:
  url "https://desk.example"
  source chores() -> string:
    get "/chores"
    live
  source notes(room: string) -> string:
    get "/notes/{room}"
    live
  source people() -> string:
    get "/people"
    live
  source rules() -> string:
    get "/rules"
source elsewhere() -> string:
  url "https://other.example/news"
  live
component App:
  state room = ""
  state tab = "notes"
  resource work = desk.chores() when room != ""
  resource said = desk.notes(room) when room != "" && tab == "notes"
  resource staff = desk.people() when room != ""
  resource read = desk.rules()
  view:
    column:
      text work
      text said
      text staff
      text read
"#;

fn warned(source: &str, host: Option<&str>) -> Vec<String> {
    let path = std::path::Path::new("app.contract");
    let report = contract::CompileSession::new().check_path_source_for_target(path, source, host);
    assert!(report.ok, "{:?}", report.diagnostics);
    let found = report.diagnostics.into_iter().map(|d| d.error);
    let found = found.filter(|e| e.id == "lower-live-held");
    found.map(|e| e.message).collect()
}

#[test]
fn a_third_live_read_of_one_server_is_named_for_a_native_app() {
    for host in ["ios", "macos", "android"] {
        let found = warned(APP, Some(host));
        let [message] = found.as_slice() else {
            panic!("{host}: {found:?}")
        };
        assert!(
            message.starts_with("`work`, `said` and `staff` are `live`"),
            "{message}"
        );
    }
    for host in [None, Some("web"), Some("linux"), Some("windows")] {
        assert!(warned(APP, host).is_empty(), "{host:?}");
    }
}

#[test]
fn live_reads_that_may_not_be_held_together_are_quiet() {
    for (from, to) in [
        // Two are held.
        ("    get \"/people\"\n    live\n", "    get \"/people\"\n"),
        // Never on one screen.
        (
            "people() when room != \"\"",
            "people() when room != \"\" && tab == \"staff\"",
        ),
        // Each server holds two.
        ("staff = desk.people()", "staff = elsewhere()"),
    ] {
        assert!(APP.contains(from), "{from}");
        assert_eq!(warned(&APP.replace(from, to), Some("ios")), [""; 0], "{to}");
    }
}

//! What `exact open` does with the TypeScript of an app.
use std::fs;

/// A package may write a computed key wherever our own carrier runs the app: in a session a
/// person drives as in a test (LLP 1192.001 D2).
#[test]
fn a_package_that_writes_computed_keys_runs_in_an_opened_session_and_a_test() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::create_dir_all(app.join("node_modules/tally")).unwrap();
    for (path, text) in [
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.tally","name":"Tally"}}"#,
        ),
        (
            "app.contract",
            r#"component App:
  mutation reply as shape string
  action start:
    send reply = run("tea")
  view:
    column:
      button("Count", press=start, testId="count")
      text (match reply { case some(r) => r, case none => "none" }) testId="reply"
"#,
        ),
        (
            "app.ts",
            r#"import { count } from "tally"
export function run(key: string): string {
  return key + ":" + count(key)
}
"#,
        ),
        (
            "node_modules/tally/package.json",
            r#"{"name":"tally","version":"1.0.0","type":"module","exports":"./index.ts"}"#,
        ),
        (
            "node_modules/tally/index.ts",
            r#"const seen: Record<string, number> = {}
export function count(key: string): number {
  seen[key] = (seen[key] ?? 0) + 1
  return seen[key]
}
"#,
        ),
        (
            "app.test.contract",
            r#"test "counts":
  tap "count"
  clock data
  expect state reply == "tea:1"
  tap "count"
  clock data
  expect state reply == "tea:1"
  expect no failures
"#,
        ),
    ] {
        fs::write(app.join(path), text).unwrap();
    }
    let exact = |args: &[&str]| -> serde_json::Value {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_exact"));
        let output = command.current_dir(app).args(args).arg("--json").output();
        serde_json::from_slice(&output.unwrap().stdout).unwrap()
    };
    let tested = exact(&["test"]);
    let opened = exact(&["open", "/"]);
    if exact_js_ts_build::Tools::resolve().is_err() {
        for said in [tested, opened] {
            let message = said["findings"][0]["message"].as_str().unwrap();
            assert!(message.contains("EXACT_TS_TOOLS_DIR"), "{said}");
        }
        return;
    }
    // Each call starts the module afresh, so its count never passes one.
    let presses = [(); 2].map(|()| (exact(&["press", "count"]), exact(&["show", "reply"])));
    exact(&["close"]);
    assert_eq!(tested["verdict"], "pass", "{tested}");
    assert_eq!(opened["verdict"], "pass", "{opened}");
    for (pressed, shown) in presses {
        assert_eq!(pressed["verdict"], "pass", "{pressed}");
        assert!(shown.to_string().contains("tea:1"), "{shown}");
    }
}

/// `exact open` has no store for the import, so its build refuses it, as each host's does.
#[test]
fn an_opened_session_refuses_kept_secrets_when_it_builds() {
    let tmp = tempfile::tempdir().unwrap();
    for (path, text) in [
        (
            "app.contract",
            r#"component App:
  mutation reply as shape number
  action start:
    send reply = load()
  view:
    button("Load", press=start)
"#,
        ),
        (
            "app.ts",
            r#"import { read } from "exact:secrets"
export const grants = "secret.keep totp.entries"
export async function load(): Promise<number> {
  return ((await read("totp.entries")) ?? "").length
}
"#,
        ),
    ] {
        fs::write(tmp.path().join(path), text).unwrap();
    }
    let exact = |args: &[&str]| {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_exact"));
        command.current_dir(tmp.path()).args(args).output().unwrap()
    };
    let open = exact(&["open", "/", "--json"]);
    exact(&["close"]);
    let said: serde_json::Value = serde_json::from_slice(&open.stdout).unwrap();
    assert!(!open.status.success(), "{said}");
    let expected = match exact_js_ts_build::Tools::resolve() {
        Ok(_) => "This host cannot load `exact:secrets`",
        Err(_) => "EXACT_TS_TOOLS_DIR",
    };
    let message = said["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains(expected), "{said}");
}

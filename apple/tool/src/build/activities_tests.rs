use super::super::core_product::{registered_product, Own};
use super::*;

const APP: &str = r#"type PushStart = { kind: string, generation: string, shape: string }
type Facts = { FIELDS }
type Fast = { left: number, note: string? }
component App:
  resource facts = exactActivities() as shape Facts
  view:
    text `${facts.READ}`
component FastActivity:
  props:
    left: number
    note: string?
  view:
    view slot="lockScreen":
      text `${left}`
    view slot="compactLeading":
      text `${left}`
    view slot="compactTrailing":
      text `${left}`
    view slot="minimal":
      text `${left}`
    view slot="expanded":
      view slot="leading":
        text `${left}`
      view slot="trailing":
        text `${left}`
      view slot="center":
        text `${left}`
      view slot="bottom":
        text `${left}`
"#;

/// The header, the registry and the keys of the app that reads the fields.
fn linked(fields: &str, read: &str, push: bool, worker: bool) -> (String, String, String) {
    let app = tempfile::tempdir().unwrap();
    let source = APP.replace("FIELDS", fields).replace("READ", read);
    std::fs::write(app.path().join("app.contract"), &source).unwrap();
    let entry = |kind: &str, push: bool| {
        json!({
            "kind": kind, "component": "FastActivity", "state": "Fast",
            "preview": {"left": 3, "note": null}, "push": push, "frequent": push,
        })
    };
    let json = json!({
        "app": {"id": "dev.exact.fast", "name": "Fast"},
        "live_activities": [entry("fast", push), entry("quiet", false)],
    });
    std::fs::write(app.path().join("app.json"), json.to_string()).unwrap();
    let manifest = contract::Manifest::read(app.path()).unwrap();
    let plan = contract::compile_path(&app.path().join("app.contract")).unwrap();
    let mut own = registered_product(&plan, Own::Core, false, false);
    let (mut header, mut registry) = (String::new(), String::new());
    let out = (&mut header, &mut registry);
    own.emit_activities(false, worker, app.path(), &manifest, out)
        .unwrap();
    let mut keys = exact_apple_stamp::plist::PlistOptions::default();
    own.apply_plist(&mut keys);
    let sdk = exact_apple_stamp::SdkTarget::Device;
    let grants = own
        .packages
        .ios_entitlements(&manifest, "dev.exact.fast", sdk, false, false);
    let keys = format!(
        "{} {:?} {}",
        keys.live_activities,
        keys.flags,
        grants.plist(false).contains("aps-environment")
    );
    (header, registry, keys)
}

const TOKEN: (&str, &str) = ("pushToStartToken: string?", "pushToStartToken ?? \"\"");

/// P9: only a plan that reads the token links ActivityKit, and only for an entry with `push`.
#[test]
fn an_app_that_reads_the_push_start_token_links_it_with_its_entries() {
    for worker in [false, true] {
        let (header, registry, keys) = linked(TOKEN.0, TOKEN.1, true, worker);
        let entry = if worker {
            "exact_worker_activities"
        } else {
            "exact_session_activities"
        };
        assert!(
            header.contains(entry) && registry.contains(entry),
            "{header}"
        );
        assert_eq!(registry.matches("import ActivityKit").count(), 1);
        assert_eq!(
            keys,
            "true {\"NSSupportsLiveActivitiesFrequentUpdates\"} true"
        );
        let line = registry
            .lines()
            .find(|l| l.contains("pushStartEntries ="))
            .unwrap();
        let text: String = serde_json::from_str(line.split_once(" = ").unwrap().1).unwrap();
        let entries: Vec<Value> = serde_json::from_str(&text).unwrap();
        let [entry] = &entries[..] else {
            panic!("only the entry with push starts by push: {text}")
        };
        assert_eq!(entry["kind"], "fast");
        for digest in ["generation", "shape"] {
            assert_eq!(entry[digest].as_str().unwrap().len(), 64, "{text}");
        }
    }
    for (fields, read, push) in [
        (TOKEN.0, TOKEN.1, false),
        ("frequentPushesEnabled: bool", "frequentPushesEnabled", true),
    ] {
        let (header, registry, keys) = linked(fields, read, push, false);
        assert_eq!((&*header, &*registry), ("", ""), "{fields} {push}");
        assert_eq!(keys, "false {} false");
    }
}

#[cfg(target_os = "macos")]
fn swift(sdk: &str, target: &str, mode: &[&str], file: &Path, source: &str) {
    std::fs::write(file, source).unwrap();
    let out = std::process::Command::new("xcrun")
        .args([
            "--sdk",
            sdk,
            "swiftc",
            "-parse-as-library",
            "-target",
            target,
        ])
        .args(["-swift-version", "5"])
        .args(mode)
        .arg(file)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_token_reader_compiles_for_the_oldest_ios() {
    let (_, registry, _) = linked(TOKEN.0, TOKEN.1, true, false);
    let app = r#"
import UIKit
final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  func take() {}
  func refuse(_ error: String) {}
  func sessionError() -> String { "" }
}
func exact_session_activities(
  _: UnsafeMutableRawPointer?, _: UnsafePointer<UInt8>?, _: Int
) -> Int32 { 0 }
"#;
    let dir = tempfile::tempdir().unwrap();
    swift(
        "iphonesimulator",
        "arm64-apple-ios16.0-simulator",
        &["-typecheck"],
        &dir.path().join("App.swift"),
        &(registry + app),
    );
}

/// The payload of `modules/BUILTINS.md`, read as ActivityKit reads it.
#[cfg(target_os = "macos")]
#[test]
fn a_push_starts_an_activity_only_in_the_state_shape_of_the_app() {
    let check = r#"
struct Start: Decodable {
  struct Aps: Decodable {
    var attributes: ExactActivityAttributes
    var state: ExactActivityAttributes.ContentState
    enum CodingKeys: String, CodingKey { case attributes, state = "content-state" }
  }
  var aps: Aps
}
@main struct Check {
  static func main() throws {
    let entries = [ExactActivityAttributes(kind: "fast", generation: "new", shape: "s2")]
    func read(_ kind: String, _ shape: String, _ content: String) throws -> ActivityJSON? {
      let text = """
        {"aps":{"timestamp":1767052800,"event":"start","attributes-type":"ExactActivityAttributes",
        "attributes":{"kind":"\(kind)","generation":"old","shape":"\(shape)"},
        "content-state":{"shape":"\(content)","state":{"left":16.5,"note":null,"days":["Mo"],"on":true}},
        "alert":{"title":"Fast started","body":""}}}
        """
      let start = try JSONDecoder().decode(Start.self, from: Data(text.utf8)).aps
      return start.attributes.state(start.state, entries: entries)
    }
    let state = ActivityJSON.object([
      "left": .number(16.5), "note": .null, "days": .array([.string("Mo")]), "on": .bool(true),
    ])
    guard try read("fast", "s2", "s2") == state else { fatalError("the state is lost") }
    for (kind, shape, content) in [("fast", "s1", "s1"), ("fast", "s2", "s1"), ("ride", "s2", "s2")] {
      guard try read(kind, shape, content) == nil else { fatalError("\(kind) \(shape) \(content)") }
    }
    let again = try JSONDecoder().decode(ActivityJSON.self, from: JSONEncoder().encode(state))
    guard again == state else { fatalError("the state changes when it is written") }
  }
}
"#;
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("check");
    let attributes = include_str!("../../../activities/Attributes.swift");
    swift(
        "macosx",
        "arm64-apple-macos13.0",
        &["-o", program.to_str().unwrap()],
        &dir.path().join("Check.swift"),
        &format!("{attributes}{check}"),
    );
    assert!(std::process::Command::new(program)
        .status()
        .unwrap()
        .success());
}

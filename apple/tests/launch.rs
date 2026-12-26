//! A module that ran at launch reaches the first window. A macOS `swiftc` runs the hook,
//! the module host and the window's own setup against stand-ins for the UIKit types.
#![cfg(target_os = "macos")]

mod screen;
use screen::compile_and_run;

const APP: &str = include_str!("../swift/App.swift");
const HOOK: &str = include_str!("../native-views/ModuleLaunch.swift");
const HOST: &str = include_str!("../native-views/NativeProviders.swift");

const UIKIT: &str = r#"
@MainActor class UIResponder: NSObject {}
class UIView: UIResponder {}
class UIViewController: UIResponder {}
final class SessionView: UIView {}
final class AppDelegate: UIResponder {}
@MainActor final class UIApplication {
  struct LaunchOptionsKey: Hashable {}
  static let shared = UIApplication()
  var delegate: AppDelegate?
}
@MainActor class ExactModuleContext {
  var isLive: (@Sendable () -> Bool)?
  weak var displayView: AnyObject?
  func close() {}
}
@MainActor class ExactModule {
  let context: ExactModuleContext
  required init(context: ExactModuleContext) { self.context = context }
  func destroy() {}
}
@MainActor class ExactNativeInstance {
  func command(_: String, args: [String: Any]) throws -> Any? { nil }
}
final class Recorder: ExactModule { var launches = 0 }
@MainActor func recorder(_ host: AppModuleHost?) -> Recorder? {
  host?.module(Recorder.self) as? Recorder
}
@MainActor func launchAppModules(_ host: AppModuleHost) { recorder(host)?.launches += 1 }
func installAppTransport(_: UIViewController, _: SessionView) {}
func installIbexCarrier(_: UIViewController, _: SessionView) {}
func followPage(_: UIViewController, _: SessionView) {}
func followActivities(_: SessionView) {}

@main struct Check {
  @MainActor static func main() {
    func check<T: Equatable>(_ got: T, _ wanted: T, line: UInt = #line) {
      guard got != wanted else { return }
      print("line \(line): got \(got), wanted \(wanted)")
      exit(1)
    }
    let app = UIApplication.shared
    let delegate = AppDelegate()
    app.delegate = delegate
    check(delegate.application(app, willFinishLaunchingWithOptions: nil), true)
    let launched = recorder(AppModuleHost.attached(to: delegate))
    check(launched?.launches, 1)
    let (screen, first, second) = (UIViewController(), SessionView(), SessionView())
    screen.mount(first)
    screen.mount(second)
    check(AppModuleHost.attached(to: delegate) == nil, true)
    check(recorder(AppModuleHost.attached(to: first)) === launched, true)
    check(AppModuleHost.attached(to: second) == nil, true)
  }
}
"#;

/// The part of `App.swift` that prepares a new session, and its default for an app without the hook.
fn window(app: &str) -> String {
    let (_, rest) = app
        .split_once("installAppTransport(self, session)\n")
        .unwrap();
    let (setup, _) = rest.split_once("#if !RESIDENT").unwrap();
    let default = (app.lines())
        .find(|line| line.contains("private func adoptLaunchedModules("))
        .unwrap();
    format!("extension UIViewController {{\n  func mount(_ session: SessionView) {{\n{setup}  }}\n}}\n{default}\n")
}

fn run(tag: &str, app: &str, hook: &str) -> std::process::Output {
    let app = format!("import Foundation\n{}{UIKIT}", window(app));
    let hook = hook.replacen("import UIKit", "import Foundation", 1);
    compile_and_run(
        tag,
        &[
            ("App.swift", &app),
            ("ModuleLaunch.swift", &hook),
            ("NativeProviders.swift", HOST),
        ],
        &["-parse-as-library"],
    )
}

#[test]
fn the_first_window_takes_the_module_that_ran_at_launch() {
    let output = run("launch", APP, HOOK);
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{log}");
}

#[test]
fn seeded_launches_are_refused() {
    let call = "adoptLaunchedModules(self, session)";
    let launch = "launchAppModules(AppModuleHost.owned(by: self))";
    assert_eq!(APP.matches(call).count(), 1);
    assert_eq!(HOOK.matches(launch).count(), 1);
    for (tag, app, hook) in [
        ("launch-kept", APP.replace(call, ""), HOOK.into()),
        ("launch-idle", APP.into(), HOOK.replace(launch, "")),
    ] {
        assert!(!run(tag, &app, &hook).status.success(), "{tag}");
    }
}

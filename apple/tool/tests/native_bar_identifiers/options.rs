use super::{ui, Simulator};
use exact_apple_tool::build::{self, Options};
use std::fs;

const MARKED: &str = include_str!("../navigation/bar_options.contract");

/// Run `check` against the fixture, and against the same app without `option`.
fn compare(
    device: &Simulator,
    name: &str,
    option: &str,
    check: &str,
) -> exact_apple_tool::Result<()> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let plain = MARKED.replace(option, "");
    assert_ne!(plain, MARKED, "{option}");
    for (marked, source) in [(false, plain.as_str()), (true, MARKED)] {
        let path = dir.path().join("bar-options.contract");
        fs::write(&path, source).map_err(|e| e.to_string())?;
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        let app = build::build_app_core_from(options, "bar-options", &path)?;
        device.install(&app)?;
        let test = format!(
            r#"import XCTest
final class Observe: XCTestCase {{
  let marked = {marked}
  @MainActor func {name}() {{
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "{}")
    app.launch()
{check}
  }}
}}"#,
            app.identifier
        );
        ui::run_xctest(device, name, &test)?;
    }
    Ok(())
}

/// A tap on Cancel leaves once, a completed edge swipe leaves once, and a cancelled swipe keeps
/// the draft. Without the option the bar shows UIKit's Back.
#[test]
#[ignore = "drives a linked release app on the iOS simulator"]
fn a_pushed_editor_shows_cancel_in_place_of_back() -> exact_apple_tool::Result<()> {
    let device = Simulator::named_for_automation(&format!("back-title-{}", std::process::id()))?;
    compare(
        &device,
        "testBackTitle",
        r#" navigationBackDisplay="text""#,
        r#"    let edit = app.buttons["Edit"]
    let cancel = app.navigationBars.buttons["Cancel"]
    let field = app.textViews["Sentence"]
    let swipe = { (distance: CGFloat, velocity: XCUIGestureVelocity) in
      let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.6))
        .withOffset(CGVector(dx: 2, dy: 0))
      edge.press(
        forDuration: 0.05, thenDragTo: edge.withOffset(CGVector(dx: distance, dy: 0)),
        withVelocity: velocity, thenHoldForDuration: distance < 100 ? 0.5 : 0)
    }
    // The editor is the third page, so leaving twice would show the first.
    let leftOnce = {
      XCTAssertTrue(app.navigationBars["shelf"].waitForExistence(timeout: 10), app.debugDescription)
      XCTAssertTrue(cancel.waitForNonExistence(timeout: 10), app.debugDescription)
      XCTAssertTrue(edit.isHittable, app.debugDescription)
    }
    XCTAssertTrue(app.buttons["Shelf"].waitForExistence(timeout: 20), app.debugDescription)
    app.buttons["Shelf"].tap()
    XCTAssertTrue(edit.waitForExistence(timeout: 10), app.debugDescription)
    edit.tap()
    XCTAssertTrue(field.waitForExistence(timeout: 10), app.debugDescription)
    guard marked else {
      XCTAssertFalse(cancel.exists, app.debugDescription)
      XCTAssertTrue(app.navigationBars.buttons.firstMatch.exists, app.debugDescription)
      return
    }
    XCTAssertTrue(cancel.waitForExistence(timeout: 10), app.debugDescription)
    XCTAssertEqual(app.navigationBars.buttons.count, 1, app.debugDescription)
    field.tap()
    field.typeText("A draft")
    swipe(80, .slow)
    XCTAssertTrue(cancel.waitForExistence(timeout: 10), app.debugDescription)
    XCTAssertEqual(field.value as? String, "A draft")
    cancel.tap()
    leftOnce()
    edit.tap()
    XCTAssertTrue(cancel.waitForExistence(timeout: 10), app.debugDescription)
    swipe(app.frame.width * 0.8, .default)
    leftOnce()"#,
    )
}

/// From iOS 27, UIKit keeps a search tab without a field among the others unless the app asks.
#[test]
#[ignore = "drives a linked release app on the iPhone Duo simulator"]
fn a_separate_search_tab_stands_apart_from_the_others() -> exact_apple_tool::Result<()> {
    let device = Simulator::duo(&format!("separate-tab-{}", std::process::id()))?;
    compare(
        &device,
        "testSeparateTab",
        r#" tabPlacement="separate""#,
        r#"    let tab = { (name: String) in app.tabBars.buttons[name].firstMatch }
    XCTAssertTrue(tab("Speakers").waitForExistence(timeout: 20), app.debugDescription)
    let (first, second, last) = (tab("Home").frame, tab("Saved").frame, tab("Speakers").frame)
    let gap = max(last.minX - second.maxX, last.minY - second.maxY)
    let between = max(second.minX - first.maxX, second.minY - first.maxY)
    print("UIKIT FIELD marked=\(marked) \(first) \(second) \(last)")
    XCTAssertEqual(gap > between + 4, marked, "\(first) \(second) \(last)")
    for name in ["Speakers", "Saved", "Speakers", "Home"] {
      tab(name).tap()
      XCTAssertTrue(
        app.navigationBars[name.lowercased()].waitForExistence(timeout: 10), app.debugDescription)
      XCTAssertFalse(app.keyboards.firstMatch.exists)
    }"#,
    )
}

#[test]
#[ignore = "drives the tabs recipe through UIKit's Clear and Cancel buttons"]
fn cancel_in_the_search_tab_returns_to_the_previous_stack() -> exact_apple_tool::Result<()> {
    let recipe = include_str!("../../../../contract/reference/docs/recipes/tabs.md");
    let (_, section) = recipe
        .split_once("\n## Return from a search tab\n")
        .unwrap();
    let (_, block) = section.split_once("```contract\n").unwrap();
    let source = block.split_once("```").unwrap().0;
    let landing = source
        .replace("autofocus=true", "")
        .replace("cancel=leave", "");
    let device = Simulator::named_for_automation(&format!("search-tab-{}", std::process::id()))?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("search-tab.contract");
    for (returns, contract) in [(true, source), (false, landing.as_str())] {
        fs::write(&path, contract)?;
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        let app = build::build_app_core_from(options, "search-tab", &path)?;
        device.install(&app)?;
        let test = include_str!("../navigation/SearchTab.swift")
            .replace("PRODUCT_IDENTIFIER", &app.identifier)
            .replace("RETURNS", &returns.to_string());
        ui::run_xctest(&device, "testSearchTab", &test)?;
    }
    Ok(())
}

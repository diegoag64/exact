//! A large title whose page names no scroller (LLP 1172.007).
use super::{build, fs, root, title_growth::ui, Options, Result, Simulator};

#[test]
#[ignore = "scrolls a running app through XCTest"]
fn a_large_title_shrinks_with_the_only_scroller_under_it() -> Result<()> {
    let app = "navigation-large-title";
    let source = tempfile::tempdir_in(root().join("target"))?;
    fs::copy(
        root().join("apps/apple-navigation/app.json"),
        source.path().join("app.json"),
    )?;
    let contract = source.path().join("app.contract");
    fs::write(&contract, include_str!("large_title.contract"))?;
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, app, &contract)?;
    let test = r#"import XCTest
final class Observe: XCTestCase {
  @MainActor func testShrinks() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "APP")
    app.activate()
    XCTAssertTrue(app.staticTexts["Only 0"].waitForExistence(timeout: 20))
    let bar = app.navigationBars.firstMatch
    let large = bar.frame.height
    XCTAssertGreaterThan(large, 80)
    app.swipeUp()
    XCTAssertLessThan(bar.frame.height, large - 30, "the title stayed over the page")
    app.swipeDown()
    app.swipeDown()
    XCTAssertEqual(bar.frame.height, large, accuracy: 1)
    app.navigationBars.buttons["Two"].tap()
    XCTAssertTrue(app.staticTexts["Right 0"].waitForExistence(timeout: 10))
    app.staticTexts["Left 9"].swipeUp()
    XCTAssertEqual(bar.frame.height, large, accuracy: 1, "one of two scrollers moved the title")
  }
}"#;
    let mut device = Simulator::named_for_automation(&format!("{app}-{}", std::process::id()))?;
    let result = (|| {
        device.install(&product)?;
        let pid = device.start(&product, &[])?;
        ui::run_xctest(
            &device,
            "testShrinks",
            &test.replace("APP", &product.identifier),
        )?;
        device.stop(pid)
    })();
    let deleted = device.delete();
    result?;
    deleted
}

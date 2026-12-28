import XCTest

final class Observe: XCTestCase {
  @MainActor func testShelf() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    continueAfterFailure = false
    app.launch()
    defer { app.terminate() }
    func expect(_ trace: String) {
      XCTAssertTrue(
        app.staticTexts[trace].waitForExistence(timeout: 12),
        app.debugDescription)
    }
    func drag(_ name: String, _ distance: CGFloat) {
      let start = app.staticTexts[name].coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.5))
      start.press(
        forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: -distance, dy: 0)),
        withVelocity: 220, thenHoldForDuration: 0.3)
    }
    expect("-")
    app.buttons["Load"].tap()
    XCTAssertTrue(app.staticTexts["Book A"].waitForExistence(timeout: 10))
    let first = app.staticTexts["Book A"].frame
    drag("Book A", 105)
    expect("-BB_!")
    let second = app.staticTexts["Book B"]
    XCTAssertEqual(second.frame.minX - first.minX, 48, accuracy: 1)
    drag("Book B", 45)
    expect("-BB_!!")
    app.buttons["Insert"].tap()
    XCTAssertTrue(app.staticTexts["Book Z"].waitForExistence(timeout: 10))
    XCTAssertEqual(second.frame.minX - first.minX, 48, accuracy: 1)
    drag("Book B", 45)
    expect("-BB_!!!")
    drag("Page 0", 160)
    expect("-BB_!!!1_")
    app.buttons["Remove"].tap()
    XCTAssertTrue(app.staticTexts["Book B"].waitForNonExistence(timeout: 10))
    drag("Book C", 40)
    expect("-BB_!!!1_CC_!")
    let start = app.staticTexts["One"].coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9))
    start.press(
      forDuration: 0.05, thenDragTo: start.withOffset(CGVector(dx: 0, dy: -75)),
      withVelocity: 150, thenHoldForDuration: 0.3)
    expect("-BB_!!!1_CC_!__Two")
    drag("West", 165)
    expect("-BB_!!!1_CC_!__TwoE_W")
  }
}

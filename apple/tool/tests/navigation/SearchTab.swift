import XCTest

final class Observe: XCTestCase {
  @MainActor func testSearchTab() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }

    let library = app.tabBars.buttons["tab-library"]
    let find = app.tabBars.buttons["tab-find"]
    let field = app.searchFields["search"]
    let cancel = app.buttons["Close"]
    let empty = app.staticTexts.matching(
      NSPredicate(format: "label IN %@", ["Results for", "Results for "])
    ).firstMatch
    let first = app.links["card-1"]
    XCTAssertTrue(first.waitForExistence(timeout: 10), app.debugDescription)
    first.tap()
    app.links["related-1"].tap()
    let card = app.navigationBars["Card 11"]
    XCTAssertTrue(card.exists, app.debugDescription)

    for _ in 0..<2 {
      find.tap()
      if !RETURNS {
        XCTAssertFalse(cancel.exists)
        field.tap()
      }
      XCTAssertTrue(cancel.waitForExistence(timeout: 10), app.debugDescription)
      // A new simulator can offer the keyboard tutorial on the first edit.
      if app.buttons["Continue"].exists { app.buttons["Continue"].tap() }
      XCTAssertTrue(empty.exists, app.debugDescription)
      field.typeText("bird")
      XCTAssertTrue(app.staticTexts["Results for bird"].exists, app.debugDescription)
      field.buttons["Clear text"].tap()
      XCTAssertTrue(empty.exists && cancel.isHittable, app.debugDescription)
      field.typeText("book")
      XCTAssertTrue(app.staticTexts["Results for book"].exists)
      cancel.tap()
      if !RETURNS {
        // UIKit can replace the tab with the field, mounted only while nav.tab is find.
        XCTAssertTrue(app.navigationBars["Search"].exists && field.isHittable, app.debugDescription)
        XCTAssertTrue(empty.exists && !cancel.exists, app.debugDescription)
        return
      }
      XCTAssertTrue(card.waitForExistence(timeout: 10), app.debugDescription)
      XCTAssertTrue(library.isSelected)
    }

    let stats = app.tabBars.buttons["tab-stats"]
    stats.tap()
    find.tap()
    cancel.tap()
    XCTAssertTrue(stats.isSelected && app.staticTexts["No reviews yet."].exists)
    library.tap()
    card.buttons.firstMatch.tap()
    app.navigationBars["Card 1"].buttons.firstMatch.tap()
    XCTAssertTrue(first.isHittable)
  }
}

import XCTest

final class Observe: XCTestCase {
  @MainActor private func launch() -> XCUIApplication {
    let app = XCUIApplication(bundleIdentifier: "org.exact.sidebar")
    app.launch()
    return app
  }

  @MainActor func testTabs() {
    if UIDevice.current.userInterfaceIdiom == .phone { return checkPhone() }
    checkSidebar()
    checkChangedTabs()
  }

  @MainActor private func checkPhone() {
    let app = launch()
    let stats = app.tabBars.buttons["Stats"]
    XCTAssertTrue(stats.waitForExistence(timeout: 10))
    XCTAssertGreaterThan(stats.frame.minY, app.frame.height * 0.8, "the phone keeps its bar")
    XCTAssertFalse(app.buttons["ToggleSideBar"].exists)
  }

  @MainActor private func checkSidebar() {
    let app = launch()
    defer { XCUIDevice.shared.orientation = .portrait }
    app.links["Open Birds"].tap()
    app.staticTexts["deck 12"].swipeUp()
    let row = app.staticTexts["deck 20"]
    let scrolled = row.frame.minY
    XCTAssertTrue(app.navigationBars["Birds"].exists)

    app.buttons["ToggleSideBar"].tap()
    let library = app.cells["Library"]
    XCTAssertTrue(library.waitForExistence(timeout: 5), "no sidebar")
    XCTAssertTrue(library.isSelected)
    XCTAssertFalse(app.buttons["Edit"].exists, "UIKit offers to edit the tabs")
    XCTAssertEqual(row.frame.minY, scrolled, accuracy: 1, "the deck lost its place")

    XCUIDevice.shared.orientation = .landscapeLeft
    XCTAssertTrue(app.cells["Stats"].waitForExistence(timeout: 5), "a turn closed the sidebar")
    XCTAssertGreaterThanOrEqual(row.frame.minX, library.frame.maxX, "the sidebar covers the deck")
    app.cells["Stats"].tap()
    XCTAssertTrue(app.navigationBars["stats"].waitForExistence(timeout: 5))
    library.tap()
    XCTAssertTrue(app.navigationBars["Birds"].waitForExistence(timeout: 5), "the deck closed")

    app.buttons["ToggleSidebar"].tap()
    let tab = app.buttons["Library"].firstMatch
    XCTAssertTrue(tab.waitForExistence(timeout: 5), "no bar in place of the sidebar")
    XCTAssertTrue(tab.isSelected && app.navigationBars["Birds"].exists)
  }

  @MainActor private func checkChangedTabs() {
    let app = launch()
    defer { XCUIDevice.shared.orientation = .portrait }
    XCUIDevice.shared.orientation = .landscapeLeft
    app.links["Open Birds"].tap()
    // iPadOS shows the sidebar at once in some windows.
    let library = app.cells["Library"]
    if !library.waitForExistence(timeout: 5) { app.buttons["ToggleSideBar"].tap() }
    XCTAssertTrue(library.waitForExistence(timeout: 5), "no sidebar")
    let row = app.staticTexts["deck 12"]
    row.swipeUp(velocity: .slow)
    let scrolled = row.frame.minY
    app.navigationBars["Birds"].buttons["Insert"].tap()
    XCTAssertTrue(app.cells["Extra"].waitForExistence(timeout: 5), "no new tab")
    app.navigationBars["Birds"].buttons["Rename"].tap()
    let decks = app.cells["Decks"]
    XCTAssertTrue(decks.waitForExistence(timeout: 5), "no new name")
    XCTAssertTrue(decks.isSelected && app.navigationBars["Birds"].exists)
    XCTAssertEqual(row.frame.minY, scrolled, accuracy: 1, "the deck lost its place")
  }
}

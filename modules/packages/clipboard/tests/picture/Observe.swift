import UIKit
import XCTest

final class Observe: XCTestCase {
  func testPicture() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    let board = UIPasteboard.general
    board.string = "Previous text"
    app.launch()
    defer { app.terminate() }
    func press(_ id: String, expecting status: String) {
      app.buttons[id].tap()
      let result = app.staticTexts.matching(
        NSPredicate(format: "identifier == 'status' AND label == %@", status))
      XCTAssertTrue(result.firstMatch.waitForExistence(timeout: 15), app.debugDescription)
    }

    XCTAssertTrue(app.buttons["copy"].waitForExistence(timeout: 20))
    let previous = board.changeCount
    press("unreadable", expecting: "INVALID_PNG")
    XCTAssertEqual(board.changeCount, previous)
    press("copy", expecting: "Copied")
    XCTAssertTrue(board.contains(pasteboardTypes: ["public.png"]))
    XCTAssertFalse(board.hasStrings)
    let copied = board.changeCount
    press("invalid", expecting: "INVALID_PNG")
    XCTAssertEqual(board.changeCount, copied)
  }
}

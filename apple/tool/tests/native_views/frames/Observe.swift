import XCTest

/// Each drawing view shows the strokes of all of them, so that the page in front reports for the
/// one that it covers.
final class Observe: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")

  /// The strokes of the list, the folded view and the detail, the views made, and double draws.
  func read() -> [Int] {
    app.staticTexts.matching(NSPredicate(format: "label MATCHES '[0-9]+(,[0-9]+){4}'"))
      .allElementsBoundByIndex.map { $0.label.split(separator: ",").compactMap { Int($0) } }
      .max { $0.reduce(0, +) < $1.reduce(0, +) } ?? [0, 0, 0, 0, 0]
  }

  /// Exactly these views draw while the page rests.
  func draws(_ names: Set<Int>, _ step: String) -> [Int] {
    var last = read()
    // The page behind can take a few frames more while a transition ends.
    for _ in 0..<40 {
      RunLoop.current.run(until: Date().addingTimeInterval(0.3))
      let next = read()
      let drawing = Set((0..<3).filter { next[$0] > last[$0] })
      if drawing == names { return next }
      last = next
    }
    XCTFail("\(step): \(last)")
    return last
  }

  func testFrames() {
    app.launch()
    defer { app.terminate() }
    let open = app.buttons["open"]
    XCTAssertTrue(open.waitForExistence(timeout: 20), "no page")

    let start = draws([0, 1], "the list alone")
    open.tap()
    let covered = draws([2], "the detail covers the list")
    XCTAssertGreaterThanOrEqual(covered[0], start[0], "the list lost its strokes")

    // Hold the edge swipe short of the point where it goes back, and let go.
    let edge = app.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.7))
    edge.press(
      forDuration: 0.05, thenDragTo: edge.withOffset(CGVector(dx: 110, dy: 0)),
      withVelocity: .slow, thenHoldForDuration: 1)
    let cancelled = draws([2], "a cancelled Back swipe")
    XCTAssertFalse(open.isHittable, "the swipe went back")
    XCTAssertGreaterThan(cancelled[0], covered[0] + 20, "the list did not draw in the swipe")
    XCTAssertEqual(draws([2], "the detail at rest")[0], cancelled[0], "the covered list drew")

    app.navigationBars.buttons.firstMatch.tap()
    XCTAssertTrue(open.waitForExistence(timeout: 5))
    let back = draws([0, 1], "back on the list")
    XCTAssertGreaterThan(back[0], cancelled[0], "the list lost its strokes")

    app.buttons["fold"].tap()
    _ = draws([0], "display: none")
    app.buttons["fold"].tap()
    _ = draws([0, 1], "the folded view returns")
    app.buttons["shrink"].tap()
    var end = draws([0, 1], "the view has zero size")
    for button in ["hide", "fold"] {
      app.buttons[button].tap()
      _ = draws([0], "\(button) a zero-size view")
      app.buttons[button].tap()
      end = draws([0, 1], "show a zero-size view after \(button)")
    }
    XCTAssertEqual(Array(end[3...]), [3, 0], "a view was made again or drew twice in a frame")
  }
  func testSearch() {
    app.launch()
    defer { app.terminate() }
    let find = app.searchFields.firstMatch
    XCTAssertTrue(find.waitForExistence(timeout: 20), "no page")
    let start = draws([0], "the page alone")
    XCTAssertEqual(start[2], 0, "the results drew before the search")
    find.tap()
    let covered = draws([2], "the results cover the page")
    XCTAssertGreaterThanOrEqual(covered[0], start[0], "the page lost its strokes")
    app.buttons["close"].firstMatch.tap()
    let end = draws([0], "the page returns")
    XCTAssertEqual(Array(end[3...]), [2, 0], "a view was made again or drew twice in a frame")
  }
}

extension ExactMacAppDelegate {
  /// A slider, a progress bar, a switch and a select begin at the side at which their page's
  /// lines begin, also in a left-to-right part of a right-to-left page.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    defer { window.orderOut(nil) }
    window.layoutIfNeeded()
    func check(_ passed: Bool, _ message: String) {
      if !passed { fatalError(message) }
    }
    func view(_ name: String) -> NSView {
      guard let id = host.testIds.first(where: { $0.value == name })?.key,
        let view = host.views[id]
      else { fatalError("missing \(name)") }
      return view
    }
    /// Whether the ink of a control lies to the right of its middle: the filled part of a
    /// track, or the title of a select. The tip of a chevron lies at the other side.
    func beginsAtRight(_ name: String) -> Bool {
      let view = view(name)
      let picture = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
      view.cacheDisplay(in: view.bounds, to: picture)
      let (wide, row) = (picture.pixelsWide, picture.pixelsHigh / 2)
      var (ink, moment) = (0.0, 0.0)
      for y in row - 6..<row + 6 {
        for x in 0..<wide {
          guard let colour = picture.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
          let dark = (1 - colour.brightnessComponent * 0.5 - colour.greenComponent * 0.5)
          let weight = Double(dark * colour.alphaComponent)
          ink += weight
          moment += weight * Double(x)
        }
      }
      let lean = moment / ink / Double(wide) - 0.5
      check(ink > 0 && abs(lean) > 0.01, "\(name) has no side: \(lean)")
      return (lean > 0) != name.hasSuffix("chevron")
    }
    func slider(_ side: String) -> NSSlider { (view("\(side)-slider") as! SceneRangeView).slider }
    let controls = ["slider", "progress", "switch", "select", "chevron"]
    for control in controls {
      check(!beginsAtRight("ltr-\(control)"), "a \(control) begins at the right")
      check(beginsAtRight("rtl-\(control)"), "a right-to-left \(control) begins at the left")
      check(!beginsAtRight("inner-\(control)"), "a \(control) takes the page's direction")
    }
    // The left arrow leads to the end of a right-to-left track. VoiceOver counts up either way.
    for (side, step) in [("ltr", -1.0), ("rtl", 1), ("inner", -1)] {
      let before = slider(side).doubleValue
      slider(side).moveLeft(nil)
      let moved = slider(side).doubleValue
      check((moved - before) * step > 0, "\(side): the left arrow led from \(before) to \(moved)")
      // AppKit answers false although it moves the thumb.
      _ = slider(side).accessibilityPerformIncrement()
      check(slider(side).doubleValue > moved, "\(side): an increment lowered the value")
    }
    // The same controls turn while they are on screen.
    check(view("turn").accessibilityPerformPress(), "Turn takes no press")
    window.layoutIfNeeded()
    for control in controls { check(beginsAtRight("ltr-\(control)"), "a \(control) did not turn") }
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    func named(_ name: String) -> SceneRangeView? {
      guard let host = sessionView,
        let id = host.views.keys.first(where: { host.snapshot?.name($0) == name })
      else { return nil }
      return host.views[id] as? SceneRangeView
    }
    guard let window, !window.isVisible, let host = sessionView, let scene = host.snapshot,
      let range = named("Level"), let goal = named("Minutes"), let even = named("Even"),
      let goalCell = goal.slider.cell as? NSSliderCell,
      let toggle = scene.order.first(where: { scene.name($0) == "Toggle" }),
      let other = named("Release"),
      let cell = range.slider.cell as? NSSliderCell,
      let refine = scene.order.first(where: { scene.name($0) == "Refine" }),
      let anyStep = scene.order.first(where: { scene.name($0) == "Any step" }),
      let lock = scene.order.first(where: { scene.name($0) == "Lock" }),
      let extend = scene.order.first(where: { scene.name($0) == "Extend" }),
      let plain = scene.order.first(where: { scene.name($0) == "Plain" })
    else { fatalError("missing range controls") }
    func marks(_ width: CGFloat, _ expected: [Double]) {
      goal.setFrameSize(NSSize(width: width, height: 40))
      goal.layoutSubtreeIfNeeded()
      let slider = goal.slider
      let values = (0..<slider.numberOfTickMarks).map { slider.tickMarkValue(at: $0) }
      guard values == expected, !slider.allowsTickMarkValuesOnly, slider.doubleValue == 15 else {
        fatalError("width \(width), expected \(expected), got \(values) at \(slider.doubleValue)")
      }
    }
    let stops: [Double] = [5, 10, 15, 20, 25]
    marks(300, stops)
    marks(32, [])
    marks(300, stops)
    precondition(host.performAccessiblePress(toggle))
    marks(300, [5, 15, 25])
    precondition(even.slider.numberOfTickMarks == 0)
    for (i, value) in [20, 15, 20, 25, 20, 15, 10, 5, 10, 15].enumerated() {
      if i == 2 {
        precondition(host.performAccessiblePress(toggle))
        marks(300, stops)
      }
      if Double(value) > goal.slider.doubleValue {
        _ = goalCell.accessibilityPerformIncrement()
      } else {
        _ = goalCell.accessibilityPerformDecrement()
      }
      let expected = "\(value) minutes \(i + 1)/\(i + 1)"
      let texts = scene.order.map { scene.text($0) }
      guard goal.slider.doubleValue == Double(value), texts.contains(expected) else {
        fatalError("expected \(expected), got \(texts) at \(goal.slider.doubleValue)")
      }
    }
    marks(300, stops)
    goal.resetForRecycle(newId: 43)
    precondition(goal.slider.numberOfTickMarks == 0)
    let slider = range.slider
    func check(_ value: String, _ actions: Int, line: UInt = #line) {
      let expected = "\(value)/\(value) \(actions)/\(actions)"
      let texts = scene.order.map { scene.text($0) }
      guard texts.contains(expected), slider.doubleValue == Double(value) else {
        fatalError(
          "line \(line) expected \(expected), got \(texts) and slider \(slider.doubleValue)")
      }
    }
    func arrow(_ key: Int, _ code: UInt16) {
      let chars = String(UnicodeScalar(key)!)
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [.function, .numericPad], timestamp: 0,
        windowNumber: window.windowNumber, context: nil, characters: chars,
        charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)!
      slider.interpretKeyEvents([event])
    }
    func fills(from neutral: Double) {
      guard #available(macOS 26, *) else { return }
      guard abs(slider.neutralValue - neutral) < 1e-3 else {
        fatalError("filled from \(slider.neutralValue), expected \(neutral)")
      }
    }
    func dragPastLimit() {
      range.trackDrag {
        for _ in 0..<2 {
          slider.doubleValue = 180
          precondition(slider.sendAction(slider.action, to: slider.target))
          precondition(slider.doubleValue == 100)
        }
      }
    }
    fills(from: 100)
    check("100", 0)
    _ = cell.accessibilityPerformIncrement()
    check("100", 0)
    arrow(NSRightArrowFunctionKey, 124)
    check("100", 0)
    slider.doubleValue = 99
    precondition(slider.sendAction(slider.action, to: slider.target))
    check("100", 0)
    slider.doubleValue = 180
    precondition(slider.sendAction(slider.action, to: slider.target))
    check("100", 0)
    dragPastLimit()
    check("100", 0)
    arrow(NSLeftArrowFunctionKey, 123)
    check("95", 1)
    dragPastLimit()
    check("100", 2)
    precondition(slider.maxValue == 200 && host.performAccessiblePress(extend))
    check("100", 2)
    _ = cell.accessibilityPerformIncrement()
    check("105", 3)
    _ = cell.accessibilityPerformDecrement()
    check("100", 4)
    arrow(NSRightArrowFunctionKey, 124)
    check("105", 5)
    arrow(NSLeftArrowFunctionKey, 123)
    check("100", 6)
    precondition(host.performAccessiblePress(refine))
    _ = cell.accessibilityPerformIncrement()
    check("100.25", 7)
    _ = cell.accessibilityPerformDecrement()
    check("100", 8)
    precondition(host.performAccessiblePress(lock))
    _ = cell.accessibilityPerformIncrement()
    check("100", 8)
    precondition(host.performAccessiblePress(lock))
    precondition(slider.isContinuous && slider.numberOfTickMarks == 0)
    slider.doubleValue = 100.2
    precondition(slider.doubleValue == 100.2 && slider.sendAction(slider.action, to: slider.target))
    check("100.25", 9)
    precondition(range.setValueFromScript("200"))
    check("200", 10)
    _ = cell.accessibilityPerformDecrement()
    check("199.75", 11)
    precondition(range.setValueFromScript("50"))
    check("50", 12)
    _ = cell.accessibilityPerformIncrement()
    check("50.25", 13)
    precondition(host.performAccessiblePress(anyStep))
    guard slider.altIncrementValue == 0 else {
      fatalError("step=any kept the previous increment of \(slider.altIncrementValue)")
    }
    precondition(host.performAccessiblePress(refine))
    arrow(NSUpArrowFunctionKey, 126)
    check("50.5", 14)
    arrow(NSDownArrowFunctionKey, 125)
    check("50.25", 15)
    fills(from: 100)
    precondition(host.performAccessiblePress(plain))
    fills(from: 50)
    window.alphaValue = 0
    window.orderBack(nil)
    window.layoutIfNeeded()
    var expected = ""
    func edges(_ events: String) {
      expected += events
      let texts = scene.order.map { scene.text($0) }
      guard texts.contains("edges=\(expected)") else { fatalError("got \(texts)") }
    }
    edges("")
    func mouse(
      _ type: NSEvent.EventType, _ dx: CGFloat = 0, _ dy: CGFloat = 0, on tracked: NSSlider = slider
    ) -> NSEvent {
      let knob = (tracked.cell as! NSSliderCell).knobRect(flipped: tracked.isFlipped)
      let point = tracked.convert(NSPoint(x: knob.midX + dx, y: knob.midY + dy), to: nil)
      return NSEvent.mouseEvent(
        with: type, location: point, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
    }
    func startTracking(_ tracked: NSSlider) {
      // Dequeue the down so AppKit tracks this event through the slider’s mouse loop.
      NSApp.postEvent(mouse(.leftMouseDown, on: tracked), atStart: true)
      let down = NSApp.nextEvent(
        matching: .leftMouseDown, until: .distantPast, inMode: .default, dequeue: true)!
      tracked.mouseDown(with: down)
    }
    precondition(range.setValueFromScript("50"))
    NSApp.postEvent(mouse(.leftMouseUp), atStart: true)
    startTracking(slider)
    edges("DU")
    let seek = scene.order.first { scene.name($0) == "Seek" }!
    precondition(host.performAccessiblePress(seek))
    check("2", 0)
    func move(_ value: Double) {
      slider.doubleValue = value
      precondition(slider.sendAction(slider.action, to: slider.target))
    }
    range.trackDrag(mouse(.leftMouseDown)) {
      move(4)
      move(2)
    }
    edges("DIIU")
    func counts(_ expected: String) {
      let texts = scene.order.map { scene.text($0) }
      guard texts.contains(expected) else { fatalError("expected \(expected), got \(texts)") }
    }
    counts("2/2 2/0")
    range.trackDrag(mouse(.leftMouseDown)) {
      move(4)
      host.pointerInput.end(host)
      move(5)
    }
    edges("DIC")
    counts("2/2 3/0")
    range.trackDrag(mouse(.leftMouseDown)) {
      move(4)
      precondition(host.performAccessiblePress(lock))
    }
    edges("DIC")
    counts("2/2 4/0")
    precondition(host.performAccessiblePress(lock))
    range.trackDrag(mouse(.leftMouseDown)) { move(4) }
    edges("DIUV")
    counts("4/4 5/1")
    for (control, distance) in [(slider, "M40,3U5,2"), (other.slider, "U5,2")] {
      window.layoutIfNeeded()
      NSApp.postEvent(mouse(.leftMouseUp, 45, 5, on: control), atStart: true)
      NSApp.postEvent(mouse(.leftMouseDragged, 40, 3, on: control), atStart: true)
      startTracking(control)
      counts(distance)
      edges("DIUV")
    }
    let hide = scene.order.first { scene.name($0) == "Hide" }!
    range.trackDrag(mouse(.leftMouseDown)) {
      precondition(host.performAccessiblePress(hide))
    }
    edges("DC")
    precondition(host.performAccessiblePress(hide))
    host.pointerInput.moved(host, mouse(.mouseMoved), host.views[lock])
    let down = mouse(.leftMouseDown)
    let released = host.pointerInput.trackSlider(host, range, range.nodeId, down) { _ in
      range.trackDrag(down) {}
    }
    precondition(!released)
    edges("HDCDU")
    range.trackDrag(mouse(.leftMouseDown)) {
      range.resetForRecycle(newId: 42)
      move(3)
    }
    edges("D")
    fills(from: 0)
    precondition(slider.altIncrementValue == 0)
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing swipe window or wrong engine")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(15)
      while !ready() {
        if Date() > deadline {
          fatalError("waiting for \(label), score \(text("score")), log \(text("log"))")
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    until("the card") { find("card") != nil }
    if !window.isKeyWindow { window.becomeKey() }
    func view(_ name: String) -> NSView { host.views[find(name)!]! }
    func point(_ view: NSView, _ x: CGFloat) -> NSPoint {
      view.convert(NSPoint(x: x, y: view.bounds.midY), to: nil)
    }
    func send(_ type: NSEvent.EventType, _ p: NSPoint) {
      window.sendEvent(
        NSEvent.mouseEvent(
          with: type, location: p, modifierFlags: [],
          // An event can be older than the frame drawn before it arrives.
          timestamp: ProcessInfo.processInfo.systemUptime - 0.03,
          windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: type == .leftMouseUp ? 0 : 0.5)!)
    }
    func drag(_ start: NSPoint, _ dx: CGFloat, _ dy: CGFloat = 0, events: Int = 10) {
      send(.leftMouseDown, start)
      for i in 1...events {
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        let part = CGFloat(i) / CGFloat(events)
        send(.leftMouseDragged, NSPoint(x: start.x + dx * part, y: start.y - dy * part))
      }
    }
    func end(_ start: NSPoint, _ dx: CGFloat, _ dy: CGFloat = 0) {
      send(.leftMouseUp, NSPoint(x: start.x + dx, y: start.y - dy))
    }
    func swipe(_ name: String, _ dx: CGFloat, at x: CGFloat = 150) {
      let start = point(view(name), x)
      drag(start, dx)
      end(start, dx)
    }
    func press(_ p: NSPoint) {
      send(.leftMouseDown, p)
      send(.leftMouseUp, p)
    }
    func check(_ ok: Bool, _ message: @autoclosure () -> String, line: Int = #line) {
      if !ok {
        fatalError("line \(line): \(message()), score \(text("score")), log \(text("log"))")
      }
    }
    var logged = ""
    func logs(_ more: String, line: Int = #line) {
      logged += more
      until("line \(line) to log \(logged)") { text("log") == logged }
    }

    // The threshold counts on release, and each direction has its own action.
    let card = view("card")
    let home = card.frame.minX
    let start = point(card, 150)
    drag(start, 40)
    check(abs(card.frame.minX - home - 40) < 6, "the card moved \(card.frame.minX - home)")
    end(start, 40)
    until("the card at rest") { card.frame.minX == home }
    check(text("score") == "0", "a short drag counted")
    swipe("card", 90)
    until("one swipe to the right") { text("score") == "1" }
    until("the card back") { card.frame.minX == home }
    swipe("card", -90)
    until("one swipe to the left") { text("score") == "0" }
    until("the card back") { card.frame.minX == home }
    // A fast mouse sends few events.
    drag(start, 90, events: 2)
    end(start, 90)
    until("a fast swipe to the right") { text("score") == "1" }
    until("the card back") { card.frame.minX == home }
    drag(start, -90, events: 1)
    end(start, -90)
    until("a fast swipe to the left") { text("score") == "0" }
    until("the card back") { card.frame.minX == home }
    // The next drag catches a card that is still on its way back.
    swipe("card", 90)
    until("the card to return") { card.frame.minX < home + 60 }
    check(card.frame.minX > home, "the card is back already")
    swipe("card", 90)
    until("two swipes in a row") { text("score") == "2" }
    for score in ["1", "0"] {
      until("the card back") { card.frame.minX == home }
      swipe("card", -90)
      until("a score of \(score)") { text("score") == score }
    }
    until("the card back") { card.frame.minX == home }
    // A drag that returns before the release does not count.
    drag(start, 90)
    send(.leftMouseDragged, NSPoint(x: start.x + 20, y: start.y))
    end(start, 20)
    until("the returned card") { card.frame.minX == home }

    // Scrolling and a vertical drag belong to the page.
    drag(start, 6, 100)
    end(start, 6, 100)
    let page = host.views[find("page")!] as! SceneScrollView
    for (down, across) in [(-120, 0), (0, -120), (0, 120)] {
      let wheel = CGEvent(
        scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: Int32(down),
        wheel2: Int32(across), wheel3: 0)!
      host.contentHit(at: start)!.scrollWheel(with: NSEvent(cgEvent: wheel)!)
    }
    until("the page to scroll") { page.contentView.bounds.minY > 60 }
    check(text("score") == "0" && card.frame.minX == home, "a vertical movement swiped the card")
    page.contentView.scroll(to: .zero)

    // A drag that the window interrupts neither counts nor leaves the card away.
    drag(start, 120)
    check(card.frame.minX > home + 60, "the card does not follow")
    window.resignKey()
    end(start, 120)
    check(text("score") == "0", "an interrupted drag counted")
    // The next one can begin at once.
    window.becomeKey()
    drag(start, 90)
    end(start, 90)
    until("a swipe after the interrupted one") { text("score") == "1" }
    until("the card back") { card.frame.minX == home }
    swipe("card", -90)
    until("the score back") { text("score") == "0" }
    until("the card back") { card.frame.minX == home }

    // A click still presses the card. Its shadow follows it.
    press(point(view("flip"), 20))
    logs("F")
    let flip = view("flip")
    let shadow = appOuterShadowCarriers(host, find("flip")!).first!
    let gap = shadow.frame.minX - flip.frame.minX
    let flipStart = point(flip, 150)
    drag(flipStart, 90)
    check(
      flip.frame.minX > home + 60 && abs(shadow.frame.minX - flip.frame.minX - gap) < 1,
      "the shadow stayed at \(shadow.frame) for \(flip.frame)")
    end(flipStart, 90)
    logs("R")
    swipe("flip", -90)
    until("the flipped card") { flip.frame.minX == home }

    // A drag can start on a button in the card, or on a card in a button.
    press(point(view("answer"), 20))
    logs("A")
    let answer = point(view("answer"), 20)
    drag(answer, 90)
    end(answer, 90)
    logs("R")
    press(point(view("inner"), 20))
    logs("B")
    swipe("inner", -90, at: 150)
    logs("L")

    // `commit` leaves the card away. It takes clicks where it is shown.
    let stay = view("stay")
    let origin = stay.frame.minX
    let place = stay.accessibilityFrame().minX
    swipe("stay", 90, at: 20)
    logs("R")
    var pose = [Double](repeating: 0, count: 6)
    until("the card to stay") {
      !exact_gesture_sample_transform(
        host.pointerInput.raw, UInt64(find("stay")!), 0, &pose)
        && abs(stay.frame.minX - origin - 110) < 0.01
    }
    check(
      abs(stay.accessibilityFrame().minX - place - 110) < 0.01,
      "accessibility has the card at \(stay.accessibilityFrame().minX - place)")
    check(
      host.contentHit(at: NSPoint(x: point(stay, 0).x - 60, y: point(stay, 0).y)) !== stay,
      "the card still takes clicks at its old place")
    let top = stay.frame.minY
    press(point(stay, 190))
    logs("S")
    until("the layout to change") { stay.frame.minY != top }
    check(
      abs(stay.frame.minX - origin - 110) < 0.01,
      "a new layout took the card to \(stay.frame.minX - origin)")
    // Once no frame is due, the app moves it from there to the place that it gives.
    RunLoop.main.run(until: Date().addingTimeInterval(0.1))
    check(host.performAccessiblePress(find("home")!), "no home button")
    until("the card at its authored place") { abs(stay.frame.minX - origin - 30) < 0.01 }
    // As on the other hosts, a swipe counts from the place without the translation.
    swipe("stay", -120, at: 150)
    logs("L")
    until("the card to its other side") { abs(stay.frame.minX - origin + 110) < 0.01 }

    // A knee in percent follows the width that the card has when a drag starts.
    let share = view("share")
    for (width, short, long) in [(320.0, 70.0, 100.0), (600, 130, 170)] {
      until("a width of \(width)") { share.frame.width == width }
      for distance in [short, long] {
        swipe("share", distance, at: 20)
        if distance == long { logs("W") }
        until("the card back") { share.frame.minX == home }
      }
    }

    // A nested box with its own drag keeps it.
    let pan = point(view("pan"), 20)
    let around = view("around")
    drag(pan, 90)
    check(around.frame.minX == home, "a pan inside moved the card around it")
    end(pan, 90)
    until("the pan") { text("log").contains("P") }

    // An action can remove its own row, and a card can go during a drag.
    swipe("row-one", -90)
    until("another row") { find("row-one") == nil && find("row-one+") != nil }
    for name in ["row-two", "row-three", "row-one+"] {
      check(view(name).frame.minX == home, "\(name) is at \(view(name).frame.minX - home)")
    }
    // The new row can have the number of the old one in the scene.
    swipe("row-one+", -90)
    until("the new row gone") { find("row-one+") == nil }
    let gone = point(view("gone"), 150)
    drag(gone, 90)
    check(host.performAccessiblePress(find("stop")!), "no stop button")
    until("the card gone") { find("gone") == nil }
    end(gone, 90)

    // The app can give the card another place during a drag. It goes there afterwards.
    check(host.performAccessiblePress(find("watch")!), "no watch button")
    drag(start, 50)
    until("the new place") {
      host.snapshot!.row(find("card")!, .transform).map { (row: ExactSceneTransform) in row.tx }
        == 20
    }
    window.resignKey()
    until("the card at its new place") { card.frame.minX == home + 20 }
    window.becomeKey()
    check(text("score") == "0", "a drag to a new place counted")
    let moved = home + 20

    // With Reduce Motion the card follows the pointer and is home at the release.
    exact_gesture_set_still(host.pointerInput.raw, true)
    drag(start, 90)
    check(card.frame.minX > moved + 40, "the card does not follow with Reduce Motion")
    end(start, 90)
    check(card.frame.minX == moved, "the card is still on its way at \(card.frame.minX - moved)")
    until("the last swipe") { text("score") == "1" }
    check(text("log").filter { $0 != "P" } == logged, "another action ran")
  }
}

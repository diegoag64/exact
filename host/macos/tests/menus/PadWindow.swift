import GameController

private final class GameButtons { var changes = 0 }

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, let menu = NSApp.mainMenu else {
      fatalError("missing window")
    }
    defer { window.orderOut(nil) }
    let full = GCController.withExtendedGamepad()
    let small = GCController.withMicroGamepad()
    // A game reads the small controller on a queue of its own.
    let game = GameButtons()
    small.handlerQueue = DispatchQueue(label: "game")
    small.physicalInputProfile.buttons[GCInputButtonX]!.pressedChangedHandler = { _, _, _ in
      game.changes += 1
    }
    for controller in [full, small, full] {
      NotificationCenter.default.post(name: .GCControllerDidConnect, object: controller)
    }
    func node(_ name: String) -> UInt32 {
      guard let id = host.testIds.first(where: { $0.value == name })?.key else {
        fatalError("missing \(name)")
      }
      return id
    }
    func expect(_ log: String, _ press: () -> Void) {
      press()
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
      let heard = host.snapshot?.text(node("log")) ?? "nothing"
      if heard != log { fatalError("\(heard) instead of \(log)") }
    }
    func press(_ controller: GCController, _ button: String) {
      let input = controller.physicalInputProfile.buttons[button]!
      input.setValue(1)
      input.setValue(0)
    }
    func press(_ controller: GCController, x: Float, y: Float) {
      let pad = controller.physicalInputProfile.dpads[GCInputDirectionPad]!
      pad.setValueForXAxis(x, yAxis: y)
      pad.setValueForXAxis(0, yAxis: 0)
    }

    if window.isKeyWindow { window.resignKey() }
    expect("-") { press(full, GCInputButtonA) }
    if !window.isKeyWindow { window.becomeKey() }
    expect("-G") { press(full, GCInputButtonA) }
    expect("-GA") { press(small, GCInputButtonX) }
    if game.changes != 2 { fatalError("the game heard \(game.changes) changes") }
    expect("-GAA") { press(small, x: -1, y: 0) }
    expect("-GAAU") { press(full, GCInputLeftShoulder) }
    expect("-GAAU") { press(full, GCInputRightTrigger) }

    // The menu shows the first key that a keyboard has.
    let undo = menu.items.compactMap(\.submenu).flatMap(\.items).first { $0.title == "Undo grade" }
    precondition(undo?.keyEquivalent == "u" && undo?.keyEquivalentModifierMask == .command)

    window.makeFirstResponder(host.views[node("note")]!)
    precondition(window.firstResponder is NSTextView)
    expect("-GAAU") { press(full, GCInputButtonA) }
    window.makeFirstResponder(host)
    expect("-GAAUG") { press(full, GCInputButtonA) }

    precondition(host.performAccessiblePress(node("options")))
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.3))
    expect("-GAAUGD") { press(full, GCInputButtonB) }
    expect("-GAAUGD") { press(full, GCInputButtonA) }
  }
}

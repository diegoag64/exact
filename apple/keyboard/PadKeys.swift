import GameController

/// Hears the buttons of every game controller. A game that reads the same controller keeps its own.
@MainActor final class PadKeys {
  /// What `aria-keyshortcuts` calls the buttons.
  static let names = [
    "GamepadA", "GamepadB", "GamepadX", "GamepadY", "GamepadLeftShoulder", "GamepadRightShoulder",
    "GamepadLeftTrigger", "GamepadRightTrigger", "GamepadView", "GamepadMenu",
    "GamepadLeftThumbstick", "GamepadRightThumbstick", "GamepadDPadUp", "GamepadDPadDown",
    "GamepadDPadLeft", "GamepadDPadRight",
  ]
  private nonisolated static let pressed = Notification.Name("ExactPadPressed")
  private var tokens: [NSObjectProtocol] = []

  init(press: @escaping @MainActor (String) -> Void) {
    GCController.controllers().forEach(Self.listen)
    let center = NotificationCenter.default
    tokens = [
      center.addObserver(forName: .GCControllerDidConnect, object: nil, queue: .main) { note in
        guard let controller = note.object as? GCController else { return }
        MainActor.assumeIsolated { Self.listen(controller) }
      },
      center.addObserver(forName: Self.pressed, object: nil, queue: .main) { note in
        guard let name = note.object as? String else { return }
        MainActor.assumeIsolated { press(name) }
      },
    ]
  }

  deinit { tokens.forEach(NotificationCenter.default.removeObserver) }

  // Every window hears one handler for each button. A small controller has no extended profile, so
  // this reads the buttons that it has.
  private static func listen(_ controller: GCController) {
    let key = unsafeBitCast(PadKeys.self, to: UnsafeRawPointer.self)
    guard objc_getAssociatedObject(controller, key) == nil else { return }
    objc_setAssociatedObject(controller, key, true, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let buttons = controller.physicalInputProfile.buttons
    let pad = controller.physicalInputProfile.dpads[GCInputDirectionPad]
    let inputs = [
      buttons[GCInputButtonA], buttons[GCInputButtonB], buttons[GCInputButtonX],
      buttons[GCInputButtonY], buttons[GCInputLeftShoulder], buttons[GCInputRightShoulder],
      buttons[GCInputLeftTrigger], buttons[GCInputRightTrigger], buttons[GCInputButtonOptions],
      buttons[GCInputButtonMenu], buttons[GCInputLeftThumbstickButton],
      buttons[GCInputRightThumbstickButton], pad?.up, pad?.down, pad?.left, pad?.right,
    ]
    for case (let name, let input?) in zip(names, inputs) {
      input.pressedChangedHandler = handler(name, input.pressedChangedHandler)
    }
  }

  // A game can have its controllers report on a queue of its own.
  private nonisolated static func handler(
    _ name: String, _ game: GCControllerButtonValueChangedHandler?
  ) -> GCControllerButtonValueChangedHandler {
    { input, value, down in
      game?(input, value, down)
      guard down else { return }
      DispatchQueue.main.async { NotificationCenter.default.post(name: pressed, object: name) }
    }
  }
}

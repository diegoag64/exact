// Linked for a button whose `aria-keyshortcuts` names a button of a game controller.

/// A private-use character stands for each button, so what holds for a letter key holds for it:
/// a text field, a web page and a closed popover keep it from the page's buttons.
func macPadKey(_ name: Substring) -> String? {
  PadKeys.names.firstIndex { $0.lowercased() == name }
    .flatMap { UnicodeScalar(0xE000 + $0) }.map(String.init)
}

extension MacKeyChord {
  // A menu has no sign for a controller's button.
  var showsInMenu: Bool { !(key.first.map { "\u{E000}"..."\u{E00F}" ~= $0 } ?? false) }
}

@MainActor func hearPads(_ menus: MacMenuHost) {
  let pads = PadKeys { [weak menus] name in
    guard let menus, let host = menus.host, let chord = MacKeyChord.parse(name),
      host.isWindowKey || macInputWindow(host)?.isKeyWindow == true
    else { return }
    _ = menus.dispatchShortcut(chord)
  }
  let key = unsafeBitCast(PadKeys.self, to: UnsafeRawPointer.self)
  objc_setAssociatedObject(menus, key, pads, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

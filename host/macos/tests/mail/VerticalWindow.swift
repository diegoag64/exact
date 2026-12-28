extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { find(name).flatMap { host.snapshot?.text($0) } }
    var failures: [String] = []
    func until(_ label: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      while !ready() || !macEditsSettled(host) {
        if Date() > limit { fatalError("waiting for \(label): \(failures)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
      window.layoutIfNeeded()
    }
    func check(_ ok: Bool, _ label: String) { if !ok { failures.append(label) } }
    func press(_ id: String) { precondition(host.performAccessiblePress(find(id)!)) }
    until("mount") { find("address") != nil }
    let address = host.views[find("address")!] as! SceneTextAreaScroll
    let editor = address.textArea
    let url = "https://example.org/" + String(repeating: "a", count: 82)
    precondition(window.makeFirstResponder(editor))
    let paste = NSPasteboard.withUniqueName()
    defer { paste.releaseGlobally() }
    paste.setString(url + "\r\n", forType: .string)
    precondition(editor.readSelection(from: paste, type: .string))
    until("wrapped address") { text("address") == url }
    let wide = address.frame.height
    press("width")
    until("capped address") { address.frame.height == 80 && address.frame.height > wide }
    precondition(editor.string == url)
    func key(_ modifiers: NSEvent.ModifierFlags) {
      editor.keyDown(
        with: NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: modifiers,
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false,
          keyCode: 36)!)
    }
    key([])
    until("submitted address") { text("receipt") == "1 " + url }
    precondition(editor.string == url)
    editor.setMarkedText(
      "に", selectedRange: NSRange(location: 1, length: 0),
      replacementRange: editor.selectedRange())
    precondition(editor.hasMarkedText())
    editor.insertNewline(nil)
    editor.insertText("日", replacementRange: editor.markedRange())
    press("width")
    until("address widened") {
      address.frame.width == 340 && text("address") == url + "日"
    }
    precondition(text("receipt") == "1 " + url)
    check(
      editor.accessibilityRole() == .textField,
      "role \(String(describing: editor.accessibilityRole()))")
    for (modifier, count) in [(NSEvent.ModifierFlags.option, 2), (.control, 3)] {
      key(modifier)
      until("modified Return") { text("receipt") == "\(count) " + url + "日" }
      check(editor.string == url + "日", "modified Return inserted text")
    }
    let code = (host.views[find("code")!] as! SceneTextAreaScroll).textArea
    precondition(window.makeFirstResponder(code))
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    board.setString("\nabcd!", forType: .string)
    precondition(code.readSelection(from: board, type: .string))
    until("paste") { true }
    check(code.string == "abcd", "paste \(code.string.debugDescription)")
    code.insertText("w\r\nxyz!", replacementRange: NSRange(0..<code.string.utf16.count))
    until("replace") { true }
    check(code.string == "wxyz", "replace \(code.string.debugDescription)")
    code.setSelectedRanges(
      [NSValue(range: NSRange(0..<1)), NSValue(range: NSRange(2..<3))],
      affinity: .downstream, stillSelecting: false)
    let multi = NSPasteboard.withUniqueName()
    defer { multi.releaseGlobally() }
    multi.setString("\nAB!", forType: .string)
    _ = code.readSelection(from: multi, type: .string)
    until("multi") { true }
    check(code.string == "ABxz", "multiple \(code.string.debugDescription)")
    code.insertText("", replacementRange: NSRange(0..<code.string.utf16.count))
    until("clear") { code.string.isEmpty }
    let drops = MacDragDropHost()
    let point = code.convert(NSPoint(x: 8, y: 8), to: nil)
    let dropped = drops.insert(in: host, location: { point }, read: { "1\n2345" })
    until("drop") { true }
    check(
      dropped && code.string == "1234" && text("code") == "1234",
      "drop \(dropped) \(code.string.debugDescription) \(String(describing: text("code")))")
    press("replace")
    until("app replacement") { code.string.contains("b") }
    check(
      code.string == "ab" && code.selectedRange() == NSRange(0..<2),
      "setRangeText \(code.string.debugDescription) \(code.selectedRange())")
    code.setSelectedRange(NSRange(0..<code.string.utf16.count))
    until("selection") { text("selection") == "0:\(code.string.utf16.count)" }
    press("commit")
    until("commit") { text("answer")?.isEmpty == false }
    check(
      code.string == "xy" && text("answer") == "applied 0:2"
        && code.selectedRange() == NSRange(2..<2),
      "commit \(code.string.debugDescription) \(String(describing: text("answer")))")
    if let id = find("notes") {
      let notes = (host.views[id] as! SceneTextAreaScroll).textArea
      precondition(window.makeFirstResponder(notes))
      notes.insertNewline(nil)
      until("multiline Return") { notes.string.contains("\n") }
      check(notes.accessibilityRole() == .textArea, "textarea role")
    }
    if !failures.isEmpty { fatalError("\(failures)") }
  }
}

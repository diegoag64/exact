extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong engine")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func fail(_ label: String) -> Never {
      let state = "selected \(text("selected")), log\(text("log"))"
      FileHandle.standardError.write(Data("\(label): \(state)\n".utf8))
      fatalError(label)
    }
    func check(_ ok: Bool, _ label: String) { if !ok { fail(label) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fail(label) }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    func click(_ name: String, _ selected: String, _ flags: NSEvent.ModifierFlags = []) {
      let row = host.views[find(name)!] as! SceneControlView
      let point = row.convert(NSPoint(x: row.bounds.midX, y: row.bounds.midY), to: nil)
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: row.window!.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 0)!
        if type == .leftMouseDown { row.mouseDown(with: event) } else { row.mouseUp(with: event) }
      }
      until("select \(selected)") { text("selected") == selected }
    }
    func key(
      _ text: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = [], in owner: NSWindow
    )
      -> NSEvent
    {
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: owner.windowNumber,
        context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
        keyCode: code)!
    }
    var log = ""
    func expect(_ added: String, _ label: String) {
      log += added
      until(label) { text("log") == log }
    }
    // A press that has to do nothing gets the time that it would need.
    func quiet(_ label: String) {
      RunLoop.main.run(until: Date().addingTimeInterval(0.2))
      check(text("log") == log, label)
    }

    until("the rows") { find("A") != nil && find("X") != nil }
    window.becomeKey()
    let menus = host.menuHostStorage as! MacMenuHost
    let edit = NSApp.mainMenu!.items.compactMap(\.submenu).first {
      $0.item(withTitle: "Archive") != nil
    }!
    let archive = edit.item(withTitle: "Archive")!
    let remove = edit.item(withTitle: "Remove")!
    func open() { edit.delegate!.menuWillOpen!(edit) }
    func close() { edit.delegate!.menuDidClose!(edit) }
    // AppKit closes the menu before it sends the choice.
    func choose(_ item: NSMenuItem) {
      close()
      NSApp.sendAction(item.action!, to: item.target, from: item)
    }
    func shortcut() { _ = window.performKeyEquivalent(with: key("e", 14, .command, in: window)) }

    // Without a focused list, and then without a selection in it.
    check(!menus.validateMenuItem(archive) && !menus.validateMenuItem(remove), "no focused list")
    check(!host.performAccessiblePress(find("archive")!), "a press without a list")
    click("A", "A//")
    check(host.performAccessiblePress(find("clear")!), "clear")
    until("no selection") { text("selected") == "//" }
    open()
    check(!archive.isEnabled && !remove.isEnabled, "enabled without a selection")
    choose(archive)
    shortcut()
    quiet("a command without a selection")

    // The keys of an opening end with it.
    click("A", "A//")
    open()
    check(archive.isEnabled && !remove.isEnabled, "the menu of the focused list")
    close()
    click("B", "B//")
    click("C", "B,C//", .command)
    shortcut()
    expect(" archive B+C", "a shortcut after a closed menu")
    open()
    close()
    // A person's next event comes after a turn of the run loop.
    quiet("a closed menu")
    click("D", "D//")
    NSApp.sendAction(archive.action!, to: archive.target, from: archive)
    expect(" archive D", "an item pressed after a closed menu")

    // An open menu keeps its keys.
    open()
    click("A", "A//")
    choose(archive)
    expect(" archive D", "the choice of an open menu")

    // Two lists put a command into one menu and share its shortcut.
    click("Y", "A/Y/")
    open()
    check(!archive.isEnabled && remove.isEnabled, "the menu of the second list")
    choose(remove)
    expect(" remove Y", "the second list's item")
    shortcut()
    expect(" remove Y", "the second list's shortcut")
    click("B", "B/Y/")
    shortcut()
    expect(" archive B", "the first list's shortcut")

    // The menu bar can show a list's menu as a submenu.
    let more = NSApp.mainMenu!.items.compactMap { $0.submenu?.item(withTitle: "More") }[0].submenu!
    let below = more.item(withTitle: "Remove")!
    more.delegate!.menuWillOpen!(more)
    check(!below.isEnabled, "a submenu without its list")
    more.delegate!.menuDidClose!(more)
    click("Y", "B/Y/")
    more.delegate!.menuWillOpen!(more)
    check(below.isEnabled, "the submenu of the focused list")
    click("X", "B/X/")
    more.delegate!.menuDidClose!(more)
    NSApp.sendAction(below.action!, to: below.target, from: below)
    expect(" remove Y", "the choice of an open submenu")
    click("Y", "B/Y/")
    click("B", "B/Y/")

    // The letter of a closed popover belongs to the list.
    window.sendEvent(key("f", 3, in: window))
    expect(" f", "a letter")
    quiet("the letter of a closed popover")

    // A shortcut takes the keys that an earlier key selected.
    window.sendEvent(key("\u{F701}", 125, in: window))
    shortcut()
    expect(" ArrowDown archive C", "a shortcut behind a key")

    // A context click beside the rows takes the selection.
    func contextMenu() -> NSMenu {
      check(host.triggerContextMenu(for: find("cards")!, at: .zero), "no context menu")
      until("the context menu") { menus.activeContextMenu != nil }
      return menus.activeContextMenu!
    }
    var menu = contextMenu()
    check(menu.items.map(\.title) == ["Archive", "Flag"], "\(menu.items.map(\.title))")
    check(menu.items.allSatisfy(\.isEnabled), "a context menu with a selection")
    menu.performActionForItem(at: 1)
    expect(" archive C", "the context menu of the list")
    check(host.performAccessiblePress(find("clear")!), "clear")
    until("no selection") { text("selected") == "/Y/" }
    menu = contextMenu()
    check(!menu.items.contains(where: \.isEnabled), "a context menu without a selection")

    // A list in a sheet has the keys while the sheet is open.
    check(host.performAccessiblePress(find("open")!), "open")
    until("the sheet") { find("M").flatMap { host.views[$0]?.window } != nil }
    guard let sheet = macInputWindow(host) else { fail("no input window") }
    click("N", "/Y/N")
    _ = dispatchAppMenuKeyEquivalent(host, key("k", 40, .command, in: sheet))
    expect(" take N", "a list in a sheet")
  }
}

/// Waits for the engine, which answers from its worker. A release build stops without a word, so
/// the report names the check.
@MainActor private func expect(
  _ holds: @autoclosure () -> Bool, _ what: @autoclosure () -> String, line: Int = #line
) {
  let end = Date().addingTimeInterval(5)
  while Date() < end {
    if holds() { return }
    _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
  }
  try! "line \(line) \(what())".write(toFile: "report.json", atomically: true, encoding: .utf8)
  preconditionFailure()
}

@MainActor private struct SidebarChecks {
  let window: NSWindow
  let host: SessionView
  let sidebar: MacTabSidebar
  var list: NSOutlineView { sidebar.list }
  var edge: CGFloat { host.convert(host.bounds, to: nil).minX }

  func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
  func view(_ name: String) -> NSView? { id(name).flatMap { host.views[$0] } }
  func width(_ name: String) -> CGFloat {
    CGFloat(id(name).flatMap { host.snapshot?.node($0)?.width } ?? -1)
  }

  func shows(_ page: String) -> Bool {
    view("page-\(page)").map { !$0.isHiddenOrHasHiddenAncestor } ?? false
  }

  private var pages: [String] {
    host.testIds.values.filter { $0.hasPrefix("page-") && shows(String($0.dropFirst(5))) }
  }

  func press(_ name: String) {
    _ = host.performAccessiblePress(id(name)!)
  }

  /// The chosen tab, the page that shows and the width that the engine gave it.
  func shows(_ row: Int, _ page: String, _ width: CGFloat, _ what: String, line: Int = #line) {
    expect(
      list.selectedRow == row && shows(page) && self.width("content") == width,
      "\(what): row \(list.selectedRow), \(pages), \(self.width("content")) of \(width)",
      line: line)
  }

  func send(_ event: NSEvent) {
    NSApp.postEvent(event, atStart: true)
    let mask = NSEvent.EventTypeMask(type: event.type)
    guard
      let next = NSApp.nextEvent(
        matching: mask, until: .distantPast, inMode: .default, dequeue: true)
    else { return }
    window.sendEvent(next)
  }

  func key(
    _ code: UInt16, _ character: Int, _ modifiers: NSEvent.ModifierFlags = [.numericPad, .function]
  ) {
    let text = String(UnicodeScalar(character)!)
    for type in [NSEvent.EventType.keyDown, .keyUp] {
      send(
        NSEvent.keyEvent(
          with: type, location: .zero, modifierFlags: modifiers,
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
          keyCode: code)!)
    }
  }
  func down() { key(125, NSDownArrowFunctionKey) }
  func up() { key(126, NSUpArrowFunctionKey) }
  func tab() { key(48, NSTabCharacter, []) }
  func backTab() { key(48, NSBackTabCharacter, .shift) }

  /// Whether the Tab key is in the list, or else in the page.
  func focused(_ inList: Bool, _ what: String, line: Int = #line) {
    expect(
      inList
        ? window.firstResponder === list
        : (window.firstResponder as? NSView)?.isDescendant(of: host) == true,
      "\(what): \(String(describing: window.firstResponder))", line: line)
  }

  /// The views that the Tab key visits.
  func stops() -> [NSView] {
    host.rebuildKeyViewLoopIfNeeded()
    var found: [NSView] = []
    var stop: NSView? = host
    while let next = stop?.nextKeyView, !found.contains(where: { $0 === next }) {
      found.append(next)
      stop = next
    }
    return found
  }

  func click(_ row: Int) {
    let box = list.convert(list.rect(ofRow: row), to: nil)
    func mouse(_ type: NSEvent.EventType) -> NSEvent {
      NSEvent.mouseEvent(
        with: type, location: NSPoint(x: box.midX, y: box.midY), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, eventNumber: 1, clickCount: 1, pressure: type == .leftMouseDown ? 1 : 0)!
    }
    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
      NSApp.postEvent(mouse(type), atStart: false)
    }
    while let next = NSApp.nextEvent(
      matching: [.leftMouseDown, .leftMouseUp], until: Date().addingTimeInterval(0.1),
      inMode: .default, dequeue: true)
    {
      NSApp.sendEvent(next)
    }
  }
}

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView,
      let sidebar = window.contentViewController as? MacTabSidebar
    else { fatalError("missing window or sidebar") }
    let test = SidebarChecks(window: window, host: host, sidebar: sidebar)
    let list = test.list
    // AppKit gives a click to the list of the key window on the screen alone.
    let key: @convention(block) (AnyObject) -> Bool = { _ in true }
    class_replaceMethod(
      ExactWindow.self, #selector(getter: NSWindow.isKeyWindow), imp_implementationWithBlock(key),
      "B@:")
    window.orderFrontRegardless()
    let full = window.contentLayoutRect.width
    window.layoutIfNeeded()

    // The sidebar takes its width from the page once, and the row is gone from the page.
    expect(
      list.numberOfRows == 3 && test.edge >= 160, "\(list.numberOfRows) rows, page at \(test.edge)")
    let narrow = full - test.edge
    expect(host.bounds.width == narrow, "page \(host.bounds) in \(full)")
    test.shows(0, "library", narrow, "at launch")
    expect(test.width("tabs") == 0, "the row is in the page too")
    let titles = (0..<3).map { row in
      let cell = list.view(atColumn: 0, row: row, makeIfNecessary: true) as? NSTableCellView
      return (cell?.textField?.stringValue ?? "", cell?.imageView?.image != nil)
    }
    expect(
      titles.map(\.0) == ["Library", "Review", "Archive"] && titles.allSatisfy(\.1), "\(titles)")
    _ = try! host.captureSnapshotPNG(to: URL(fileURLWithPath: "tabs.png"))

    func badge() -> [String] {
      func labels(_ view: NSView) -> [String] {
        view.isHidden
          ? []
          : ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(labels)
      }
      return labels(list.view(atColumn: 0, row: 1, makeIfNecessary: true)!)
    }
    expect(badge() == ["Review", "3"], "\(badge())")
    test.press("clear")
    expect(badge() == ["Review"], "\(badge())")

    // The segments of the page stay there.
    func segments(_ view: NSView) -> [NSSegmentedControl] {
      ((view as? NSSegmentedControl).map { [$0] } ?? []) + view.subviews.flatMap(segments)
    }
    let own = segments(host)
    expect(own.count == 1 && own[0].segmentCount == 2, "\(own.count) segmented controls")
    own[0].selectedSegment = 1
    _ = own[0].sendAction(own[0].action, to: own[0].target)
    expect(own[0].selectedSegment == 1, "the page's segment")
    test.shows(0, "library", narrow, "after a segment")

    // The arrow keys choose a tab, and pass one that is off.
    expect(window.makeFirstResponder(list), "the list takes no focus")
    test.down()
    test.shows(1, "review", narrow, "down")
    test.down()
    test.shows(1, "review", narrow, "down to a disabled tab")
    test.up()
    test.shows(0, "library", narrow, "up")

    // The Tab key goes from the list into the page and back.
    test.tab()
    test.focused(false, "Tab from the list")
    test.tab()
    test.focused(true, "Tab from the page")
    test.backTab()
    test.focused(false, "Shift-Tab from the list")
    test.backTab()
    test.focused(true, "Shift-Tab from the page")

    // The app decides.
    test.press("refuse")
    test.down()
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    test.shows(0, "library", narrow, "a refused tab")
    test.press("refuse")

    // An open screen waits in its tab. A click on the shown tab returns to the first one.
    test.press("open")
    test.shows(0, "card", narrow, "an open card")
    test.click(1)
    test.shows(1, "review", narrow, "a click")
    test.click(0)
    test.shows(0, "card", narrow, "back in the tab")
    expect(host.performNavigationBack(), "Back does nothing")
    test.shows(0, "library", narrow, "Back")
    test.press("open")
    test.shows(0, "card", narrow, "an open card again")
    test.click(0)
    test.shows(0, "library", narrow, "a click on the shown tab")
    test.click(2)
    RunLoop.main.run(until: Date().addingTimeInterval(0.2))
    test.shows(0, "library", narrow, "a click on a disabled tab")

    // Assistive software selects a row.
    let rows = list.accessibilityRows() ?? []
    list.setAccessibilitySelectedRows([rows[1]])
    test.shows(1, "review", narrow, "a selected row")
    list.setAccessibilitySelectedRows([rows[0]])
    test.shows(0, "library", narrow, "the first row again")

    let toggle = #selector(NSSplitViewController.toggleSidebar(_:))
    let command = NSApp.mainMenu!.items.lazy.compactMap { menu in
      menu.submenu?.items.first { $0.action == toggle }
    }.first
    guard let command else { fatalError("no menu command") }

    // Without the word the tabs are the row of the page, and the sidebar is gone.
    test.press("change")
    test.shows(-1, "library", full, "the row of the page")
    expect(
      test.width("tab-review") > 0 && test.view("tab-review")?.isHiddenOrHasHiddenAncestor == false,
      "the row does not show")
    expect(!sidebar.validateUserInterfaceItem(command), "an empty sidebar can open")
    let covers = { window.styleMask.contains(.fullSizeContentView) }
    expect(covers(), "the page does not reach below the title bar")
    test.press("change")
    expect(!covers(), "the page stays below the title bar")
    test.shows(0, "library", narrow, "the sidebar after the row")

    // The menu hides the sidebar. The page takes its room and keeps its tab.
    test.click(1)
    test.shows(1, "review", narrow, "before the menu")
    expect(
      command.keyEquivalent == "s" && sidebar.validateUserInterfaceItem(command)
        && command.title == "Hide Sidebar", "command \(command.title)")
    sidebar.toggleSidebar(nil)
    test.shows(1, "review", full, "without the sidebar")
    expect(
      sidebar.validateUserInterfaceItem(command) && command.title == "Show Sidebar",
      "command \(command.title)")
    expect(!test.stops().contains { $0 === list }, "a hidden list is a stop")
    // AppKit ignores the command while the sidebar closes.
    expect(list.isHiddenOrHasHiddenAncestor, "the sidebar still closes")
    sidebar.toggleSidebar(nil)
    test.shows(1, "review", narrow, "with the sidebar again")

    // The rows have the names of the tabs.
    expect(test.stops().contains { $0 === list }, "\(test.stops())")
    let cell = list.view(atColumn: 0, row: 1, makeIfNecessary: true)!
    expect(
      list.accessibilityLabel() == "Sections" && cell.accessibilityIdentifier() == "tab-review",
      "\(String(describing: list.accessibilityLabel())), \(cell.accessibilityIdentifier())")

    // A control of a sheet finds its page beside the sidebar.
    test.click(0)
    test.shows(0, "library", narrow, "before the sheet")
    test.press("help")
    expect(test.view("mark")?.window?.sheetParent === window, "no sheet")
    expect(
      (test.view("mark") as? SceneBoxView)?.accessibilityPerformPress() == true,
      "a button of a sheet takes no press")
    expect(badge() == ["Review", "5"], "after the sheet: \(badge())")
    window.close()
    exit(0)
  }
}

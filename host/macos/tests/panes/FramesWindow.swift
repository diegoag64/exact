extension ExactMacAppDelegate {
  /// A pane that another page covers keeps its drawing view, which takes no frames until it returns.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    let main = PaneChecks(window: window, host: host)
    func size(_ width: CGFloat) { window.setContentSize(CGSize(width: width, height: 600)) }
    var module: FramesModule? {
      var found: FramesModule?
      AppModuleHost.attached(to: host)?.forEachModule { found = found ?? $0 as? FramesModule }
      return found
    }
    func strokes(_ name: String) -> Int { module?.sketches[name]?.strokes ?? 0 }

    /// Exactly the named views draw, once in each frame.
    func draws(_ names: Set<String>, _ what: String, line: Int = #line) {
      let all = ["list", "folded", "detail"].filter { module?.sketches[$0] != nil }
      var before: [String: Int] = [:]
      func mark() { before = Dictionary(uniqueKeysWithValues: all.map { ($0, strokes($0)) }) }
      func drawing() -> Set<String> { Set(all.filter { strokes($0) > before[$0]! }) }
      mark()
      // Once a round of frames reaches these views alone, the next twelve do too.
      expect(
        {
          let now = drawing()
          if !now.isSubset(of: names) { mark() }
          return now == names && names.allSatisfy { strokes($0) >= before[$0]! + 12 }
        }(), "\(what): \(drawing()) draw, \(module?.summary ?? "no module")", line: line)
      expect(module?.sketches.values.allSatisfy { $0.twice == 0 } == true, "\(what): twice")
    }

    size(1000)
    expect(main.id("open") != nil, "no list")
    main.press("open")
    expect(module?.sketches.count == 3, "three views: \(module?.summary ?? "no module")")
    draws(["list", "folded", "detail"], "side by side")
    let (list, count) = (module?.sketches["list"], module?.mounts)

    size(640)
    draws(["detail"], "the detail covers the list")
    let covered = strokes("list")
    expect(list?.view.window === window, "the covered view left the window")
    size(1000)
    draws(["list", "folded", "detail"], "the list returns")
    expect(strokes("list") > covered, "the list lost its strokes")

    main.press("fold")
    draws(["list", "detail"], "display: none")
    main.press("fold")
    draws(["list", "folded", "detail"], "the folded view returns")

    main.press("shrink")
    expect(module?.sketches["folded"]?.view.frame.size == .zero, "the widget did not shrink")
    draws(["list", "folded", "detail"], "zero size")
    for button in ["hide", "fold"] {
      main.press(button)
      draws(["list", "detail"], "hidden at zero size")
      main.press(button)
      draws(["list", "folded", "detail"], "returned at zero size")
    }

    list?.stop()
    draws(["folded", "detail"], "a stopped ticket")
    size(640)
    size(1000)
    draws(["folded", "detail"], "a stopped ticket after the list returns")
    expect(module?.sketches["list"] === list && module?.mounts == count, "a view was made again")
    exit(0)
  }
}

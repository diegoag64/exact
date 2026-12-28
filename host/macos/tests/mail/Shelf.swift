extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong engine owner")
    }
    window.layoutIfNeeded()
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func expect(_ trace: String, when ready: () -> Bool = { true }) {
      let deadline = Date().addingTimeInterval(10)
      while true {
        let actual = id("trace").flatMap { host.snapshot?.text($0) }
        if actual == trace && ready() { return }
        precondition(Date() < deadline, "expected \(trace), saw \(actual ?? "no trace")")
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func port(_ name: String) -> SceneScrollView { host.views[id(name)!] as! SceneScrollView }
    func swipe(_ name: String, _ path: [CGFloat]) {
      let view = port(name)
      func post(_ name: Notification.Name) {
        NotificationCenter.default.post(name: name, object: view)
      }
      post(NSScrollView.willStartLiveScrollNotification)
      for at in path {
        let point =
          name == "rows" || name == "chapters" ? CGPoint(x: 0, y: at) : CGPoint(x: at, y: 0)
        view.contentView.scrollToPosition(point)
        post(NSScrollView.didLiveScrollNotification)
        host.flushMacScrollReports()
      }
      post(NSScrollView.didEndLiveScrollNotification)
    }
    expect("-")
    precondition(host.performAccessiblePress(id("load")!))
    expect("-") { port("books").mainAxis().maximum == 372 }
    swipe("books", [24, 0])
    expect("-!")
    swipe("books", [106])
    expect("-!BB_!")
    precondition(port("books").mainAxis().offset == 108)
    swipe("books", [264, 108])
    expect("-!BB_!!")
    precondition(host.performAccessiblePress(id("insert")!))
    expect("-!BB_!!") { port("books").mainAxis().offset == 264 }
    swipe("books", [310, 264])
    expect("-!BB_!!!")
    // Both handlers change the trace before this batch of completions is acknowledged.
    for (name, x) in [("pages", 240), ("edge", 120)] {
      let scroll = port(name)
      scroll.contentView.scrollToPosition(CGPoint(x: CGFloat(x), y: 0))
      host.enqueueMacScroll(scroll, allowQuiet: false, interactive: false)
    }
    host.flushMacScrollReports()
    expect("-!BB_!!!1_ee_")
    swipe("rows", [47])
    expect("-!BB_!!!1_ee___next")
    precondition(port("rows").mainAxis().offset == 50)
    precondition(host.performAccessiblePress(id("remove")!))
    expect("-!BB_!!!1_ee___next") { port("books").mainAxis().maximum == 372 }
    swipe("books", [298, 264])
    expect("-!BB_!!!1_ee___nextCC_!")
    swipe("chapters", [90])
    expect("-!BB_!!!1_ee___nextCC_!__Two")
    precondition(!port("grid").mainAxis().across)
    swipe("grid", [240])
    expect("-!BB_!!!1_ee___nextCC_!__TwoE_W")
  }
}

// Compile beside the clock to inspect the display link without a test hook in the app.
extension ExactModuleContext {
  func checkFrames(_ owner: NSObject) async {
    let mount = NativeMount()
    let parent = UIView()
    var shown = true
    try! mount.configure(
      owner: owner, parent: parent, node: 5, generation: 1, payload: "plain\0{}", accepted: true,
      shown: { shown }, deliver: { _, _ in })
    let events = mount.events!
    func idle() async {
      let deadline = Date().addingTimeInterval(5)
      while displayLink != nil && Date() < deadline { await Task.yield() }
      precondition(displayLink == nil && frameCallbacks.isEmpty, "the clock is still running")
    }
    var calls = 0
    let ticket = events.frames { _ in calls += 1 }
    precondition(displayLink != nil)
    fireFrames(timestamp: 1)
    precondition(calls == 1)
    shown = false
    events.updateFrames()
    await idle()
    ticket.stop()
    shown = true
    events.updateFrames()
    fireFrames(timestamp: 2)
    precondition(calls == 1, "a stopped ticket resumed")
    await idle()

    let only = events.frames { _ in calls += 1 }
    only.stop()
    fireFrames(timestamp: 3)
    precondition(calls == 1, "a stopped ticket drew before the clock stopped")
    await idle()

    let live = events.frames { _ in calls += 1 }
    precondition(displayLink != nil)
    mount.teardown()
    fireFrames(timestamp: 4)
    precondition(calls == 1, "a retired mount drew")
    await idle()
    live.stop()
  }
}

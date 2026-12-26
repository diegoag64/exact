import AVFoundation

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong session owner")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func log() -> [String] {
      let text = find("log").flatMap { host.snapshot?.text($0) } ?? ""
      return text.split(separator: " ").map(String.init)
    }
    func run(_ seconds: Double) {
      let end = Date().addingTimeInterval(seconds)
      while Date() < end {
        window.layoutIfNeeded()
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
      }
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label): \(log())") }
        run(0.01)
      }
    }
    /// The host shows each press before the next one. It would skip two that cancel out.
    func press(_ name: String) {
      until("the button \(name)") { find(name) != nil }
      guard host.performAccessiblePress(find(name)!) else { fatalError("press \(name) refused") }
      run(0.2)
    }
    /// The events of one step. Nothing may follow them.
    func expect(_ events: [String], _ what: String) {
      until(what) { log().count >= events.count }
      run(0.4)
      guard log() == events else { fatalError("\(what): \(log())") }
      clear()
    }
    /// A video that plays reports its next time soon after.
    func clear() {
      let old = log().count
      press("clear")
      until("a cleared log") { old == 0 || log().count < old }
    }
    func player() -> AVPlayer { (host.views[find("clip")!] as! SceneVideoView).player! }
    func isTime(_ word: String) -> Bool { Double(word) != nil }

    expect(["length", "8"], "a loaded video")
    press("toggle")
    until("a video that plays") { log().count > 3 }
    guard log().first == "play", log().dropFirst().allSatisfy(isTime) else {
      fatalError("a start: \(log())")
    }
    // The person pauses with the system controls, which change the player itself. A stopped player
    // can correct its time once more.
    player().pause()
    until("a pause") { log().contains("pause") }
    guard isTime(log().prefix { $0 != "pause" }.last!) else {
      fatalError("no time before a pause: \(log())")
    }
    run(0.4)
    press("toggle")
    clear()

    for _ in 0..<2 {
      press("last")
      expect(["7.7"], "a move of a paused video")
    }
    press("toggle")
    until("the end") { log().contains("ended") }
    run(0.4)
    guard log().first == "play", !log().contains("pause"), log().suffix(2) == ["8", "ended"] else {
      fatalError("the end: \(log())")
    }

    // A new `loop` keeps the video going, and a looping video has no end.
    press("toggle")
    press("toggle")
    until("a second start") { log().last(where: { !isTime($0) }) == "play" }
    clear()
    press("loop")
    press("last")
    until("a second pass") {
      let times = log().compactMap(Double.init)
      return times.contains { $0 > 7 } && times.last! < 2
    }
    guard log().allSatisfy(isTime) else { fatalError("a new loop: \(log())") }
    press("toggle")
    until("a pause of a looping video") { log().contains("pause") }
    run(0.4)
    clear()

    // The looper fails before the player has an item.
    for loops in [true, false] {
      for (film, what) in [
        (1, "a saved video that is missing"), (2, "a broken video"), (3, "a name without a file"),
      ] {
        press("next")
        expect(["error"], "\(what), loop \(loops)")
        press("loop")
        press("loop")
        run(0.4)
        guard log().isEmpty else { fatalError("\(what) \(film) failed twice: \(log())") }
      }
      if loops {
        press("rewind")
        expect(["length", "8"], "a video after a broken one")
        press("loop")
      }
    }
    host.teardownForTermination()
    print("Checked the playback of a video, its moves, its end, its loops and its failures")
  }
}

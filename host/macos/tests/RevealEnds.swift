import AppKit

var revealAnswers: [String] = []

struct ShownAuthority { let raw = OpaquePointer(bitPattern: 8)! }

extension Snapshot {
  var order: [UInt32] { [1] }
  var authority: ShownAuthority? { ShownAuthority() }
}

/// Whether the engine has a newer scene than the one that is shown.
var sceneMoved = false

func exact_session_native(
  _ session: UnsafeMutableRawPointer, _ target: inout ExactSceneTarget, _ shown: OpaquePointer,
  _ kind: UInt32, _ ticket: UInt64, _ bytes: UnsafePointer<UInt8>?, _ count: Int,
  _ queued: inout Bool
) -> Bool {
  precondition(kind == SceneNativeEvent.revealend.rawValue && target.node == 1)
  queued = !sceneMoved
  guard queued else { return true }
  let outcome = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
  revealAnswers.append("\(ticket) \(outcome)")
  return true
}

func exact_session_run_shown(_ session: UnsafeMutableRawPointer, _ ran: inout Bool) -> Bool {
  true
}

// Each way that a followed reveal can end, with AppKit's own clip animation.
MainActor.assumeIsolated {
  let window = NSWindow(
    contentRect: NSMakeRect(100, 100, 400, 300), styleMask: [.borderless], backing: .buffered,
    defer: false)
  let host = SessionView()
  host.testWindow = window
  let scroll = SceneScrollView(nodeId: 3, frame: window.contentView!.bounds)
  scroll.host = host
  host.views[3] = scroll
  window.contentView!.addSubview(scroll)
  scroll.updateExtent(CGSize(width: 400, height: 2000))
  for (id, y) in [(UInt32(11), 0), (12, 250), (13, 900)] {
    host.snapshot!.frames[id] = CGRect(x: 0, y: y, width: 400, height: 40)
    host.snapshot!.parents[id] = 3
  }
  let (instant, smooth): (UInt32, UInt32) = (12, 32 + 12)
  @MainActor func follow(
    _ ticket: UInt32, _ target: UInt32, _ kind: UInt32, tag: UInt32 = 100
  ) {
    var reveal = MacReveal()
    reveal.apply(host, ticket, tag)
    reveal.apply(host, target, kind)
  }
  @MainActor func run(_ seconds: TimeInterval = 2, until done: () -> Bool = { false }) {
    let end = Date(timeIntervalSinceNow: seconds)
    while !done(), Date() < end { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01)) }
  }
  @MainActor func expect(_ answers: [String], at offset: CGFloat? = nil, line: UInt = #line) {
    run { revealAnswers.count >= answers.count }
    // Nothing more may follow.
    run(0.4)
    let place = scroll.contentView.scrollPosition.y
    precondition(
      revealAnswers == answers && (offset ?? place) == place,
      "\(revealAnswers) at \(place), expected \(answers)", line: line)
    revealAnswers = []
  }
  follow(1, 12, instant)
  precondition(revealAnswers.isEmpty, "an answer may not run inside the batch")
  expect(["1 arrived"], at: 250)
  follow(2, 12, smooth)
  expect(["2 unchanged"], at: 250)
  // The engine sends the ticket alone when it finds no target.
  var missing = MacReveal()
  missing.apply(host, 3, 101)
  expect(["3 removed"], at: 250)
  // The answer waits until the engine takes it.
  sceneMoved = true
  follow(14, 12, instant)
  run(0.2)
  precondition(revealAnswers.isEmpty)
  sceneMoved = false
  expect(["14 unchanged"], at: 250)
  // An offset into a row is placed at once.
  follow(15, 12, Float(5).bitPattern ^ Float.infinity.bitPattern)
  expect(["15 arrived"], at: 255)
  // Scroll node 24 has no view of its own, so its row cannot be shown.
  (host.snapshot!.parents[25], host.snapshot!.parents[24]) = (24, 3)
  follow(16, 25, instant)
  expect(["16 removed"])

  // Nothing behind a dialog or a sheet can be revealed.
  scroll.revealPosition(.zero)
  host.snapshot!.groupInert = true
  follow(9, 12, smooth)
  host.snapshot!.groupInert = false
  expect(["9 removed"], at: 0)
  // Neither can what has no box, or stands in something that has none.
  for (ticket, hidden) in [(UInt32(17), UInt32(12)), (18, 26)] {
    host.snapshot!.parents[12] = 26
    host.snapshot!.parents[26] = 3
    host.snapshot!.hidden = hidden
    follow(ticket, 12, instant)
    expect(["\(ticket) removed"], at: 0)
  }
  (host.snapshot!.hidden, host.snapshot!.parents[12]) = (nil, 3)
  let sheet = NSWindow()
  host.testWindow = sheet
  follow(10, 12, instant)
  host.testWindow = window
  expect(["10 removed"], at: 0)

  // AppKit does not advance animations while the display sleeps.
  if CGDisplayIsAsleep(CGMainDisplayID()) != 0 {
    print("The display is asleep: no smooth reveal was followed.")
  } else if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
    /// Start an animation from the beginning and wait until it is under way.
    @MainActor func glide(_ ticket: UInt32, tag: UInt32 = 100) {
      scroll.revealPosition(.zero)
      follow(ticket, 12, smooth, tag: tag)
      precondition(scroll.contentView.scrollPosition.y < 50, "the smooth reveal jumped")
      run { scroll.contentView.scrollPosition.y > 50 }
      precondition(scroll.contentView.scrollPosition.y > 50, "the smooth reveal did not start")
    }
    glide(4)
    expect(["4 arrived"], at: 250)
    glide(5)
    scroll.isLiveScrolling = true
    expect(["5 interrupted"])
    scroll.isLiveScrolling = false
    glide(6)
    follow(7, 13, instant)
    expect(["6 superseded", "7 arrived"])
    glide(8)
    host.snapshot?.generation += 1
    expect(["8 removed"])
    // A list can drop a row on the way and mount it again as another node.
    glide(13, tag: 102)
    host.snapshot?.generation += 1
    expect(["13 aimed"], at: 250)
    // The target or something around it can lose its box on the way.
    for (ticket, hidden) in [(UInt32(19), UInt32(12)), (20, 26)] {
      host.snapshot!.parents[12] = 26
      glide(ticket)
      host.snapshot!.hidden = hidden
      expect(["\(ticket) removed"])
      host.snapshot!.hidden = nil
    }
    host.snapshot!.parents[12] = 3
    // A reveal that moves nothing takes nothing over, and a sheet does not stop one under way.
    glide(11)
    host.testWindow = sheet
    follow(12, 13, instant)
    run { revealAnswers.count == 2 }
    precondition(scroll.contentView.scrollPosition.y > 249, "an answer before the end")
    expect(["12 removed", "11 arrived"], at: 250)
    host.testWindow = window
  }
}

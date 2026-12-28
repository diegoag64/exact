import AppKit
import IOKit.pwr_mgt

@MainActor func syncMacWakelock(_ view: SessionView) {
  guard !view.retired, view.session != nil else { return }
  MacWakelock.attached(create: true)?.windows.sync(view)
}

@MainActor func closeMacWakelock(_ view: SessionView) {
  MacWakelock.attached(create: false)?.windows.close(view)
}

/// One display assertion belongs to the application, regardless of which window is key.
/// Other clients' assertions remain independent (LLP 1172.008.001 D2).
@MainActor final class MacWakelock: NSObject {
  lazy var windows = WindowVisibility(
    update: { [weak self] view, visible, _ in self?.sample(view, visible) },
    detach: { [weak self] id in self?.combiner.detach(id) },
    commit: { [weak self] in self?.apply() })
  private(set) var combiner = WakeCombiner()
  private(set) var assertion: IOPMAssertionID?

  static func attached(create: Bool) -> MacWakelock? {
    let app: NSObject = NSApp
    let key = unsafeBitCast(MacWakelock.self, to: UnsafeRawPointer.self)
    if let current = objc_getAssociatedObject(app, key) as? MacWakelock { return current }
    guard create else { return nil }
    let made = MacWakelock()
    objc_setAssociatedObject(app, key, made, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return made
  }

  private func sample(_ view: SessionView, _ visible: Bool) {
    let id = ObjectIdentifier(view)
    guard visible, let session = view.session
    else {
      combiner.setForeground(id, false)
      return
    }
    var record = ExactWakeRecord()
    let ready = readWakelock(session, &record)
    combiner.setForeground(id, ready)
    guard ready else { return }
    let delivery = WakeCombiner.Delivery(
      session: view.sessionId, incarnation: record.incarnation, revision: record.revision,
      held: record.held)
    combiner.deliver(id, delivery)
  }

  private func apply() {
    guard let hold = combiner.apply(current: assertion != nil) else { return }
    let result: IOReturn
    if hold {
      var id = IOPMAssertionID()
      result = IOPMAssertionCreateWithName(
        kIOPMAssertPreventUserIdleDisplaySleep as CFString,
        IOPMAssertionLevel(kIOPMAssertionLevelOn),
        "Keep the display awake for visible content" as CFString, &id)
      if result == kIOReturnSuccess { assertion = id }
    } else {
      guard let id = assertion else { return }
      result = IOPMAssertionRelease(id)
      if result == kIOReturnSuccess { assertion = nil }
    }
    combiner.confirm(assertion != nil)
    if combiner.refused {
      NSLog("AppKit wakelock display assertion change refused (%d)", result)
    }
  }
}

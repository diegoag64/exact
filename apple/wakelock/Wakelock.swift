#if canImport(UIKit)
  import UIKit

  @MainActor
  func syncWakelock(_ view: SessionView) {
    WakeCoordinator.attached(create: true)?.windows.sync(view)
  }

  /// A full-screen modal can keep a detached presenter visible.
  @MainActor
  func updateWakelockWindow(_ view: SessionView) {
    WakeCoordinator.attached(create: view.window != nil)?.windows.sync(view)
  }

  @MainActor
  func closeWakelock(_ view: SessionView) {
    WakeCoordinator.attached(create: false)?.windows.close(view)
  }

  /// UIApplication owns the idle timer shared by its windows (LLP 1172.008.001 D2).
  @MainActor
  private final class WakeCoordinator {
    private var combiner = WakeCombiner()
    lazy var windows = WindowVisibility(
      update: { [weak self] view, visible, _ in
        let id = ObjectIdentifier(view)
        self?.read(view, id)
        self?.combiner.setForeground(id, visible)
      },
      detach: { [weak self] id in self?.combiner.detach(id) },
      commit: { [weak self] in self?.apply() })

    static func attached(create: Bool) -> WakeCoordinator? {
      let app = UIApplication.shared
      let coordinatorKey = unsafeBitCast(WakeCoordinator.self, to: UnsafeRawPointer.self)
      if let held = objc_getAssociatedObject(app, coordinatorKey) as? WakeCoordinator {
        return held
      }
      guard create else { return nil }
      let made = WakeCoordinator()
      objc_setAssociatedObject(app, coordinatorKey, made, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      return made
    }

    private func read(_ view: SessionView, _ id: ObjectIdentifier) {
      guard let session = view.session else { return }
      var record = ExactWakeRecord()
      guard readWakelock(session, &record) else { return }
      let delivery = WakeCombiner.Delivery(
        session: view.snapshot.map { UInt64($0.header.session) } ?? 0,
        incarnation: record.incarnation, revision: record.revision, held: record.held)
      combiner.deliver(id, delivery)
    }

    private func apply() {
      let app = UIApplication.shared
      if let value = combiner.apply(current: app.isIdleTimerDisabled) {
        app.isIdleTimerDisabled = value
        combiner.confirm(app.isIdleTimerDisabled)
        if combiner.refused {
          NSLog("UIKit declined the idle timer change requested by wakelock")
        }
      }
    }
  }
#endif

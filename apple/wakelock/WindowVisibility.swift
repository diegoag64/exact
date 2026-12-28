import Foundation

/// Observe each session independently. A notification samples all windows before
/// the consumer applies a shared result such as the display assertion.
@MainActor final class WindowVisibility {
  private final class Notifications {
    var tokens: [NSObjectProtocol] = []

    deinit {
      for token in tokens { NotificationCenter.default.removeObserver(token) }
    }
  }

  // A view can disappear without an explicit close. Its address may already
  // belong to another view by the time the main queue handles the release.
  private final class Lifetime {
    let release: @MainActor @Sendable () -> Void

    init(_ release: @escaping @MainActor @Sendable () -> Void) {
      self.release = release
    }

    deinit { DispatchQueue.main.async(execute: release) }
  }

  private var notifications: Notifications?
  private var key: UnsafeRawPointer { UnsafeRawPointer(Unmanaged.passUnretained(self).toOpaque()) }

  private struct Sample {
    weak var view: SessionView?
    var visible: Bool
  }

  private var samples: [ObjectIdentifier: Sample] = [:]
  private let update: (SessionView, Bool, Bool) -> Void
  private let detach: (ObjectIdentifier) -> Void
  private let commit: () -> Void

  init(
    update: @escaping (_ view: SessionView, _ visible: Bool, _ changed: Bool) -> Void,
    detach: @escaping (ObjectIdentifier) -> Void,
    commit: @escaping () -> Void
  ) {
    self.update = update
    self.detach = detach
    self.commit = commit
  }

  func sync(_ view: SessionView) {
    let id = ObjectIdentifier(view)
    if samples[id]?.view == nil {
      remove(id)
      let lifetime = Lifetime { [weak self] in
        guard let self, let sample = self.samples[id], sample.view == nil else { return }
        self.remove(id)
        self.commit()
      }
      objc_setAssociatedObject(view, key, lifetime, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    if notifications == nil {
      let observers = Notifications()
      observers.tokens = Self.notifications().map { name in
        NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) {
          [weak self] _ in
          MainActor.assumeIsolated { self?.resample() }
        }
      }
      notifications = observers
    }
    sample(view)
    commit()
  }

  func close(_ view: SessionView) {
    guard samples[ObjectIdentifier(view)]?.view === view else { return }
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    remove(ObjectIdentifier(view))
    commit()
  }

  private func remove(_ id: ObjectIdentifier) {
    guard samples.removeValue(forKey: id) != nil else { return }
    if samples.isEmpty { notifications = nil }
    detach(id)
  }

  private func sample(_ view: SessionView) {
    let id = ObjectIdentifier(view)
    let visible = Self.foreground(view)
    let previous = samples[id]
    let changed = previous?.view !== view || previous?.visible != visible
    if changed { samples[id] = Sample(view: view, visible: visible) }
    // A new engine delivery can arrive without a change to the window.
    update(view, visible, changed)
  }

  private func resample() {
    for (id, previous) in samples {
      if let view = previous.view {
        sample(view)
      } else {
        remove(id)
      }
    }
    commit()
  }
}

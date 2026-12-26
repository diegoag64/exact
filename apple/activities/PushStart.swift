import ActivityKit
import ObjectiveC
import UIKit

extension ExactActivityAttributes: ActivityAttributes {}

/// Give the session the push-to-start token that ActivityKit has kept, before it opens, then each
/// new one. No version before iOS 17.2 has one.
@MainActor
func followActivities(_ view: SessionView) {
  guard #available(iOS 17.2, *) else { return }
  let key = UnsafeRawPointer(Unmanaged.passUnretained(PushStart.token).toOpaque())
  objc_setAssociatedObject(view, key, PushStart(view), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@available(iOS 17.2, *)
@MainActor
private final class PushStart {
  private typealias Live = Activity<ExactActivityAttributes>
  nonisolated static let token = NSObject()
  private weak var view: SessionView?
  private let permission = ActivityAuthorizationInfo()
  private var current = Live.pushToStartToken
  private var following: [Task<Void, Never>] = []

  init(_ view: SessionView) {
    self.view = view
    publish()
    let (changes, frequent) = (
      permission.activityEnablementUpdates, permission.frequentPushEnablementUpdates
    )
    following = [
      Task { [weak self] in
        for await token in Live.pushToStartTokenUpdates {
          self?.current = token
          self?.publish()
        }
      },
      Task { [weak self] in
        for await _ in changes { self?.publish() }
      },
      Task { [weak self] in
        for await _ in frequent { self?.publish() }
      },
    ]
  }

  deinit {
    for task in following { task.cancel() }
  }

  private func publish() {
    guard let view, let session = view.session else { return }
    // A token from before the person turned Live Activities off starts nothing.
    let token = permission.areActivitiesEnabled ? current : nil
    let hex = token?.map { String(format: "%02x", $0) }.joined()
    let text = """
      {"activities":[],"frequentPushesEnabled":\(permission.frequentPushesEnabled),\
      "pushToStartActivities":\(pushStartEntries),\
      "pushToStartToken":\(hex.map { "\"\($0)\"" } ?? "null")}
      """
    var facts = Array(text.utf8)
    switch setSessionActivities(session, &facts, facts.count) {
    case 0: break
    case 1: view.take()
    default: view.refuse(view.sessionError())
    }
  }
}

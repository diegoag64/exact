import Foundation
import ObjectiveC

// A placement can start a clock before the final paint pass. Both read the same
// policy, scoped to this session for the duration of the apply.
@MainActor private let motionKey = NSObject()

@MainActor func skipsTransitions(_ host: SessionView) -> Bool {
  objc_getAssociatedObject(host, Unmanaged.passUnretained(motionKey).toOpaque()) != nil
}

@MainActor func beginMotionUpdate(_ host: SessionView, _ revision: Revision) -> () -> Void {
  guard exact_revision_still(revision.raw) else { return {} }
  let key = Unmanaged.passUnretained(motionKey).toOpaque()
  let previous = objc_getAssociatedObject(host, key)
  objc_setAssociatedObject(host, key, motionKey, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  return { objc_setAssociatedObject(host, key, previous, .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
}

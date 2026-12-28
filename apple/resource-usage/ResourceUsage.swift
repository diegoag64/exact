import UIKit

@MainActor func resourcePreference(_ view: SessionView) -> UInt32 {
  guard #available(iOS 27, *) else { return 0 }
  return view.traitCollection.systemPrefersReducedResourceUsage ? 1 << 25 : 0
}

@MainActor private final class ResourceObservation {
  static let key = unsafeBitCast(ResourceObservation.self, to: UnsafeRawPointer.self)
}

@MainActor func observeResourcePreference(_ view: SessionView, active: Bool) {
  guard #available(iOS 27, *) else { return }
  let key = ResourceObservation.key
  if active {
    let token = view.registerForTraitChanges([UITraitSystemPrefersReducedResourceUsage.self]) {
      (view: SessionView, _: UITraitCollection) in view.scheduleViewportUpdate()
    }
    objc_setAssociatedObject(view, key, token, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  } else if let token = objc_getAssociatedObject(view, key) as? UITraitChangeRegistration {
    view.unregisterForTraitChanges(token)
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}

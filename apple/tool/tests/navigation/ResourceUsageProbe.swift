import UIKit

final class SessionView: UIView {
  var reports: [UInt32] = []
  func scheduleViewportUpdate() {
    reports.append(viewportPreferences(self))
  }
}

@main
@MainActor
struct ResourceUsageProbe {
  static func main() {
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.isHidden = false
    defer { window.isHidden = true }
    let view = SessionView(frame: window.bounds)
    window.addSubview(view)
    let bit: UInt32 = 1 << 25
    guard #available(iOS 27, *) else {
      precondition(viewportPreferences(view) & bit == 0)
      print("Reduced resource usage passed with the older iOS default")
      return
    }
    func setReduced(_ reduced: Bool) {
      window.traitOverrides.systemPrefersReducedResourceUsage = reduced
      view.updateTraitsIfNeeded()
    }
    setReduced(true)
    observeViewportPreferences(view, active: true)
    let initial = viewportPreferences(view)
    precondition(initial & bit != 0, "missing launch preference")
    setReduced(false)
    setReduced(true)
    precondition(view.reports == [initial & ~bit, initial], "expected only bit 25 to change")
    observeViewportPreferences(view, active: false)
    setReduced(false)
    precondition(view.reports.count == 2, "detached view still reporting")
    print("Reduced resource usage passed on iOS", UIDevice.current.systemVersion)
  }
}

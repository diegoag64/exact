#if canImport(UIKit)
  import UIKit

  extension WindowVisibility {
    static func notifications() -> [Notification.Name] {
      [
        UIScene.willEnterForegroundNotification, UIScene.didActivateNotification,
        UIScene.didEnterBackgroundNotification, UIScene.didDisconnectNotification,
      ]
    }

    static func foreground(_ view: SessionView) -> Bool {
      var window = view.window
      #if NAVIGATION
        window = window ?? view.modals.presentedWindow
      #endif
      guard let state = window?.windowScene?.activationState else { return false }
      return state == .foregroundActive || state == .foregroundInactive
    }
  }
#endif

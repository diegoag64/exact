import AppKit

extension WindowVisibility {
  static func notifications() -> [Notification.Name] {
    [
      NSApplication.didHideNotification, NSApplication.didUnhideNotification,
      NSWindow.didMiniaturizeNotification, NSWindow.didDeminiaturizeNotification,
      NSWindow.didChangeOcclusionStateNotification,
    ]
  }

  static func foreground(_ view: SessionView) -> Bool {
    guard !NSApp.isHidden, let window = view.window else { return false }
    return window.isVisible && !window.isMiniaturized && window.occlusionState.contains(.visible)
      && !view.isHiddenOrHasHiddenAncestor
  }
}

import UIKit

/// Asks the session's hit test for what is drawn at a point. A label takes part, though it takes
/// no touch.
private final class ContextProbe: UIEvent {
  let host: SessionView

  init(_ host: SessionView) { self.host = host }
}

/// Takes the press that its delegate lets through. A control refuses a tap recognizer of a view
/// around it, so this is none.
private final class SecondaryPress: UIGestureRecognizer {
  override func touchesBegan(_: Set<UITouch>, with _: UIEvent) { state = .recognized }
}

/// Runs `contextmenu` for a long press or a secondary click on an element without a menu of its
/// own. The window has one pair of recognizers, so one gesture runs one action, and a scroll, a
/// drag or a press keeps the rules that UIKit has for two recognizers.
@MainActor
final class ContextClick: NSObject, UIGestureRecognizerDelegate {
  private weak var host: SessionView?
  private let hold = UILongPressGestureRecognizer()
  private let click = SecondaryPress()
  private var target: UInt32?
  // The last touch in the window, or where UIKit opens a link's menu.
  private var touch = UITouch.TouchType.direct
  private var place = CGPoint.zero
  private var secondary = false
  private var held: UIKeyModifierFlags = []

  init(_ host: SessionView) {
    self.host = host
    super.init()
    for recognizer in [hold, click] {
      recognizer.delegate = self
      recognizer.addTarget(self, action: #selector(run(_:)))
    }
  }

  func move(to window: UIWindow?) {
    for recognizer in [hold, click] where recognizer.view !== window {
      recognizer.view?.removeGestureRecognizer(recognizer)
      window?.addGestureRecognizer(recognizer)
    }
  }

  func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive event: UIEvent) -> Bool {
    secondary = event.buttonMask.contains(.secondary)
    held = event.modifierFlags
    // As on a Mac, Control makes the primary button a secondary one.
    return recognizer === hold || secondary || held.contains(.control)
  }

  func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    self.touch = touch.type
    place = touch.location(in: nil)
    if recognizer === click && touch.type != .indirectPointer { return false }
    return owner(of: recognizer) != nil
  }

  /// Text that the Exact engine shapes selects a word on a long press of its own.
  func gestureRecognizer(
    _ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
  ) -> Bool {
    guard recognizer === hold, other is UILongPressGestureRecognizer, let view = other.view else {
      return false
    }
    return host?.snapshot?.node(UInt32(clamping: view.tag))?.kind == SceneKind.text.rawValue
  }

  func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
    target = owner(of: recognizer)
    return target != nil
  }

  /// The nearest element with a handler. A field, selectable text and an element with a long press
  /// or a reorder handle of its own keep that, and a view with a menu opens the menu. The edit
  /// menu of text that the Exact engine shapes counts for none. Its interaction is one for a
  /// context menu too, but no view is the delegate.
  private func owner(of recognizer: UIGestureRecognizer) -> UInt32? {
    guard let host, let scene = host.snapshot, var at = hit(in: recognizer.view) else {
      return nil
    }
    var found: UInt32?
    while at >= 0 {
      let id = UInt32(at)
      if let view = host.views[id] {
        let menus = view.interactions.compactMap {
          ($0 as? UIContextMenuInteraction)?.delegate as? UIView
        }
        // A link around the element runs its handler and then opens the link's own menu.
        if menus.contains(where: { found == nil || $0 === host }) { return nil }
        if found == nil, view is UITextInput || recognizer === hold && ownsHold(view) {
          return nil
        }
      }
      if found == nil, listens(scene, id) { found = id }
      at = scene.parent(id)
    }
    return found
  }

  /// The node under the press, unless a field covers it.
  private func hit(in window: UIView?) -> Int64? {
    guard let host else { return nil }
    var hit = window?.hitTest(place, with: ContextProbe(host))
    while let view = hit, host.views[UInt32(clamping: view.tag)] !== view {
      if view is UITextInput { return nil }
      hit = view.superview
    }
    return hit.map { Int64($0.tag) }
  }

  private func listens(_ scene: Snapshot, _ id: UInt32) -> Bool {
    scene.node(id).map(takesContextClick) == true && !scene.inert(id)
  }

  /// The nearest element with a handler at a point of a link with a menu. A modal's window has no
  /// recognizer that could know the place.
  fileprivate func listener(on link: UIView, _ point: CGPoint) -> UInt32 {
    place = link.convert(point, to: nil)
    guard let scene = host?.snapshot, var at = hit(in: link.window) else {
      return UInt32(clamping: link.tag)
    }
    while at >= 0, !listens(scene, UInt32(at)) { at = scene.parent(UInt32(at)) }
    return UInt32(clamping: at < 0 ? Int64(link.tag) : at)
  }

  @objc private func run(_ recognizer: UIGestureRecognizer) {
    guard recognizer.state == .began || recognizer === click && recognizer.state == .ended,
      let host, let id = target, let view = host.views[id],
      let input = host.snapshot?.nativeTarget(id)
    else { return }
    host.nativeInput(input, .contextmenu, value: value(host, view))
  }

  fileprivate func value(_ host: SessionView, _ view: UIView) -> String {
    let offset = view.convert(place, from: nil)
    // A modal has a window of its own.
    let client = host.window === view.window ? host.convert(place, from: nil) : place
    var flags = 0
    for (bit, key) in [UIKeyModifierFlags.shift, .control, .alternate, .command].enumerated()
    where held.contains(key) { flags |= 1 << bit }
    // As in Chromium, a long press has no button.
    let finger = touch != .indirectPointer
    if finger { flags |= touch == .pencil ? 32 : 16 }
    let buttons = secondary ? 2 : finger ? 0 : 1
    return "\(offset.x - view.bounds.minX),\(offset.y - view.bounds.minY),"
      + "\(client.x),\(client.y),0,\(buttons),\(flags)" + characterRange(view, offset)
  }
}

/// The element whose handler runs before UIKit opens a link's menu at a point, and its value.
@MainActor func linkContext(
  _ host: SessionView, _ menu: UIContextMenuInteraction, _ point: CGPoint
) -> (UInt32, String)? {
  guard let click = objc_getAssociatedObject(host, contextKey) as? ContextClick,
    let link = menu.view
  else { return nil }
  let id = click.listener(on: link, point)
  return (id, click.value(host, host.views[id] ?? link))
}

/// `OwnHold` replaces this for an app with gestures.
@MainActor private func ownsHold(_: some UIView) -> Bool { false }

/// `CharacterRange` replaces this for an app that reads the character.
@MainActor private func characterRange(_: some UIView, _: CGPoint) -> String { "" }

@MainActor private func takesContextClick(_ node: ExactSceneNode) -> Bool {
  node.flags & (SceneFlag.nativeContextMenu | SceneFlag.disabled) == SceneFlag.nativeContextMenu
}

/// Whether a node needs a view of its own for a probe to find.
@MainActor func contextView(_: SessionView, _ node: ExactSceneNode) -> Bool {
  node.flags & SceneFlag.nativeContextMenu != 0
}

/// Whether a probe stops at this box.
@MainActor func contextBox(_: UIView, _ node: ExactSceneNode, _ event: UIEvent?) -> Bool {
  event is ContextProbe && takesContextClick(node)
}

/// The text that a probe finds, also where a control takes the touches of its label.
@MainActor func contextLabel(_ view: UIView, _ point: CGPoint, _ event: UIEvent?) -> UIView? {
  guard let host = (event as? ContextProbe)?.host, !view.isHidden, view.bounds.contains(point),
    let node = host.snapshot?.node(UInt32(clamping: view.tag)),
    node.kind == SceneKind.text.rawValue, takesContextClick(node)
  else { return nil }
  return view
}

private let contextKey = unsafeBitCast(ContextClick.self, to: UnsafeRawPointer.self)

extension SessionView {
  override func willMove(toWindow window: UIWindow?) {
    super.willMove(toWindow: window)
    // A fullscreen modal can take the session out of the window that shows the modal.
    guard let window else { return }
    let found = objc_getAssociatedObject(self, contextKey) as? ContextClick
    let click = found ?? ContextClick(self)
    if found == nil {
      objc_setAssociatedObject(self, contextKey, click, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    click.move(to: window)
  }
}

@MainActor func closeContextClick(_ host: SessionView) {
  (objc_getAssociatedObject(host, contextKey) as? ContextClick)?.move(to: nil)
  objc_setAssociatedObject(host, contextKey, nil, .OBJC_ASSOCIATION_ASSIGN)
}

import UIKit

enum SceneTable: UInt32 { case pointertarget, transform, effect }
struct SceneRevision {
  struct Row { var node: UInt32 }
  struct Removal { var table: UInt32, key: UInt64 }
  var pointer_targets: [Row] = []
  var effects: [Row] = []
  var removals: [Removal] = []
}
struct ExactScenePointerTarget { var down = 1, motion = 1, up = 1 }
struct ExactSceneEffect { var interactive = 1 }
struct ExactSceneTransform { var touch_action = 0 }
struct NativeTarget {}
enum SceneNativeEvent { case pointerdown, pointerup, pointermove, pointercancel }
final class Snapshot {
  var pointer = ExactScenePointerTarget()
  var effect = ExactSceneEffect()
  func nativeTarget(_ id: UInt32) -> NativeTarget? { NativeTarget() }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .pointertarget: return pointer as? T
    case .effect: return effect as? T
    case .transform: return ExactSceneTransform() as? T
    }
  }
}
class SessionView: UIView {
  var events: [SceneNativeEvent] = []
  var snapshot: Snapshot? = Snapshot()
  func nativeInput(_ target: NativeTarget, _ event: SceneNativeEvent, value: String) {
    events.append(event)
  }
}
class Finger: UITouch {
  var hit: UIView!
  override var view: UIView? { hit }
  override func location(in view: UIView?) -> CGPoint { .zero }
}
@main struct Probe {
  @MainActor static func main() {
    let host = SessionView()
    let scroll = UIScrollView()
    let view = UILabel()
    host.addSubview(scroll)
    scroll.addSubview(view)
    let snapshot = host.snapshot!
    func bind(_ id: UInt32) -> UIGestureRecognizer {
      applyPointer(host, snapshot, view, id, true)
      return view.gestureRecognizers!.first!
    }
    let event = UIEvent()
    let touch = Finger()
    touch.hit = view
    let original = bind(1)
    original.touchesBegan([touch], with: event)
    original.touchesMoved([touch], with: event)
    resetLinkedView(host, 1, view)
    precondition(!hasPointer(view) && original.view == nil, "pooled row still tracks its touch")
    let reused = bind(2)
    snapshot.pointer.down = 0
    var gates = Set<UInt32>()
    let revision = SceneRevision(pointer_targets: [.init(node: 2)])
    host.pointerGates(revision, snapshot, &gates)
    precondition(gates == [2] && bind(2) === reused)
    host.events = []
    reused.touchesBegan([touch], with: event)
    reused.touchesEnded([touch], with: event)
    precondition(host.events == [.pointerup], "reused row kept its old handlers or contact")
    retireLinkedView(host, 2, view, departing: false, held: false)
    precondition(!hasPointer(view))
    let active = bind(3)
    active.touchesBegan([touch], with: event)
    NotificationCenter.default.post(name: UIApplication.willResignActiveNotification, object: nil)
    NotificationCenter.default.post(name: UIApplication.didBecomeActiveNotification, object: nil)
    precondition(host.events == [.pointerup, .pointercancel])
    snapshot.effect.interactive = 0
    view.isUserInteractionEnabled = false
    applyPointer(host, snapshot, view, 3, true)
    precondition(!view.isUserInteractionEnabled && !hasPointer(view))
  }
}

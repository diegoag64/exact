// A turn can cross many stops. Compare the mounted elements only at the final offset,
// including when UIKit paged without consulting the projected-stop solver.
extension SnapAreas {
  func element(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ vertical: Bool, _ rest: SnapRest, rtl: Bool
  ) -> UInt32? {
    guard let areas = groups[id],
      let (edge, length) = Self.edges(vertical, port, rest.visible)
    else { return nil }
    let at = vertical ? rest.at.y : rest.at.x
    let low = vertical ? rest.range.minY : rest.range.minX
    let high = vertical ? rest.range.maxY : rest.range.maxX
    var best: (distance: CGFloat, start: Float, node: UInt32)?
    for area in areas.values {
      guard let stop = Self.stop(area, vertical, edge: edge, length: length, near: at)
      else { continue }
      let distance = abs(max(low, min(high, stop)) - at)
      guard port.mandatory != 0 || distance <= length / 3 else { continue }
      // At a clamped edge take the first area along the axis, independent of dictionary order.
      let start = vertical ? area.y : rtl ? -(area.x + area.width) : area.x
      let entry = (distance, start, area.node)
      if best.map({ entry < $0 }) ?? true { best = entry }
    }
    return best?.node
  }
}

@MainActor private final class SnapSelection {
  static let key = unsafeBitCast(SnapSelection.self, to: UnsafeRawPointer.self)
  let owner: UInt32
  let generation: UInt32
  // A shelf can mount empty. Only its first targets establish the initial selection.
  static let empty = "0,0,0,0"
  var elements: String?

  init(_ node: ExactSceneNode, _ elements: String) {
    owner = node.node
    generation = node.generation
    self.elements = elements == Self.empty ? nil : elements
  }
}

@MainActor private func snapElements(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> String? {
  let id = node.node
  guard let port: ExactSceneSnapPort = scene.row(id, .snapport),
    let rest = snapRest(host, scene, id, liveOffset: true)
  else { return nil }
  func axis(_ vertical: Bool) -> String {
    let rtl = node.flags & SceneFlag.layoutRtl != 0
    guard let target = scene.snapAreas.element(id, port, vertical, rest, rtl: rtl),
      let generation = scene.node(target)?.generation
    else { return "0,0" }
    return "\(target),\(generation)"
  }
  return "\(axis(true)),\(axis(false))"
}

// Scroll offsets have one reporting axis. A snap target can change on either axis.
@MainActor func snapsAlong(_ scene: Snapshot, _ id: UInt32, _ across: Bool) -> Bool {
  guard let extent: ExactSceneScrollExtent = scene.row(id, .scrollextent),
    extent.scroll_events & 2 != 0,
    let port: ExactSceneSnapPort = scene.row(id, .snapport)
  else { return false }
  return port.axes & (across ? 1 : 2) != 0
}

@MainActor func noteSnapStarts(_ host: SessionView, _ scene: Snapshot, _ revision: Revision) {
  var owners = Set(revision.snapports.lazy.map(\.node))
  owners.formUnion(revision.snapareas.lazy.map(\.owner))
  for id in owners {
    guard let view = host.views[id], let node = scene.node(id),
      let extent: ExactSceneScrollExtent = scene.row(id, .scrollextent),
      extent.scroll_events & 2 != 0
    else { continue }
    if let last = objc_getAssociatedObject(view, SnapSelection.key) as? SnapSelection,
      last.owner == id, last.generation == node.generation, last.elements != nil
    {
      continue
    }
    guard let value = snapElements(host, scene, node) else { continue }
    objc_setAssociatedObject(
      view, SnapSelection.key, SnapSelection(node, value), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}

@MainActor func reportSnapChange(_ host: SessionView, _ target: ExactSceneTarget) {
  guard let scene = host.snapshot, scene.header.revision == target.revision,
    let view = host.views[target.node],
    let last = objc_getAssociatedObject(view, SnapSelection.key) as? SnapSelection,
    last.owner == target.node, last.generation == target.generation,
    let node = scene.node(target.node), node.generation == target.generation,
    let now = snapElements(host, scene, node),
    now != (last.elements ?? SnapSelection.empty)
  else { return }
  if postSnapChange(host, scene, target, now) { last.elements = now }
}

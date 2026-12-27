// A snap area can move between scroll views without changing its node.
// Keep the last owner so a removal or move touches only its previous group.
struct SnapAreas {
  private(set) var owner: [UInt32: UInt32] = [:]
  private var groups: [UInt32: [UInt32: ExactSceneSnapArea]] = [:]

  private mutating func remove(_ node: UInt32) {
    guard let id = owner.removeValue(forKey: node) else { return }
    groups[id]?.removeValue(forKey: node)
    if groups[id]?.isEmpty == true { groups.removeValue(forKey: id) }
  }

  mutating func apply(_ revision: Revision) {
    if revision.header.whole != 0 {
      self = Self()
    } else if !owner.isEmpty {
      for removal in revision.removals
      where removal.table == SceneTable.snaparea.rawValue
        || removal.table == SceneTable.node.rawValue
      {
        remove(UInt32(truncatingIfNeeded: removal.key))
      }
    }
    for area in revision.snapareas {
      if owner[area.node] != area.owner {
        remove(area.node)
        owner[area.node] = area.owner
      }
      groups[area.owner, default: [:]][area.node] = area
    }
  }

  // UIKit pages only to multiples of the viewport. Holes, partial-width
  // items, scroll padding and optional stops still use the authored solver.
  func pagesByWidth(
    _ id: UInt32, _ port: ExactSceneSnapPort, origin: CGFloat, width: CGFloat, content: CGFloat
  ) -> Bool {
    guard port.axes == 1, port.mandatory != 0, port.padding_left == 0, port.padding_right == 0,
      width > 0, let areas = groups[id], areas.count > 1,
      abs(CGFloat(areas.count) * width - content) < 0.5
    else { return false }
    var covered = Set<Int>()
    for area in areas.values {
      let x = CGFloat(area.x) - origin
      let page = (x / width).rounded()
      guard area.stop_always != 0, area.x_align != 0,
        abs(CGFloat(area.width) - width) < 0.5, abs(x - page * width) < 0.5,
        page >= 0, page < CGFloat(areas.count), covered.insert(Int(page)).inserted
      else { return false }
    }
    return true
  }

  /// Whether the view always rests at a horizontal stop, and each is at least as wide as the view.
  func fillWidth(_ id: UInt32, _ port: ExactSceneSnapPort, _ width: CGFloat) -> Bool {
    port.axes == 1 && port.mandatory != 0
      && groups[id]?.values.allSatisfy {
        $0.x_align != 0 && CGFloat($0.width) > width - 0.5
      } == true
  }

  /// The offset where an area rests on one axis, before the range limits it. An area longer than
  /// the view rests wherever it fills the view.
  private static func stop(
    _ area: ExactSceneSnapArea, _ vertical: Bool, edge: CGFloat, length: CGFloat, near: CGFloat
  ) -> CGFloat? {
    let start = CGFloat(vertical ? area.y : area.x) - edge
    let excess = CGFloat(vertical ? area.height : area.width) - length
    let align = vertical ? area.y_align : area.x_align
    if align != 0, excess > 0 { return max(start, min(start + excess, near)) }
    switch align {
    case 1: return start
    case 2: return start + excess
    case 3: return start + excess / 2
    default: return nil
    }
  }

  private static func edges(_ vertical: Bool, _ port: ExactSceneSnapPort, _ visible: CGRect)
    -> (edge: CGFloat, length: CGFloat)?
  {
    let leading = CGFloat(vertical ? port.padding_top : port.padding_left)
    let trailing = CGFloat(vertical ? port.padding_bottom : port.padding_right)
    let length = (vertical ? visible.height : visible.width) - leading - trailing
    guard port.axes & (vertical ? 2 : 1) != 0, length > 0 else { return nil }
    return ((vertical ? visible.minY : visible.minX) + leading, length)
  }

  /// The area at which the view rests on one axis. At the end of the range several areas can share
  /// one offset. The one whose own stop is nearest counts.
  func resting(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ vertical: Bool, at offset: CGPoint,
    range: CGRect, visible: CGRect
  ) -> UInt32? {
    guard let (edge, length) = Self.edges(vertical, port, visible) else { return nil }
    let at = vertical ? offset.y : offset.x
    let (low, high) = vertical ? (range.minY, range.maxY) : (range.minX, range.maxX)
    var best: (distance: CGFloat, node: UInt32)?
    for area in (groups[id] ?? [:]).values {
      guard let stop = Self.stop(area, vertical, edge: edge, length: length, near: at),
        abs(max(low, min(high, stop)) - at) <= 0.5
      else { continue }
      let one = (abs(stop - at), area.node)
      if best.map({ one < $0 }) ?? true { best = one }
    }
    return best?.node
  }

  /// Where the view rests at that area now. A `mandatory` view whose area is gone takes the
  /// nearest one.
  func offset(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ vertical: Bool, resting node: UInt32,
    near offset: CGPoint, range: CGRect, visible: CGRect
  ) -> CGFloat {
    let at = vertical ? offset.y : offset.x
    guard let (edge, length) = Self.edges(vertical, port, visible) else { return at }
    guard let area = groups[id]?[node],
      let stop = Self.stop(area, vertical, edge: edge, length: length, near: at)
    else {
      guard port.mandatory != 0 else { return at }
      let nearest = target(id, port, offset, range: range, visible: visible)
      return vertical ? nearest.y : nearest.x
    }
    let (low, high) = vertical ? (range.minY, range.maxY) : (range.minX, range.maxX)
    return max(low, min(high, stop))
  }

  /// The side to which a release flicks on each axis, or 0. `speed` is in points a second. A finger
  /// that turned back flicks from the place where it lifts, and `origin` moves there.
  static func flick(
    _ port: ExactSceneSnapPort, speed: CGPoint, from start: CGPoint, to now: CGPoint,
    origin: inout CGPoint
  ) -> CGPoint {
    func side(_ speed: CGFloat, _ start: CGFloat, _ now: CGFloat, _ origin: inout CGFloat)
      -> CGFloat
    {
      guard abs(speed) > 250 else { return 0 }
      if speed * (now - start) < 0 { origin = now }
      return speed < 0 ? -1 : 1
    }
    // The arc of a thumb is no flick on the other axis.
    if port.axes == 2 || port.axes == 3 && abs(speed.x) < abs(speed.y) {
      return CGPoint(x: 0, y: side(speed.y, start.y, now.y, &origin.y))
    }
    return CGPoint(x: side(speed.x, start.x, now.x, &origin.x), y: 0)
  }

  // Visible edges and proposed position use the same coordinates as the host range.
  // The host supplies all three together when scrolling settles.
  // `flick` holds the sign of the speed at release on each axis, and 0 for a slow release.
  func target(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ proposed: CGPoint,
    range: CGRect, visible: CGRect, dragOrigin: CGPoint? = nil, flick: CGPoint = .zero
  ) -> CGPoint {
    guard let areas = groups[id] else { return proposed }
    func axis(_ vertical: Bool, _ projected: CGFloat) -> CGFloat {
      guard let (edge, length) = Self.edges(vertical, port, visible) else { return projected }
      let low = vertical ? range.minY : range.minX
      let high = vertical ? range.maxY : range.maxX
      let origin = dragOrigin.map { max(low, min(high, vertical ? $0.y : $0.x)) }
      let way = port.mandatory != 0 ? (vertical ? flick.y : flick.x) : 0
      var ahead: CGFloat?
      var barrier: CGFloat?
      var nearest = projected
      var distance = CGFloat.infinity
      for area in areas.values {
        guard let stop = Self.stop(area, vertical, edge: edge, length: length, near: projected)
        else { continue }
        let candidate = max(low, min(high, stop))
        // Momentum cannot pass the first mandatory stop from the touch-down page. Quick flicks can
        // project behind that page, but a flick only stops on its own side.
        // Iterate all areas even after an exact hit: scene rows are unordered.
        if area.stop_always != 0, let origin {
          if way >= 0 && candidate > origin + 0.5 && candidate <= projected {
            barrier = min(barrier ?? high, candidate)
          } else if way <= 0 && candidate < origin - 0.5 && candidate >= projected {
            barrier = max(barrier ?? low, candidate)
          }
        }
        let delta = abs(candidate - projected)
        if way != 0, let origin, way * (candidate - origin) > 0.5,
          ahead.map({ (delta, way * candidate) < (abs($0 - projected), way * $0) }) ?? true
        {
          ahead = candidate
        }
        if delta < distance || (delta == distance && candidate < nearest) {
          nearest = candidate
          distance = delta
        }
      }
      if let barrier { return barrier }
      // A flick turns to the next stop even if its projection falls short of halfway.
      if let ahead { return ahead }
      return port.mandatory != 0 || distance <= length / 3 ? nearest : projected
    }
    return CGPoint(x: axis(false, proposed.x), y: axis(true, proposed.y))
  }
}

/// Where a scroller rests, or where its turn ends.
struct SnapRest {
  let at: CGPoint
  let range, visible: CGRect
  /// A list that measures its rows again moves its offset with them.
  let placesRows: Bool
}

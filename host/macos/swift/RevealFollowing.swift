import AppKit

@MainActor func followMacReveal(
  _ host: SessionView, _ id: UInt32, _ kind: UInt32, _ ticket: (id: UInt32, row: Bool)?,
  _ reveal: @escaping () -> Void
) -> Bool {
  let results = RevealResults.of(host) { [weak host] ticket, outcome in
    guard let host, !host.retired, let session = host.session else { return true }
    guard let scene = host.snapshot, let root = scene.order.first, let node = scene.node(root)
    else { return false }
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: root, generation: node.generation)
    guard
      postAppNativeEventWithRequest(
        session, target, SceneNativeEvent.revealend.rawValue, UInt64(ticket), outcome, scene)
    else { return false }
    host.take()
    return true
  }
  guard kind != 101 else {
    results.missing(id)
    return true
  }
  let generation = host.snapshot?.node(id)?.generation
  var scrolls: [(id: UInt32, view: SceneScrollView)] = []
  var possible = generation != nil && host.snapshot?.inert(id) == false
  var path = [id]
  var parent = host.snapshot?.parent(id) ?? -1
  while parent >= 0 {
    let key = UInt32(parent)
    path.append(key)
    if let view = host.views[key] as? SceneScrollView {
      scrolls.append((key, view))
    } else if let node = host.snapshot?.node(key), node.flags & SceneFlag.scrolls != 0 {
      possible = false
    }
    parent = host.snapshot?.parent(key) ?? -1
  }
  let boxed = { [weak host] (path: ArraySlice<UInt32>) in
    !path.contains { host?.snapshot?.displayNone($0) == true }
  }
  var aims: [UInt32: CGPoint] = [:]
  let glance = { [weak host] () -> RevealResults.Glance in
    let shown = host?.snapshot?.node(id)?.generation == generation
    // A list drops a distant row on the way and mounts it again as another node.
    guard host != nil, shown || ticket?.row == true,
      boxed(shown ? path[...] : path.drop { $0 != scrolls.first?.id }),
      scrolls.allSatisfy({ $0.view.window != nil && !$0.view.isHiddenOrHasHiddenAncestor })
    else { return .init() }
    // An offset into a row is placed at once.
    if kind < 48, shown { aims = results.measure(reveal) }
    return .init(
      places: .init(
        uniqueKeysWithValues: scrolls.map { ($0.id, $0.view.contentView.scrollPosition) }),
      aims: aims, shown: shown, held: scrolls.contains(where: \.view.isLiveScrolling))
  }
  possible =
    possible && boxed(path[...]) && scrolls.allSatisfy { $0.view.window === macInputWindow(host) }
  results.follow(ticket?.id, possible: possible, glance, reveal: reveal)
  return true
}

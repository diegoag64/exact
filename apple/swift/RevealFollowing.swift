import UIKit

extension SessionView {
  func followReveal(_ batch: ArraySlice<(UInt32, UInt32)>) -> Bool {
    guard let first = batch.first, let (kind, id) = batch.last, kind != 56 else { return false }
    let results = RevealResults.of(self) { [weak self] ticket, outcome in
      guard let self, self.session != nil else { return true }
      guard let scene = self.snapshot, let root = scene.order.first,
        let target = scene.nativeTarget(root)
      else { return false }
      return self.nativeInput(
        target, .revealend, request: UInt64(ticket), value: outcome, reportError: false)
    }
    guard kind != 101 else {
      results.missing(id)
      return true
    }
    let row = first.0 == 102
    let ticket = row || first.0 == 100 ? first.1 : nil
    let command = ticket == nil ? batch : batch.dropFirst()
    let generation = snapshot?.node(id)?.generation
    var scrolls: [(id: UInt32, view: UIScrollView)] = []
    var possible = generation != nil && snapshot?.inert(id) == false
    var path = [id]
    var parent = snapshot?.parent(id) ?? -1
    while let key = UInt32(exactly: parent) {
      path.append(key)
      if let view = views[key] as? UIScrollView {
        scrolls.append((key, view))
      } else if let node = snapshot?.node(key), node.flags & SceneFlag.scrolls != 0 {
        possible = false
      }
      parent = snapshot?.parent(key) ?? -1
    }
    let boxed = { [weak self] (path: ArraySlice<UInt32>) in
      !path.contains { self?.snapshot?.displayNone($0) == true }
    }
    var aims: [UInt32: CGPoint] = [:]
    let glance = { [weak self] () -> RevealResults.Glance in
      let shown = self?.snapshot?.node(id)?.generation == generation
      // A list drops a distant row on the way and mounts it again as another node.
      guard let self, shown || row,
        boxed(shown ? path[...] : path.drop { $0 != scrolls.first?.id }),
        scrolls.allSatisfy({ $0.view.window != nil && !$0.view.isHidden })
      else { return .init() }
      // An offset into a row is placed at once.
      if kind < 48, shown { aims = results.measure { self.revealElement(command) } }
      return .init(
        places: .init(uniqueKeysWithValues: scrolls.map { ($0.id, $0.view.contentOffset) }),
        aims: aims, shown: shown,
        held: scrolls.contains { $0.view.isTracking || $0.view.isDragging })
    }
    results.follow(ticket, possible: possible && boxed(path[...]), glance) {
      revealElement(command)
    }
    return true
  }
}

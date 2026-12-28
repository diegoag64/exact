import UIKit

/// The scroller at the top of a page that has a large title and no `navigationScroll`.
/// Of nested scrollers it is the outer one. Scrollers beside each other give none.
@MainActor
func titleScroll(_ host: SessionView, _ node: UInt32, _ c: UIViewController) -> UIScrollView? {
  guard host.viewportCover, c.navigationItem.largeTitleDisplayMode == .always else { return nil }
  let tops = (host.scrollInsets.scrolls[node] ?? []).compactMap { host.views[$0] as? UIScrollView }
    .filter {
      $0.contentSize.width <= $0.bounds.width + 1 && $0.convert($0.bounds, to: c.view).minY < 1
    }
  return tops.first { page in tops.allSatisfy { $0.isDescendant(of: page) } }
}

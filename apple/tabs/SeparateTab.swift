import UIKit

/// `tabPlacement="separate"` sets the search tab apart. iOS 26 does so for every search tab. Its
/// field, if the page has one, still waits for a tap. On the rail of an iPhone Duo UIKit throws
/// when a bar takes prominence a second time, so this never clears it.
@available(iOS 18.0, *)
@MainActor func separateSearchTab(
  _ tabs: UITabBarController, _ scene: Snapshot, _ items: [TabBarHost.ItemSpec]
) {
  guard #available(iOS 27.0, *), tabs.prominentTabIdentifier == nil,
    let (search, item) = zip(tabs.tabs, items).first(where: { $0.0 is UISearchTab }),
    let row: ExactSceneTabBarItem = scene.row(item.node, .tabbaritem),
    row.flags & 1 << 5 != 0
  else { return }
  tabs.prominentTabIdentifier = search.identifier
}

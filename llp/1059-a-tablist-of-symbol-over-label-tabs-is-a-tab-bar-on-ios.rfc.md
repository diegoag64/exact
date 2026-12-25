# LLP 1059: A tablist of symbol-over-label tabs is a tab bar on iOS

**Type:** RFC
**Status:** Stub; public text pending

On iOS a horizontal `role="tablist"` is presented by the shape of its tabs: tabs that are each one image or one label become a `UISegmentedControl`, tabs that are each a symbol plus a label become a `UITabBar`, and anything else stays as authored.

On iOS 26 and later, the root tablist’s `tab-bar-minimize` sets the native bar’s scroll behavior. The default is `automatic`.

On iOS 18 and later, `toolbarPlacement="sidebar-adaptable"` on the root tablist sets `UITabBarController.mode` to `.tabSidebar`. UIKit decides when a sidebar can be shown and owns its visibility. A tab keeps its `UITab` and its navigation stack by node while tabs beside it come, go or move, so an open sidebar and an open screen stay. `TabBar.adaptive` carries the request. Only an app that names the placement links `SidebarTabs.swift`. The Mac accepts the placement and keeps the row until it has a sidebar of its own. A host without a native sidebar refuses the literal word, and a value that follows `page.platform` names it for iOS alone.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.

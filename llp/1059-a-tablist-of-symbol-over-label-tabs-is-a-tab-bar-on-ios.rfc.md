# LLP 1059: A tablist of symbol-over-label tabs is a tab bar on iOS

**Type:** RFC
**Status:** Stub; public text pending

On iOS a horizontal `role="tablist"` is presented by the shape of its tabs: tabs that are each one image or one label become a `UISegmentedControl`, tabs that are each a symbol plus a label become a `UITabBar`, and anything else stays as authored.

On iOS 26 and later, the root tablist’s `tab-bar-minimize` sets the native bar’s scroll behavior. The default is `automatic`.

On iOS 18 and later, `toolbarPlacement="sidebar-adaptable"` on the root tablist sets `UITabBarController.mode` to `.tabSidebar`. UIKit decides when a sidebar can be shown and owns its visibility. A tab keeps its `UITab` and its navigation stack by node while tabs beside it come, go or move, so an open sidebar and an open screen stay. `TabBar.adaptive` carries the request. Only an app that names the placement links `SidebarTabs.swift`. On macOS the same tabs are the source list of an `NSSplitViewController`, the row in the page is covered, and the scene is the content item, so its viewport is the width beside the list. The list never owns the selection: a click or an arrow key presses the tab, and the list follows the published `TabBarItem`, so a refused press changes nothing. Only an app that names the placement links `TabSidebar.swift`. Without the placement the Mac draws the authored row. A host without a native sidebar refuses the literal word, and a value that follows `page.platform` names it for iOS and macOS.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.

use std::fs;

use super::{acquire_simulator, compile_tab_bar_host, repo_root, run_on_sim};

const TAB_STACK_PROBE_SWIFT: &str = include_str!("TabStackProbe.swift");

#[test]
fn realized_tab_stacks_stay_attached_and_lazy_tabs_defer_selection() {
    let tab_src = fs::read_to_string(repo_root().join("apple/tabs/TabBarHost.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        compile_tab_bar_host(
            tmp.path(),
            src,
            TAB_STACK_PROBE_SWIFT,
            name,
            &["NAVIGATION", "NATIVE_HINTS"],
        )
    };
    let bin = compile(&tab_src, "tab_stack");
    let seeds = [
        (
            "uses-inert",
            "snapshot.acceptsTarget(node.node, generation: node.generation),",
            "!snapshot.inert(node.node),",
            "realized tab must allow direct UIKit selection",
        ),
        (
            "row-guard-before-owner",
            "guard outlet == outletNode, let session = sessionView, let scene = session.snapshot,\n        entries.allSatisfy({ $0.presented_stack != 0 })",
            "guard outlet == outletNode, let session = sessionView, let scene = session.snapshot,\n        let bar: ExactSceneTabBar = scene.row(barNode, .tabbar), bar.outlet == outlet,\n        entries.allSatisfy({ $0.presented_stack != 0 })",
            "collapsing 2-tab to 1-tab while selecting B must switch outlet to B's existing navB even without a bar row",
        ),
        (
            "ignores-owner-nav",
            "guard let ownerNav = slot.children.first as? UINavigationController,",
            "guard false, let ownerNav = slot.children.first as? UINavigationController,",
            "hiding A while selecting B must switch outlet to B's existing navB before presentEntries",
        ),
        (
            "allows-lazy",
            "nav.viewControllers.allSatisfy({ vc in session.controllers.values.contains { $0 === vc } })\n      else { return false }",
            "nav.viewControllers.allSatisfy({ vc in session.controllers.values.contains { $0 === vc } })\n      else { return true }",
            "lazy tab must defer UIKit selection until its stack exists",
        ),
        (
            "ignores-ack",
            "session.acknowledgement == nil,",
            "",
            "unacknowledged turn must defer direct UIKit selection",
        ),
        (
            "ignores-retired",
            "nav.viewControllers.allSatisfy({ vc in session.controllers.values.contains { $0 === vc } })",
            "true",
            "retired controller in inactive slot must defer UIKit selection",
        ),
        (
            "keeps-split-nav",
            "if session.splitColumnCount(outlet) > 1, let outgoing = self.adoptedNav {",
            "if false && session.splitColumnCount(outlet) > 1, let outgoing = self.adoptedNav {",
            "leaving multi-column tab must detach its narrow split nav from slot1",
        ),
        (
            "skips-prepare",
            "if let slot, adoptedNav?.parent === slot { return }",
            "return;",
            "tab 1 must receive its own UINavigationController",
        ),
        (
            "leaks-inactive",
            "detachInactiveSlotNavs(except: nil)",
            "let _ = adoptedNav",
            "teardown must detach inactive nav1 and clear its delegate",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(n, old, new, fail)| {
            let src = tab_src.replacen(old, new, 1);
            assert_ne!(src, tab_src, "seed {n}: anchor missing");
            (*n, compile(&src, &format!("tab_stack_{n}")), *fail)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    if stdout.contains("TAB_STACK_SKIPPED") {
        return;
    }
    assert!(
        res.status.success() && stdout.contains("TAB_STACK_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

const TAB_TITLE_PROBE_SWIFT: &str = r##"
import UIKit

@main
@MainActor
struct TabTitleMain {
  static func main() {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let session = SessionView(frame: window.bounds)
    window.addSubview(session)
    window.isHidden = false
    var failures: [String] = []
    func check(_ ok: Bool, _ message: String) { if !ok { failures.append(message) } }

    let snap = Snapshot()
    snap.all = [1, 10, 2, 3, 4]
    snap.parents = [1: -1, 10: 1, 2: 1, 3: 2, 4: 2]
    snap.kids = [1: [10, 2], 2: [3, 4]]
    snap.tabBarRow = ExactSceneTabBar(node: 2, outlet: 10, selected_index: 0, hidden: 0, accessory: 0)
    snap.itemRows[3] = ExactSceneTabBarItem(node: 3, bar: 2, ordinal: 0, flags: 1)
    snap.itemRows[4] = ExactSceneTabBarItem(node: 4, bar: 2, ordinal: 1, flags: 1 << 3)
    snap.sideTexts.texts[3] = "4:Home10:house.fill0:"
    snap.sideTexts.texts[4] = "7:Profile6:person0:"
    session.snapshot = snap
    session.syncTabBarHost()
    guard let tbc = session.subviews.compactMap({ $0.next as? UITabBarController }).first else {
      fputs("FAIL: missing tab controller\n", stderr)
      exit(2)
    }
    func verify(_ phase: String, _ name: String, title: String = "", image: Bool = true) {
      let face: (title: String, image: UIImage?, label: String?)
      if #available(iOS 18.0, *) {
        guard tbc.tabs.count == 2 else {
          failures.append("\(phase): missing tabs")
          return
        }
        check(tbc.tabs[0].title == "Home", "\(phase): lost Home title")
        let tab = tbc.tabs[1]
        face = (tab.title, tab.image, tab.accessibilityLabel)
      } else {
        guard let items = tbc.tabBar.items, items.count == 2 else {
          failures.append("\(phase): missing items")
          return
        }
        check(items[0].title == "Home", "\(phase): lost Home title")
        let item = items[1]
        face = (item.title ?? "", item.image, item.accessibilityLabel)
      }
      check(face.title == title, "\(phase): title was '\(face.title)'")
      check((face.image != nil) == image, "\(phase): unexpected image presence")
      check(face.label == name, "\(phase): accessibility label was '\(face.label ?? "nil")'")
    }

    verify("built", "Profile")
    snap.sideTexts.texts[4] = "7:Account6:person0:"
    session.syncTabBarHost()
    verify("updated", "Account")
    snap.itemRows[4]?.flags = 0
    session.syncTabBarHost()
    verify("text added", "Account", title: "Account")
    snap.itemRows[4]?.flags = 1 << 3
    session.syncTabBarHost()
    verify("text removed", "Account")
    snap.sideTexts.texts[4] = "7:Account18:assets/missing.png0:"
    session.syncTabBarHost()
    verify("missing icon", "Account", title: "Account", image: false)
    snap.sideTexts.texts[4] = "7:Account6:person0:"
    session.syncTabBarHost()
    verify("restored icon", "Account")
    if #available(iOS 18.0, *) {
      snap.itemRows[4]?.flags = (1 << 3) | (1 << 2)
      session.syncTabBarHost()
      check(tbc.tabs.last is UISearchTab, "missing search tab")
      verify("search", "Account")
    }

    let loader = session.imageLoader
    let pad = tbc.traitCollection.userInterfaceIdiom == .pad
    if #available(iOS 17.0, *) { tbc.traitOverrides.horizontalSizeClass = .regular }
    loader.points = pad && tbc.traitCollection.horizontalSizeClass == .regular ? 17 : 23
    for source in [
      "https://xn--9ca.example/a.png", "https://a-b.example:443/~a_b-9?q",
      "https://example.org/%C3%A9", "https://example.org/a%2Eb?%41",
      "https://example.org/a", "https://example.org/%61",
      "https://example.org/u/1?v=4&s=64", "https://example.org/!$&'()*+,;=:@/a?/b?c=d+e@f",
    ] {
      let spelling = URL(string: source)?.absoluteString
      check(spelling?.utf8.elementsEqual(source.utf8) == true, "URL changed: \(source)")
    }
    for source in [
      "https://-é.example/avatar.png", "https://a..é/avatar.png",
      "https://é.example/a.png", "https://example.org/é",
    ] {
      let spelling = URL(string: source)?.absoluteString
      check(spelling?.utf8.elementsEqual(source.utf8) != true, "unexpected round trip: \(source)")
    }
    let photo = TabImageLoader.Picture(
      image: UIGraphicsImageRenderer(size: CGSize(width: 48, height: 24)).image { context in
        UIColor.red.setFill()
        context.fill(CGRect(x: 10, y: 0, width: 28, height: 24))
      })
    snap.kids[4] = [5]
    snap.names[4] = "Your profile"
    snap.itemRows[4]?.flags = 2
    func show(_ path: String, radius: CGFloat = 14) {
      let source = "https://example.org/" + path
      snap.sideTexts.texts[4] = "2:Me\(source.utf8.count):\(source)0:"
      snap.photos[5] = radius
      session.syncTabBarHost()
    }
    func icon(_ index: Int) -> UIImage? {
      if #available(iOS 18.0, *) { return tbc.tabs[index].image }
      return tbc.tabBar.items?[index].image
    }
    func cornerAlpha(_ index: Int, inset: CGFloat = 0) -> UInt8? {
      guard let image = icon(index), let cg = image.cgImage else { return nil }
      check(image.renderingMode == .alwaysOriginal, "the photo must keep its colours")
      let ctx = CGContext(
        data: nil, width: cg.width, height: cg.height, bitsPerComponent: 8,
        bytesPerRow: cg.width, space: nil,
        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.alphaOnly.rawValue))!
      ctx.draw(cg, in: CGRect(x: 0, y: 0, width: cg.width, height: cg.height))
      let alpha = ctx.data!.assumingMemoryBound(to: UInt8.self)
      check(alpha[cg.width * (cg.height / 2) + cg.width / 8] == 255, "centre crop must fill the slot")
      return alpha[Int(inset * image.scale)]
    }

    show("old")
    verify("pending", "Your profile", title: "Me")
    let old = loader.loads.last!
    show("new")
    check(loader.cancelled == [old.ticket], "replace the old request")
    loader.loads.last!.done(.success(photo))
    old.done(.failure(URLError(.cancelled)))
    verify("loaded", "Your profile", title: "Me")
    check(cornerAlpha(1) == 0, "round avatar needs a clear corner")
    loader.cached = photo
    snap.sideTexts.texts[3] = "4:Home23:https://example.org/new0:"
    snap.kids[3] = [6]
    snap.photos[6] = 0
    session.syncTabBarHost()
    check(cornerAlpha(0) == 255 && cornerAlpha(1) == 0, "two crops of the same photo")
    show("new", radius: 4)
    check(cornerAlpha(1) == 0 && (cornerAlpha(1, inset: 5) ?? 0) > 200, "small radius")
    show("new", radius: 0)
    check(cornerAlpha(1) == 255 && loader.loads.count == 3, "recrop without reloading")
    loader.cached = nil
    show("failure")
    loader.loads.last!.done(.failure(URLError(.badServerResponse)))
    verify("failed", "Your profile", title: "Me")
    show("first")
    let first = loader.loads.last!
    snap.photos[5] = nil
    snap.sideTexts.texts[4] = "2:Me6:person0:"
    session.syncTabBarHost()
    show("second")
    let last = loader.loads.last!
    first.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "sign-out must retire the previous avatar")
    check(session.results == [true, true, false], "one event per completed source")
    show("first")
    last.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "replaced request painted")
    let stale = loader.loads.last!
    show("second")
    show("first")
    stale.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "A to B to A must retire the first A")
    let pending = loader.loads.last!
    snap.generation += 1
    session.syncTabBarHost()
    pending.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "remount must retire the old generation")
    loader.loads.last!.done(.success(photo))
    check(cornerAlpha(1) == 0, "remounted photo")
    snap.photos[5] = nil
    session.syncTabBarHost()
    check(icon(1)?.cgImage == nil, "symbol named like the URL retained the photo")

    func replaceWithInvalid(_ source: String, removingMiddle: Bool) {
      if removingMiddle {
        snap.itemRows[7] = ExactSceneTabBarItem(node: 7, bar: 2, ordinal: 1, flags: 0)
        snap.itemRows[4]?.ordinal = 2
        snap.kids[2] = [3, 7, 4]
        snap.sideTexts.texts[7] = "3:Map3:map0:"
      }
      show(removingMiddle ? "last.png" : "alice.png")
      let alice = loader.loads.last!
      snap.kids[2] = [3, 4]
      snap.itemRows[4]?.ordinal = 1
      snap.sideTexts.texts[4] = "2:Me\(source.utf8.count):\(source)0:"
      session.syncTabBarHost()
      check(loader.cancelled.contains(alice.ticket), "retire before URL conversion")
      let events = session.results.count
      alice.done(.success(photo))
      check(icon(1)?.isSymbolImage == true && session.results.count == events, "late photo painted")
    }
    replaceWithInvalid("https://-é.example/avatar.png", removingMiddle: false)
    replaceWithInvalid("https://a..é/avatar.png", removingMiddle: true)
    show("alice.png")
    let removed = loader.loads.last!
    snap.kids[2] = [3, 7]
    session.syncTabBarHost()
    snap.kids[2] = [3, 4]
    session.syncTabBarHost()
    removed.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "remove and re-add must retire the old request")
    loader.loads.last!.done(.success(photo))
    if #available(iOS 17.0, *), pad {
      check(icon(1)?.size.width == 17, "regular pad slot")
      loader.cached = photo
      loader.points = 23
      tbc.traitOverrides.horizontalSizeClass = .compact
      session.layoutTabBarHost()
      check(icon(1)?.size.width == 23, "compact pad slot")
      loader.points = 17
      tbc.traitOverrides.horizontalSizeClass = .regular
      session.layoutTabBarHost()
      check(icon(1)?.size.width == 17, "restored regular pad slot")
      loader.cached = nil
    }
    show("moving")
    let moving = loader.loads.last!
    snap.itemRows[4]?.ordinal = 2
    snap.kids[2] = [3, 7, 4]
    session.syncTabBarHost()
    moving.done(.success(photo))
    check(cornerAlpha(2) == 0 && icon(1)?.isSymbolImage == true, "photo must follow its item")
    show("detach")
    let detached = loader.loads.last!
    let before = loader.cancelled
    session.detachTabBarHost()
    detached.done(.success(photo))
    check(loader.cancelled == before + [detached.ticket], "detach must cancel only active loads")
    window.isHidden = true
    if failures.isEmpty {
      print("TAB_TITLE_PASSED")
      exit(0)
    }
    for failure in failures { fputs("FAIL: \(failure)\n", stderr) }
    exit(2)
  }
}
"##;

#[test]
fn an_untitled_tab_shows_its_icon_and_speaks_its_label() {
    let tab_src = ["TabBarHost", "TabPhotos"]
        .map(|f| fs::read_to_string(repo_root().join(format!("apple/tabs/{f}.swift"))).unwrap())
        .concat();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        let flags = &["REMOTE_TAB_ICONS"];
        compile_tab_bar_host(tmp.path(), src, TAB_TITLE_PROBE_SWIFT, name, flags)
    };
    let bin = compile(&tab_src, "tab_title");
    let seeds = [
        (
            "skips-retirement-on-invalid-url",
            "        cancelIcon(id, restoring: session)",
            r#"        if items.contains(where: {
          guard case .remote(let next) = $0.symbol else { return false }
          return next.id == id && URL(string: next.source) == nil
        }) { continue }
        cancelIcon(id, restoring: session)"#,
            "retire before URL conversion",
        ),
        (
            "keeps-detached-load",
            "sessionView?.imageLoader.cancel(load.url, ticket)",
            "_ = ticket",
            "detach must cancel only active loads",
        ),
        (
            "drops-crop",
            "corners: load.corners",
            "corners: []",
            "round avatar needs a clear corner",
        ),
        (
            "shows-label",
            "untitled && image != nil ? \"\" : title",
            "title",
            "built: title was 'Profile'",
        ),
        (
            "blank-tab",
            "untitled && image != nil ? \"\" : title",
            "untitled ? \"\" : title",
            "missing icon: title was ''",
        ),
        (
            "keeps-spoken-label",
            "if prev.title != spec.title {",
            "if false {",
            "updated: accessibility label was 'Profile'",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(n, old, new, fail)| {
            let src = tab_src.replace(old, new);
            assert_ne!(src, tab_src, "seed {n}: anchor missing");
            (*n, compile(&src, &format!("tab_title_{n}")), *fail)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(
        res.status.success() && stdout.contains("TAB_TITLE_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

#[test]
fn a_docked_keyboard_covers_the_tab_bar_and_shortens_its_pages() {
    let tab_src = fs::read_to_string(repo_root().join("apple/tabs/TabBarHost.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        compile_tab_bar_host(
            tmp.path(),
            src,
            include_str!("TabKeyboard.swift"),
            name,
            &["NAVIGATION", "NATIVE_HINTS", "VIEWPORT"],
        )
    };
    let bin = compile(&tab_src, "tab_keyboard");
    let seeds = [
        (
            "lifts-bar",
            "guard let root = session.superview, let top",
            "guard false, let root = session.superview, let top",
            "inset: behind the keyboard the bar ends at",
        ),
        (
            "ignores-cover",
            "if session.viewportCover || usesOwnerViewport(session) { area",
            "if usesOwnerViewport(session) { area",
            "cover: behind the keyboard the bar ends at",
        ),
        (
            "ignores-owners",
            "if session.viewportCover || usesOwnerViewport(session) { area",
            "if session.viewportCover { area",
            "owners: behind the keyboard the bar ends at",
        ),
        (
            "moves-inner-tabs",
            "tbc.view.superview === session ? keyboardCover(session) : 0",
            "keyboardCover(session)",
            "the inner tabs end at",
        ),
        (
            "stretches-on-sync",
            "fitPage(nav.view, in: container.view)\n      }\n      adoptedNav",
            "nav.view.frame = container.view.bounds\n      }\n      adoptedNav",
            "times a sync resized the page",
        ),
        (
            "forgets-hidden-tabs",
            "for slot in slotControllers where slot !== container && slot !== split {",
            "for slot in slotControllers where slot === container {",
            "beside a page a hidden tab gives up",
        ),
        (
            "forgets-tabs-beside-columns",
            "for slot in slotControllers where slot !== container && slot !== split {",
            "for slot in slotControllers\n        where slot !== container && session.splitColumnCount(outletNode) < 2 {",
            "beside columns a hidden tab gives up",
        ),
        (
            "widens-column",
            "for slot in slotControllers where slot !== container && slot !== split {",
            "for slot in slotControllers where slot !== container {",
            "before its tab is selected a column is as wide as",
        ),
        (
            "covers-first-visit",
            "fitPage(nav.view, in: slot.view)",
            "nav.view.frame = slot.view.bounds",
            "a first visit gives up",
        ),
        (
            "covers-page",
            "max(0, frame.height - underKeyboard)",
            "frame.height",
            "above the keyboard the page ends at",
        ),
        (
            "covers-columns",
            "whole.size.height -= underKeyboard",
            "whole.size.height -= 0",
            "owners: above the keyboard the columns end at",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(n, old, new, fail)| {
            let src = tab_src.replacen(old, new, 1);
            assert_ne!(src, tab_src, "seed {n}: anchor missing");
            (*n, compile(&src, &format!("tab_keyboard_{n}")), *fail)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(
        res.status.success() && stdout.contains("TAB_KEYBOARD_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

const SIDEBAR_PROBE_SWIFT: &str = concat!(
    include_str!("../../../tabs/SidebarTabs.swift"),
    include_str!("SidebarProbe.swift"),
);

#[test]
fn sidebar_tabs_keep_their_stacks_when_other_tabs_change() {
    let tab_src = fs::read_to_string(repo_root().join("apple/tabs/TabBarHost.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |tabs: &str, probe: &str, name: &str| {
        let defines = ["NAVIGATION", "NATIVE_HINTS"];
        compile_tab_bar_host(tmp.path(), tabs, probe, name, &defines)
    };
    let bin = compile(&tab_src, SIDEBAR_PROBE_SWIFT, "sidebar");
    let seeds = [
        (
            "one-bar",
            "? .tabBar : .tabSidebar",
            "? .tabBar : .tabBar",
            "the tabs cannot become a sidebar",
        ),
        (
            "movable",
            "tab.preferredPlacement = .fixed",
            "_ = tab",
            "UIKit can rearrange the tabs",
        ),
        (
            "new-stacks",
            "return bar.adaptive != 0",
            "return false",
            "an insertion replaced a navigation stack",
        ),
        (
            "old-index",
            "currentItems.firstIndex { $0.node == nextItems[next].node }",
            "Optional(next)",
            "Stats took over the stack of another tab",
        ),
        (
            "taken-stack",
            "slot = former.map { slotControllers[$0] }",
            "guard let former else { return }\n        slot = slotControllers[former]",
            "a new tab took over the stack of Review",
        ),
        (
            "late-mode",
            "keeps: keepsTabs(bar)",
            "keeps: { if #available(iOS 18.0, *) { tbc.mode == .tabSidebar } else { false } }()",
            "the new sidebar replaced a stack",
        ),
        (
            "old-names",
            "guard let index = former[idx], currentItems[index] != spec else { continue }",
            "guard !structureChanged, let index = former[idx], currentItems[index] != spec\n        else { continue }",
            "the tabs are",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(name, old, new, failure)| {
            let edit = |source: &str| source.replacen(old, new, 1);
            let (tabs, probe) = (edit(&tab_src), edit(SIDEBAR_PROBE_SWIFT));
            assert!(
                tabs != tab_src || probe != SIDEBAR_PROBE_SWIFT,
                "seed {name}: anchor missing"
            );
            let bin = compile(&tabs, &probe, &format!("sidebar_{name}"));
            (*name, bin, *failure)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    if stdout.contains("SIDEBAR_SKIPPED") {
        return;
    }
    assert!(
        res.status.success() && stdout.contains("SIDEBAR_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

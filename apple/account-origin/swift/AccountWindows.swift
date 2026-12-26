import AppKit

/// The windows of a signed-in app over its one account origin (LLP 1172.009.001 §3 to §5). The page
/// of every window keeps this value, so it lives as long as a window does. A window's id is its
/// page's session.
@MainActor
final class MacAccountWindows: NSObject {
  private struct Shown {
    weak var window: ExactWindow?
    /// Where its next page opens.
    var url: String
    /// The mount its page was made for; 0 while it shows none.
    var mount: UInt64 = 0
    var opened = false
  }

  private var windows: [UInt64: Shown] = [:]
  private(set) var host: AccountOriginHost?
  private var origin: UnsafeMutableRawPointer?
  /// How often the login changed. A place that is kept under one login does not open under another.
  private var logins: UInt64 = 0
  private weak var menu: NSMenu?

  static func begin(in view: SessionView) {
    if let windows = shared() { return windows.add(view) }
    let windows = MacAccountWindows()
    guard let host = MacAccountStartup.origin(under: view, windows.adapt) else { return }
    windows.host = host
    windows.add(view)
    host.onRefusal = { [weak windows] why in windows?.pages.forEach { $0.presentRefusal(why) } }
    host.onAuthorize = { [weak windows] url, callback, done in
      guard let page = windows?.signingIn else { return done(1, nil) }
      accountOriginAuthorize(page, url, callback, done)
    }
    windows.observe()
    host.begin()
  }

  /// Opens each window that the page of `host` asked for.
  static func open(askedBy host: SessionView) {
    guard let windows = host.originStartupStorage as? MacAccountWindows, let registry = registry()
    else { return }
    // Opening a window can take this page out.
    while let session = host.session, !host.retired {
      var url: UnsafePointer<UInt8>?
      var target: UnsafePointer<UInt8>?
      var urlLength = 0
      var targetLength = 0
      var reuse = false
      var epoch: UInt64 = 0
      let kind = exact_account_view_take_window_intent(
        session, &url, &urlLength, &target, &targetLength, &reuse, &epoch)
      if kind == 0 { return }
      // A Mac app closes its window by a host command, which this app does not take.
      guard kind == 1 else { continue }
      let text = { String(decoding: UnsafeBufferPointer(start: $0, count: $1), as: UTF8.self) }
      registry.openWindow(
        askedBy: host, url: text(url, urlLength), target: text(target, targetLength), reuse: reuse,
        epoch: windows.logins)
    }
  }

  private static func registry() -> MacWindowRegistry? {
    (NSApp.delegate as? ExactMacAppDelegate)?.windowRegistryStorage as? MacWindowRegistry
  }

  private static func shared() -> MacAccountWindows? {
    for window in NSApp.windows {
      let storage = (window as? ExactWindow)?.sessionView?.originStartupStorage
      if let windows = storage as? MacAccountWindows { return windows }
    }
    return nil
  }

  private var pages: [SessionView] {
    windows.values.compactMap { $0.window?.sessionView }.filter { !$0.retired }
  }

  private var signingIn: SessionView? {
    guard let origin else { return nil }
    let id = exact_account_origin_signing_in(origin)
    return pages.first { $0.sessionId == id }
  }

  /// The origin's entries, with every window opened as it begins and shown after each pump.
  private func adapt(_ entries: inout AccountOriginEntries) {
    let (begin, pump) = (entries.begin, entries.pump)
    entries.begin = { [weak self] host, plan in
      let origin = begin(host, plan)
      self?.opened(origin)
      return origin
    }
    entries.pump = { [weak self] origin in
      let changed = pump(origin)
      self?.show(origin)
      return changed
    }
  }

  private func opened(_ origin: UnsafeMutableRawPointer) {
    self.origin = origin
    for (id, shown) in windows { open(id, shown.url) }
  }

  private func add(_ view: SessionView) {
    guard let window = view.window as? ExactWindow else { return }
    view.originStartupStorage = self
    windows[view.sessionId] = Shown(window: window, url: view.startURL)
    NotificationCenter.default.addObserver(
      self, selector: #selector(closed), name: NSWindow.willCloseNotification, object: window)
    open(view.sessionId, view.startURL)
  }

  private func open(_ id: UInt64, _ url: String) {
    guard let origin else { return }
    Array(url.utf8).withUnsafeBufferPointer {
      exact_account_origin_open_window(origin, id, $0.baseAddress, $0.count)
    }
  }

  @objc private func closed(_ note: Notification) {
    guard let window = note.object as? ExactWindow,
      let id = windows.first(where: { $0.value.window === window })?.key
    else { return }
    windows[id] = nil
    if let origin { exact_account_origin_close_window(origin, id) }
    if windows.isEmpty { finish() }
  }

  /// Shows what a pump changed in each window.
  private func show(_ origin: UnsafeMutableRawPointer) {
    if exact_account_origin_leaving(origin) { leave(origin) }
    for id in windows.keys.sorted() {
      guard let shown = windows[id], let window = shown.window, let page = window.sessionView,
        !page.retired
      else { continue }
      let mount = exact_account_origin_window_mount(origin, id)
      if mount == shown.mount {
        if mount != 0 { page.take() }
        continue
      }
      windows[id]?.mount = mount
      if mount != 0 { windows[id]?.opened = true }
      MacAccountStartup.replace(
        page, in: window, at: shown.url,
        with: mount == 0 ? nil : exact_account_origin_window_view(origin, id))
    }
  }

  /// The login changed. Every page goes in this turn with all that it presents, and only then may
  /// the origin answer. A window that has shown no page yet was asked for under the old login, so
  /// it closes.
  private func leave(_ origin: UnsafeMutableRawPointer) {
    logins += 1
    menu?.cancelTrackingWithoutAnimation()
    Self.registry()?.forgetRequests()
    for (id, shown) in windows {
      guard let window = shown.window, let page = window.sessionView, !page.retired else {
        continue
      }
      if !shown.opened && !page.isPrimaryWindow {
        window.close()
        continue
      }
      windows[id]?.mount = 0
      windows[id]?.url = "/"
      window.sheets.forEach(window.endSheet)
      MacAccountStartup.replace(page, in: window, at: "/", with: nil)
      window.title = macAppName
      window.undoManager?.removeAllActions()
      // A menu that is tracking has the page on its stack until the run loop leaves its mode.
      RunLoop.main.perform(inModes: [.default]) { withExtendedLifetime(page) {} }
    }
    exact_account_origin_views_gone(origin)
  }

  private func observe() {
    let center = NotificationCenter.default
    let menus = NSMenu.didBeginTrackingNotification
    center.addObserver(self, selector: #selector(tracking), name: menus, object: nil)
    let quits = NSApplication.willTerminateNotification
    center.addObserver(self, selector: #selector(quits(_:)), name: quits, object: nil)
  }

  @objc private func tracking(_ note: Notification) { menu = note.object as? NSMenu }

  @objc private func quits(_: Notification) { finish() }

  /// The app ends with its last window. It waits for the edits that its windows admitted.
  private func finish() {
    if let origin { exact_account_origin_finish(origin, 3000) }
  }
}

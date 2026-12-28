import AppKit
@_spi(LaunchFile) import ExactAppModules
import ExactModules

private final class Presenter: NSObject, NSFilePresenter {
  let presentedItemURL: URL?
  let presentedItemOperationQueue = OperationQueue()
  let beforeRead: @Sendable () -> Void

  init(_ url: URL, beforeRead: @escaping @Sendable () -> Void) {
    presentedItemURL = url
    self.beforeRead = beforeRead
  }

  func relinquishPresentedItem(
    toReader reader: @escaping @Sendable ((@Sendable () -> Void)?) -> Void
  ) {
    beforeRead()
    reader(nil)
  }
}

@main struct Probe {
  @MainActor static func checkCoordination(_ root: URL) async throws {
    let url = root.appendingPathComponent("pending.epub")
    try Data([1]).write(to: url)
    let pending = Task { try await ExactSDKHost.openLaunchFile(url) }
    let release = DispatchSemaphore(value: 0)
    let blocker = Presenter(url) {
      pending.cancel()
      precondition(
        release.wait(timeout: .now() + 15) == .success, "Cancellation waited for the presenter")
    }
    NSFileCoordinator.addFilePresenter(blocker)
    do {
      _ = try await pending.value
      preconditionFailure("Delivered a cancelled open")
    } catch is CancellationError {}
    release.signal()
    NSFileCoordinator.removeFilePresenter(blocker)

    let writer = Presenter(url) {
      try! FileManager.default.removeItem(at: url)
      try! FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)
    }
    NSFileCoordinator.addFilePresenter(writer)
    defer { NSFileCoordinator.removeFilePresenter(writer) }
    do {
      _ = try await ExactSDKHost.openLaunchFile(url)
      preconditionFailure("Opened a replacement directory as a book")
    } catch CocoaError.fileReadUnknown {}
  }

  @MainActor static func main() async throws {
    _ = NSApplication.shared
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? FileManager.default.removeItem(at: root) }

    try await checkCoordination(root)
    let windows = (1...2).map { _ in
      NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: true)
    }
    let hosts = windows.map { ExactSDKHost(anchor: $0.contentView!) }
    let modules = windows.map { _ in ExactModuleContext() }
    let calls = [1, 2].map {
      CallContext(
        sessionId: UInt64($0), generation: 1, owner: 1, requestId: 1, origin: .app,
        userActivation: false, foreground: true)
    }
    weak var first: FileHandle?
    for i in windows.indices {
      let host = hosts[i]
      host.begin(calls[i]) { true }
      host.bind(modules[i], calls[i], grants: ["fs.read doc:/"])
      let library = try await modules[i].readLaunchFile(calls[i], offset: 0, count: 1)
      precondition(library == nil)
      let url = root.appendingPathComponent("\(i).epub")
      let original = Data("Book \(i)".utf8)
      try original.write(to: url)
      let link = root.appendingPathComponent("alias-\(i).epub")
      try FileManager.default.createSymbolicLink(at: link, withDestinationURL: url)
      let file = try await ExactSDKHost.openLaunchFile(i == 0 ? link : url)
      do {
        try file.write(contentsOf: Data([1]))
        preconditionFailure("Writable lease")
      } catch {}
      let after = try Data(contentsOf: url)
      precondition(after == original)
      if i == 0 { first = file }
      try host.registerLaunchFile(file)
      try Data("Replacement".utf8).write(to: url)
    }
    func read(_ window: Int, _ call: Int, _ offset: Int = 0, _ count: Int = 4096) async throws
      -> Data?
    {
      try await modules[window].readLaunchFile(calls[call], offset: offset, count: count)
    }
    let a = try await read(0, 0, 2, 4)
    precondition(a == Data("ok 0".utf8))
    do {
      _ = try await read(0, 1)
      preconditionFailure("Borrowed another window's call")
    } catch ModuleCallError.cancelled {}
    let end = try await read(1, 1, 6, 1_048_576)
    precondition(end == Data())
    for (offset, count) in [(-1, 1), (0, -1), (Int.max, 1), (0, 1_048_577)] {
      do {
        _ = try await read(1, 1, offset, count)
        preconditionFailure("Unbounded read")
      } catch ModuleCallError.invalidArgument {}
    }

    hosts[0].retire(1)
    hosts[0].begin(calls[0]) { true }
    hosts[0].bind(modules[0], calls[0], grants: ["fs.read"])
    do {
      _ = try await read(0, 0)
      preconditionFailure("Temporary access granted a document")
    } catch ModuleCallError.grantDenied {}

    // The call is live as it takes the lease. Close at the delivery check.
    hosts[0].retire(1)
    var closing = false
    hosts[0].begin(calls[0]) {
      if closing { hosts[0].close() }
      defer { closing = true }
      return !closing
    }
    hosts[0].bind(modules[0], calls[0], grants: ["fs.read doc:/"])
    do {
      _ = try await read(0, 0)
      preconditionFailure("Delivered after close")
    } catch ModuleCallError.cancelled {}
    precondition(first == nil, "Closed window kept its lease")
    let b = try await read(1, 1)
    precondition(b == Data("Book 1".utf8))
    hosts[1].close()
  }
}

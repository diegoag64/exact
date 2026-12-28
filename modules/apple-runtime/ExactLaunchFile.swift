import ExactModules
import Foundation
import ObjectiveC
import os

extension ExactSDKHost {
  @_spi(LaunchFile) public nonisolated static func openLaunchFile(_ url: URL) async throws
    -> FileHandle
  {
    guard url.isFileURL else { throw CocoaError(.fileReadUnsupportedScheme) }
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    // Serialize submission with cancellation so neither can miss the other.
    let request = OSAllocatedUnfairLock(uncheckedState: NSFileCoordinator())
    let result: Result<FileHandle, Error> = await withTaskCancellationHandler {
      await withCheckedContinuation { reply in
        request.withLock { coordinator in
          guard !Task.isCancelled else {
            reply.resume(returning: .failure(CancellationError()))
            return
          }
          let intent = NSFileAccessIntent.readingIntent(
            with: url, options: [.withoutChanges, .resolvesSymbolicLink])
          coordinator.coordinate(with: [intent], queue: OperationQueue()) { error in
            reply.resume(
              returning: Result {
                guard error == nil else { throw CocoaError(.fileReadUnknown) }
                return try snapshot(intent.url)
              })
          }
        }
      }
    } onCancel: {
      request.withLock { $0.cancel() }
    }
    try Task.checkCancellation()
    return try result.get()
  }

  private nonisolated static func snapshot(_ url: URL) throws -> FileHandle {
    let fd = Darwin.open(url.path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW)
    guard fd >= 0 else { throw CocoaError(.fileReadUnknown) }
    defer { Darwin.close(fd) }
    var info = stat()
    guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG else {
      throw CocoaError(.fileReadUnknown)
    }
    let copy = try ExactFileSnapshot(fd, name: "document")
    defer { copy.remove() }
    guard let file = try? FileHandle(forReadingFrom: copy.url), unlink(copy.url.path) == 0 else {
      throw CocoaError(.fileReadUnknown)
    }
    return file
  }

  private static let launchKey = NSObject()
  fileprivate var launchFile: FileHandle? {
    get {
      objc_getAssociatedObject(self, Unmanaged.passUnretained(Self.launchKey).toOpaque())
        as? FileHandle
    }
    set {
      objc_setAssociatedObject(
        self, Unmanaged.passUnretained(Self.launchKey).toOpaque(), newValue,
        .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  @_spi(LaunchFile) public func registerLaunchFile(_ file: FileHandle) throws {
    guard !closed, launchFile == nil else { throw CocoaError(.fileReadNoPermission) }
    launchFile = file
  }
}

@MainActor func closeLaunchFile(_ host: ExactSDKHost) {
  host.launchFile = nil
}

extension ExactModuleContext {
  /// Returns nil for a window opened without a file and empty data at EOF.
  public func readLaunchFile(_ call: CallContext, offset: Int, count: Int) async throws -> Data? {
    let host = try sdk(call, grant: "fs.read doc:/")
    guard let file = host.launchFile else { return nil }
    guard (0...1_048_576).contains(count), offset >= 0, offset <= Int.max - count else {
      throw ModuleCallError.invalidArgument(
        field: "range", detail: "Use a nonnegative file range of at most 1 MiB.")
    }
    let data = try await readRange(file, offset, count)
    guard try sdk(call, grant: "fs.read doc:/").launchFile === file else {
      throw ModuleCallError.cancelled(requestId: call.requestId)
    }
    return data
  }

  // Concurrent reads must not share a seek position.
  private nonisolated func readRange(_ file: FileHandle, _ offset: Int, _ count: Int) async throws
    -> Data
  {
    var data = Data(count: count)
    var total = 0
    try data.withUnsafeMutableBytes { bytes in
      guard let start = bytes.baseAddress else { return }
      while total < count {
        let n = pread(file.fileDescriptor, start + total, count - total, off_t(offset + total))
        if n < 0 && errno == EINTR { continue }
        guard n >= 0 else { throw CocoaError(.fileReadUnknown) }
        if n == 0 { break }
        total += n
      }
    }
    data.count = total
    return data
  }
}

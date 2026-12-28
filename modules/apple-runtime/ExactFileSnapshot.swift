import Foundation

// Copy the opened file, even if another file has taken its name.
struct ExactFileSnapshot {
  let url: URL

  init(_ fd: Int32, name: String) throws {
    let manager = FileManager.default
    let folder = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    url = folder.appendingPathComponent(name)
    do {
      try manager.createDirectory(
        at: folder, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
    } catch {
      throw CocoaError(.fileWriteUnknown)
    }
    do {
      if fclonefileat(fd, AT_FDCWD, url.path, 0) != 0 {
        let output = Darwin.open(url.path, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0o400)
        guard output >= 0 else { throw CocoaError(.fileWriteUnknown) }
        defer { Darwin.close(output) }
        guard fcopyfile(fd, output, nil, copyfile_flags_t(COPYFILE_DATA)) == 0 else {
          throw CocoaError(.fileWriteUnknown)
        }
      }
      guard chmod(url.path, 0o400) == 0 else { throw CocoaError(.fileWriteUnknown) }
    } catch {
      try? manager.removeItem(at: folder)
      throw error
    }
  }

  func remove() { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
}

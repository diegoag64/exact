import Foundation

/// The copies of one paste. `app:/tmp/` names `root`.
struct PastedFiles: Sendable {
  let directory: URL

  init(under root: URL) {
    directory = root.appendingPathComponent("picked").appendingPathComponent(UUID().uuidString)
  }

  /// Returns the app path of the file that `write` makes. `name` gets the extension `ending`
  /// if it has another or none.
  func add(
    _ index: Int, _ name: String, ending: String = "", _ write: (URL) throws -> Void
  ) throws -> String {
    // An app path holds no escape, separator or line break.
    var name = (name as NSString).lastPathComponent
      .components(separatedBy: CharacterSet(charactersIn: "%\\").union(.newlines))
      .joined(separator: "_")
    if ["", ".", "..", "/"].contains(name) { name = "file" }
    if !ending.isEmpty && (name as NSString).pathExtension != ending { name += ".\(ending)" }
    let folder = directory.appendingPathComponent(String(index))
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try write(folder.appendingPathComponent(name))
    return "app:/tmp/picked/\(directory.lastPathComponent)/\(index)/\(name)"
  }
}

/// Reports one editor's pastes to its field in the order the reader made them.
@MainActor final class PasteOrder {
  private let queue = DispatchQueue(label: "exact.paste", qos: .userInitiated)
  private var waiting = 0

  /// `copy` runs off the main thread. `report` gets its paths, or nil when a copy failed, and
  /// returns whether the app took them.
  func send(
    _ files: PastedFiles? = nil, _ copy: @escaping @Sendable () throws -> [String] = { [] },
    report: @escaping @MainActor ([String]?) -> Bool
  ) {
    if files == nil && waiting == 0 {
      _ = report([])
      return
    }
    waiting += 1
    queue.async { [weak self] in
      let paths = try? copy()
      DispatchQueue.main.async {
        self?.waiting -= 1
        if !report(paths), let files { try? FileManager.default.removeItem(at: files.directory) }
      }
    }
  }
}

/// The session owns the copies before the event that names them, so the handler can pass them to
/// a module. `post` returns whether the session took the event.
@MainActor func hand(
  _ paths: [String], of files: PastedFiles, to host: SessionView, post: () -> Bool
) -> Bool {
  guard !paths.isEmpty else { return post() }
  registerPickedFiles(host, files.directory, paths)
  if post() { return true }
  forgetPickedFiles(host, files.directory)
  return false
}

/// A browser adds an image's address to the image as text.
func pastesAddress(_ address: URL?, as text: String) -> Bool {
  guard let address, let readable = URL(string: text) else { return false }
  func normalized(_ url: URL) -> String {
    url.absoluteString.replacing(#/%[0-9a-fA-F]{2}/#) { $0.output.uppercased() }
  }
  return normalized(address) == normalized(readable)
}

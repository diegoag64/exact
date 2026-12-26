import Foundation

/// The HTML of one paste, or an empty string. The engine reads it as untrusted text.
struct PasteHTML: Sendable {
  private var html = ""

  /// Reads the board again if something else was copied during the read. After a second change
  /// the paste goes out without HTML, so its HTML never belongs to another copy than its text.
  @MainActor static func read<T>(
    _ board: PasteBoard, plain: Bool, _ contents: () -> T
  ) -> (T, Self) {
    for _ in 0..<2 {
      let count = board.changeCount
      let paste = (contents(), Self(html: plain ? "" : fragment(board)))
      if board.changeCount == count { return paste }
    }
    return (contents(), Self())
  }

  /// A page copied whole must not hold the window.
  private static func fragment(_ board: PasteBoard) -> String {
    guard let data = pastedHTML(board), data.count <= 1 << 20 else { return "" }
    return String(data: data, encoding: .utf8) ?? ""
  }

  /// The event's request number is the length of the HTML, which stands before the text.
  var request: UInt64 { UInt64(html.utf8.count) }
  func payload(_ text: String) -> String { html + text }
}

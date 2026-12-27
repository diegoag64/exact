import Foundation

struct CallContext {}

@MainActor struct ExactModuleContext {
  let anchor: AnyObject?
  func sdk(_ call: CallContext) throws -> Self { self }
}

let shareNames = ["article", "", ""]

@main struct ShareClaimTest {
  @MainActor static func main() async throws {
    let inbox = try ShareInbox.shared(shareGroup)
    let record = "\0https://example.org/story\0\0"
    try inbox.save(record)
    try inbox.save(record)
    let screen = ScreenController()
    func launch(refuse: Bool = false) async -> SessionView {
      let view = SessionView()
      screen.soleSession = view
      view.refuse = refuse
      await receiveSharedText(screen, foreground: true)?.value
      return view
    }
    func id(_ view: SessionView) -> String {
      precondition(view.opened.count == 1)
      let url = view.opened[0]
      precondition(url.hasPrefix("/inbox?article=https%3A%2F%2Fexample.org%2Fstory&shareId="))
      let id = String(url.suffix(36))
      precondition(UUID(uuidString: id) != nil)
      return id
    }
    let rejected = await launch(refuse: true)
    let before = await launch()
    let files = try inbox.pending()
    precondition(files.count == 2, "opening a route lost an unsaved share")
    let first = id(before)
    let after = await launch()
    var rows = Set([id(after)])
    let retry = await launch()
    rows.insert(id(retry))
    precondition(rows == [first])
    precondition(receiveSharedText(screen, foreground: true) == nil, "read an active claim again")
    func acknowledge(_ view: SessionView, _ value: String, _ expected: Bool) async throws {
      let context = ExactModuleContext(anchor: view)
      let removed = try await context.acknowledgeShare(value, for: CallContext())
      precondition(removed == expected)
    }
    try await acknowledge(rejected, first, false)
    let next = files.map(\.lastPathComponent).sorted().last!
    try await acknowledge(retry, String(next.dropLast(4).suffix(36)), false)
    try await acknowledge(retry, first, true)
    try await acknowledge(retry, first, false)
    let second = await launch()
    precondition(id(second) != first)
    try await acknowledge(second, first, false)
    try await acknowledge(second, id(second), true)
    let empty = try inbox.pending().isEmpty
    precondition(empty)
  }
}

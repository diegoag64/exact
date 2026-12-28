import ExactAppModules
import ExactModules

final class BookModule: ExactModule {
  func readBook(context: CallContext, args: LocalBook_ReadBookArgs) async throws -> String {
    guard let data = try await self.context.readLaunchFile(context, offset: 0, count: 4096)
    else { return "Library" }
    return String(decoding: data, as: UTF8.self)
  }
}

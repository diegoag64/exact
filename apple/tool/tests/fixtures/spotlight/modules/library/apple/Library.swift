import CoreSpotlight
import ExactAppModules
import UniformTypeIdentifiers

import struct ExactModules.CallContext

final class LibraryModule: ExactModule {
  private static let saved = "a:7/notes?x=%20#café"

  static func spotlightRoute(for identifier: String) -> String {
    identifier == saved ? "/article/7" : "/"
  }

  func indexArticle(context: CallContext, args: LocalLibrary_IndexArticleArgs) async throws
    -> String
  {
    let attributes = CSSearchableItemAttributeSet(contentType: .text)
    attributes.title = "Reading a tide chart"
    let item = CSSearchableItem(
      uniqueIdentifier: Self.saved, domainIdentifier: "library", attributeSet: attributes)
    try await CSSearchableIndex.default().indexSearchableItems([item])
    return "Indexed"
  }
}

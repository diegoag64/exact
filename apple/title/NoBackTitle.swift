import UIKit

/// A bar that always uses the chevron needs no title storage.
struct BarBackTitle: Equatable {
  init(text: String?) {}
  var text: String? { nil }
}

@MainActor func barBackTitle(_: some UIView, _: UInt32) -> String? { nil }

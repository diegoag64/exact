struct SearchFilter {
  let value: String
  let title: String
  let selected: Bool

  // Match the option's exact spelling, even for canonically equivalent strings.
  var key: [UInt8] { Array(value.utf8) }
}

extension Snapshot {
  func hasSearchTokens(_ id: UInt32) -> Bool {
    let control: ExactSceneFormControl? = row(id, .formcontrol)
    return control?.flags == (1 << 8 | 1 << 5)
  }

  func searchFilters(_ id: UInt32) -> [SearchFilter] {
    children(id).map { child in
      let state: ExactSceneAuthored? = row(child, .authored)
      return SearchFilter(
        value: option(child).value, title: text(child),
        selected: (state?.state ?? 0) & SceneState.checked != 0)
    }
  }
}

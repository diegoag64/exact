class MacVerticalArea: MacVerticalBase {
  private var verticalInput: Bool {
    guard let node = host?.snapshot?.node(nodeId) else { return false }
    return node.flags & SceneFlag.fieldMultiline == 0
  }

  fileprivate func singleValue(_ value: String) -> String {
    guard verticalInput else { return value }
    return value.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: "\n", with: "")
  }

  override func accessibilityRole() -> NSAccessibility.Role? {
    verticalInput ? .textField : super.accessibilityRole()
  }

  override func applyControlledValue(_ value: String) {
    super.applyControlledValue(singleValue(value))
  }

  override func insertNewline(_ sender: Any?) {
    guard verticalInput else { return super.insertNewline(sender) }
    guard isEditable, !hasMarkedText() else { return }
    host?.deliverFieldSubmit(nodeId: nodeId)
  }

  override func insertLineBreak(_ sender: Any?) {
    guard verticalInput else { return super.insertLineBreak(sender) }
    insertNewline(sender)
  }

  override func insertNewlineIgnoringFieldEditor(_ sender: Any?) {
    guard verticalInput else { return super.insertNewlineIgnoringFieldEditor(sender) }
    insertNewline(sender)
  }

  override func insertText(_ value: Any, replacementRange range: NSRange) {
    if let text = value as? String ?? (value as? NSAttributedString)?.string {
      let clean = singleValue(text)
      if clean != text { return super.insertText(clean, replacementRange: range) }
    }
    super.insertText(value, replacementRange: range)
  }

  // AppKit replaces the first selection and then deletes the others at their original
  // offsets. Fit one insertion against all the space freed by this paste.
  override func readSelection(from board: NSPasteboard, type: NSPasteboard.PasteboardType) -> Bool {
    guard verticalInput, type == .string, selectedRanges.count > 1,
      let text = board.string(forType: type)
    else { return super.readSelection(from: board, type: type) }
    guard isEditable, !hasMarkedText() else { return false }
    let ranges = selectedRanges.map(\.rangeValue)
    let source = string as NSString
    let first = ranges[0]
    var span = first
    var kept = ""
    for range in ranges.dropFirst() {
      kept += source.substring(with: NSRange(NSMaxRange(span)..<range.location))
      span = NSUnionRange(span, range)
    }
    let removed = NSRange(location: first.location, length: span.length - kept.utf16.count)
    let paste = fittingText(self, singleValue(text), string, removed)
    insertAppText(self, paste + kept, span)
    setSelectedRange(NSRange(location: first.location + paste.utf16.count, length: 0))
    return true
  }

  override func shouldChangeText(
    inRanges ranges: [NSValue], replacementStrings strings: [String]?
  ) -> Bool {
    if ranges.count == 1, let text = strings?.first {
      let clean = singleValue(text)
      if clean != text {
        super.insertText(clean, replacementRange: ranges[0].rangeValue)
        return false
      }
    }
    return super.shouldChangeText(inRanges: ranges, replacementStrings: strings)
  }
}

@MainActor func areaDrop(_ area: MacAreaView?, _ text: String) -> String {
  area?.singleValue(text) ?? text
}

import UIKit

@inline(__always) private func verticalPaste<T>(_ input: T) -> ((String) -> String)? { nil }

// UIKit adds an Undo step for a whole paste even when the field refuses it or shortens it. That
// step reaches past the end of the text, and Undo then ends the app. A field that can do either
// inserts the pasted text itself, so the step names what was inserted.
extension SessionView: UITextPasteDelegate {
  @inline(__always) func lengthLimit<T>(_ input: T) -> FieldLimit? { nil }

  // UIKit ends the app when a field refuses an Undo or a Redo, even if the field has turned
  // read-only since the edit. The app's own text then comes back.
  func restoresText(_ input: TextInputView) -> Bool {
    input.undoManager.map { $0.isUndoing || $0.isRedoing } ?? false
  }

  func syncFieldPaste(_ input: TextInputView, _ flags: UInt32) {
    guard let field = input as? any UITextPasteConfigurationSupporting else { return }
    let own = !permitsEdit(flags) || lengthLimit(input) != nil || verticalPaste(input) != nil
    if own != (field.pasteDelegate === self) { field.pasteDelegate = own ? self : nil }
  }

  func textPasteConfigurationSupporting(
    _ field: any UITextPasteConfigurationSupporting, performPasteOf text: NSAttributedString,
    to range: UITextRange
  ) -> UITextRange {
    guard let input = field as? TextInputView, textInputPermitsEdit(input) else { return range }
    // UIKit can end a composition in an editor of its own without a report. The cut moves the range.
    let whole = input.textInputText
    settleFieldLength(input)
    guard input.textInputText == whole else { return input.selectedTextRange ?? range }
    let origin = input.textInputStart
    let start = max(0, input.offset(from: origin, to: range.start))
    let replaced = max(0, input.offset(from: origin, to: range.end) - start)
    let value = verticalPaste(input)?(text.string) ?? text.string
    let kept =
      lengthLimit(input).map {
        $0.fitting(value, $0.units - input.textInputText.utf16.count + replaced)
      } ?? value
    guard !kept.isEmpty || replaced > 0 else { return range }
    forgetFieldLength(input)
    input.replace(range, withText: kept)
    return input.textInputRange(NSRange(location: start, length: kept.utf16.count)) ?? range
  }
}

import UIKit

final class VerticalInput: VerticalInputBase {
  fileprivate func singleValue(_ value: String) -> String {
    value.replacingOccurrences(of: "\r", with: "").replacingOccurrences(of: "\n", with: "")
  }

  override var textInputText: String {
    get { super.textInputText }
    set { super.textInputText = singleValue(newValue) }
  }

  fileprivate func submit(_ host: SessionView) {
    host.settleFieldLength(self)
    _ = host.returnField(self)
  }

  // A keyboard can send Return through UIKeyInput or the text view delegate.
  override func insertText(_ text: String) {
    guard let host = textInputHost, host.textInputPermitsEdit(self) else { return }
    if text == "\n" || text == "\r" {
      if markedTextRange != nil { return unmarkText() }
      return submit(host)
    }
    let clean = singleValue(text)
    if host.textInputPermitsEdit(self, replacing: (selectedRange, clean)) {
      super.insertText(clean)
    }
  }
}

@MainActor func replaceVerticalBreaks(_ area: SceneTextArea, _ range: NSRange, _ value: String)
  -> Bool
{
  guard let editor = area as? VerticalInput, let host = editor.textInputHost else { return false }
  // FieldPaste removes line breaks before UIKit asks about a pasted replacement.
  if value == "\n" || value == "\r" {
    guard editor.markedTextRange == nil else { return false }
    if host.textInputPermitsEdit(editor) { editor.submit(host) }
    return true
  }
  let clean = editor.singleValue(value)
  guard clean != value else { return false }
  if host.textInputPermitsEdit(editor),
    host.textInputPermitsEdit(editor, replacing: (range, clean)),
    let place = editor.textInputRange(range)
  {
    editor.replace(place, withText: clean)
  }
  return true
}

@MainActor func verticalPaste(_ input: TextInputView) -> ((String) -> String)? {
  (input as? VerticalInput)?.singleValue
}

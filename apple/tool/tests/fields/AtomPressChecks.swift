import UIKit

/// Presses the pills of texts and fields where a finger finds them.
@MainActor final class AtomPressChecks {
  private weak var host: SessionView?
  private var failures: [String] = []

  init(_ host: SessionView) {
    self.host = host
    wait({ self.controls("plain").count == 1 }) { self.read() }
  }

  private func view(_ name: String) -> UIView {
    host?.views.values.first { $0.accessibilityIdentifier == name } ?? UIView()
  }

  private var said: String { (view("said") as? UILabel)?.text ?? "" }

  private func controls(_ name: String) -> [AtomControl] {
    view(name).layoutIfNeeded()
    return (atomElements(host!, UInt32(clamping: view(name).tag)) ?? []).compactMap {
      $0 as? AtomControl
    }
  }

  private func check(_ holds: Bool, _ claim: String) {
    if !holds { failures.append(claim) }
  }

  /// Presses the control that a finger on this pill reaches, and waits for the app's words.
  private func press(_ name: String, _ index: Int, _ words: String, _ next: @escaping () -> Void) {
    let found = controls(name)
    guard found.indices.contains(index), let window = host?.window else {
      check(false, "\(name) has \(found.count) pills to press")
      return next()
    }
    let control = found[index]
    let center = CGPoint(x: control.bounds.midX, y: control.bounds.midY)
    let hit = window.hitTest(control.convert(center, to: window), with: nil)
    check(
      hit === control, "a finger on pill \(index) of \(name) reaches \(String(describing: hit))")
    control.sendActions(for: .touchUpInside)
    wait({ self.said == words }) {
      self.check(self.said == words, "\(name) \(index) said \(self.said), not \(words)")
      next()
    }
  }

  private func tap(_ name: String) { (view(name) as? UIControl).map { host?.press($0) } }

  private func read() {
    for name in ["read", "select"] {
      let found = controls(name)
      check(
        found.map(\.accessibilityLabel) == ["Sam from work", "guide"],
        "\(name) names \(found.map(\.accessibilityLabel))")
      check(found.map(\.accessibilityTraits) == [.button, .link], "\(name) has other traits")
      check(found.allSatisfy { $0.bounds.width > 20 && $0.bounds.height > 10 }, "\(name) is thin")
    }
    check(controls("quiet").isEmpty, "a text without an action has a pill to press")
    check(controls("late").isEmpty, "an empty text has a pill to press")
    for name in ["cut", "cutselect"] {
      check(controls(name).count == 1, "\(controls(name).count) pills in \(name)")
    }
    let elements = host?.accessibleContent(nil) ?? []
    let read = elements.firstIndex { $0 as? UIView === view("read") }
    let after = read.map { elements[($0 + 1)...].prefix(2).map { $0 is AtomControl } }
    check(after == [true, true], "the pills do not follow their text: \(elements)")
    press("read", 0, "who [Sam](who:1) who:1 3 15 bare") {
      self.press("read", 1, "page [guide](page:a) page:a 20 35 bare") { self.select() }
    }
  }

  private func select() {
    let text = view("select") as? UITextView ?? UITextView()
    text.selectedRange = NSRange(location: 0, length: 2)
    press("select", 0, "who [Sam](who:1) who:1 3 15 bare") {
      self.check(text.selectedRange == NSRange(location: 0, length: 2), "a press selects")
      // The place is one in the part's own text.
      self.press("whole", 0, "who [Kim](who:2) who:2 7 19 bare") {
        // A pill can be all of a text, here and in the field below.
        self.press("only", 0, "who [Sam](who:1) who:1 0 12 bare") {
          self.press("cutselect", 0, "who [Kim](who:2) who:2 3 15 bare") {
            self.press("inrow", 0, "who [Kim](who:2) who:2 9 21 bare") {
              let rowed = (self.view("rowed") as? UILabel)?.text
              self.check(rowed == "0", "a press on a pill presses its row")
              self.scroll()
            }
          }
        }
      }
    }
  }

  /// A row's view shows another row after a scroll.
  private func scroll() {
    press("row0", 0, "who [Sam](who:1) who:1 9 21 bare") {
      let rows = self.view("rows") as? UIScrollView
      rows?.setContentOffset(CGPoint(x: 0, y: 24 * 30), animated: false)
      self.wait({ self.controls("row30").count == 1 }) {
        for index in 28..<34 where self.view("row\(index)").superview != nil {
          let found = self.controls("row\(index)").count
          self.check(found == (index + 1) % 2, "row \(index) has \(found) pills to press")
        }
        self.press("row30", 0, "who [Sam](who:1) who:1 10 22 bare") { self.late() }
      }
    }
  }

  /// Two equal pills stay two, and a text without pills has none to press.
  private func late() {
    tap("toggle")
    wait({ self.controls("late").count == 2 }) {
      self.press("late", 1, "who [Sam](who:1) who:1 12 24 bare") {
        self.tap("toggle")
        self.wait({ self.controls("late").isEmpty }) {
          self.check(self.controls("late").isEmpty, "a pill to press in an empty text")
          self.edit()
        }
      }
    }
  }

  private func edit() {
    let area = view("field") as? UITextView ?? UITextView()
    area.selectedRange = NSRange(location: 2, length: 0)
    press("field", 0, "who [Sam](who:1) who:1 4 16 bare") {
      self.check(!area.isFirstResponder, "a press opens the keyboard")
      self.check(area.selectedRange == NSRange(location: 2, length: 0), "a press moves the caret")
      area.becomeFirstResponder()
      area.selectedRange = NSRange(location: 0, length: 0)
      area.insertText("Please ")
      self.press("field", 0, "who [Sam](who:1) who:1 11 23 bare") {
        self.check(area.isFirstResponder, "a press closes the keyboard")
        self.check(area.selectedRange == NSRange(location: 7, length: 0), "a press after an edit")
        // The last pill is below the field's edge until the text scrolls.
        area.setContentOffset(
          CGPoint(x: 0, y: area.contentSize.height - area.bounds.height), animated: false)
        self.press("field", 1, "who [Kim](who:2) who:2 55 67 bare") { self.plain(area) }
      }
    }
  }

  private func plain(_ area: UITextView) {
    press("plain", 0, "at @ann 0 4 bare") {
      self.tap("begin")
      self.wait({ self.controls("field").count == 1 }) {
        self.press("field", 0, "who [Sam](who:1) who:1 0 12 bare") {
          area.setMarkedText("@", selectedRange: NSRange(location: 1, length: 0))
          self.check(self.controls("field").isEmpty, "a pill to press while a text is composed")
          area.unmarkText()
          self.finish()
        }
      }
    }
  }

  private func wait(
    _ ready: @escaping () -> Bool, _ attempts: Int = 80, _ next: @escaping () -> Void
  ) {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
      if attempts == 0 || self.host?.acknowledgement == nil && ready() { return next() }
      self.wait(ready, attempts - 1, next)
    }
  }

  private func finish() {
    let path = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
      .appendingPathComponent("press-atoms.json")
    try! JSONSerialization.data(withJSONObject: ["failures": failures]).write(
      to: path, options: .atomic)
  }
}

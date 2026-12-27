import UIKit

func report(_ message: String) -> Never {
  print(message)
  fflush(stdout)
  exit(0)
}

enum Table { case formcontrol, textcolour }
struct ExactSceneTextColour {
  let light: UInt32
  let dark: UInt32
}
enum SceneFlag {
  static let disabled: UInt32 = 1
  static let authoredInert: UInt32 = 2
}
enum SceneKind: UInt32 { case box }
func suggestion(_ scene: Snapshot, _ id: UInt32) -> String {
  scene.history != nil && (id == 7 || id == 11) ? "days" : ""
}
struct ExactSceneFormControl {
  var flags: UInt32
  var min: Float
  var max: Float
  var step: Float = 0
}
struct NativeTarget {
  struct Target {
    let node: UInt32
    let generation: UInt32
    var revision: UInt64
  }
  var target: Target
  let authority: NSObject
}
final class Snapshot {
  struct Header { var revision: UInt64 = 1 }
  var header = Header()
  var authority = NSObject()
  var generation: UInt32 = 1
  var day = ""
  var blocked = false
  var limits: ExactSceneFormControl?
  var history: [String]?
  var listInert = false
  var kind: UInt32 { SceneKind.box.rawValue }
  func node(_ id: UInt32) -> Snapshot? {
    (7...10).contains(id) || (history != nil && id >= 11) ? self : nil
  }
  func parent(_ id: UInt32) -> Int64 { id >= 12 ? 11 : id == 7 ? 0 : -1 }
  func children(_ id: UInt32) -> [UInt32] {
    id == 0 ? [7, 11] : history!.indices.map { UInt32($0 + 12) }
  }
  func subtree(_ roots: [UInt32]) -> [UInt32] { roots }
  func option(_ id: UInt32) -> (value: String, name: String?) { (history![Int(id) - 12], nil) }
  var flags: UInt32 = 0
  var ink: ExactSceneTextColour?
  func row<T>(_ id: UInt32, _ table: Table) -> T? {
    table == .textcolour ? ink as? T : limits as? T
  }
  func inert(_ id: UInt32) -> Bool { blocked || (id >= 11 && listInert) }
  func text(_ id: UInt32) -> String { day }
  func name(_ id: UInt32) -> String { "Sample date" }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    NativeTarget(
      target: .init(node: id, generation: generation, revision: header.revision),
      authority: authority)
  }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    node(id) != nil && generation == self.generation && !inert(id)
      && flags & SceneFlag.disabled == 0
  }
}
enum SceneNativeEvent { case controlinput, controlchange, filecancel, fileerror }
func linksFileError() -> Bool { true }
func linksFileCancel() -> Bool { true }
func registerPickedFiles(_ host: SessionView, _ directory: URL, _ paths: [(String, String)]) {}
final class SessionView {
  var snapshot: Snapshot?
  var views = [UInt32: UIView]()
  var events = [String]()
  var turns = 0
  weak var timeAuthority: NSObject?
  weak var fileAuthority: NSObject?
  var fileRevisions = [UInt64]()
  var announcements = [String]()
  func post(notification: UIAccessibility.Notification, argument: Any?) {
    precondition(notification == .announcement)
    announcements.append(argument as! String)
  }
  var acceptedEvents = 2
  func postNativeInput(_ target: NativeTarget, _ kind: SceneNativeEvent, value: String) -> Bool {
    precondition(target.target.generation == snapshot?.generation)
    if target.target.node == 9 || target.target.node == 10 {
      precondition(target.target.revision == snapshot?.header.revision)
      precondition(target.authority === timeAuthority)
    }
    if target.target.node == 7, target.target.revision != snapshot?.header.revision {
      report("Stale date revision")
    }
    if target.target.node == 8 {
      precondition(target.authority === fileAuthority)
      fileRevisions.append(target.target.revision)
    }
    events.append(value.isEmpty ? "\(kind)" : "\(kind) \(value)")
    return events.count <= acceptedEvents
  }
  func runPosted(shown: Bool, activation: Bool) {
    turns += 1
    precondition(
      shown && (events == ["filecancel"] || events == ["fileerror"] || events.count == 2))
    precondition(activation == (events.count == 2))
  }
}

final class RecordingCalendar: UICalendarView {
  var reloads: [DateComponents] = []
  override func reloadDecorations(forDateComponents dates: [DateComponents], animated: Bool) {
    reloads.append(contentsOf: dates)
    super.reloadDecorations(forDateComponents: dates, animated: animated)
  }
}
final class RecordingSelection: UICalendarSelectionSingleDate {
  var updates = 0
  override func updateSelectableDates() {
    updates += 1
    super.updateSelectableDates()
  }
}

@MainActor final class Delegate: UIResponder, UIApplicationDelegate {
  func application(
    _ app: UIApplication, configurationForConnecting session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    let config = UISceneConfiguration(name: nil, sessionRole: session.role)
    config.delegateClass = WindowDelegate.self
    return config
  }
}

@MainActor final class WindowDelegate: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?
  final class Presenter: UIViewController {
    var refuse = false
    override func present(
      _ panel: UIViewController, animated: Bool, completion: (() -> Void)? = nil
    ) {
      if !refuse { super.present(panel, animated: animated, completion: completion) }
    }
  }
  let owner = Presenter()
  let host = SessionView()
  let scene = Snapshot()
  let picker = SceneDatePicker()
  func scene(
    _ windowScene: UIScene, willConnectTo session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) {
    UIView.setAnimationsEnabled(false)
    let win = UIWindow(windowScene: windowScene as! UIWindowScene)
    window = win
    win.rootViewController = owner
    owner.view.backgroundColor = .white
    win.makeKeyAndVisible()
    host.snapshot = scene
    picker.tag = 7
    host.views[7] = picker
    owner.view.addSubview(picker)
    picker.frame = CGRect(x: 24, y: 90, width: 192, height: 44)
    Task { await run() }
  }
  func wait(_ condition: () -> Bool) async {
    let deadline = Date().addingTimeInterval(10)
    while !condition() && Date() < deadline { try? await Task.sleep(nanoseconds: 50_000_000) }
    precondition(condition())
  }
  func open() async -> UICalendarSelectionSingleDate {
    await wait { self.owner.presentedViewController == nil }
    picker.sendActions(for: .primaryActionTriggered)
    await wait {
      self.owner.presentedViewController?.view.window != nil
        && self.owner.presentedViewController?.isBeingPresented == false
    }
    let calendar = owner.presentedViewController!.view as! UICalendarView
    // The six rows of dots make a decorated calendar taller than half the screen.
    if scene.history == nil && calendar.bounds.height > owner.view.bounds.height / 2
      || calendar.convert(calendar.bounds, to: picker).intersects(picker.bounds)
    {
      report("The calendar covers the page")
    }
    precondition(calendar.calendar.identifier == .gregorian && calendar.timeZone == .current)
    return calendar.selectionBehavior as! UICalendarSelectionSingleDate
  }
  func cancel() async {
    let panel = owner.presentedViewController!
    let presentation = panel.presentationController!
    panel.dismiss(animated: false)
    await wait { self.owner.presentedViewController == nil }
    // Programmatic dismissal does not send the interactive dismissal callback.
    presentation.delegate?.presentationControllerDidDismiss?(presentation)
  }
  func update(_ day: String) {
    scene.day = day
    picker.apply(host, 7)
  }
  func checkTime() async {
    let time = SceneTimePicker()
    time.frame = picker.frame
    time.tag = 9
    host.views[9] = time
    owner.view.addSubview(time)
    host.events.removeAll()
    scene.limits = nil
    func update(_ text: String) {
      scene.day = text
      time.apply(host, UInt32(time.tag))
      time.layoutIfNeeded()
    }
    func empty() {
      precondition(time.window != nil && !time.isHidden && time.configuration?.image != nil)
      precondition(time.configuration?.title == nil && time.titleLabel?.window == nil)
      precondition(time.accessibilityLabel == "Sample date" && time.accessibilityValue == nil)
    }
    func openTime() async -> (UIDatePicker, UIBarButtonItem, UIBarButtonItem) {
      await wait { self.owner.presentedViewController == nil }
      host.timeAuthority = scene.authority
      time.sendActions(for: .primaryActionTriggered)
      await wait {
        self.owner.presentedViewController?.view.window != nil
          && self.owner.presentedViewController?.isBeingPresented == false
      }
      let panel = owner.presentedViewController as! UINavigationController
      let page = panel.topViewController!
      let wheel = page.view as! UIDatePicker
      precondition(wheel.datePickerMode == .time && wheel.preferredDatePickerStyle == .wheels)
      precondition(wheel.calendar.identifier == .gregorian && wheel.timeZone == .gmt)
      return (
        wheel, page.navigationItem.leftBarButtonItem!, page.navigationItem.rightBarButtonItem!
      )
    }
    func tap(_ item: UIBarButtonItem) {
      UIApplication.shared.sendAction(item.action!, to: item.target, from: item, for: nil)
    }
    update("")
    empty()
    owner.refuse = true
    host.timeAuthority = scene.authority
    time.sendActions(for: .primaryActionTriggered)
    scene.authority = NSObject()
    precondition(host.timeAuthority == nil)
    owner.refuse = false
    let (_, _, dismissed) = await openTime()
    let panel = owner.presentedViewController!
    let presentation = panel.presentationController!
    panel.dismiss(animated: false)
    await wait { self.owner.presentedViewController == nil }
    // Programmatic dismissal does not send the interactive dismissal callback.
    presentation.delegate?.presentationControllerDidDismiss?(presentation)
    scene.authority = NSObject()
    if host.timeAuthority != nil { report("Dismissed time still owns input") }
    empty()
    let (draft, cancel, cancelled) = await openTime()
    tap(dismissed)
    precondition(draft.minimumDate == nil && draft.maximumDate == nil)
    draft.setDate(Date(timeIntervalSince1970: 3660), animated: false)
    draft.sendActions(for: .valueChanged)
    update("")
    tap(cancel)
    await wait { self.owner.presentedViewController == nil }
    empty()
    let (suggestion, _, done) = await openTime()
    let minute = PickerValue.display(suggestion.date, .time)!
    scene.header.revision += 3
    scene.authority = NSObject()
    update("")
    tap(cancelled)
    precondition(host.events.isEmpty)
    tap(done)
    tap(done)
    precondition(host.events == ["controlinput " + minute, "controlchange " + minute])
    empty()
    host.events.removeAll()
    update(minute)
    precondition(time.configuration?.image == nil && time.titleLabel?.window != nil)
    precondition(time.titleLabel?.text == time.configuration?.title)
    precondition(time.accessibilityValue == time.titleLabel?.text)
    update("13:30")
    precondition(time.titleLabel?.text != nil && time.accessibilityValue == time.titleLabel?.text)
    let (_, _, saved) = await openTime()
    update("")
    await wait { self.owner.presentedViewController == nil }
    empty()
    let (_, _, stale) = await openTime()
    scene.generation += 1
    update("")
    let (_, _, reused) = await openTime()
    host.views[9] = nil
    host.views[10] = time
    time.tag = 10
    update("")
    let (_, _, unbounded) = await openTime()
    scene.limits = .init(flags: 24, min: 60, max: 90)
    update("")
    let (limited, cancelLimit, _) = await openTime()
    precondition((3600...5400).contains(limited.date.timeIntervalSince1970))
    tap(cancelLimit)
    update("09:30")
    let (wheel, _, accept) = await openTime()
    precondition(wheel.minimumDate?.timeIntervalSince1970 == 3600)
    precondition(wheel.maximumDate?.timeIntervalSince1970 == 5400)
    precondition(
      wheel.date.timeIntervalSince1970 == 5400 && time.accessibilityValue == time.titleLabel?.text)
    for old in [saved, stale, reused, unbounded] { tap(old) }
    wheel.setDate(Date(timeIntervalSince1970: 3660), animated: false)
    wheel.sendActions(for: .valueChanged)
    precondition(host.events.isEmpty)
    tap(accept)
    precondition(host.events == ["controlinput 01:01", "controlchange 01:01"])
    host.events.removeAll()
    let (_, _, disabled) = await openTime()
    time.isEnabled = false
    tap(disabled)
    time.isEnabled = true
    let (_, _, blocked) = await openTime()
    scene.blocked = true
    tap(blocked)
    scene.blocked = false
    let (_, _, detached) = await openTime()
    time.removeFromSuperview()
    tap(detached)
    precondition(host.events.isEmpty)
  }
  func checkDateTime() async {
    let field = SceneDateTimePicker()
    field.frame = picker.frame
    field.tag = 9
    host.views[9] = field
    owner.view.addSubview(field)
    host.events.removeAll()
    // 2027-01-08T23:30 to 2027-01-09T01:00.
    let start = 29_990_850.0 * 60
    scene.limits = .init(flags: 24 | 1410 << 10 | 60 << 21, min: 20826, max: 20827)
    func update(_ text: String) {
      scene.day = text
      field.apply(host, 9)
      field.layoutIfNeeded()
    }
    func open() async -> (UIDatePicker, UIBarButtonItem) {
      await wait { self.owner.presentedViewController == nil }
      host.timeAuthority = scene.authority
      field.sendActions(for: .primaryActionTriggered)
      await wait {
        self.owner.presentedViewController?.view.window != nil
          && self.owner.presentedViewController?.isBeingPresented == false
      }
      let page = (owner.presentedViewController as! UINavigationController).topViewController!
      let panel = page.navigationController!.view!
      if panel.bounds.height > owner.view.bounds.height * 0.7 { report("The sheet leaves space") }
      let picker = page.view.subviews.first { $0 is UIDatePicker } as! UIDatePicker
      precondition(
        picker.datePickerMode == .dateAndTime && picker.preferredDatePickerStyle == .inline)
      precondition(picker.timeZone == .gmt)
      precondition(picker.minimumDate?.timeIntervalSince1970 == start)
      precondition(picker.maximumDate?.timeIntervalSince1970 == start + 5400)
      return (picker, page.navigationItem.rightBarButtonItem!)
    }
    func tap(_ item: UIBarButtonItem) {
      UIApplication.shared.sendAction(item.action!, to: item.target, from: item, for: nil)
    }
    update("")
    precondition(field.configuration?.title == nil && field.configuration?.image != nil)
    let (_, suggestion) = await open()
    tap(suggestion)
    precondition(
      host.events == ["controlinput 2027-01-08T23:30", "controlchange 2027-01-08T23:30"])
    host.events.removeAll()
    update("2027-01-08T23:45")
    let title = field.configuration?.title
    precondition(title?.contains("2027") == true && field.accessibilityValue == title)
    let (_, replaced) = await open()
    update("2027-01-09T00:15")
    await wait { self.owner.presentedViewController == nil }
    tap(replaced)
    precondition(host.events.isEmpty)
    let (picker, done) = await open()
    precondition(picker.date.timeIntervalSince1970 == start + 2700)
    picker.setDate(Date(timeIntervalSince1970: start + 3600), animated: false)
    picker.sendActions(for: .valueChanged)
    tap(done)
    precondition(
      host.events == ["controlinput 2027-01-09T00:30", "controlchange 2027-01-09T00:30"])
    host.events.removeAll()
    field.removeFromSuperview()
    scene.limits = nil
  }
  func checkFiles() async throws {
    scene.day = ".zip"
    let file = SceneFilePicker()
    file.tag = 8
    host.views[8] = file
    owner.view.addSubview(file)
    file.frame = picker.frame
    host.events.removeAll()
    func openFile(from presenter: UIViewController) async -> UIDocumentPickerViewController {
      await wait { presenter.presentedViewController == nil }
      file.apply(host, 8)
      if #available(iOS 17.4, *) {
        file.performPrimaryAction()
      } else {
        file.sendActions(for: .primaryActionTriggered)
      }
      host.fileAuthority = scene.authority
      await wait { presenter.presentedViewController?.isBeingPresented == false }
      return presenter.presentedViewController as! UIDocumentPickerViewController
    }
    let before = host.turns
    scene.limits = .init(flags: 32, min: 0, max: 0)
    let plain = await openFile(from: owner)
    plain.dismiss(animated: false)
    file.documentPickerWasCancelled(plain)
    precondition(
      host.events.isEmpty && host.turns == before,
      "Engine turns without a cancel handler = \(host.turns - before)")
    scene.generation += 1
    scene.limits = .init(flags: 64, min: 0, max: 0)
    let covered = await openFile(from: owner)
    scene.blocked = true
    file.isUserInteractionEnabled = false
    if owner.presentedViewController === covered && !covered.isBeingDismissed {
      report("Covered picker stayed open")
    }
    await wait { self.owner.presentedViewController == nil }
    scene.blocked = false
    file.isUserInteractionEnabled = true
    file.documentPickerWasCancelled(covered)
    precondition(host.events.isEmpty && host.turns == before)
    let old = await openFile(from: owner)
    scene.generation += 1
    file.apply(host, 8)
    let current = await openFile(from: owner)
    file.documentPickerWasCancelled(old)
    precondition(host.events.isEmpty)
    scene.header.revision += 1
    current.dismiss(animated: false)
    file.documentPickerWasCancelled(current)
    file.documentPickerWasCancelled(current)
    precondition(host.events == ["filecancel"] && host.turns == before + 1)
    if host.fileRevisions != [scene.header.revision] { report("Stale cancel revision") }
    let stale = await openFile(from: owner)
    scene.generation += 1
    file.documentPickerWasCancelled(stale)
    stale.dismiss(animated: false)
    precondition(host.events == ["filecancel"])

    await wait { self.owner.presentedViewController == nil }
    let sheet = UIViewController()
    sheet.modalPresentationStyle = .pageSheet
    owner.present(sheet, animated: false)
    await wait { sheet.view.window != nil && !sheet.isBeingPresented }
    sheet.view.addSubview(file)
    func reuseBeforeApply() {
      host.views.removeValue(forKey: 8)
      file.removeFromSuperview()
      // Reattach before a new generation can mask a retained request.
      host.views[8] = file
      sheet.view.addSubview(file)
    }
    let removed = await openFile(from: sheet)
    host.events.removeAll()
    reuseBeforeApply()
    file.documentPickerWasCancelled(removed)
    if !host.events.isEmpty { report("Removed input received cancel") }
    await wait { sheet.presentedViewController == nil }
    scene.generation += 1

    let manager = FileManager.default
    let root = manager.temporaryDirectory
    let source = root.appendingPathComponent("fixture.txt")
    let bytes = Data("document".utf8)
    try bytes.write(to: source)
    let directory = root.appendingPathComponent("picked")
    enum Outcome: CaseIterable {
      case delivered, replaced, disabled, inert, refused, inputOnly
      case failed, retry, unhandled, removedDuringFailure, replacedDuringFailure
    }
    for outcome in Outcome.allCases {
      let turns = host.turns
      host.events.removeAll()
      host.fileRevisions.removeAll()
      switch outcome {
      case .refused: host.acceptedEvents = 0
      case .inputOnly: host.acceptedEvents = 1
      default: host.acceptedEvents = 2
      }
      let fails = [.failed, .unhandled, .removedDuringFailure, .replacedDuringFailure].contains(
        outcome)
      scene.limits = .init(flags: outcome == .unhandled ? 32 : 32 | 64 | 256, min: 0, max: 0)
      host.announcements.removeAll()
      let active = await openFile(from: sheet)
      if outcome == .delivered {
        file.removeFromSuperview()
        sheet.view.addSubview(file)
      }
      file.documentPicker(removed, didPickDocumentsAt: [source])
      file.documentPickerWasCancelled(removed)
      precondition(sheet.presentedViewController === active && host.events.isEmpty)
      let title = file.currentTitle
      let second = root.appendingPathComponent("private.txt")
      if outcome == .retry { try bytes.write(to: second) }
      let urls = fails || outcome == .retry ? [source, second] : [source]
      file.documentPicker(active, didPickDocumentsAt: urls)
      active.dismiss(animated: false)
      file.documentPicker(active, didPickDocumentsAt: [source])
      file.documentPickerWasCancelled(active)
      // Advance the scene before the copy can return to the main actor.
      scene.header.revision += 3
      scene.authority = NSObject()
      if outcome == .replaced || outcome == .replacedDuringFailure { scene.generation += 1 }
      if outcome == .removedDuringFailure { reuseBeforeApply() }
      scene.blocked = outcome == .inert
      scene.flags = outcome == .disabled ? SceneFlag.disabled : 0
      // The request holds the opening authority until the copy finishes.
      precondition(host.fileAuthority != nil)
      await wait { self.host.fileAuthority == nil }
      if fails {
        if file.currentTitle != title || file.accessibilityLabel != title {
          report("Failed copy changed the label")
        }
        let expected = outcome == .failed ? ["fileerror"] : []
        if host.events != expected || host.turns != turns + expected.count {
          report("Wrong file error delivery")
        }
        precondition(host.fileRevisions == (expected.isEmpty ? [] : [scene.header.revision]))
        let message = CocoaError(.fileReadUnknown).localizedDescription
        precondition(host.announcements == (outcome == .unhandled ? [message] : []))
      } else if outcome == .replaced || outcome == .disabled || outcome == .inert {
        precondition(host.events.isEmpty && host.turns == turns)
        scene.blocked = false
        scene.flags = 0
      } else {
        precondition(host.turns == turns + host.acceptedEvents)
        let payload = String(host.events[0].dropFirst("controlinput ".count))
        precondition(host.events == ["controlinput " + payload, "controlchange " + payload])
        let revision = scene.header.revision
        if host.fileRevisions != [revision, revision] { report("Stale import revision") }
        let parts = payload.components(separatedBy: "\0")
        precondition(parts.count == 4 * urls.count && parts[0].hasPrefix("app:/tmp/picked/"))
        precondition(parts[1] == source.lastPathComponent && parts[3] == String(bytes.count))
        if host.acceptedEvents > 0 {
          let copy = root.appendingPathComponent(String(parts[0].dropFirst("app:/tmp/".count)))
          let saved = try Data(contentsOf: copy)
          precondition(saved == bytes)
          if outcome == .retry {
            precondition(parts[5] == second.lastPathComponent)
            let retried = try Data(
              contentsOf: copy.deletingLastPathComponent().appendingPathComponent("1"))
            precondition(retried == bytes)
          }
          try manager.removeItem(at: copy.deletingLastPathComponent())
        }
      }
      if outcome == .retry { try manager.removeItem(at: second) }
      await wait { (try? manager.contentsOfDirectory(atPath: directory.path)) == [] }
    }

    // An open picker keeps the count it was opened with. The next one asks for one file.
    host.acceptedEvents = 2
    host.events.removeAll()
    scene.limits = .init(flags: 32, min: 0, max: 0)
    let several = await openFile(from: sheet)
    precondition(several.allowsMultipleSelection)
    scene.limits = .init(flags: 0, min: 0, max: 0)
    file.apply(host, 8)
    file.documentPicker(several, didPickDocumentsAt: [source, source])
    several.dismiss(animated: false)
    scene.authority = NSObject()
    await wait { self.host.fileAuthority == nil }
    let names = host.events.map { $0.components(separatedBy: "\0").filter { $0 == "fixture.txt" } }
    if names.map(\.count) != [2, 2] { report("Lost files picked before the input turned single") }
    let one = await openFile(from: sheet)
    precondition(!one.allowsMultipleSelection)
    host.events.removeAll()
    scene.limits = .init(flags: 32, min: 0, max: 0)
    file.apply(host, 8)
    file.documentPicker(one, didPickDocumentsAt: [source, source])
    one.dismiss(animated: false)
    scene.authority = NSObject()
    await wait { self.host.fileAuthority == nil }
    if !host.events.isEmpty { report("Took two files from a picker for one") }
    sheet.dismiss(animated: false)
  }
  func run() async {
    await wait { self.picker.window != nil }
    if CommandLine.arguments.contains("--history-only") {
      await checkHistory()
      report("Calendar checks passed")
    }
    if !CommandLine.arguments.contains("--files-only") {
      await checkCalendar()
      await checkHistory()
      await checkTime()
      await checkDateTime()
    }
    try! await checkFiles()
    report("Calendar checks passed")
  }
  func checkHistory() async {
    host.events.removeAll()
    func march(_ day: Int) -> DateComponents { DateComponents(year: 2026, month: 3, day: day) }
    scene.history = ["2026-03-08", "2026-03-12", "2026-03-12", "2026-02-31"]
    scene.limits = .init(flags: 32, min: 0, max: 0)
    update("2026-03-12")
    owner.refuse = true
    autoreleasepool { picker.sendActions(for: .primaryActionTriggered) }
    owner.refuse = false
    func unexpectedChange() -> Set<UInt32> { report("Refused calendar still observes changes") }
    refreshDateSuggestions(host, scene, unexpectedChange())
    let first = await open()
    let days = owner.presentedViewController!.view as! UICalendarView
    func marked(_ calendar: UICalendarView, _ day: Int) -> Bool {
      calendar.delegate?.calendarView?(calendar, decorationFor: march(day)) != nil
    }
    guard marked(days, 8), marked(days, 12), !marked(days, 15) else { report("Wrong dots") }
    func accepts(_ choice: UICalendarSelectionSingleDate, _ day: Int) -> Bool {
      choice.delegate?.dateSelection?(choice, canSelectDate: march(day)) ?? true
    }
    guard accepts(first, 8), !accepts(first, 15) else { report("Wrong allowed dates") }
    first.delegate?.dateSelection(first, didSelectDate: march(8))
    precondition(host.events == ["controlinput 2026-03-08", "controlchange 2026-03-08"])
    host.events.removeAll()
    update("2026-03-08")
    let next = await open()
    let calendar = owner.presentedViewController!.view as! UICalendarView
    let month = calendar.visibleDateComponents
    precondition(month.month == 3 && next.selectedDate?.day == 8)
    scene.history = ["2026-03-08", "2026-03-12", "2026-03-15"]
    scene.header.revision += 1
    refreshDateSuggestions(host, scene, [11])
    guard marked(calendar, 15), marked(calendar, 12), accepts(next, 15)
    else { report("Stale date suggestions") }
    precondition(calendar.visibleDateComponents == month && next.selectedDate?.day == 8)
    precondition(owner.presentedViewController?.view === calendar && host.events.isEmpty)
    calendar.setVisibleDateComponents(DateComponents(year: 2026, month: 4), animated: false)
    scene.history?[1] = "2026-04-02"
    refreshDateSuggestions(host, scene, [13])
    precondition(!marked(calendar, 12) && !accepts(next, 12))
    next.delegate?.dateSelection(next, didSelectDate: march(12))
    precondition(calendar.visibleDateComponents.month == 4 && next.selectedDate?.day == 8)
    precondition(owner.presentedViewController?.view === calendar && host.events.isEmpty)
    scene.limits = nil
    refreshDateSuggestions(host, scene, [7])
    precondition(accepts(next, 12) && !marked(calendar, 12))
    if calendar.visibleDateComponents.month != 4 { report("Lost visible month") }
    precondition(next.selectedDate?.day == 8 && host.events.isEmpty)
    await cancel()

    scene.history = []
    scene.limits = .init(flags: 32, min: 0, max: 0)
    let empty = await open()
    precondition(!accepts(empty, 8) && host.events.isEmpty)
    await cancel()

    scene.history = ["2026-03-08"]
    let recorder = RecordingCalendar()
    let value = PickerValue(.day, text: scene.day, bounds: scene.limits)
    recorder.availableDateRange = value.calendar.dateInterval(of: .month, for: value.chosen)!
    let delegate = dateSuggestions(picker, recorder, 7, value)!
    let choice = RecordingSelection(delegate: delegate)
    recorder.selectionBehavior = choice
    let updates = choice.updates
    scene.history?.append(contentsOf: ["2026-02-31", "2026-03-09 ", "2026-04-02"])
    refreshDateSuggestions(host, scene, [11])
    if !recorder.reloads.isEmpty || choice.updates != updates { report("Refreshed unusable dates") }
    scene.history?.append("2026-03-15")
    refreshDateSuggestions(host, scene, [11])
    if recorder.reloads != [march(15)] { report("Missing decoration reload") }
    if choice.updates == updates { report("Missing availability update") }
    scene.listInert = true
    refreshDateSuggestions(host, scene, [11])
    if marked(recorder, 15) || accepts(choice, 15) { report("Inert list still offers a day") }
    scene.listInert = false
    refreshDateSuggestions(host, scene, [11])
    precondition(marked(recorder, 15) && accepts(choice, 15) && host.events.isEmpty)
    endDateSuggestions(picker)
    scene.limits = nil
    scene.history = nil
  }
  func checkCalendar() async {
    let cal = Calendar(identifier: .gregorian)
    let now = Date()
    let today = cal.dateComponents([.year, .month, .day], from: now)
    let label = PickerValue.display(now, .day)!
    update("")
    precondition(picker.configuration?.title == nil && picker.accessibilityValue == nil)
    let first = await open()
    precondition(picker.accessibilityLabel == "Sample date" && picker.configuration?.image != nil)
    if first.selectedDate != nil { report("Unexpected selected day") }
    await cancel()
    picker.dateSelection(first, didSelectDate: today)
    precondition(host.events.isEmpty)
    update("2024-02-29")
    precondition(picker.configuration?.image == nil && picker.configuration?.title != nil)
    precondition(picker.accessibilityValue == picker.configuration?.title)
    let title = picker.configuration?.title
    picker.overrideUserInterfaceStyle = .light
    await wait { self.picker.traitCollection.userInterfaceStyle == .light }
    scene.ink = .init(light: 0x1122_3300, dark: 0x1122_3301)
    update("2024-02-29")
    let prior = await open()
    precondition(prior.selectedDate?.day == 29)
    if picker.configuration != .plain() { report("Transparent date painted its button") }
    precondition(picker.accessibilityLabel == "Sample date" && picker.accessibilityValue == title)
    picker.overrideUserInterfaceStyle = .dark
    await wait { self.picker.traitCollection.userInterfaceStyle == .dark }
    precondition(picker.configuration?.title == title)
    picker.overrideUserInterfaceStyle = .light
    await wait { self.picker.traitCollection.userInterfaceStyle == .light }
    update("")
    precondition(picker.configuration == .plain() && picker.accessibilityValue == nil)
    scene.ink = nil
    picker.overrideUserInterfaceStyle = .unspecified
    update("")
    await wait { self.owner.presentedViewController == nil }
    let detached = await open()
    precondition(detached.selectedDate == nil && picker.configuration?.title == nil)
    precondition(picker.accessibilityValue == nil && picker.configuration?.image != nil)
    picker.removeFromSuperview()
    await wait { self.owner.presentedViewController == nil }
    owner.view.addSubview(picker)
    picker.dateSelection(detached, didSelectDate: today)
    let second = await open()
    precondition(second.selectedDate == nil)
    picker.dateSelection(prior, didSelectDate: today)
    precondition(host.events.isEmpty)
    scene.header.revision += 1
    picker.dateSelection(second, didSelectDate: today)
    picker.dateSelection(second, didSelectDate: today)
    precondition(host.events == ["controlinput " + label, "controlchange " + label])
    host.events.removeAll()
    let stale = await open()
    scene.generation += 1
    picker.dateSelection(stale, didSelectDate: today)
    precondition(host.events.isEmpty)
    let blocked = await open()
    scene.blocked = true
    picker.dateSelection(blocked, didSelectDate: today)
    scene.blocked = false
    let disabled = await open()
    picker.isEnabled = false
    await wait { self.owner.presentedViewController == nil }
    picker.dateSelection(disabled, didSelectDate: today)
    picker.isEnabled = true
    let locked = await open()
    scene.flags = SceneFlag.disabled
    picker.apply(host, 7)
    await wait { self.owner.presentedViewController == nil }
    picker.dateSelection(locked, didSelectDate: today)
    precondition(host.events.isEmpty)
    scene.flags = 0
    let replaced = await open()
    host.views.removeAll()
    picker.dateSelection(replaced, didSelectDate: today)
    host.views[7] = picker
    precondition(host.events.isEmpty)
    let earlier = await open()
    scene.limits = .init(flags: 24, min: 19723, max: 19723)
    update("")
    await wait { self.owner.presentedViewController == nil }
    picker.dateSelection(earlier, didSelectDate: DateComponents(year: 2024, month: 1, day: 1))
    let limited = await open()
    precondition(limited.selectedDate == nil)
    picker.dateSelection(limited, didSelectDate: DateComponents(year: 2024, month: 1, day: 2))
    precondition(host.events.isEmpty)
    let exact = await open()
    picker.dateSelection(exact, didSelectDate: DateComponents(year: 2024, month: 1, day: 1))
    precondition(host.events == ["controlinput 2024-01-01", "controlchange 2024-01-01"])
    host.events.removeAll()
    await wait { self.owner.presentedViewController == nil }
    scene.limits = .init(flags: 24, min: -141437, max: -141428)
    update("1582-10-10")
    picker.sendActions(for: .primaryActionTriggered)
    precondition(owner.presentedViewController == nil && host.events.isEmpty)
    scene.limits = nil
    update("1582-10-10")
    let cutover = await open()
    precondition(cutover.selectedDate == nil)
    picker.dateSelection(cutover, didSelectDate: DateComponents(year: 1582, month: 10, day: 15))
    precondition(host.events == ["controlinput 1582-10-15", "controlchange 1582-10-15"])
    scene.limits = .init(flags: 8, min: 1_100_000, max: 0)
    update("9999-12-31")
    let far = await open()
    precondition(far.selectedDate?.year == 9999)
    await cancel()
  }
}
UIApplicationMain(CommandLine.argc, CommandLine.unsafeArgv, nil, NSStringFromClass(Delegate.self))

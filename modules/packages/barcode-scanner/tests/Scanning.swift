import CoreImage
import ExactAppModules
import ExactModules
import UIKit

/// Runs the scanner view over pictures from a file. The first failed check ends the run.
private func check(_ ok: Bool, _ message: String) {
  guard !ok else { return }
  print("FAIL \(message)")
  exit(1)
}

@main
struct Scanning {
  @MainActor static func main() async throws {
    var events: [(name: String, value: [String: Any])] = []
    let sink = ExactNativeEvents(
      emit: { _, text in
        let event = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
        events.append(
          (event["exact:event"] as! String, (event["args"] as! [[String: Any]])[0]))
      }, onIntrinsicSize: { _ in })
    func values() -> [String] {
      defer { events = [] }
      return events.map { $0.value["rawValue"] as? String ?? $0.value["reason"] as! String }
        .sorted()
    }
    func until(_ message: String, _ ready: () -> Bool) async throws {
      for _ in 0..<400 where !ready() { try await Task.sleep(for: .milliseconds(50)) }
      check(ready(), message)
    }

    let module = ExactBarcodeScannerModule(context: ExactModuleContext())
    let factory = ExactBarcodeScannerModule.views.values.first!
    let scanner = try factory.create(module: module, props: [:], events: sink)
    let camera = ScannerCamera.last!
    // The left code is centred at (80, 120) and the right one at (240, 120).
    let picture = CIImage(
      contentsOf: URL(filePath: #filePath).deletingLastPathComponent()
        .appending(path: "tickets.png"))!
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 240))
    scanner.view.frame = CGRect(x: 0, y: 0, width: 160, height: 240)

    try scanner.setProps([:])
    // The camera would start in a task that the main actor runs before this one.
    await Task {}.value
    check(!camera.running, "the camera ran outside a window")
    window.addSubview(scanner.view)
    try await until("the camera did not start in a window") { camera.running }

    camera.show(picture)
    check(events.count == 1, "a code outside the view was reported")
    let code = events[0].value
    let box = code["boundingBox"] as! [String: Double]
    let corners = (code["cornerPoints"] as! [[String: Double]]).map {
      [$0["x"]! < 80, $0["y"]! < 120]
    }
    check(
      events[0].name == "detect" && code["format"] as? String == "qr_code"
        && abs(box["x"]! + box["width"]! / 2 - 80) < 3
        && abs(box["y"]! + box["height"]! / 2 - 120) < 3,
      "the code has the wrong name or place: \(code)")
    check(
      corners == [[true, true], [false, true], [false, false], [true, false]],
      "the corners do not run clockwise from the top left")
    check(values() == ["ticket 42"], "the code has the wrong value")

    scanner.view.frame.size.width = 320
    camera.show(picture)
    check(values() == ["ticket 43"], "a second code did not report itself alone")
    for _ in 0..<2 {
      try await Task.sleep(for: .milliseconds(600))
      camera.show(picture)
    }
    check(values() == [], "a code that stayed in the picture was reported again")
    try await Task.sleep(for: .milliseconds(1100))
    camera.show(picture)
    check(
      values() == ["ticket 42", "ticket 43"], "a code that came back was not reported")

    try scanner.setProps(["torch": "true", "active": "false"])
    check(!camera.running, "the camera ran while the view was not active")
    camera.show(picture)
    check(values() == [], "a code was reported while the view was not active")
    try scanner.setProps(["torch": "true", "formats": #"["upc_a"]"#])
    try await until("the camera did not start again") { camera.running }
    check(camera.torch, "the torch did not reach the camera")
    let milk = [Sighting(format: .ean13, value: "0012345678905", box: .zero, corners: [])]
    camera.show(picture)
    camera.found?(milk)
    check(values() == ["012345678905"], "UPC-A did not arrive alone with its 12 digits")
    try scanner.setProps(["formats": #"["ean_13"]"#])
    camera.found?(milk)
    check(values() == ["0012345678905"], "EAN-13 lost a digit")
    check(!camera.torch, "the torch stayed lit")

    camera.failed?("Stopped")
    check(events.last?.value["message"] as? String == "Stopped", "a failure was silent")
    check(values() == ["failed"], "a failure had the wrong reason")

    scanner.view.removeFromSuperview()
    check(!camera.running, "the camera ran after the view left its window")
    ScannerCamera.allows = false
    window.addSubview(scanner.view)
    try await until("a refused permission was silent") { !events.isEmpty }
    check(!camera.running && values() == ["denied"], "a refused permission ran the camera")
    scanner.view.removeFromSuperview()
    (ScannerCamera.allows, ScannerCamera.fitted) = (true, false)
    window.addSubview(scanner.view)
    try await until("a missing camera was silent") { !events.isEmpty }
    check(values() == ["missing"], "a missing camera had the wrong reason")

    ScannerCamera.fitted = true
    scanner.view.removeFromSuperview()
    window.addSubview(scanner.view)
    try await until("the camera did not start before destroy") { camera.running }
    scanner.destroy()
    check(!camera.running, "destroy left the camera running")
    print("passed")
  }
}

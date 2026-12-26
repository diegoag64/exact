import AVFoundation
import ExactAppModules
import UIKit

final class ExactBarcodeScannerModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Scanner.tag: Scanner.factory { _, events in Scanner(events: events) }]
  }
}

private final class Scanner: ExactBarcodeScanner_BarcodeScanner {
  private let picture = Picture()
  private lazy var camera = ScannerCamera(preview: picture.preview)
  private var sightings = Sightings()
  private var active = false
  private var torch = false
  private var running = false
  /// Tells the answer of this start from the answer of an earlier one.
  private var start = 0

  override var view: ExactNativeView { picture }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    picture.moved = { [weak self] in self?.sync() }
    camera.found = { [weak self] codes in self?.found(codes) }
    camera.failed = { [weak self] message in self?.refuse(.failed, message) }
  }

  override func update(_ props: Props) throws {
    active = props.active ?? true
    torch = props.torch ?? false
    sightings.formats = Set(props.formats ?? BarcodeFormat.allCases)
    sync()
  }

  override func destroy() {
    active = false
    sync()
  }

  private func sync() {
    let wanted = active && picture.window != nil
    if running, wanted { camera.set(formats: sightings.formats, torch: torch) }
    guard wanted != running else { return }
    running = wanted
    start += 1
    guard wanted else { return camera.stop() }
    sightings.forget()
    Task { [weak self, start] in
      let allowed = await ScannerCamera.allowed()
      guard let self, start == self.start else { return }
      guard allowed else {
        return refuse(.denied, "Allow the camera for this app in Settings to scan a code.")
      }
      camera.set(formats: sightings.formats, torch: torch)
      if !camera.start() { refuse(.missing, "This device has no back camera.") }
    }
  }

  private func found(_ codes: [Sighting]) {
    guard running else { return }
    let shown = codes.filter { picture.bounds.contains(CGPoint(x: $0.box.midX, y: $0.box.midY)) }
    for code in sightings.arrivals(shown, at: ProcessInfo.processInfo.systemUptime) {
      try? emitDetect(code)
    }
  }

  private func refuse(_ reason: ScannerReason, _ message: String) {
    guard running else { return }
    try? emitUnavailable(ScannerRefusal(reason: reason, message: message))
  }
}

private final class Picture: ExactNativeView {
  override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
  var preview: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
  var moved: (() -> Void)?

  override func didMoveToWindow() {
    super.didMoveToWindow()
    moved?()
  }

  @available(iOS, deprecated: 17, message: "ScannerCamera follows the rotation.")
  override func layoutSubviews() {
    super.layoutSubviews()
    if #available(iOS 17, *) { return }
    guard let connection = preview.connection, connection.isVideoOrientationSupported else {
      return
    }
    switch window?.windowScene?.interfaceOrientation {
    case .landscapeLeft: connection.videoOrientation = .landscapeLeft
    case .landscapeRight: connection.videoOrientation = .landscapeRight
    case .portraitUpsideDown: connection.videoOrientation = .portraitUpsideDown
    default: connection.videoOrientation = .portrait
    }
  }
}

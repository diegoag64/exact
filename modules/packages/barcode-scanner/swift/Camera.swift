@preconcurrency import AVFoundation
import QuartzCore

/// The back camera. Only `queue` starts, stops or configures the session.
final class ScannerCamera: NSObject, AVCaptureMetadataOutputObjectsDelegate, @unchecked Sendable {
  private static let formats: [AVMetadataObject.ObjectType: BarcodeFormat] = [
    .aztec: .aztec, .codabar: .codabar, .code39: .code39, .code93: .code93, .code128: .code128,
    .dataMatrix: .dataMatrix, .ean8: .ean8, .ean13: .ean13, .interleaved2of5: .itf, .itf14: .itf,
    .pdf417: .pdf417, .qr: .qrCode, .upce: .upcE,
  ]

  @MainActor var found: (([Sighting]) -> Void)?
  @MainActor var failed: ((String) -> Void)?
  private let preview: AVCaptureVideoPreviewLayer
  private let queue = DispatchQueue(label: "exact.barcode-scanner")
  private let session = AVCaptureSession()
  private let output = AVCaptureMetadataOutput()
  private var device: AVCaptureDevice?
  private var types: [AVMetadataObject.ObjectType] = []
  private var torch = false
  private var wanted = false
  @MainActor private var rotation: NSObject?
  @MainActor private var level: NSKeyValueObservation?

  @MainActor init(preview: AVCaptureVideoPreviewLayer) {
    self.preview = preview
    super.init()
    preview.session = session
    preview.videoGravity = .resizeAspectFill
    NotificationCenter.default.addObserver(
      self, selector: #selector(stopped), name: .AVCaptureSessionRuntimeError, object: session)
  }

  /// Asks the first time, then answers at once.
  static func allowed() async -> Bool { await AVCaptureDevice.requestAccess(for: .video) }

  func set(formats: Set<BarcodeFormat>, torch: Bool) {
    // UPC-A arrives as EAN-13.
    let types = Self.formats.filter {
      formats.contains($0.value) || $0.key == .ean13 && formats.contains(.upcA)
    }.map(\.key)
    queue.async { [self] in
      self.types = types
      self.torch = torch
      if session.isRunning { apply() }
    }
  }

  /// Returns false on a device without a back camera.
  @MainActor func start() -> Bool {
    guard
      let camera = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back)
    else { return false }
    queue.async { [self] in
      wanted = true
      do {
        try configure(camera)
        run()
        DispatchQueue.main.async { self.follow(camera) }
      } catch { report(error) }
    }
    return true
  }

  func stop() {
    queue.async { [self] in
      wanted = false
      if session.isRunning { session.stopRunning() }
    }
  }

  private func configure(_ camera: AVCaptureDevice) throws {
    guard device == nil else { return }
    let input = try AVCaptureDeviceInput(device: camera)
    guard session.canAddInput(input), session.canAddOutput(output) else {
      throw AVError(.sessionNotRunning)
    }
    session.beginConfiguration()
    session.addInput(input)
    session.addOutput(output)
    session.commitConfiguration()
    output.setMetadataObjectsDelegate(self, queue: .main)
    device = camera
  }

  private func run() {
    session.startRunning()
    apply()
  }

  /// The torch goes out when the session stops, so each start sets it again.
  private func apply() {
    output.metadataObjectTypes = types.filter(output.availableMetadataObjectTypes.contains)
    guard let device, device.hasTorch, device.isTorchAvailable, device.isTorchActive != torch,
      (try? device.lockForConfiguration()) != nil
    else { return }
    device.torchMode = torch ? .on : .off
    device.unlockForConfiguration()
  }

  private func report(_ error: Error) {
    let message = error.localizedDescription
    DispatchQueue.main.async { self.failed?(message) }
  }

  @objc private func stopped(_ note: Notification) {
    let error = note.userInfo?[AVCaptureSessionErrorKey] as? AVError ?? AVError(.unknown)
    queue.async { [self] in
      guard wanted else { return }
      // After the media services restart, the session keeps its configuration.
      if error.code == .mediaServicesWereReset { run() } else { report(error) }
    }
  }

  /// Keeps the picture upright, also when the device turns by 180 degrees without a layout.
  /// The view does it on iOS 16.
  @MainActor private func follow(_ camera: AVCaptureDevice) {
    guard #available(iOS 17, *), level == nil else { return preview.setNeedsLayout() }
    let coordinator = AVCaptureDevice.RotationCoordinator(device: camera, previewLayer: preview)
    level = coordinator.observe(
      \.videoRotationAngleForHorizonLevelPreview, options: .initial
    ) { [weak self] coordinator, _ in
      let angle = coordinator.videoRotationAngleForHorizonLevelPreview
      guard let connection = self?.preview.connection,
        connection.isVideoRotationAngleSupported(angle)
      else { return }
      connection.videoRotationAngle = angle
    }
    rotation = coordinator
  }

  func metadataOutput(
    _ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject],
    from connection: AVCaptureConnection
  ) {
    let codes = objects.compactMap { object -> Sighting? in
      guard let format = Self.formats[object.type],
        let code = preview.transformedMetadataObject(for: object)
          as? AVMetadataMachineReadableCodeObject,
        let value = code.stringValue
      else { return nil }
      return Sighting(format: format, value: value, box: code.bounds, corners: code.corners)
    }
    // The delegate queue is the main queue.
    MainActor.assumeIsolated { found?(codes) }
  }
}

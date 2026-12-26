import CoreGraphics
import CoreImage
import QuartzCore

/// Stands in for the camera. A picture is an image, drawn over the view point for pixel.
@MainActor final class ScannerCamera {
  static var allows = true
  static var fitted = true
  static var last: ScannerCamera?

  var found: (([Sighting]) -> Void)?
  var failed: ((String) -> Void)?
  private(set) var running = false
  private(set) var torch = false

  init(preview: CALayer) { Self.last = self }

  static func allowed() async -> Bool { allows }

  func set(formats: Set<BarcodeFormat>, torch: Bool) { self.torch = torch }

  func start() -> Bool {
    running = Self.fitted
    return running
  }

  func stop() { running = false }

  func show(_ image: CIImage) {
    let height = image.extent.height
    // Core Image has its origin at the bottom left.
    func flip(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x, y: height - p.y) }
    let codes = CIDetector(ofType: CIDetectorTypeQRCode, context: nil)?.features(in: image) ?? []
    found?(
      codes.compactMap { feature in
        guard let code = feature as? CIQRCodeFeature, let value = code.messageString else {
          return nil
        }
        let box = code.bounds
        return Sighting(
          format: .qrCode, value: value,
          box: CGRect(x: box.minX, y: height - box.maxY, width: box.width, height: box.height),
          corners: [code.topLeft, code.bottomLeft, code.bottomRight, code.topRight].map(flip))
      })
  }
}

import CoreGraphics
import Foundation

/// A code in one picture, in the coordinates of the view.
struct Sighting {
  let format: BarcodeFormat
  let value: String
  let box: CGRect
  /// From the top left, counter-clockwise.
  let corners: [CGPoint]
}

/// Decides which codes are new in the picture.
struct Sightings {
  /// The camera misses a code in some frames, so a code is gone only after this many seconds.
  static let absence: TimeInterval = 1

  var formats: Set<BarcodeFormat> = []
  private var seen: [Code: TimeInterval] = [:]

  private struct Code: Hashable {
    let format: BarcodeFormat
    let value: String
  }

  init() {}

  /// Makes every code new again.
  mutating func forget() { seen = [:] }

  /// The wanted codes that were not in the picture before `now`.
  mutating func arrivals(_ codes: [Sighting], at now: TimeInterval) -> [DetectedBarcode] {
    seen = seen.filter { now - $0.value <= Self.absence }
    return codes.compactMap { code in
      let name = name(code)
      guard formats.contains(name.format), seen.updateValue(now, forKey: name) == nil else {
        return nil
      }
      // The web lists the corners clockwise.
      let clockwise = code.corners.prefix(1) + code.corners.dropFirst().reversed()
      return DetectedBarcode(
        rawValue: name.value, format: name.format,
        boundingBox: BarcodeBox(
          x: code.box.minX, y: code.box.minY, width: code.box.width, height: code.box.height),
        cornerPoints: clockwise.map { BarcodePoint(x: $0.x, y: $0.y) })
    }
  }

  /// The camera reports UPC-A as EAN-13 with a leading zero.
  private func name(_ code: Sighting) -> Code {
    guard code.format == .ean13, code.value.hasPrefix("0"), formats.contains(.upcA) else {
      return Code(format: code.format, value: code.value)
    }
    return Code(format: .upcA, value: String(code.value.dropFirst()))
  }
}

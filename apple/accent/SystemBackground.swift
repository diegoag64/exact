import UIKit

/// Resolve before comparing cached paint, so a contrast change invalidates a border
/// even when the background stays the same.
func resolveSystemBackground(_ host: SessionView, _ paint: inout ExactScenePaint) {
  guard host.traitCollection.accessibilityContrast == .high else { return }
  (paint.background_light, paint.background_dark) = systemPair(
    host, paint.background_light, paint.background_dark)
  if paint.top > 0 {
    (paint.top_light, paint.top_dark) = systemPair(host, paint.top_light, paint.top_dark)
  }
  if paint.right > 0 {
    (paint.right_light, paint.right_dark) = systemPair(host, paint.right_light, paint.right_dark)
  }
  if paint.bottom > 0 {
    (paint.bottom_light, paint.bottom_dark) = systemPair(
      host, paint.bottom_light, paint.bottom_dark)
  }
  if paint.left > 0 {
    (paint.left_light, paint.left_dark) = systemPair(host, paint.left_light, paint.left_dark)
  }
}

/// Scene pairs describe the base level, even inside an elevated sheet.
func systemPair(_ host: SessionView, _ light: UInt32, _ dark: UInt32) -> (UInt32, UInt32) {
  guard host.traitCollection.accessibilityContrast == .high,
    let colour = systemBackground(light, dark)
  else { return (light, dark) }
  func rgba(_ style: UIUserInterfaceStyle, _ pair: UInt32) -> UInt32 {
    let traits = UITraitCollection(traitsFrom: [
      host.traitCollection, UITraitCollection(userInterfaceStyle: style),
      UITraitCollection(userInterfaceLevel: .base),
    ])
    var (red, green, blue, alpha) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
    guard
      colour.resolvedColor(with: traits).getRed(&red, green: &green, blue: &blue, alpha: &alpha)
    else { return pair }
    let byte = { (part: CGFloat) in UInt32((min(max(part, 0), 1) * 255).rounded()) }
    return byte(red) << 24 | byte(green) << 16 | byte(blue) << 8 | byte(alpha)
  }
  return (rgba(.light, light), rgba(.dark, dark))
}

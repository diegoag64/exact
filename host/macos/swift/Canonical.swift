import Accelerate
import AppKit
import IOSurface
import QuartzCore

/// Shows the page as the canonical renderer draws it (LLP 1172.023.007), beneath the page's views.
/// Those keep input, scrolling, accessibility and what is the platform's, and draw nothing else.
@MainActor final class MacCanonical: NSObject {
  private let view: UnsafeMutableRawPointer
  private let root = CALayer()
  private weak var host: SessionView?
  private var link: CADisplayLink?
  /// Whether the views hold a scene that is not laid out yet. They scroll while it is applied.
  private var applying = false
  private var given: [String: CGImage] = [:]

  static func of(_ host: SessionView) -> MacCanonical? {
    if let page = host.canonicalStorage as? MacCanonical { return page }
    guard !host.retired, let page = MacCanonical(host) else { return nil }
    host.canonicalStorage = page
    return page
  }

  static func close(_ host: SessionView) {
    (host.canonicalStorage as? MacCanonical)?.link?.invalidate()
    host.canonicalStorage = nil
  }

  private init?(_ host: SessionView) {
    guard let layer = host.layer,
      let view = exact_canonical_open(Unmanaged.passUnretained(root).toOpaque())
    else { return nil }
    self.view = view
    self.host = host
    super.init()
    root.anchorPoint = .zero
    root.zPosition = -CGFloat(1 << 34)
    layer.insertSublayer(root, at: 0)
    let drawings = macCanonicalDrawings()
    if !drawings.isEmpty {
      drawings.withUnsafeBytes {
        exact_canonical_drawings(
          view, $0.baseAddress?.assumingMemoryBound(to: UInt8.self), $0.count)
      }
    }
    // The link holds this object until `close`.
    link = host.displayLink(target: self, selector: #selector(step))
    link?.isPaused = true
    link?.add(to: .main, forMode: .common)
  }

  deinit {
    root.removeFromSuperlayer()
    exact_canonical_close(view)
  }

  func apply(_ revision: Revision, _ snapshot: Snapshot) {
    applying = true
    if takes(revision.raw) { return }
    guard let whole = exact_snapshot_whole(snapshot.raw) else { return }
    _ = takes(whole)
    exact_revision_release(whole)
  }

  private func takes(_ revision: UnsafeMutableRawPointer) -> Bool {
    exact_canonical_apply(view, exact_revision_header(revision), revision, exact_revision_rows)
  }

  func scroll(_ node: UInt32, _ to: CGPoint) {
    exact_canonical_scroll(view, node, Float(to.x), Float(to.y))
    if !applying { refresh() }
  }

  /// Gives a decoded picture to the images that name `source`.
  func give(_ source: String, _ image: CGImage) {
    guard given[source] !== image, let pixels = Self.pixels(image) else { return }
    given[source] = image
    var source = source
    source.withUTF8 { name in
      pixels.withUnsafeBufferPointer {
        exact_canonical_picture(
          view, name.baseAddress, name.count, $0.baseAddress, UInt32(image.width),
          UInt32(image.height))
      }
    }
    if !applying { refresh() }
  }

  /// The rows of an image in sRGB, not premultiplied, from the top.
  private static func pixels(_ image: CGImage) -> [UInt8]? {
    let (width, height) = (image.width, image.height)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    let drawn = pixels.withUnsafeMutableBytes { bytes -> Bool in
      guard let space = CGColorSpace(name: CGColorSpace.sRGB),
        let context = CGContext(
          data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8,
          bytesPerRow: width * 4, space: space,
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
      else { return false }
      context.setBlendMode(.copy)
      context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
      var buffer = vImage_Buffer(
        data: bytes.baseAddress, height: vImagePixelCount(height), width: vImagePixelCount(width),
        rowBytes: width * 4)
      return vImageUnpremultiplyData_RGBA8888(&buffer, &buffer, 0) == kvImageNoError
    }
    return drawn ? pixels : nil
  }

  /// Shows the scene that was applied, where the views have scrolled to.
  func show() {
    applying = false
    guard let host else { return }
    for (id, view) in host.views {
      offerMacPicture(view)
      guard let scroll = view as? NSScrollView else { continue }
      let to = scroll.contentView.bounds.origin
      exact_canonical_scroll(self.view, id, Float(to.x), Float(to.y))
    }
    refresh()
  }

  /// Draws the page into a picture of the window. AppKit's own leaves out what a GPU has drawn.
  static func still(_ host: SessionView) -> [(CALayer, Any?)] {
    guard let page = host.canonicalStorage as? MacCanonical else { return [] }
    var drawn: [(CALayer, Any?)] = []
    var layers = [page.root]
    while let layer = layers.popLast() {
      layers += layer.sublayers ?? []
      guard let contents = layer.contents,
        CFGetTypeID(contents as CFTypeRef) == IOSurfaceGetTypeID()
      else { continue }
      drawn.append((layer, contents))
      layer.contents = Self.image(contents as! IOSurfaceRef)
    }
    return drawn
  }

  private static func image(_ surface: IOSurfaceRef) -> CGImage? {
    IOSurfaceLock(surface, .readOnly, nil)
    defer { IOSurfaceUnlock(surface, .readOnly, nil) }
    let (rows, height) = (IOSurfaceGetBytesPerRow(surface), IOSurfaceGetHeight(surface))
    let bytes = Data(bytes: IOSurfaceGetBaseAddress(surface), count: rows * height)
    let info =
      CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
    guard let provider = CGDataProvider(data: bytes as CFData),
      let space = CGColorSpace(name: CGColorSpace.sRGB)
    else { return nil }
    return CGImage(
      width: IOSurfaceGetWidth(surface), height: height, bitsPerComponent: 8, bitsPerPixel: 32,
      bytesPerRow: rows, space: space, bitmapInfo: CGBitmapInfo(rawValue: info), provider: provider,
      decode: nil, shouldInterpolate: false, intent: .defaultIntent)
  }

  @objc private func step() { refresh() }

  private func refresh() {
    guard let host, let window = host.window, !host.bounds.isEmpty else { return }
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    root.frame = host.bounds
    let pixels = host.convertToBacking(host.bounds.size)
    let dark = host.isDarkAppearance
    var ground: UInt32 = dark ? 0x1e1e_1eff : 0xffff_ffff
    host.effectiveAppearance.performAsCurrentDrawingAppearance {
      guard let colour = window.backgroundColor.usingColorSpace(.sRGB) else { return }
      let parts = [colour.redComponent, colour.greenComponent, colour.blueComponent]
      ground = parts.reduce(0) { $0 << 8 | UInt32(min(max($1, 0), 1) * 255 + 0.5) } << 8 | 255
    }
    let more = exact_canonical_refresh(
      view, 0, UInt32(pixels.width.rounded()), UInt32(pixels.height.rounded()),
      Float(pixels.width / host.bounds.width), dark, ground)
    if link?.isPaused != !more { link?.isPaused = !more }
  }
}

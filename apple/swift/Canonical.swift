import Accelerate
import ObjectiveC
import UIKit

/// Shows each page as the canonical renderer draws it (LLP 1172.023.007 D15), below what the page's
/// view holds. The views keep input, scrolling, accessibility and what is the platform's, and draw nothing
/// else. What a scroller holds is drawn in the layer of its scroll view, so UIKit moves it.
@MainActor final class CanonicalPages: NSObject {
  private final class Part {
    weak var view: UIView?
    /// The view that the drawing is in, over that view's own colour.
    weak var home: UIView?
    let root = CALayer()
    var size = CGSize.zero
    var draws = false
    init(_ view: UIView) {
      self.view = view
      root.anchorPoint = .zero
      root.zPosition = -CGFloat(1 << 20)
    }
  }
  /// How many refreshes after a change look for a page or a sheet that UIKit has yet to put up.
  private static let settling = 30

  private let view: UnsafeMutableRawPointer
  /// The parts by the node that each shows, or 0 for what is in no page and no sheet.
  private var parts: [UInt32: Part]
  private var carried: [UInt32: (UIScrollView, NSKeyValueObservation)] = [:]
  private weak var host: SessionView?
  private var link: CADisplayLink?
  private var left = 0
  private var given: [String: CGImage] = [:]

  private static let key = UnsafeRawPointer(bitPattern: 0x4341_4E4F)!

  static func of(_ host: SessionView) -> CanonicalPages? {
    if let pages = objc_getAssociatedObject(host, key) as? CanonicalPages { return pages }
    guard host.session != nil, let pages = CanonicalPages(host) else { return nil }
    objc_setAssociatedObject(host, key, pages, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return pages
  }

  /// Whether the renderer draws what this view shows. UIKit draws every other control itself.
  static func draws(_ view: UIView) -> Bool {
    #if VECTORS
      if view is SceneVectorView { return true }
    #endif
    return view is SceneBox || view is SceneScroll || view is SceneControl
      || view is GlyphTextView || view is UILabel || view is UIImageView
  }

  /// Whether this is the solid ground of a page. UIKit draws it too, under the renderer's layers,
  /// because bars, sheets and the bands around the safe area take their colour from it.
  static func isGround(_ host: SessionView, _ id: UInt32, _ paint: ExactScenePaint) -> Bool {
    guard paint.background_light & paint.background_dark & 255 == 255 else { return false }
    var isPage = (host.snapshot?.parent(id) ?? 0) < 0
    #if NAVIGATION
      isPage = isPage || host.entryByNode[id] != nil
    #endif
    return isPage
  }

  static func close(_ host: SessionView) {
    (objc_getAssociatedObject(host, key) as? CanonicalPages)?.link?.invalidate()
    objc_setAssociatedObject(host, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  private init?(_ host: SessionView) {
    let page = Part(host)
    guard let view = exact_canonical_open(Unmanaged.passUnretained(page.root).toOpaque())
    else { return nil }
    self.view = view
    self.host = host
    parts = [0: page]
    super.init()
    var drawings = Data()
    #if VECTORS
      drawings = (try? host.vectorData()) ?? drawings
    #endif
    drawings.withUnsafeBytes {
      guard let bytes = $0.baseAddress else { return }
      exact_canonical_drawings(view, bytes.assumingMemoryBound(to: UInt8.self), $0.count)
    }
    // The link holds this object until `close`.
    link = CADisplayLink(target: self, selector: #selector(step))
    link?.isPaused = true
    link?.add(to: .main, forMode: .common)
  }

  deinit {
    for part in parts.values { part.root.removeFromSuperlayer() }
    exact_canonical_close(view)
  }

  func apply(_ revision: Revision, _ snapshot: Snapshot) {
    if takes(revision.raw) { return }
    guard let whole = exact_snapshot_whole(snapshot.raw) else { return }
    _ = takes(whole)
    exact_revision_release(whole)
  }

  private func takes(_ revision: UnsafeMutableRawPointer) -> Bool {
    exact_canonical_apply(view, exact_revision_header(revision), revision, exact_revision_rows)
  }

  /// Gives a decoded picture to the images that name `source`.
  func give(_ source: String, _ image: CGImage) {
    guard given[source] !== image, let pixels = canonicalPixels(image) else { return }
    given[source] = image
    var source = source
    source.withUTF8 { name in
      pixels.withUnsafeBufferPointer {
        exact_canonical_picture(
          view, name.baseAddress, name.count, $0.baseAddress, UInt32(image.width),
          UInt32(image.height))
      }
    }
    refresh()
  }

  /// Shows the scene that was applied, in the pages and sheets that are up.
  func show() {
    left = Self.settling
    settle()
  }

  @objc private func step() {
    guard left > 0 else { return refresh() }
    left -= 1
    settle()
  }

  private func settle() {
    guard let host, host.snapshot != nil else { return }
    var shown = canonicalParts(host)
    shown[0] = host
    for (top, part) in parts where shown[top] !== part.view {
      part.root.removeFromSuperlayer()
      exact_canonical_part(view, top, nil)
      parts[top] = nil
    }
    for (top, view) in shown {
      if parts[top] == nil {
        let part = Part(view)
        parts[top] = part
        exact_canonical_part(self.view, top, Unmanaged.passUnretained(part.root).toOpaque())
      }
      guard let part = parts[top], let node = top == 0 ? host.mountedRoots.first : top
      else { continue }
      var (home, corner) = (view, host.placement(node)?.1.origin)
      // A page's own view holds its ground. A scroll view would move the drawing.
      if let own = host.views[node], !(own is UIScrollView), own !== view,
        own.isDescendant(of: view)
      {
        (home, corner) = (own, .zero)
      }
      part.home = home
      if part.root.superlayer !== home.layer { home.layer.insertSublayer(part.root, at: 0) }
      if let corner { exact_canonical_place(self.view, top, Float(corner.x), Float(corner.y)) }
    }
    carry(host)
    refresh()
  }

  private func carry(_ host: SessionView) {
    var gone = carried
    for (id, view) in host.views {
      guard let scroll = view as? UIScrollView, !(view is UITextView),
        let frame = host.placement(id)?.1
      else { continue }
      if gone.removeValue(forKey: id)?.0 !== scroll {
        carried[id] = (scroll, follow(scroll, id))
      }
      let (to, at) = (scroll.contentOffset, scroll.frame)
      exact_canonical_carry(
        self.view, id, Unmanaged.passUnretained(scroll.layer).toOpaque(),
        Float(frame.minX - at.minX), Float(frame.minY - at.minY), Float(at.maxX - frame.maxX),
        Float(at.maxY - frame.maxY))
      exact_canonical_scroll(self.view, id, Float(to.x), Float(to.y))
    }
    for id in gone.keys {
      exact_canonical_carry(self.view, id, nil, 0, 0, 0, 0)
      carried[id] = nil
    }
  }

  private func follow(_ scroll: UIScrollView, _ id: UInt32) -> NSKeyValueObservation {
    scroll.observe(\.contentOffset) { [weak self] scroll, _ in
      MainActor.assumeIsolated {
        guard let self else { return }
        let to = scroll.contentOffset
        exact_canonical_scroll(self.view, id, Float(to.x), Float(to.y))
        if self.link?.isPaused == true { self.refresh() }
      }
    }
  }

  private func refresh() {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    var more = left > 0
    for (top, part) in parts {
      guard let view = part.view, view.window != nil, !view.bounds.isEmpty else { continue }
      let scale = view.traitCollection.displayScale
      let size = view.bounds.size
      if part.root.bounds.size != size { part.root.frame = CGRect(origin: .zero, size: size) }
      let dark = view.traitCollection.userInterfaceStyle == .dark
      let again = exact_canonical_refresh(
        self.view, top, UInt32((size.width * scale).rounded()),
        UInt32((size.height * scale).rounded()), Float(scale), dark, ground(part.home ?? view))
      more = more || again
    }
    if link?.isPaused != !more { link?.isPaused = !more }
  }

  /// The colour behind a page's drawing, or 0 where that is not one colour.
  private func ground(_ view: UIView) -> UInt32 {
    var at: UIView? = view
    while let view = at {
      if let colour = view.backgroundColor?.resolvedColor(with: view.traitCollection) {
        var (red, green, blue, alpha) = (CGFloat(), CGFloat(), CGFloat(), CGFloat())
        guard colour.getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return 0 }
        if alpha == 1 {
          let parts = [red, green, blue].map { UInt32(min(max($0, 0), 1) * 255 + 0.5) }
          return parts.reduce(0) { $0 << 8 | $1 } << 8 | 255
        }
        if alpha > 0 { return 0 }
      }
      at = view === host ? nil : view.superview
    }
    return 0
  }
}

extension ExactScenePaint {
  /// Leaves the corners, which also clip what is in the box.
  mutating func removeInk() {
    (background_light, background_dark) = (0, 0)
    (top, right, bottom, left) = (0, 0, 0, 0)
  }
}

/// The rows of an image in sRGB, not premultiplied, from the top.
private func canonicalPixels(_ image: CGImage) -> [UInt8]? {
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

/// The views that show a page or a sheet of their own, by the node that each shows.
@MainActor private func canonicalParts(_ host: SessionView) -> [UInt32: UIView] {
  var parts: [UInt32: UIView] = [:]
  #if NAVIGATION
    for (node, entry) in host.entryByNode {
      if let view = host.controllers[entry.visit]?.viewIfLoaded { parts[node] = view }
    }
  #endif
  #if ALERTS
    for (node, controller) in host.dialogues.controllers {
      if let view = controller.viewIfLoaded, host.dialogues.parent(node) === view {
        parts[node] = view
      }
    }
  #endif
  return parts
}

/// The layer of a text view. It holds a selection, and no picture while there is none.
final class CanonicalTextLayer: CALayer {
  private var view: GlyphTextView? { delegate as? GlyphTextView }
  override func display() {
    if view?.selectedRange == nil { contents = nil } else { super.display() }
  }
  override func draw(in context: CGContext) { view?.drawSelection(in: context) }
}

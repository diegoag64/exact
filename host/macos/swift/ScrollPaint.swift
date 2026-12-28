import AppKit

// The clip view changes its bounds origin as the document moves. The scroll view stays still.
private final class ScrollPaintMask: CALayer {
  var margin = CGSize.zero
  var border = NSEdgeInsets()
  var port = CGRect.zero
}

@MainActor func applyScrollPaint(
  _ scroll: SceneScrollView, _ margin: CGSize, _ border: NSEdgeInsets
) {
  guard let layer = scroll.layer else { return }
  guard margin != .zero else {
    if layer.mask is ScrollPaintMask {
      layer.mask = nil
      scroll.contentView.clipsToBounds = true
    }
    return
  }
  let mask = layer.mask as? ScrollPaintMask ?? MacBoxBorder.suppress(ScrollPaintMask())
  if layer.mask !== mask {
    mask.backgroundColor = NSColor.black.cgColor
    layer.mask = mask
  }
  if scroll.contentView.clipsToBounds { scroll.contentView.clipsToBounds = false }
  mask.margin = margin
  mask.border = border
  fitScrollPaint(scroll)
}

@MainActor func fitScrollPaint(_ scroll: SceneScrollView) {
  guard let mask = scroll.layer?.mask as? ScrollPaintMask else { return }
  let b = mask.border
  let bounds = scroll.bounds
  mask.port = CGRect(
    x: bounds.minX + b.left, y: bounds.minY + b.top,
    width: max(0, bounds.width - b.left - b.right),
    height: max(0, bounds.height - b.top - b.bottom))
  let frame = mask.port.insetBy(dx: -mask.margin.width, dy: -mask.margin.height)
  if mask.frame != frame { mask.frame = frame }
}

@MainActor func inScrollMargin(_ scroll: SceneScrollView, _ point: NSPoint) -> Bool {
  guard let mask = scroll.layer?.mask as? ScrollPaintMask else { return false }
  return !mask.port.contains(scroll.convert(point, from: scroll.superview))
}

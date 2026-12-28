import UIKit

private final class ScrollPaintMask: CALayer {
  var port = CGRect.zero
}

@MainActor func paintScrollMargin(
  _ host: SessionView, _ id: UInt32, _ scroll: SceneScroll?, _ clip: ExactSceneClipRect?,
  _ border: CGFloat
) -> Bool {
  guard let scroll, let clip, let scene = host.snapshot else { return false }
  let margin = scrollPaintMargin(scene, id)
  guard margin != .zero else { return false }
  let port = CGRect(
    x: scroll.bounds.minX + CGFloat(clip.x) - border,
    y: scroll.bounds.minY + CGFloat(clip.y) - border,
    width: CGFloat(clip.width), height: CGFloat(clip.height))
  let layer = scroll.layer
  let mask = layer.mask as? ScrollPaintMask ?? ScrollPaintMask()
  if layer.mask !== mask {
    suppressLayerActions(mask)
    mask.backgroundColor = UIColor.black.cgColor
    layer.mask = mask
  }
  let frame = port.insetBy(dx: -margin.width, dy: -margin.height)
  if mask.frame != frame {
    mask.frame = frame
    // A pan or resize closes the room of a pressed glass.
    mask.sublayers = nil
  }
  mask.port = port
  if scroll.clipsToBounds { scroll.clipsToBounds = false }
  scroll.hasClipMask = true
  return true
}

@MainActor func inScrollMargin(_ view: UIView, _ point: CGPoint) -> Bool {
  guard let mask = view.layer.mask as? ScrollPaintMask else { return false }
  return !mask.port.contains(point)
}

extension Snapshot {
  var raw: Int { 0 }
  func displayNone(_: UInt32) -> Bool { false }
  func text(_: UInt32) -> String { "A" }
}

extension SessionView {
  var session: UnsafeMutableRawPointer? { nil }
  func take() {}
  func bringTier2OverlayToFront() {}
}

extension GlyphTextView {
  func colours(_ dark: Bool) -> (UIColor, UIColor) {
    let fill = highlights[0]
    let ink = inlineInks[0]
    return (Self.rgba(dark ? fill.dark : fill.light), Self.rgba(dark ? ink.dark : ink.light))
  }
}

extension UIBarButtonItem {
  var colours: (UIColor, UIColor) {
    let face = (objc_getAssociatedObject(self, BarBadge.key) as! BarBadge).face
    return (face.fill, face.ink)
  }
}

func stringBytes(_: (Int) -> Int) -> String { "" }
func exact_snapshot_side_text(_: Int, _: UInt32, _: UInt64, _: Int) -> Int { 0 }
func exact_session_font_ref(_: UnsafeMutableRawPointer, _: UInt32, _: UInt32) -> UnsafeRawPointer? {
  nil
}
func exact_session_tier2_invalidate_env(_: UnsafeMutableRawPointer) {}

func systemBackground(_ light: UInt32, _ dark: UInt32) -> UIColor? {
  switch (light, dark) {
  case (0xff38_3cff, 0xff42_45ff): return .systemRed
  case (0x3c3c_4399, 0xebeb_f599): return .secondaryLabel
  default: return nil
  }
}

@main @MainActor struct SystemBackground {
  static func rgba(_ colour: UIColor) -> [Int] {
    var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
    precondition(colour.getRed(&r, green: &g, blue: &b, alpha: &a))
    return [r, g, b, a].map { Int(($0 * 255).rounded()) }
  }

  static func main() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let scene = host.snapshot!
    let red: (UInt32, UInt32) = (0xff38_3cff, 0xff42_45ff)
    // A box takes the paint directly, or a layer of its own with a border.
    let rows: [(UInt32, (UInt32, UInt32), Float)] = [
      (1, red, 0), (2, red, 2), (3, (0x3c3c_4399, 0xebeb_f599), 0),
      (4, (0xff38_3cff, 0xff42_46ff), 0),
    ]
    for (id, (light, dark), border) in rows {
      let box = SceneBox(frame: CGRect(x: 0, y: 0, width: 120, height: 40))
      (box.host, box.tag) = (host, Int(id))
      host.views[id] = box
      host.addSubview(box)
      var node = ExactSceneNode()
      (node.node, node.width, node.height) = (id, 120, 40)
      scene.nodes[id] = node
      var paint = ExactScenePaint()
      (paint.background_light, paint.background_dark) = (light, dark)
      (paint.top, paint.top_light, paint.top_dark) = (border, red.0, red.1)
      scene.paints[id] = paint
    }
    let badge = UIBarButtonItem()
    host.projectedBarItems[6] = badge
    let initial = UILabel()
    initial.text = "A"
    host.views[5] = initial
    scene.nodes[1]!.kind = SceneKind.box.rawValue
    var text = ExactSceneNode()
    (text.node, text.kind) = (5, SceneKind.text.rawValue)
    scene.nodes[5] = text
    var ink = ExactSceneTextColour()
    (ink.light, ink.dark) = (0x3c3c_4399, 0xebeb_f599)
    scene.inks[5] = ink
    scene.childIDs = [6: [1], 1: [5], 7: [8]]
    text.node = 8
    scene.nodes[8] = text
    scene.inks[8] = ink
    scene.paints[8] = scene.paints[1]
    let glyph = GlyphTextView(frame: host.bounds)
    glyph.tag = 7
    host.views[7] = glyph
    host.addSubview(glyph)
    host.syncGlyphTextFace(7)
    host.style(5)
    var reds = Set<[Int]>()
    for style in [UIUserInterfaceStyle.light, .dark, .light] {
      for contrast in [UIAccessibilityContrast.normal, .high, .normal] {
        host.traitOverrides.userInterfaceStyle = style
        host.traitOverrides.accessibilityContrast = contrast
        host.traitOverrides.userInterfaceLevel = .elevated
        host.updateTraitsIfNeeded()
        glyph.updateTraitsIfNeeded()
        host.refreshStyles()
        let traits = host.traitCollection.modifyingTraits { $0.userInterfaceLevel = .base }
        func shown(_ id: UInt32) -> [Int] {
          let layer = host.layers[id]?.backgroundColor.map { UIColor(cgColor: $0) }
          let colour = layer ?? host.views[id]!.backgroundColor!
          return rgba(colour.resolvedColor(with: host.traitCollection))
        }
        precondition(host.layers[2] != nil && host.layers[1] == nil)
        let (dark, high) = (style == .dark, contrast == .high)
        let pair = dark ? [255, 66, 69, 255] : [255, 56, 60, 255]
        let red = high ? rgba(UIColor.systemRed.resolvedColor(with: traits)) : pair
        precondition(shown(1) == red && shown(2) == red, "\(shown(1)) \(shown(2)) \(red)")
        let quiet = dark ? [235, 235, 245, 153] : [60, 60, 67, 153]
        let label = high ? rgba(UIColor.secondaryLabel.resolvedColor(with: traits)) : quiet
        let face = badge.colours
        precondition(rgba(face.0) == red && rgba(face.1) == label, "stale badge")
        let run = glyph.colours(dark)
        precondition(rgba(run.0) == red && rgba(run.1) == label, "stale run")
        precondition(rgba(host.labelInk(ink).resolvedColor(with: traits)) == label)
        precondition(rgba(host.packedColour(0xff38_3cff, 0xff42_45ff, in: traits)) == red)
        precondition(shown(3) == label, "\(shown(3)) \(label)")
        precondition(shown(4) == (dark ? [255, 66, 70, 255] : pair), "\(shown(4))")
        let edge = host.layers[2]!.sublayers!.first!.backgroundColor!
        precondition(rgba(UIColor(cgColor: edge)) == red)
        reds.insert(red)
      }
    }
    precondition(reds.count == 4)
  }
}

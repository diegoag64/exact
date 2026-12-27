import UIKit

func linksSliderText() -> Bool { true }
func linksSliderNeutral() -> Bool { true }

final class Snapshot {
  var item = ExactSceneNode()
  var form = ExactSceneFormControl(node: 7, flags: 4, value: 4, min: 2, max: 9, step: 2)
  var valueText = ""
  var blocked = false
  var revision: UInt64 = 1
  func node(_ id: UInt32) -> ExactSceneNode? { id == 7 ? item : nil }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    id == 7 && table == .formcontrol ? form as? T : nil
  }
  func name(_ id: UInt32) -> String { "Level" }
  func text(_ id: UInt32) -> String { id == 7 ? valueText : "" }
  func inert(_ id: UInt32) -> Bool { blocked }
  func nativeTarget(_ id: UInt32) -> ExactSceneTarget? {
    ExactSceneTarget(revision: revision, node: id, generation: item.generation)
  }
}

final class SessionView: UIView {
  var views: [UInt32: UIView] = [:]
  var snapshot: Snapshot?
  var events: [SceneNativeEvent] = []
  var values: [Float] = []
  var revisions: [UInt64] = []
  @discardableResult func nativeInput(
    _ target: ExactSceneTarget, _ kind: SceneNativeEvent, value: String
  ) -> Bool {
    precondition(target.node == 7 && target.generation == snapshot?.item.generation)
    events.append(kind)
    values.append(Float(value)!)
    revisions.append(target.revision)
    return true
  }
}

@main
struct Probe {
  @MainActor static func main() {
    let host = SessionView()
    let snap = Snapshot()
    snap.item.node = 7
    snap.item.generation = 1
    let type: UIView.Type = SceneSlider.self
    let slider = type.init() as! SceneSlider
    slider.tag = 7
    // A standalone probe has no UIApplication to route sendActions.
    func fire(_ event: UIControl.Event) {
      let actions = slider.actions(forTarget: slider, forControlEvent: event) ?? []
      precondition(actions.count == 1)
      _ = slider.perform(Selector(actions[0]))
    }
    host.views[7] = slider
    host.snapshot = snap
    host.syncSliderFace(7)
    slider.tintColor = .red
    precondition(slider.minimumTrackTintColor == .red)
    precondition(slider.minimumValue == 2 && slider.maximumValue == 9 && slider.value == 4)
    precondition(slider.accessibilityLabel == "Level" && Float(slider.accessibilityValue!) == 4)
    precondition(slider.accessibilityTraits.contains(.adjustable))
    precondition(host.events.isEmpty)
    for end: UIControl.Event in [.touchUpInside, .touchUpOutside] {
      let start = host.events.count
      fire(.touchDown)
      slider.value = 5
      fire(.valueChanged)
      slider.value = 6.1
      fire(.valueChanged)
      snap.revision += 1
      host.syncSliderFace(7)
      precondition(slider.value == 6)
      slider.value = 9
      fire(.valueChanged)
      fire(end)
      guard host.events[start...] == [.controlinput, .controlinput, .controlchange] else {
        exit(42)
      }
      precondition(host.values[start...] == [6, 8, 8])
      precondition(host.revisions.last == snap.revision)
      host.syncSliderFace(7)
    }
    // The scene can already show the preview when the system takes the touch.
    let beforeCancel = host.events.count
    snap.form.value = 2
    host.syncSliderFace(7)
    fire(.touchDown)
    slider.value = 4
    fire(.valueChanged)
    snap.form.value = 4
    snap.revision += 1
    host.syncSliderFace(7)
    fire(.touchCancel)
    guard host.events[beforeCancel...] == [.controlinput, .controlinput],
      host.values[beforeCancel...] == [4, 2], host.revisions.last == snap.revision,
      slider.value == 2, slider.accessibilityValue == "2.0"
    else { exit(47) }
    fire(.touchDown)
    fire(.touchCancel)
    precondition(host.events.count == beforeCancel + 2)

    snap.valueText = "Low"
    host.syncSliderFace(7)
    precondition(slider.accessibilityValue == "Low")
    slider.accessibilityIncrement()
    precondition(slider.accessibilityValue == "6.0")
    snap.form.value = 6
    snap.valueText = "Medium"
    host.syncSliderFace(7)
    precondition(slider.accessibilityValue == "Medium")
    precondition(
      slider.accessibilityLabel == "Level" && slider.accessibilityTraits.contains(.adjustable))
    snap.item.generation += 1
    precondition(slider.accessibilityValue == "6.0")
    snap.valueText = ""
    host.syncSliderFace(7)
    precondition(slider.accessibilityValue == "6.0")
    slider.accessibilityDecrement()
    precondition(host.values.suffix(4) == [6, 6, 4, 4])
    fire(.touchDown)
    slider.value = 6
    fire(.valueChanged)
    // A continuous range can publish a different value within the old step.
    snap.form.step = 0
    snap.form.value = 6.25
    snap.valueText = "Six and a quarter"
    host.syncSliderFace(7)
    precondition(slider.accessibilityValue == "6.0")
    fire(.touchUpInside)
    snap.form.value = 4
    snap.valueText = "Four"
    host.syncSliderFace(7)
    precondition(slider.accessibilityValue == "Four")
    slider.value = 4.25
    fire(.valueChanged)
    precondition(slider.accessibilityValue == "4.25")
    precondition(host.events.suffix(2) == [.controlinput, .controlchange])
    precondition(host.values.suffix(2) == [4.25, 4.25])
    let count = host.events.count
    fire(.touchDown)
    snap.item.generation += 1
    slider.value = 6
    fire(.valueChanged)
    host.syncSliderFace(7)
    fire(.touchUpInside)
    precondition(slider.value == 4 && host.events.count == count)
    snap.blocked = true
    slider.value = 5
    fire(.valueChanged)
    snap.item.flags = SceneFlag.disabled
    snap.blocked = false
    host.syncSliderFace(7)
    precondition(!slider.isEnabled)
    slider.value = 7
    fire(.valueChanged)
    precondition(host.events.count == count)

    // This app links no accessibility code, which would give the slider a direction too.
    let sides: [(UInt32, UISemanticContentAttribute)] = [
      (SceneFlag.layoutRtl, .forceRightToLeft), (0, .forceLeftToRight),
    ]
    for (flags, side) in sides {
      snap.item.flags = flags
      host.syncSliderFace(7)
      guard slider.semanticContentAttribute == side else { exit(44) }
      let before = slider.value
      slider.accessibilityIncrement()
      precondition(slider.value > before, "\(before) to \(slider.value)")
    }
    for end: UIControl.Event in [.touchUpInside, .touchUpOutside] {
      snap.form = ExactSceneFormControl(node: 7, flags: 4, value: 5, min: 0, max: 10, step: 1)
      snap.valueText = "50 percent"
      host.syncSliderFace(7)
      let before = host.events.count
      fire(.touchDown)
      snap.revision += 1
      snap.form.max = 20
      snap.valueText = "25 percent"
      host.syncSliderFace(7)
      precondition(slider.value == 5 && slider.maximumValue == 10)
      fire(end)
      guard slider.value == 5, slider.maximumValue == 20,
        slider.accessibilityValue == "25 percent", host.events.count == before
      else {
        print(
          "Released \(slider.value) of \(slider.maximumValue), read \(slider.accessibilityValue!), sent \(host.events.count - before) events"
        )
        exit(48)
      }
    }

    // The same tick can mean a different percentage when only the maximum changes.
    func changeMaximum(
      from live: Float, to published: Float, step: Float, thumb: Float, text: String
    ) {
      snap.form = ExactSceneFormControl(
        node: 7, flags: 4, value: 0, min: 0, max: live, step: step)
      host.syncSliderFace(7)
      fire(.touchDown)
      slider.value = thumb
      fire(.valueChanged)
      snap.form.max = published
      snap.form.value = thumb
      snap.valueText = text
      host.syncSliderFace(7)
      let tracking = slider.accessibilityValue
      fire(.touchUpInside)
      let released = slider.accessibilityValue
      precondition(
        tracking == String(slider.value) && released == tracking,
        "Read \(tracking!) then \(released!)")
      host.syncSliderFace(7)
      precondition(slider.accessibilityValue == text)
    }
    changeMaximum(from: 1, to: 2, step: 0.1, thumb: 0.9, text: "45 percent")
    changeMaximum(from: 10, to: 5, step: 1, thumb: 5, text: "100 percent")

    if #available(iOS 26, *) {
      // Bits 10 to 31 place 1 a third of the way from 0.5 to 2.
      let plain = ExactSceneFormControl(
        node: 7, flags: 4, value: 0.75, min: 0.5, max: 2, step: 0.25)
      var neutral = plain
      neutral.flags |= 1 << 9 | 1_398_101 << 10
      for (row, place) in [(neutral, Float(1) / 3), (plain, 0), (neutral, Float(1) / 3)] {
        snap.form = row
        snap.valueText = ""
        host.syncSliderFace(7)
        let drawn = slider.trackConfiguration
        guard let track = drawn, abs(track.neutralValue - place) < 1e-6,
          !track.allowsTickValuesOnly,
          slider.sliderStyle == .default,
          slider.value == 0.75
        else {
          print(
            "Track \(String(describing: drawn)) at \(slider.value), expected \(place)"
          )
          exit(43)
        }
        slider.accessibilityIncrement()
        precondition(slider.value == 1 && host.values.suffix(2) == [1, 1])
      }
    }

    snap.valueText = ""
    let ranges: [(Float, Float, Float, Float, Float)] = [
      (1, 1.3, 0.1, 1.2, 1.3),
      (0.6, 0.9, 0.1, 0.8, 0.9),
      (-0.1, 0.137, 0.001, 0.136, 0.137),
      (-1, 0.3, 0.1, 0.2, 0.3),
      (2, 9, 2, 6, 8),
    ]
    var failed = false
    for (low, high, step, previous, last) in ranges {
      snap.form = ExactSceneFormControl(
        node: 7, flags: 4, value: previous, min: low, max: high, step: step)
      host.syncSliderFace(7)
      let start = host.events.count
      slider.accessibilityIncrement()
      let incremented = slider.accessibilityValue!
      host.syncSliderFace(7)
      fire(.touchDown)
      slider.value = high
      fire(.valueChanged)
      fire(.touchUpInside)
      let dragged = slider.accessibilityValue!
      snap.form.value = last
      host.syncSliderFace(7)
      slider.accessibilityIncrement()
      if incremented != String(last) || dragged != String(last)
        || slider.accessibilityValue != String(last)
        || host.events[start...] != [.controlinput, .controlchange, .controlinput, .controlchange]
        || host.values[start...] != [last, last, last, last]
      {
        print(
          "\(low)...\(high) by \(step), increment \(incremented), drag \(dragged), sent \(host.values[start...])"
        )
        failed = true
      }
    }
    if failed { exit(45) }

    snap.form = ExactSceneFormControl(
      node: 7, flags: 4, value: Float(0.2).nextUp, min: -1, max: 0.3, step: 0.1)
    host.syncSliderFace(7)
    let start = host.events.count
    fire(.touchDown)
    for position: Float in [0.21, 0.3, 0.2] {
      slider.value = position
      fire(.valueChanged)
    }
    // The scene can still show the previous tick when the thumb returns to its start.
    snap.form.value = 0.3
    host.syncSliderFace(7)
    fire(.touchUpInside)
    guard slider.accessibilityValue == "0.2",
      host.events[start...] == [.controlinput, .controlinput],
      host.values[start...] == [0.3, 0.2]
    else { exit(46) }

    // Use integer hundredths for scene replies, independent of the slider's Float arithmetic.
    for low in [0, -100] {
      for step in [10, 1, 25, 30] {
        let stops = stride(from: low, through: 100, by: step).map { Float($0) / 100 }
        let minimum = Float(low) / 100
        snap.form = ExactSceneFormControl(
          node: 7, flags: 4, value: minimum, min: minimum, max: 1, step: Float(step) / 100)
        snap.valueText = "Minimum"
        host.syncSliderFace(7)
        for reply in stops.dropFirst() + [minimum] {
          fire(.touchDown)
          slider.value = reply == stops.last ? 1 : reply
          fire(.valueChanged)
          host.syncSliderFace(7)
          precondition(slider.accessibilityValue == String(reply) && host.values.last == reply)
          // The reply can arrive during tracking, with no further revision on release.
          snap.form.value = reply
          snap.valueText = "Level \(reply)"
          host.syncSliderFace(7)
          fire(.touchUpInside)
          precondition(
            slider.accessibilityValue == snap.valueText,
            "step \(snap.form.step), thumb \(slider.value), scene \(reply), read \(slider.accessibilityValue!)"
          )
        }
      }
    }
  }
}

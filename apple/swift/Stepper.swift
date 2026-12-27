import UIKit

/// A range drawn as plus and minus buttons. VoiceOver reads and adjusts it as one element.
final class SceneStepper: UIStepper {
  private weak var host: SessionView?
  private var identity: (node: UInt32, generation: UInt32) = (0, 0)
  /// Held down, a button can step again before the scene shows the last step.
  private var unanswered = 0
  /// The value when the finger went down, while it is down.
  private var held: Double?

  override init(frame: CGRect) {
    super.init(frame: frame)
    isAccessibilityElement = true
    addTarget(self, action: #selector(began), for: .touchDown)
    addTarget(self, action: #selector(stepped), for: .valueChanged)
    addTarget(self, action: #selector(ended), for: [.touchUpInside, .touchUpOutside, .touchCancel])
  }

  required init?(coder: NSCoder) { preconditionFailure("create steppers programmatically") }

  override var accessibilityTraits: UIAccessibilityTraits {
    get { isEnabled ? .adjustable : [.adjustable, .notEnabled] }
    set {}
  }

  override var accessibilityValue: String? {
    get {
      let text = linksSliderText() && unanswered == 0 ? host?.snapshot?.text(identity.node) : nil
      return text.flatMap { $0.isEmpty ? nil : $0 } ?? Float(value).formatted()
    }
    set {}
  }

  override func accessibilityIncrement() { adjust(stepValue) }
  override func accessibilityDecrement() { adjust(-stepValue) }

  private func adjust(_ by: Double) {
    let next = min(max(value + by, minimumValue), maximumValue)
    guard isEnabled, next != value else { return }
    value = next
    stepped()
  }

  fileprivate func show(
    _ form: ExactSceneFormControl, _ id: (UInt32, UInt32), enabled: Bool, in host: SessionView
  ) {
    self.host = host
    if identity != id { (unanswered, held) = (0, nil) }
    identity = id
    let range = RangeSteps(form)
    let steps = range.last
    isEnabled = enabled && steps > 0
    if !isEnabled { held = nil }
    guard unanswered == 0, held == nil else { return }
    stepValue = range.step
    // UIKit throws unless the minimum stays below the maximum.
    maximumValue = .greatestFiniteMagnitude
    minimumValue = range.low
    maximumValue = range.low + max(steps, 1) * range.step
    value = rangeDecimal(form.value)
  }

  @objc private func began() { held = value }

  /// A held button sends `input` for each step and `change` when it is let go, as a slider does.
  /// VoiceOver sends both at once.
  @objc private func stepped() {
    send(held == nil ? [.controlinput, .controlchange] : [.controlinput])
  }

  @objc private func ended() {
    guard let start = held else { return }
    held = nil
    if start != value {
      send([.controlchange])
    } else if unanswered == 0 {
      host?.syncStepperFace(identity.node)
    }
  }

  private func send(_ kinds: [SceneNativeEvent]) {
    guard isEnabled, let host, host.views[identity.node] === self else { return }
    let sent = identity
    let target = host.snapshot.flatMap { $0.inert(sent.node) ? nil : $0.nativeTarget(sent.node) }
    let text = String(Float(value))
    let runs = kinds.filter { kind in
      target.map { host.postNativeInput($0, kind, value: text) } ?? false
    }.count
    guard runs > 0 else { return host.syncStepperFace(sent.node) }
    unanswered += runs
    for _ in 0..<runs {
      // A step of a held button is no choice yet, so it cannot start a module's screen.
      host.runPosted(shown: true, activation: kinds.contains(.controlchange)) { [weak self] _ in
        guard let self, self.identity == sent else { return }
        self.unanswered -= 1
        // An action can keep the old value.
        if self.unanswered == 0 { self.host?.syncStepperFace(sent.node) }
      }
    }
  }
}

extension SessionView {
  func syncStepperFace(_ id: UInt32) {
    guard let stepper = views[id] as? SceneStepper, let snapshot, let node = snapshot.node(id),
      let form: ExactSceneFormControl = snapshot.row(id, .formcontrol)
    else { return }
    let enabled = node.flags & SceneFlag.disabled == 0 && !snapshot.inert(id)
    stepper.accessibilityLabel = snapshot.name(id)
    // UIKit orders the two buttons by this trait and ignores semanticContentAttribute.
    if #available(iOS 17, *) {
      stepper.traitOverrides.layoutDirection =
        node.flags & SceneFlag.layoutRtl != 0 ? .rightToLeft : .leftToRight
    }
    stepper.show(form, (id, node.generation), enabled: enabled, in: self)
  }
}

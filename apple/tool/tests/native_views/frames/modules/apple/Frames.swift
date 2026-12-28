import QuartzCore

#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

let exactModule: ExactModule.Type = FramesModule.self

final class FramesModule: ExactModule {
  var sketches: [String: Sketch] = [:]
  var mounts = 0

  override class var views: [String: ExactNativeFactory] {
    [
      "sketch-view": ExactNativeFactory(for: FramesModule.self) { module, props, events in
        module.mounts += 1
        let sketch = Sketch(module, events)
        module.sketches[props["sketch"] ?? ""] = sketch
        return sketch
      }
    ]
  }

  /// The strokes of each view, the views made so far and the frames that one view drew twice.
  var summary: String {
    let strokes = ["list", "folded", "detail"].map { "\(sketches[$0]?.strokes ?? 0)" }
    let twice = sketches.values.reduce(0) { $0 + $1.twice }
    return (strokes + ["\(mounts)", "\(twice)"]).joined(separator: ",")
  }
}

/// Adds a stroke on each frame. Its props never change.
final class Sketch: ExactNativeInstance {
  private(set) var strokes = 0
  private(set) var twice = 0
  private var last = 0.0
  private var ticket: ExactTicket?
  private unowned let module: FramesModule
  #if os(macOS)
    private let label = NSTextField(labelWithString: "")
  #else
    private let label = UILabel()
  #endif
  override var view: ExactNativeView { label }

  init(_ module: FramesModule, _ events: ExactNativeEvents) {
    self.module = module
    super.init(events: events)
    ticket = events.frames { [weak self] tick in self?.draw(tick) }
  }

  private func draw(_ tick: ExactFrameTick) {
    if tick.now == last { twice += 1 }
    last = tick.now
    strokes += 1
    #if os(macOS)
      label.stringValue = module.summary
    #else
      label.text = module.summary
    #endif
  }

  func stop() { ticket?.stop() }
}

// Recover the decimal carried by the scene before subtracting bounds or multiplying steps.
func rangeDecimal(_ value: Float) -> Double {
  Double(String(value))!
}

struct RangeSteps {
  let low: Double
  let high: Double
  let step: Double

  init(_ form: ExactSceneFormControl) {
    low = rangeDecimal(form.min)
    high = rangeDecimal(form.max)
    step = form.step > 0 ? rangeDecimal(form.step) : 1
  }

  // Match sanitize_range_value at decimal ties and at the last whole step.
  private func tidy(_ value: Double) -> Double {
    (value * 1e9).rounded() / 1e9
  }

  private func index(_ value: Double) -> Double {
    let ticks = (value - low) / step
    let error = Double.ulpOfOne * (max(abs(value), abs(low)) / step + ticks)
    return (ticks + 0.5 + min(error, 1e-7)).rounded(.down)
  }

  var last: Double {
    let tick = index(high)
    let value = low + tick * step
    if value > high && (tidy(value) != high || tidy(low) != low || tidy(step) != step) {
      return tick - 1
    }
    return tick
  }

  func tick(_ value: Float) -> Double {
    index(rangeDecimal(value))
  }

  func snapped(_ value: Float) -> Float {
    let position = min(tick(value), last)
    return Float(min(high, max(low, tidy(low + position * step))))
  }
}

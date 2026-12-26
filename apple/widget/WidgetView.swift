// SwiftUI over one settled frame, for WidgetKit's archive (LLP 1126.000 D5).
import SwiftUI
import WidgetKit

struct WidgetContent: View {
  let entry: WidgetEntry
  @Environment(\.widgetFamily) private var family
  @Environment(\.widgetContentMargins) private var margins
  @Environment(\.dynamicTypeSize) private var textSize
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    if family == .accessoryInline {
      content(entry.size)
    } else {
      GeometryReader { geometry in
        let across = geometry.size.width - margins.leading - margins.trailing
        let down = geometry.size.height - margins.top - margins.bottom
        content(CGSize(width: max(1, across), height: max(1, down))).padding(margins)
      }
    }
  }

  private var bodySize: CGFloat {
    let traits = UITraitCollection(preferredContentSizeCategory: UIContentSizeCategory(textSize))
    return UIFont.preferredFont(forTextStyle: .body, compatibleWith: traits).pointSize
  }

  @ViewBuilder private func content(_ size: CGSize) -> some View {
    let drawn = entry.plan.flatMap { plan in
      do {
        return try widgetFrame(
          plan: plan, props: entry.props, size: size, body: bodySize, date: entry.date)
      } catch {
        NSLog("widget %@: %@", entry.kind, String(describing: error))
        return nil
      }
    }
    if let items = drawn {
      if family == .accessoryInline {
        // The system draws this family as one line of its own text.
        items.compactMap(\.paragraph).reduce(Text(verbatim: "")) { line, paragraph in
          line + paragraph.spoken(from: entry.date)
        }
      } else {
        ZStack(alignment: .topLeading) {
          ForEach(items) { WidgetItemView(item: $0, date: entry.date) }
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .containerBackground(for: .widget) {
          if let ground = items.first?.paint,
            (ground.background_light | ground.background_dark) & 255 != 0
          {
            colour(ground.background_light, ground.background_dark, scheme)
          } else {
            Rectangle().fill(.background)
          }
        }
      }
    } else {
      Text(verbatim: entry.app).font(.headline).frame(maxWidth: .infinity, maxHeight: .infinity)
        .containerBackground(.background, for: .widget)
    }
  }
}

private func colour(_ light: UInt32, _ dark: UInt32, _ scheme: ColorScheme) -> Color {
  let rgba = scheme == .dark ? dark : light
  return Color(
    .sRGB, red: Double(rgba >> 24 & 255) / 255, green: Double(rgba >> 16 & 255) / 255,
    blue: Double(rgba >> 8 & 255) / 255, opacity: Double(rgba & 255) / 255)
}

private struct WidgetItemView: View {
  let item: WidgetItem
  let date: Date
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    ZStack(alignment: .topLeading) {
      // The system draws the first box's background to the widget's edge.
      if let paint = item.paint { WidgetPaint(paint: paint, ground: !item.root) }
      if let paragraph = item.paragraph {
        WidgetParagraphView(paragraph: paragraph, size: item.frame.size, date: date)
          .widgetAccentable()
          .accessibilityElement(children: .ignore)
          .accessibilityLabel(
            item.name.isEmpty ? paragraph.spoken(from: date) : Text(verbatim: item.name)
          )
          .accessibilityAddTraits(item.heading ? .isHeader : [])
          .accessibilityHidden(item.hidden)
      }
    }
    .frame(width: item.frame.width, height: item.frame.height, alignment: .topLeading)
    .offset(x: item.frame.minX, y: item.frame.minY)
  }
}

extension WidgetParagraph {
  fileprivate func spoken(from date: Date) -> Text {
    switch time {
    case .relative(let instant): Text(instant, style: .relative)
    case .timer(let instant): Text(instant, style: .timer)
    case .countdown(let instant):
      Text(timerInterval: min(date, instant)...instant, countsDown: true)
    case nil: Text(verbatim: text)
    }
  }
}

private struct WidgetParagraphView: View {
  let paragraph: WidgetParagraph
  let size: CGSize
  let date: Date
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let font = paragraph.font.resolved
    let style = paragraph.style
    let height = style.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) }
    let lines = lines(font)
    // Only the last line of a clamp, or a time that grows, ends in an ellipsis.
    let clamped = style?.clamp ?? 0 > 0 || paragraph.time != nil
    VStack(alignment: .leading, spacing: 0) {
      ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
        styled(line, font)
          .lineLimit(1)
          .multilineTextAlignment(textAlignment)
          .fixedSize(horizontal: !(clamped && index == lines.count - 1), vertical: false)
          .frame(width: size.width, height: height ?? font.lineHeight, alignment: alignment)
      }
    }
  }

  /// A time that the system keeps is one line in the box that the layout reserved.
  private func lines(_ font: UIFont) -> [Text] {
    if paragraph.time != nil { return [paragraph.spoken(from: date)] }
    let style = paragraph.style
    let lines = widgetLines(
      paragraph.text, font, spacing: CGFloat(style?.spacing ?? 0), width: size.width,
      clamp: Int(style?.clamp ?? 0),
      wraps: style?.whitespace ?? 0 == SceneKernelWhiteSpace.normal.rawValue)
    return lines.texts.map { Text(verbatim: $0) }
  }

  private func styled(_ line: Text, _ font: UIFont) -> Text {
    let decoration = paragraph.style?.decoration ?? 0
    return line.font(Font(font as CTFont))
      .foregroundColor(paragraph.colour.map { colour($0.light, $0.dark, scheme) } ?? .primary)
      .tracking(CGFloat(paragraph.style?.spacing ?? 0))
      .underline(decoration & 1 != 0)
      .strikethrough(decoration & 2 != 0)
  }

  /// A text that the system keeps fills its line, so it aligns itself.
  private var textAlignment: TextAlignment {
    switch alignment {
    case .center: .center
    case .trailing: .trailing
    default: .leading
    }
  }

  private var alignment: Alignment {
    // A paragraph without an alignment follows its direction.
    let style = paragraph.style
    let rtl = style?.direction == SceneKernelDirection.rtl.rawValue + 1
    let start: Alignment = rtl ? .trailing : .leading
    let end: Alignment = rtl ? .leading : .trailing
    guard let stored = style?.alignment, stored > 0 else { return start }
    switch SceneKernelTextAlign(rawValue: stored - 1) {
    case .center: return .center
    case .right: return .trailing
    case .left: return .leading
    case .end: return end
    default: return start
    }
  }
}

/// The background and the border of a box.
private struct WidgetPaint: View {
  let paint: ExactScenePaint
  let ground: Bool
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let radii = [
      CGSize(width: Double(paint.top_left_x), height: Double(paint.top_left_y)),
      CGSize(width: Double(paint.top_right_x), height: Double(paint.top_right_y)),
      CGSize(width: Double(paint.bottom_right_x), height: Double(paint.bottom_right_y)),
      CGSize(width: Double(paint.bottom_left_x), height: Double(paint.bottom_left_y)),
    ]
    WidgetOutline(radii: radii)
      .fill(ground ? colour(paint.background_light, paint.background_dark, scheme) : .clear)
      .overlay {
        // The compiler admits one border for all four sides.
        if paint.top > 0 {
          WidgetOutline(radii: radii, border: CGFloat(paint.top))
            .fill(colour(paint.top_light, paint.top_dark, scheme), style: FillStyle(eoFill: true))
        }
      }
  }
}

/// A box with elliptical corners, and with a border the ring inside its edge.
private struct WidgetOutline: Shape {
  let radii: [CGSize]
  var border: CGFloat = 0

  func path(in rect: CGRect) -> Path {
    let across = max(radii[0].width + radii[1].width, radii[3].width + radii[2].width)
    let down = max(radii[0].height + radii[3].height, radii[1].height + radii[2].height)
    let scale = min(1, across > 0 ? rect.width / across : 1, down > 0 ? rect.height / down : 1)
    let fitted = radii.map { CGSize(width: $0.width * scale, height: $0.height * scale) }
    var path = Path()
    add(rect, fitted, to: &path)
    let inner = rect.insetBy(dx: border, dy: border)
    if border > 0, !inner.isEmpty {
      let corners = fitted.map {
        CGSize(width: max(0, $0.width - border), height: max(0, $0.height - border))
      }
      add(inner, corners, to: &path)
    }
    return path
  }

  private func add(_ rect: CGRect, _ radii: [CGSize], to path: inout Path) {
    let corners = [
      CGPoint(x: rect.minX, y: rect.minY), CGPoint(x: rect.maxX, y: rect.minY),
      CGPoint(x: rect.maxX, y: rect.maxY), CGPoint(x: rect.minX, y: rect.maxY),
    ]
    // The distance of a control point from the corner, for a quarter of an ellipse.
    let bend = 1 - 0.552_284_75
    for (index, corner) in corners.enumerated() {
      let radius = radii[index]
      let x = (index == 0 || index == 3 ? 1 : -1) * radius.width
      let y = (index < 2 ? 1 : -1) * radius.height
      let beside = CGPoint(x: corner.x + x, y: corner.y)
      let below = CGPoint(x: corner.x, y: corner.y + y)
      let besideControl = CGPoint(x: corner.x + x * bend, y: corner.y)
      let belowControl = CGPoint(x: corner.x, y: corner.y + y * bend)
      let enters = index % 2 == 0 ? below : beside
      if index == 0 { path.move(to: enters) } else { path.addLine(to: enters) }
      if index % 2 == 0 {
        path.addCurve(to: beside, control1: belowControl, control2: besideControl)
      } else {
        path.addCurve(to: below, control1: besideControl, control2: belowControl)
      }
    }
    path.closeSubpath()
  }
}

private struct MarkdownRun: Decodable {
  let length: Int
  let size: CGFloat
  let weight, family, slant, numeric, decoration: UInt32
}

@MainActor func macMarkdownRuns(
  _ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ text: String, _ spacing: Float,
  _ fonts: inout MacUpdateFonts
) -> MacInlineRuns {
  let wire = stringBytes {
    exact_snapshot_side_text(snapshot.raw, SceneTable.markdownruns.rawValue, UInt64(id), $0)
  }
  guard !wire.isEmpty else { return MacInlineRuns() }
  guard let spans = try? JSONDecoder().decode([MarkdownRun].self, from: Data(wire.utf8)),
    spans.allSatisfy({ $0.length > 0 && $0.length <= Int(UInt32.max) && $0.size > 0 }),
    spans.reduce(0, { $0 + $1.length }) == text.utf16.count
  else {
    host.presentRefusal("Invalid Markdown runs for the displayed text")
    return MacInlineRuns()
  }
  var result = MacInlineRuns()
  for span in spans {
    let font =
      resolveMacCustomFont(host, span.family, span.size, span.weight, span.slant, span.numeric)
      ?? fonts.resolve(
        size: span.size, weight: span.weight, slant: span.slant, numeric: span.numeric,
        family: span.family)
    result.append(text, span.length, font, spacing, span.decoration)
  }
  return result
}

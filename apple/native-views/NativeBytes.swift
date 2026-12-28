import Foundation

// Contract bytes cross the data boundary as canonical base64. Codable represents
// Swift [UInt8] as numbers. Convert only schema fields that declare bytes.
private indirect enum ExactByteLayout {
  case bytes
  case list(ExactByteLayout)
  case record([String: ExactByteLayout])

  // A single byte buffer needs no intermediate array of JSON numbers.
  nonisolated static func argument(_ data: Data, named key: String) async throws -> [UInt8] {
    let object = try JSONSerialization.jsonObject(with: data) as? [String: Any]
    return try decode(object?[key])
  }

  private static func decode(_ value: Any?) throws -> [UInt8] {
    guard let text = value as? String, let data = Data(base64Encoded: text),
      data.base64EncodedString() == text
    else { throw ModuleCallError.declaredRefusal(reason: "Invalid bytes in native call") }
    return Array(data)
  }

  func transcode(_ data: Data, toProvider: Bool) throws -> Data {
    let value = try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
    return try JSONSerialization.data(
      withJSONObject: convert(value, toProvider), options: [.fragmentsAllowed])
  }

  private func convert(_ value: Any, _ toProvider: Bool) throws -> Any {
    if value is NSNull { return value }
    switch self {
    case .bytes:
      if toProvider { return try Self.decode(value) }
      if let bytes = value as? [UInt8] { return Data(bytes).base64EncodedString() }
    case .list(let item):
      if let items = value as? [Any] { return try items.map { try item.convert($0, toProvider) } }
    case .record(let fields):
      if var object = value as? [String: Any] {
        for (name, field) in fields {
          if let child = object[name] { object[name] = try field.convert(child, toProvider) }
        }
        return object
      }
    }
    throw ModuleCallError.declaredRefusal(reason: "Invalid bytes in native call")
  }
}

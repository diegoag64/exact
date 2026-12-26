import AppKit

final class SessionView: NSObject {
  var session: UnsafeMutableRawPointer? = .init(bitPattern: 1)
  func take() {}
}

typealias Emit =
  @convention(c) (
    UnsafeMutableRawPointer?, UInt32, UInt64, UInt32, UInt32, UnsafePointer<UInt8>?, Int
  ) -> Void

/// Stands in for the engine. It asks for the next bytes at once and records what arrives.
final class Engine {
  var commands: [(kind: UInt32, id: UInt64, idle: UInt32, wait: UInt32, request: String)] = []
  var heard: [UInt64: [String]] = [:], bodies: [UInt64: String] = [:], largest = 0
  let names = ["open", "bytes", "closed", "idle", "failed"]

  func receive(_ id: UInt64, _ kind: UInt32, _ status: UInt16, _ text: String) {
    guard kind == 1 else {
      heard[id, default: []].append("\(names[Int(kind)]) \(kind == 4 ? text : "\(status)")")
      return
    }
    largest = max(largest, text.utf8.count)
    bodies[id, default: ""] += text
    // Connection 5 belongs to a request that ends with the first bytes.
    commands.append((id == 5 ? 2 : 1, id, 0, 0, ""))
  }
}

let engine = Engine()

func takeEventStreams(
  _: UnsafeMutableRawPointer?, _ context: UnsafeMutableRawPointer?, _ emit: Emit
) -> Bool {
  let commands = engine.commands
  engine.commands = []
  for c in commands {
    let bytes = Array(c.request.utf8)
    emit(context, c.kind, c.id, c.idle, c.wait, bytes, bytes.count)
  }
  return false
}

func sendEventStream(
  _: UnsafeMutableRawPointer?, _ id: UInt64, _ kind: UInt32, _ status: UInt16,
  _ bytes: UnsafePointer<UInt8>?, _ count: Int, _: Double
) -> Bool {
  let text = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
  engine.receive(id, kind, status, text)
  return true
}

let origin = CommandLine.arguments[1]
let view = SessionView()
for (at, path) in ["two", "beat", "moved", "flood", "held", "late"].enumerated() {
  let request = "\(origin)/\(path)\0X-Token\0t-\(path)\0Accept\0text/event-stream\0"
  engine.commands.append((0, UInt64(at + 1), 600, path == "late" ? 500 : 0, request))
}
engine.commands.append((0, 7, 600, 0, "\(CommandLine.arguments[2])\0Accept\0text/event-stream\0"))
drainEventStreams(view)
RunLoop.main.run(until: Date(timeIntervalSinceNow: 3.5))
closeEventStreams(view)
for id in engine.heard.keys.sorted() {
  print(id, engine.heard[id]!.joined(separator: ", "), engine.bodies[id, default: ""].utf8.count)
}
print("two", engine.bodies[1, default: ""].split(separator: "\n"))
print("in order", engine.bodies[4] == (0..<20_000).map { "data: \($0)\n\n" }.joined())
print("largest", engine.largest)

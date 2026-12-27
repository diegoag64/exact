import ExactModules

@MainActor public protocol ExactShareReceiver: AnyObject {
  func acknowledgeShare(_ id: String) async throws -> Bool
}

extension ExactModuleContext {
  /// Call after committing the share. Only the open share in this session can be removed.
  public func acknowledgeShare(_ id: String, for call: CallContext) async throws -> Bool {
    guard let receiver = try sdk(call).anchor as? ExactShareReceiver else { return false }
    return try await receiver.acknowledgeShare(id)
  }
}

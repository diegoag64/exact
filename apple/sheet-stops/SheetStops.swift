/// The stops of a sheet route that its page leaves available, or nil for all of them (LLP 1212 D3).
@MainActor private func availableSheetStops(_ view: SessionView, _ root: ExactSceneEntry)
  -> [UISheetPresentationController.Detent.Identifier]?
{
  guard let row: ExactSceneChrome = view.snapshot?.row(root.node, .chrome), row.sheet_stops != 0,
    let ids = sheetStopIds(view, root)
  else { return nil }
  return ids.enumerated().filter { row.sheet_stops & (1 << $0.offset) != 0 }.map(\.element)
}

/// Offers the available stops. A sheet whose stop is gone moves to the next taller one.
/// The caller has set the undimmed limit of the route.
@MainActor private func limitSheetStops(
  _ view: SessionView, _ root: ExactSceneEntry, _ sheet: UISheetPresentationController
) {
  guard let all = view.declaredRouteDetents(root.route, visit: root.visit) else { return }
  let available = availableSheetStops(view, root)
  if available == nil && sheet.detents.count == all.count { return }
  let offered = all.filter { available?.contains($0.identifier) ?? true }
  let current = sheet.selectedDetentIdentifier ?? sheet.detents.first?.identifier
  let index = all.firstIndex { $0.identifier == current } ?? 0
  let ids = offered.map(\.identifier)
  sheet.detents = offered
  if let limit = sheet.largestUndimmedDetentIdentifier, !ids.contains(limit) {
    sheet.largestUndimmedDetentIdentifier = nil
  }
  // UIKit moves the sheet itself but keeps the identifier of a removed stop, and would return
  // to that stop when it is offered again.
  sheet.selectedDetentIdentifier =
    all[index...].lazy.map(\.identifier).first(where: ids.contains) ?? ids.last
  if let row: ExactSceneChrome = view.snapshot?.row(root.node, .chrome), row.sheet_grabber == 0 {
    sheet.prefersGrabberVisible = offered.count > 1
  }
}

import UIKit

/// UIKit changes the material continuously as the sheet expands. Leave the page
/// and both safe-area bands clear so the same material shows through all three.
@MainActor func sheetMaterial(_ host: SessionView, _ id: UInt32) -> Bool {
  guard #available(iOS 26, *), let entry = host.entryByNode[id], entry.modal_group != 0,
    let root = host.snapshot?.entries.first(where: { $0.modal_group == entry.modal_group }),
    root.presentation == ScenePresentation.sheet.rawValue,
    let row = host.chrome(id), row.implicit_backgrounds & 1 != 0
  else { return false }
  return groupedSheetGround(host, id) == nil
}

private func groupedSheetGround(_: some UIView, _: UInt32) -> UIColor? { nil }

//! The sparse table number depends on the other tables the product links.
pub fn emit(companion: bool, header: &mut String, swift: &mut String) {
    let prefix = if companion { "exact_images" } else { "exact" };
    *header += &format!(
        "typedef struct {{ uint32_t node; float x, y; }} ExactScrollClip;\n\
         const ExactScrollClip *{prefix}_snapshot_scroll_clip(const void *, uint32_t);\n"
    );
    *swift += &format!(
        r#"
func scrollPaintMargin(_ scene: Snapshot, _ id: UInt32) -> CGSize {{
  guard let row = {prefix}_snapshot_scroll_clip(scene.raw, id)?.pointee else {{ return .zero }}
  return CGSize(width: CGFloat(row.x), height: CGFloat(row.y))
}}
"#
    );
}

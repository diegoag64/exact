//! Stage only inputs the plain Windows Android host can consume.
use exact_core_link as link;
use exact_core_plan::BindingKey;
use exact_schema::PropId;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(super) fn compile(app: &Path, relink: bool) -> Result<exact_plan::Plan, String> {
    let source = app.join("app.contract");
    let Ok(contract::PortCompiled::Ordinary(plan, _)) =
        contract::compile_path_ported_for_target(&source, "android")
    else {
        return Err("Android host packs require a plain Contract app.".into());
    };
    if relink {
        admit(app, &plan)?;
    }
    Ok(plan)
}

pub(super) fn source_plan(app: &Path) -> Result<exact_plan::Plan, String> {
    use exact_schema::{NodeType, StyleId::*};
    if app.join("app.ts").try_exists().map_err(|e| e.to_string())?
        || exact_android_tool::parse_app_worlds(app)?.is_some()
    {
        return Err(
            "Windows source builds require a plain Contract app without TypeScript or worlds."
                .into(),
        );
    }
    let plan = compile(app, true)?;
    let supported = |b: exact_plan::BindingsRow| {
        if b.is_prop(PropId::ImageSource) {
            return b
                .direct_text(&plan)
                .is_some_and(|src| src.starts_with("assets/"));
        }
        if b.is_prop(PropId::Text) {
            return b.direct_text(&plan).is_some();
        }
        matches!(
            b.style_id(),
            Some(
                Width
                    | Height
                    | PaddingTop
                    | PaddingRight
                    | PaddingBottom
                    | PaddingLeft
                    | Display
                    | FlexDirection
                    | AlignItems
                    | JustifyContent
                    | RowGap
                    | ColumnGap
                    | TextColor
                    | BackgroundColor
            )
        ) && exact_core_plan::literal_value(&plan, &b).is_some()
    };
    if !plan.nodes.iter().all(|n| {
        matches!(
            NodeType::from_wire(n.node_type),
            Some(NodeType::View | NodeType::Text | NodeType::Image)
        )
    }) || !plan.bindings.iter().all(supported)
        || !plan.handlers.is_empty()
        || !plan.actions.is_empty()
        || !plan.slots.is_empty()
        || !plan.resources.is_empty()
        || !plan.routes.is_empty()
        || !plan.timers.is_empty()
        || !plan.sources.is_empty()
        || !plan.keyframes.is_empty()
        || plan.root_settings_required()
        || exact_core_plan::wakelock_required(&plan)
        || link::plan_uses_colour_roles(&plan)
        || link::plan_uses_paragraphs(&plan)
        || link::plan_needs_tier2_text(&plan)
        || link::plan_uses_gradient(&plan)
    {
        return Err("Windows source builds support static views, text and bundled images. Supply --host-pack STAGE for another app.".into());
    }
    Ok(plan)
}

fn admit(app: &Path, plan: &exact_plan::Plan) -> Result<(), String> {
    if link::plan_uses_custom_fonts(plan)
        || link::plan_uses_vectors(plan)
        || link::plan_uses_video(plan)
        || link::plan_uses_native_views(plan)
        || plan.account_call().is_some()
        || !plan.package_extensions().is_empty()
    {
        return Err(
            "Android resource linking requires a plain Contract app with text or images.".into(),
        );
    }
    let mut required: std::collections::BTreeSet<_> = plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::ImageSource))
        .filter_map(|b| b.direct_text(plan))
        .filter(|src| src.starts_with("assets/"))
        .collect();
    let assets = app.join("assets");
    if !required.is_empty() && assets.is_dir() {
        visit_images(&assets, &mut |file| {
            let path = file
                .strip_prefix(app)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            required.remove(path.as_str());
            Ok(())
        })
        .map_err(|e| format!("Inspect Android images: {e}"))?;
    }
    if let Some(path) = required.first() {
        return Err(format!("Expected a nonempty bundled image at {path}."));
    }
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let providers = scratch.path().join("providers");
    exact_android_tool::stage_android_native_views(plan, app, &providers)?;
    if providers.exists() {
        return Err("Android resource linking does not support generated host providers.".into());
    }
    Ok(())
}

pub(super) fn stage(app: &Path, dir: &Path, plan: &exact_plan::Plan) -> Result<PathBuf, String> {
    let payload = dir.join("resources");
    let assets = payload.join("assets");
    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
    fs::write(assets.join("app.plan"), plan.encode()).map_err(|e| e.to_string())?;
    let input = app.join("assets");
    if link::plan_uses_images(plan) && input.try_exists().map_err(|e| e.to_string())? {
        copy_images(&input, &assets.join("app_assets"))
            .map_err(|e| format!("Stage Android images: {e}"))?;
    }
    Ok(payload)
}

pub(super) fn copy_images(src: &Path, dest: &Path) -> std::io::Result<()> {
    visit_images(src, &mut |file| {
        let output = dest.join(file.strip_prefix(src).unwrap());
        fs::create_dir_all(output.parent().unwrap())?;
        fs::copy(file, output)?;
        Ok(())
    })
}

fn visit_images(
    src: &Path,
    visit: &mut impl FnMut(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    // Junctions and other reparse points can also lead outside the app.
    const HIDDEN: u32 = 0x2;
    const REPARSE_POINT: u32 = 0x400;
    if src.symlink_metadata()?.file_attributes() & (HIDDEN | REPARSE_POINT) != 0 {
        return Ok(());
    }
    for item in fs::read_dir(src)? {
        let path = item?.path();
        let name = path
            .file_name()
            .unwrap()
            .to_str()
            .ok_or(std::io::ErrorKind::InvalidData)?;
        let meta = path.symlink_metadata()?;
        if name.starts_with('.') || meta.file_attributes() & (HIDDEN | REPARSE_POINT) != 0 {
            continue;
        }
        if meta.is_dir() {
            visit_images(&path, visit)?;
        } else if meta.is_file() && meta.len() > 0 && exact_android_tool::bundled_image(name) {
            visit(&path)?;
        }
    }
    Ok(())
}

pub(super) fn stage_kotlin(dir: &Path, plan: &exact_plan::Plan) -> std::io::Result<()> {
    let hybrid = Path::new(env!("CARGO_MANIFEST_DIR")).join("../android/hybrid");
    let root = hybrid.join("app/src/main/java/exact/android");
    let out = dir.join("kotlin");
    fs::create_dir(&out)?;
    let copy = |path: &Path| fs::copy(path, out.join(path.file_name().unwrap()));
    let images = link::plan_uses_images(plan);
    for entry in fs::read_dir(&root)? {
        let path = entry?.path();
        if images && (path.ends_with("ExactSymbolStub.kt") || path.ends_with("ImageStoreStub.kt")) {
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "kt") && path.is_file() {
            copy(&path)?;
        }
    }
    if images {
        copy(&root.join("symbols/ExactSymbolRenderer.kt"))?;
        for name in ["AppFiles.kt", "ImageDiskCache.kt", "ImageStore.kt"] {
            copy(&root.join("images").join(name))?;
        }
        copy(&hybrid.join("compile/ImageResultsStub.kt"))?;
    }
    Ok(())
}

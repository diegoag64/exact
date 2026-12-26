//! The library of an app whose own Rust types draw its canvases (LLP 1231.000 D11).
use super::*;
use exact_apple_tool::build as shared;
use std::collections::BTreeMap;

/// What the build links into the library.
pub(super) struct Library {
    rows: BTreeMap<String, String>,
    given: shared::GivenToSurfaces,
}

/// The app's rows, after a check that each canvas has one.
pub(super) fn library(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    app: &api::App,
) -> Result<Option<Library>, String> {
    if app.surfaces.is_none() {
        return Ok(None);
    }
    let root = map.compiled_app_root();
    let manifest = contract::Manifest::read(root)?;
    let (mut rows, _) = shared::check_worlds(root, &manifest.json).map_err(|e| e.message)?;
    // A game of `worlds` is another host's.
    rows.retain(|_, row| row.contains("::"));
    match shared::canvas_refusals(plan, &rows).into_iter().next() {
        Some(why) => Err(why),
        None => Ok(Some(Library {
            given: shared::given_to_surfaces(plan, map),
            rows,
        })),
    }
}

impl Library {
    /// Builds the library, puts it in `product` and answers the sources that it was built from.
    pub(super) fn build(
        &self,
        root: &Path,
        product: &Path,
        app: &mut api::App,
    ) -> Result<BTreeSet<PathBuf>, String> {
        let sdk = exact_apple_tool::root();
        let out = root.join("target/exact-linux/surface");
        let (built, read) = shared::linux_library(&sdk, root, &self.rows, &self.given, &out)
            .map_err(|e| e.to_string())?;
        let file = product.join(api::surfaces::FILE);
        fs::copy(built, &file).map_err(|e| e.to_string())?;
        if let Some(surfaces) = &mut app.surfaces {
            surfaces.seal(&file)?;
        }
        Ok(read)
    }
}

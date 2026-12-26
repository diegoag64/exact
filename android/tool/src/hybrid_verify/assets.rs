//! Assets of Android archives in a package. The receipt names each one and its content.

use super::*;

/// Whether the host has a file at this path under `assets/`. A build on macOS takes a name in
/// other letter case for the same file.
pub(crate) fn is_host_asset(entry: &str) -> bool {
    let entry = entry.to_ascii_lowercase();
    let folder = BUNDLED_ASSET_PREFIX.trim_end_matches('/');
    let own = [
        HYBRID_PLAN,
        HYBRID_ADMISSION,
        HYBRID_VECTORS,
        HYBRID_IBC,
        HYBRID_LAUNCH_EXLS,
        HYBRID_FONT_STACKS,
        WORLD_NAME_ASSET,
        ORIGIN_ASSET,
        INVENTORY,
        MODULES,
        KEEP,
        NOTICES,
        delivery::BOOTSTRAP,
        delivery::EMBEDDED,
    ];
    own.iter().any(|name| name.eq_ignore_ascii_case(&entry))
        || entry == folder
        || entry.starts_with(BUNDLED_ASSET_PREFIX)
        || entry.ends_with(".shaders")
        || entry.ends_with(".assets")
}

/// `found` has each asset that the host does not have itself. Only an asset with a name in the
/// receipt is read.
pub(super) fn check<T>(
    found: BTreeMap<&str, T>,
    receipt: Option<&[u8]>,
    read: impl Fn(T, &mut Sha256) -> Result<()>,
) -> Result<()> {
    let mut selected = native_views::packaged(receipt, true)?;
    for (name, asset) in found {
        let mut hash = Sha256::new();
        let digest = selected.remove(name);
        if digest.is_some() {
            read(asset, &mut hash)?;
        }
        reject_if!(digest != Some(format!("{:x}", hash.finalize())) =>
            "unexpected hybrid APK entry {name}; it is no asset of a selected Android library. Rebuild the app.");
    }
    if let Some(name) = selected.keys().next() {
        bail!("{name} is missing. Rebuild the app with its Android libraries.");
    }
    Ok(())
}

/// Check the same in the staged directory that a Play build takes.
pub(super) fn check_stage(stage: &Path, receipt: Option<&[u8]>) -> Result<()> {
    let mut files = BTreeMap::new();
    for (name, path) in crate::delivery::files(&stage.join("assets"))? {
        let name = format!("assets/{name}");
        if !is_host_asset(&name) {
            files.insert(name, path);
        }
    }
    let found = files.iter().map(|(name, path)| (&**name, path)).collect();
    check(found, receipt, |path, hash| {
        hash.update(fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?);
        Ok(())
    })
}

#[cfg(test)]
mod tests;

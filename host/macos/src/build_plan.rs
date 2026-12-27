//! What `exact build macos --plan` checks without building.
use super::*;

pub(super) fn account_signing() -> String {
    format!("{ACCOUNT_SIGNING_REMEDY} Use --unsigned instead of --sign-identity, then embed the profile and sign the bundle.")
}

/// The settings of signed updates, if this kind of product can have them. A host pack is one Core
/// archive, so it also refuses the other apps that need more.
pub(super) fn admit_updates(
    app_dir: &Path,
    (header, sources): (&mut String, &mut Vec<PathBuf>),
    packages: &local::Packages,
    origin: bool,
    use_pack: bool,
) -> Result<Option<Vec<u8>>, String> {
    let updates = delivery::prepare(app_dir, header, sources, packages)
        .map_err(|e| format!("configure Mac updates: {e}"))?;
    reject_if!(updates.is_some() && origin =>
        "macOS signed updates require an ordinary plan. Remove delivery.json from this Origin build.".into());
    reject_if!(use_pack && (origin || updates.is_some() || app_has_worlds(app_dir)?) =>
        "macOS host packs need a single Core archive. Omit host-pack flags for Origin, delivery or Metal world builds.".into());
    Ok(updates)
}

/// Refuse what the build refuses in the source, and list what it needs to sign.
pub fn record_signing_plan(
    result: &mut serde_json::Value,
    app_dir: &Path,
    options: &MacosBuildOptions,
    use_pack: bool,
    blockers: &mut Vec<String>,
) -> Result<Option<&'static str>, BuildError> {
    let app_dir = &resolve(app_dir)?;
    let config = configured(app_dir, options)?;
    result["info_plist"] = serde_json::json!(config.info_keys);
    // Plans inspect destinations without opening any resource files.
    let helper = crate::resources::declares_helper(app_dir).map_err(BuildError::Admission)?;
    if helper && !permits_helper(options) {
        blockers.push(HELPER_SIGNING.into());
    }
    let (plan, map, envelope, account) = compile_mapped_app(app_dir, None)?;
    let (whole, sites) = match map.unpruned() {
        Some((plan, map)) => (plan, map),
        None => (&plan, &map),
    };
    let origin = envelope.is_some();
    crate::admit::check_build_plan(
        whole,
        app_dir,
        sites,
        origin,
        account.is_some(),
        options.release,
    )
    .map_err(|refusals| presentation(whole.clone(), sites.clone(), refusals))?;
    admit_manifest(
        app_dir,
        &plan,
        !use_pack && !origin,
        !use_pack && account.is_some(),
        options.release,
    )
    .map_err(BuildError::Admission)?;
    if use_pack && crate::calls::live_queries(&plan, app_dir, &config) {
        return Err(BuildError::Admission(
            exact_apple_tool::build::queries::MAC_STANDALONE.into(),
        ));
    }
    if use_pack && config.store {
        crate::calls::store_package(app_dir, &config, use_pack).map_err(BuildError::Admission)?;
    }
    if account.is_some() && options.signing_identity.is_some() {
        blockers.push(account_signing());
    }
    let packages = local::macos(&plan, app_dir).map_err(BuildError::Admission)?;
    let unused = (&mut String::new(), &mut Vec::new());
    admit_updates(app_dir, unused, &packages, origin, use_pack).map_err(BuildError::Admission)?;
    if packages.needs_profile() {
        result["entitlements"] =
            crate::plist::module_entitlements(&packages, &config.bundle_id, !options.release)
                .into();
        if options.unsigned {
            result["steps"] = serde_json::json!([EXTERNAL_PROFILE]);
            return Ok(Some(EXTERNAL_PROFILE));
        }
        blockers.push(BuildError::ExternalSigning.to_string());
    }
    Ok(None)
}

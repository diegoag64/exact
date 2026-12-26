//! Resolve app source ownership before compiling a desktop TypeScript module.
use super::*;
pub use exact_js_admit::secrets::Reservations;
use native::Publication;

/// Include transitive imports and probes for package resolution in development.
pub fn watch_inputs(dir: &Path) -> BTreeSet<PathBuf> {
    if !dir.join("app.ts").is_file() {
        return BTreeSet::new();
    }
    watch_hoisted_inputs(dir, "app.ts")
}

/// Remove each native source once. An omitted or repeated owner would
/// leave the host and the generated declarations with different routes.
pub fn partition(mut sources: Vec<String>, native: &[String]) -> Result<Vec<String>, String> {
    for name in native {
        let Some(index) = sources.iter().position(|s| s == name) else {
            return Err(format!("contains an unknown or repeated source: {name}"));
        };
        sources.remove(index);
    }
    if !native.is_empty() && sources.is_empty() {
        return Err(
            "must leave at least one source for app.ts. Omit the list for a store-only app.".into(),
        );
    }
    Ok(sources)
}

fn build_mode(release: bool) -> BuildMode {
    if release {
        BuildMode::Release
    } else {
        BuildMode::Development {
            skip_typecheck: false,
        }
    }
}

/// Linux uses the portable product.
pub fn compile(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
) -> Result<Vec<u8>, String> {
    app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(release),
        env,
        Publication::Shared,
        None,
    )
    .map(|(bytes, _)| bytes)
}

/// For a session without a host. Exact's own Ibex carrier runs the calls there, and it
/// enforces stateless confinement (LLP 1192.001 D2). With `kept`, the session has a store for
/// `exact:secrets`, and the bytecode carries the `secret.keep` names that `kept` leaves free.
pub fn compile_hostless(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    env: &PublicEnv,
    kept: Option<&Reservations>,
) -> Result<Vec<u8>, String> {
    app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(false),
        env,
        Publication::Stateless,
        kept,
    )
    .map(|(bytes, _)| bytes)
}

/// As [`compile`]. The window has nothing that answers a module call from the interpreter.
pub fn compile_windows(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
) -> Result<Vec<u8>, String> {
    let (bytes, manifest) = app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(release),
        env,
        Publication::Shared,
        None,
    )?;
    let manifest: BundleManifest = serde_json::from_str(&manifest).map_err(|e| e.to_string())?;
    if manifest.exports.iter().any(|name| name == local::PUMP) {
        return Err("Windows cannot call a native module from app.ts yet. Call it from an action in app.contract.".into());
    }
    Ok(bytes)
}

/// The iOS and macOS carriers can enforce stateless confinement.
pub fn compile_app(
    dir: &Path,
    declarations: &str,
    sources: &[String],
    release: bool,
    env: &PublicEnv,
    actor: &[String],
) -> Result<Vec<u8>, String> {
    if let Some(name) = actor.iter().find(|name| !sources.contains(name)) {
        return Err(format!("dataActor requires app.ts to own `{name}`. Remove the native provider for this source."));
    }
    let publication = if actor.is_empty() {
        Publication::Stateless
    } else {
        Publication::Actor
    };
    app_bytecode_with_env(
        dir,
        declarations,
        sources,
        build_mode(release),
        env,
        publication,
        None,
    )
    .map(|(bytes, _)| bytes)
}

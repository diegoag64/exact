use std::path::Path;

mod sdk;
#[path = "../../hybrid/compile/windows.rs"]
mod windows_host;
pub use windows_host::{check_plain_app, check_stage};

const MIN_SDK: u32 = 31;
pub type Result<T> = std::result::Result<T, String>;

/// Check the hybrid APK verifier's tools. A source build also needs the
/// workspace's pinned Rust toolchain and Android target.
pub fn hybrid_preflight(from_source: bool) -> Result<()> {
    let _tools = hybrid_sdk(from_source)?;
    #[cfg(windows)]
    if let (sdk, Some(root)) = &_tools {
        windows_host::check_source(root, sdk)?;
    }
    Ok(())
}

fn hybrid_sdk(needs_rust: bool) -> Result<(sdk::Sdk, Option<std::path::PathBuf>)> {
    let root = needs_rust.then(workspace).transpose()?;
    Ok((sdk::Sdk::for_verification(root.as_deref())?, root))
}

fn workspace() -> Result<std::path::PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .map_err(|error| format!("resolve Android tool workspace: {error}"))
}

/// Validate the same public client for Android admission and the APK.
pub fn account_provider(app: &Path) -> Result<contract::AuthManifest> {
    let auth = contract::Manifest::read(app)?
        .auth()?
        .ok_or("Android sign-in requires auth in app.json")?;
    let user_info = auth
        .user_info_endpoint
        .as_deref()
        .ok_or("Android sign-in requires auth.userInfoEndpoint")?;
    if [
        &auth.issuer,
        &auth.token_endpoint,
        &auth.authorization_endpoint,
        user_info,
    ]
    .iter()
    .any(|url| !url.starts_with("https://"))
        || auth.callback.contains('?')
    {
        return Err(
            "Android sign-in needs HTTPS endpoints and a private scheme callback without a query"
                .into(),
        );
    }
    Ok(auth)
}

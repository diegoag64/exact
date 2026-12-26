//! Plain HTTP from `app.ts` (LLP 1133.036 D5). Android refuses it to every host that the network
//! security configuration does not name, and a configuration cannot name a range of addresses. So
//! the host sends these requests under one name that no server can have, through its own relay,
//! to the address that the worker checked. Everything else in the app stays closed.

use super::{write, Result};
use std::collections::HashMap;
use std::path::Path;

/// The name in `AppHttp.kt`. `.invalid` never resolves (RFC 6761 §6.4).
const NAME: &str = "plain-http.exact.invalid";
const RESOURCE: &str = "@xml/exact_network";
pub(super) const FILE: &str = "res/xml/exact_network.xml";

/// Put the configuration beside the app's other small resources and name it in `manifest`.
pub(super) fn stage(resources: &Path, manifest: &str) -> Result<String> {
    let folder = resources.join("xml");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    write(&folder, "exact_network.xml", format!(
        "<network-security-config><domain-config cleartextTrafficPermitted=\"true\"><domain includeSubdomains=\"true\">{NAME}</domain></domain-config></network-security-config>"
    ))?;
    let application = format!("<application android:networkSecurityConfig=\"{RESOURCE}\"");
    Ok(manifest.replacen("<application", &application, 1))
}

/// Whether the app's bytecode may send plain HTTP.
pub(super) fn sends(module: Option<&[u8]>) -> Result<bool> {
    let sends = module.map(exact_js_ibex::grants_plain_http).transpose();
    Ok(sends.map_err(|e| e.to_string())? == Some(true))
}

/// An APK has the configuration exactly when its `app.ts` may send plain HTTP, and it opens only
/// the one name. An APK that permits all plain HTTP for local development has none, because
/// Android would obey only the configuration. `read` returns the text of a compiled XML file.
pub(crate) fn verify(
    tree: &str,
    entries: &HashMap<&str, &[u8]>,
    module: Option<&[u8]>,
    allow_cleartext: bool,
    read: impl FnOnce(&str) -> Result<String>,
) -> Result<()> {
    let needed = !allow_cleartext && sends(module)?;
    let key = "networkSecurityConfig(0x01010527)";
    let named = crate::verify::attribute(tree, "      E: application ", key);
    let named = named.is_some_and(|values| !values.is_empty());
    if (named, entries.contains_key(FILE)) != (needed, needed) {
        return Err(if needed {
            format!("app.ts may send plain HTTP and the APK lacks {FILE}. Rebuild the APK.")
        } else {
            "the APK has a network security configuration that its app.ts does not need. Rebuild the APK.".into()
        });
    }
    if needed {
        let text = read(FILE)?;
        let parts = text.lines().map(str::trim_start).filter_map(|line| {
            let tag = line
                .strip_prefix("E: ")
                .and_then(|tag| tag.split(' ').next());
            tag.or_else(|| line.strip_prefix("T: '")?.strip_suffix('\''))
        });
        let ours = ["network-security-config", "domain-config", "domain", NAME];
        if !parts.eq(ours) {
            return Err(format!(
                "{FILE} in the APK is not the one that Exact writes:\n{text}"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests;

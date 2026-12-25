//! A site that opens without a connection: `host.web.offline` in `app.json` (LLP 1172.011 E13).
//!
//! `offline.js` allows for these differences between hosts and browsers:
//! - A host can add a slash to a route, or serve a page only under its file name.
//! - WebKit plays media only from a 206 answer, so a request for a part of a file asks the server first.
//! - After a restart WebKit starts a waiting version without sending `activate`, and Firefox can lose the
//!   worker if it quits while `activate` has work to do. So a visit deletes the files of earlier versions,
//!   once the site still publishes the version that runs. Until then they may belong to an install that
//!   failed and will go on.
use crate::assets::Cache;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// At the root, because a worker answers only for its own directory. Every version has this name.
pub(crate) const WORKER: &str = "exact-offline.js";
/// The script of each document. It installs the worker.
pub(crate) const START: &str = concat!("<script>", include_str!("offline-start.js"), "</script>");

/// Whether a document's policy must allow a worker of its own origin.
pub(crate) fn links_worker(files: &BTreeMap<String, Vec<u8>>) -> bool {
    files.contains_key(WORKER) || files.contains_key(crate::modules::PUSH_WORKER)
}

/// Writes the worker over the place kept for it, with the digest of every other file. Nothing may
/// join the publication after it.
pub(crate) fn finish(files: &mut BTreeMap<String, Vec<u8>>, assets: &Cache) {
    if files.remove(WORKER).is_some() {
        let mut known: BTreeMap<&str, String> = files
            .iter()
            .map(|(name, bytes)| (name.as_str(), format!("{:x}", Sha256::digest(bytes))))
            .collect();
        for asset in assets.values() {
            known.insert(&asset.published_path, asset.published_digest().into());
        }
        // The worker carries the route table itself.
        known.remove("routes.json");
        let table = files.get("routes.json").map_or(&b"null"[..], |t| t);
        let worker = format!(
            "const files={},table={};\n{}{}",
            serde_json::json!(known),
            String::from_utf8_lossy(table),
            include_str!("../serve/route-pattern.js").replace("export ", ""),
            include_str!("offline.js")
        );
        files.insert(WORKER.into(), worker.into_bytes());
    }
}

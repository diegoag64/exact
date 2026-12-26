//! Tell an app what its server needs to start a Live Activity by push (LLP 1126.001 WP9).
use super::core_product::Selected;
use crate::{Failure, Result};
use contract::snapshot::{self, Declaration};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::path::Path;

/// What the installed binary knows of each `live_activities` entry with `push`.
fn entries(app: &Path, manifest: &contract::Manifest) -> Result<Vec<Value>> {
    let entries = snapshot::compile_entries(app, manifest)
        .map_err(|errors| Failure::check(contract::format_compile_errors(&errors)))?;
    let pushed = |entry: &snapshot::Entry| match &entry.declaration {
        Declaration::Activity(activity) => activity.push,
        _ => false,
    };
    Ok(entries
        .iter()
        .filter(|(_, entry)| pushed(entry))
        .map(|(kind, entry)| {
            json!({
                "kind": kind,
                "generation": format!("{:x}", Sha256::digest(entry.plan.encode())),
                "shape": snapshot::shape_digest(&entry.plan),
            })
        })
        .collect())
}

impl Selected {
    /// Link ActivityKit's token where the plan reads it and an entry takes pushes. Every other app
    /// answers `exactActivities()` without a token.
    pub(super) fn emit_activities(
        &mut self,
        selected: bool,
        worker: bool,
        app: &Path,
        manifest: &contract::Manifest,
        (header, registry): (&mut String, &mut String),
    ) -> Result<()> {
        return_if!(!selected && !self.config.uikit.activities => Ok(()));
        return_if!(!manifest.takes_activity_pushes() => Ok(()));
        let owner = if worker { "worker" } else { "session" };
        let entry = format!("exact_{owner}_activities");
        writeln!(header, "int32_t {entry}(void *, const uint8_t *, size_t);").unwrap();
        writeln!(registry, "let setSessionActivities = {entry}").unwrap();
        let entries = json!(entries(app, manifest)?).to_string();
        writeln!(registry, "let pushStartEntries = {entries:?}").unwrap();
        registry.push_str(include_str!("../../../activities/Attributes.swift"));
        registry.push_str(include_str!("../../../activities/PushStart.swift"));
        let declared = manifest.live_activities()?;
        let mut pushed = declared.iter().filter(|activity| activity.push);
        let frequent = pushed.any(|activity| activity.frequent);
        self.packages.start_activities_by_push(frequent);
        Ok(())
    }
}

#[cfg(test)]
#[path = "activities_tests.rs"]
mod tests;

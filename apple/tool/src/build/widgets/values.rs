//! The saving of the values that `refresh` names, linked into the app (LLP 1126.000 D8).
use super::{BuildAction, Own, Selected};
use crate::build::widgets::declared;
use crate::{Failure, Result};
use contract::snapshot::timelines;
use std::path::{Path, PathBuf};

impl Selected {
    /// An app that carries its own bundle id has a watch app, and saves the values of its widgets.
    pub(in crate::build) fn select_companions(
        &mut self,
        action: &BuildAction<'_>,
        manifest: &contract::Manifest,
    ) -> Result<()> {
        self.select_watch(action, manifest)?;
        let bundled = matches!(
            action,
            BuildAction::LinkPath { .. } | BuildAction::LinkSimulatorApp
        );
        return_if!(!bundled || manifest.json.pointer("/widgets/0").is_none() => Ok(()));
        self.own.get_or_insert(Own::Core);
        self.config.uikit.widget_values = true;
        Ok(())
    }

    /// Whether the app sends values to its watch app, its widgets or its Live Activities. The
    /// session that does so runs on the main thread.
    pub(in crate::build) fn has_companions(&self) -> bool {
        self.watch_state.is_some()
            || self.config.uikit.widget_values
            || self.config.uikit.activities
    }

    /// Link what the app sends its watch app and its widgets.
    pub(in crate::build) fn link_companions(
        &self,
        app_dir: &Path,
        manifest: &contract::Manifest,
        plan: &exact_plan::Plan,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) -> Result<()> {
        self.link_watch_state(registry, sources);
        return_if!(!self.config.uikit.widget_values => Ok(()));
        let entries = declared::entries(app_dir, manifest)?;
        let rows = timelines(&entries, plan)
            .map_err(|errors| Failure::check(contract::format_compile_errors(&errors)))?;
        *registry += "let widgetValues: [(kind: String, names: String)] = [\n";
        for row in rows {
            let names = [vec![row.value], row.resources].concat().join("\0");
            *registry += &format!("  ({:?}, {names:?}),\n", row.kind);
        }
        *registry += "]\n";
        sources.push(crate::root().join("apple/widgets/Values.swift"));
        Ok(())
    }
}

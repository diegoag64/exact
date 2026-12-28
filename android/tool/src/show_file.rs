//! What `showFile` can open in an Android app (LLP 1069.012).
use crate::canvas_capture::{folders, literal_calls, staged, ungranted};
use crate::hybrid_verify::app_config;
use exact_plan::Plan;
use std::path::Path;

/// The key that `exact check` points at in the source.
pub const SHOW_FILE: &str = "command.showFile";

/// The folders whose files the app can show. Shared by the check and the APK. `None` for an app
/// that shows nothing.
pub fn show_file(plan: &Plan, app: &Path) -> Result<Option<Vec<String>>, String> {
    if !exact_core_plan::show_file_required(plan) {
        return Ok(None);
    }
    let calls = literal_calls(plan, "showFile").ok_or(
        "Cannot read the arguments of `showFile` in this plan. Rebuild the app from source.",
    )?;
    let folders = folders(&app_config(app)?, "fs.read")?;
    let mut paths = calls.iter().filter_map(|[path, _]| *path);
    if let Some(path) = paths.clone().find(|path| !readable(path)) {
        return Err(format!(
            "`showFile` cannot read {path}. Name a file under app:/data, app:/cache or app:/tmp, \
             without `%`, `\\` or an empty, `.` or `..` part."
        ));
    }
    if let Some((path, grant)) = paths.find_map(|p| ungranted(p, &folders, "fs.read")) {
        return Err(format!(
            "No grant in app.json lets `showFile` read {path}. Add {grant} to `grants`."
        ));
    }
    if folders.is_empty() {
        return Err("`showFile` needs a grant for the folder of the file. Add \"fs.read app:/data\" to `grants` in app.json.".into());
    }
    Ok(Some(staged(&folders)))
}

/// Whether the running app can read a path of this form. `AppFiles.kt` has the same rule.
fn readable(path: &str) -> bool {
    let parts: Vec<_> = path.split('/').collect();
    let ["app:", "data" | "cache" | "tmp", names @ ..] = &parts[..] else {
        return false;
    };
    !names.is_empty()
        && !path.contains(['\0', '\\', '%'])
        && !names.iter().any(|name| matches!(*name, "" | "." | ".."))
}

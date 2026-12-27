//! Firebase Cloud Messaging for an app that calls `subscribePush` or `unsubscribePush`, or reads `pushEvents`,
//! and the alarms of one that sets a time for a reminder.

use super::{libraries::Libraries, library, maps, scanner, webkit, write, Result};
use exact_module_schema::{local, Target};
use exact_pkg_clipboard as clipboard;
use exact_pkg_notifications as notifications;
use exact_pkg_passkeys as passkeys;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::Path;

const SETTINGS: &str = "google-services.json";

pub(crate) fn used(plan: &exact_plan::Plan) -> bool {
    plan.modules.iter().any(|row| {
        local::provider_interface(plan.str(row.package)) == notifications::PACKAGE_ID
            && matches!(
                local::request_slice(plan.str(row.request)),
                Some("push" | "events")
            )
    })
}

/// Whether a reminder of the app waits for a time.
pub(super) fn waits(plan: &exact_plan::Plan) -> bool {
    let mut times = local::REMINDER_TIMES.iter();
    times.any(|option| local::reminds_with(plan, option))
}

/// The clipboard package of an app that copies pictures. Its provider is in the app's manifest.
fn pictures(plan: &exact_plan::Plan) -> Option<&str> {
    let mut ids = plan.modules.iter().map(|row| plan.str(row.package));
    // The row of a text that the host copies itself names the package without `local/`.
    ids.find(|id| {
        id.starts_with("local/") && local::provider_interface(id) == clipboard::PACKAGE_ID
    })
    .filter(|_| local::sanitizes_clipboard(plan, clipboard::WRITE_PNG))
}

pub(super) fn credential_manager(
    plan: &exact_plan::Plan,
) -> Option<(&'static [(&'static str, &'static str)], &'static str)> {
    let updates = plan.modules.iter().any(|row| {
        local::provider_interface(plan.str(row.package)) == passkeys::PACKAGE_ID
            && plan.str(row.declared) == passkeys::SIGNAL
    });
    if updates {
        Some((&passkeys::ANDROID_PROJECT, passkeys::ANDROID_MANIFEST))
    } else if local::immediate_passkeys(plan) {
        Some((
            &passkeys::ANDROID_IMMEDIATE_PROJECT,
            passkeys::ANDROID_IMMEDIATE_MANIFEST,
        ))
    } else {
        None
    }
}

/// The packages in the release record: those that link libraries or declare a component.
pub(crate) fn recorded(plan: &exact_plan::Plan) -> BTreeSet<&str> {
    let mut ids = library::app_modules(plan);
    ids.extend((used(plan) || waits(plan)).then_some(notifications::PACKAGE_ID));
    ids.extend(pictures(plan).map(local::provider_interface));
    ids.extend(webkit::used(plan).then_some(webkit::ID));
    ids.extend(scanner::used(plan).then_some(scanner::ID));
    ids.extend(credential_manager(plan).map(|_| passkeys::PACKAGE_ID));
    ids.extend(maps::used(plan).then_some(maps::ID));
    ids
}

/// The release record. It ties the APK to the libraries of this package too.
pub(crate) fn record(app: &Path, plan: &exact_plan::Plan) -> Result<Option<Vec<u8>>> {
    let record = release(app, plan)?;
    let bytes = record.map(|record| serde_json::to_vec_pretty(&record));
    bytes.transpose().map_err(|e| e.to_string())
}

pub(super) fn release(app: &Path, plan: &exact_plan::Plan) -> Result<Option<local::Release>> {
    let mut linked = Vec::new();
    if used(plan) || waits(plan) {
        let id = format!("local/{}", notifications::PACKAGE_ID);
        let schema = local::reminder_provider(plan, &id, notifications::schema())?;
        let mut hash = Sha256::new();
        if used(plan) {
            let settings = std::fs::read_to_string(app.join(SETTINGS))
                .map_err(|e| format!("{SETTINGS}: {e}"))?;
            for text in [
                notifications::ANDROID_PUSH_SOURCE,
                notifications::ANDROID_PUSH_MANIFEST,
                &settings,
            ]
            .into_iter()
            .chain(project(plan).map(|(_, text)| text))
            {
                hash.update(Sha256::digest(text));
            }
        }
        if waits(plan) {
            hash.update(Sha256::digest(notifications::ANDROID_ALARMS_SOURCE));
            hash.update(Sha256::digest(notifications::ANDROID_ALARMS_MANIFEST));
        }
        let digest = format!("{:x}", hash.finalize());
        linked.push((schema, [(notifications::PACKAGE_ID.into(), digest)].into()));
    }
    if let Some(id) = pictures(plan) {
        let schema = local::clipboard_provider(plan, id, clipboard::schema(), Target::Android)?;
        let mut hash = Sha256::new();
        for (_, source) in clipboard::android_sources(&schema) {
            hash.update(Sha256::digest(source));
        }
        let digest = format!("{:x}", hash.finalize());
        linked.push((schema, [(clipboard::PACKAGE_ID.into(), digest)].into()));
    }
    if let Some((project, manifest)) = credential_manager(plan) {
        let id = format!("local/{}", passkeys::PACKAGE_ID);
        let schema = local::passkeys_provider(plan, &id, passkeys::schema())?;
        let mut hash = Sha256::new();
        hash.update(Sha256::digest(manifest));
        for (_, source) in project {
            hash.update(Sha256::digest(source));
        }
        for source in super::passkey_sources(&schema)?.values() {
            hash.update(Sha256::digest(source));
        }
        let digest = format!("{:x}", hash.finalize());
        linked.push((schema, [(passkeys::PACKAGE_ID.into(), digest)].into()));
    }
    if webkit::used(plan) {
        linked.push(webkit::record());
    }
    if scanner::used(plan) {
        linked.push(scanner::record(plan)?);
    }
    if maps::used(plan) {
        let style = maps::style(&crate::hybrid_verify::app_config(app)?, app)?;
        linked.push(maps::record(plan, &style));
    }
    local::release_record(app, plan, Target::Android, linked)
}

/// The app's client in `google-services.json`, as the
/// [string resources](https://firebase.google.com/docs/projects/multiprojects) that Firebase reads.
pub(super) fn settings(root: &Path, package: &str) -> Result<String> {
    let add = format!("Add the Android app {package} to your Firebase project and save its {SETTINGS} beside app.json.");
    let text = std::fs::read(root.join(SETTINGS))
        .map_err(|e| format!("Push on Android needs {SETTINGS}: {e}. {add}"))?;
    let file: serde_json::Value =
        serde_json::from_slice(&text).map_err(|e| format!("{SETTINGS}: {e}. {add}"))?;
    let mut clients = file["client"].as_array().into_iter().flatten();
    let client = clients
        .find(|c| c["client_info"]["android_client_info"]["package_name"] == package)
        .ok_or_else(|| format!("{SETTINGS} has no client for {package}. {add}"))?;
    let project = &file["project_info"];
    let mut xml = String::from("<resources>");
    for (name, value) in [
        ("google_app_id", &client["client_info"]["mobilesdk_app_id"]),
        ("google_api_key", &client["api_key"][0]["current_key"]),
        ("gcm_defaultSenderId", &project["project_number"]),
        ("project_id", &project["project_id"]),
    ] {
        let plain = |s: &&str| {
            let known = |b: u8| b.is_ascii_alphanumeric() || b"-._:".contains(&b);
            !s.is_empty() && s.bytes().all(known)
        };
        let value = value.as_str().filter(plain).ok_or_else(|| {
            format!("{SETTINGS} has no valid {name} for {package}. Download the file again.")
        })?;
        xml.push_str(&format!(
            "<string name=\"{name}\" translatable=\"false\">{value}</string>"
        ));
    }
    Ok(xml + "</resources>")
}

/// Write the provider, and what the service needs when Android starts it without the app's activity:
/// the channels, and whether a page reads the messages.
pub(super) fn sources(dir: &Path, channels: &str, events: bool) -> Result<()> {
    let list = Some(channels).filter(|c| !c.is_empty());
    let package = notifications::KOTLIN_PACKAGE;
    write(dir, "PushProvider.kt", notifications::ANDROID_PUSH_SOURCE)?;
    write(
        dir,
        "PushChannels.kt",
        format!(
            "package {package}\n\ninternal const val PUSH_EVENTS = {events}\ninternal val pushChannels: List<ReminderChannel> = {}\n",
            list.unwrap_or("emptyList()")
        ),
    )
}

fn project(plan: &exact_plan::Plan) -> [(&'static str, &'static str); 4] {
    if credential_manager(plan).is_some() {
        notifications::ANDROID_PUSH_WITH_CREDENTIALS
    } else {
        notifications::ANDROID_PUSH_PROJECT
    }
}

/// Resolve Firebase from the package's locked project and link it.
pub(super) fn link(
    libraries: &mut Libraries,
    plan: &exact_plan::Plan,
    dir: &Path,
    min_sdk: u32,
) -> Result<()> {
    libraries
        .link_package(
            notifications::PACKAGE_ID,
            &project(plan),
            notifications::ANDROID_PUSH_MANIFEST,
            Some(notifications::ANDROID_PUSH_NATIVE),
            dir,
            min_sdk,
        )
        .map_err(|e| format!("Push on Android links Firebase with Gradle. {e}"))
}

/// Declare the receiver that Android wakes for a reminder.
pub(super) fn link_alarms(libraries: &mut Libraries, dir: &Path, min_sdk: u32) -> Result<()> {
    let manifest = notifications::ANDROID_ALARMS_MANIFEST;
    libraries.link_package(notifications::PACKAGE_ID, &[], manifest, None, dir, min_sdk)
}

#[cfg(test)]
mod tests {
    #[test]
    fn settings_take_the_client_of_the_package() {
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/packages/notifications/tests/alarm");
        let strings = super::settings(&app, "dev.exact.alarm").unwrap();
        for (name, value) in [
            ("google_app_id", "1:100000000001:android:00000000000000bb"),
            ("google_api_key", "alarm-key-for-tests"),
            ("gcm_defaultSenderId", "100000000001"),
            ("project_id", "exact-alarm-test"),
        ] {
            let row = format!("<string name=\"{name}\" translatable=\"false\">{value}</string>");
            assert!(strings.contains(&row), "{strings}");
        }
    }
}

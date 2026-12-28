//! The on-device prompt client and its locked ML Kit libraries (LLP 1133.016).
use super::{libraries::Libraries, maps, push, push::Credentials, Result};
use exact_module_schema::{
    local::{self, language_model},
    ModuleSchema, Target,
};
use exact_pkg_notifications as notifications;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) const ID: &str = language_model::PACKAGE_ID;
pub(super) const PACKAGE: &str = "exact.modules.exact_language_model";
pub(super) const BIND: &str = "com.google.android.apps.aicore.service.BIND_SERVICE";

macro_rules! files {
    ($dir:literal: $($name:expr),*) => {
        [$(($name, include_str!(concat!(
            "../../../../modules/packages/language-model/android/", $dir, $name
        )))),*]
    };
}

const VERIFICATION: &str = "gradle/verification-metadata.xml";
const REVIEWED: &str = files!["prompt/": "gradle/verification-metadata.xml"][0].1;

pub(super) struct SharedLock {
    lock: String,
    verification: String,
}

// The SDK owns the combined classpath. Resolve the package separately against just
// its part of that lock, so local archives never inherit the package's approvals.
pub(super) fn shared_lock(app: &Path, plan: &exact_plan::Plan) -> Result<Option<SharedLock>> {
    let mut selected = None;
    let root = app.canonicalize().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let root = dunce::simplified(&root);
    for id in local::provider_ids(plan).filter(|id| local::app_owned(id)) {
        let sdk = root
            .join("modules")
            .join(local::slug(id)?)
            .join("android/SDK");
        if !sdk
            .join("gradle.lockfile")
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            continue;
        }
        let inputs = local::inputs(app, id)?;
        let read = |name: &str| {
            let path = sdk.join(name);
            if !inputs.contains(&path) {
                bail!("{id}: supply android/SDK/{name} to lock exactLanguageModel.");
            }
            std::fs::read_to_string(path).map_err(|e| format!("{id}: {name}: {e}"))
        };
        let mut pins = BTreeSet::new();
        let lock = read("gradle.lockfile")?;
        for (pin, configurations) in lock.lines().filter_map(|line| line.split_once('=')) {
            let mut names = configurations.split(',');
            if !names.clone().any(|name| name == "exactLanguageModel") {
                continue;
            }
            if !names.any(|name| matches!(name, "runtimeClasspath" | "releaseRuntimeClasspath"))
                || pin == "empty"
            {
                bail!("{id}: {pin} must be locked for both exactLanguageModel and the SDK runtime. Run `gradle --write-locks --write-verification-metadata sha256 dependencies` in android/SDK.");
            }
            pins.insert(pin);
        }
        if pins.is_empty() {
            continue;
        }
        if let Some((other, _)) = selected {
            bail!("{other} and {id} both lock exactLanguageModel. Resolve the model in one selected Android SDK.");
        }
        let xml = read(VERIFICATION)?;
        let verification = verification(&xml).map_err(|e| format!("{id}: {VERIFICATION}: {e}"))?;
        let mut lock = String::new();
        for pin in pins {
            lock.push_str(&format!("{pin}=runtimeClasspath\n"));
        }
        lock.push_str("empty=\n");
        selected = Some((id, SharedLock { lock, verification }));
    }
    Ok(selected.map(|(_, lock)| lock))
}

// Keep every checksum the package knows and take the others from the SDK. Gradle also
// verifies parent POMs, which no lock lists. The lock alone selects the versions.
fn verification(xml: &str) -> Result<String> {
    let reviewed = roxmltree::Document::parse(REVIEWED).map_err(|e| e.to_string())?;
    let sdk = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let root = sdk.root_element();
    let config = root.children().find(|n| n.has_tag_name("configuration"));
    if !root.has_tag_name("verification-metadata")
        || !config.is_some_and(|c| {
            c.children()
                .any(|n| n.has_tag_name("verify-metadata") && n.text() == Some("true"))
                && !c.descendants().any(|n| n.has_tag_name("trust"))
        })
    {
        bail!("Set verify-metadata to true and remove trusted-artifacts exemptions in the SDK.");
    }
    let mut known = artifacts(&reviewed)
        .map(artifact_key)
        .collect::<Result<BTreeSet<_>>>()?;
    let mut extra = String::new();
    for artifact in artifacts(&sdk) {
        if known.insert(artifact_key(artifact)?) {
            let component = artifact.parent().ok_or("Expected a component")?;
            let start = component.range().start;
            let children = component.first_child().ok_or("Expected an artifact")?;
            extra.push_str(&xml[start..children.range().start]);
            extra.push_str(&xml[artifact.range()]);
            extra.push_str("</component>");
        }
    }
    Ok(REVIEWED.replace("</components>", &(extra + "</components>")))
}

fn artifacts<'a, 'input>(
    doc: &'a roxmltree::Document<'input>,
) -> impl Iterator<Item = roxmltree::Node<'a, 'input>> {
    doc.descendants()
        .filter(|node| node.has_tag_name("artifact"))
}

fn artifact_key<'a>(artifact: roxmltree::Node<'a, '_>) -> Result<[&'a str; 4]> {
    let component = artifact.parent().ok_or("Expected a component")?;
    let [group, name, version] =
        ["group", "name", "version"].map(|a| component.attribute(a).unwrap_or_default());
    let key = [
        group,
        name,
        version,
        artifact.attribute("name").unwrap_or_default(),
    ];
    if !component.has_tag_name("component")
        || !component.parent().is_some_and(|p| {
            p.has_tag_name("components") && p.parent() == Some(artifact.document().root_element())
        })
        || key.iter().any(|s| s.trim().is_empty())
    {
        bail!("Put each named artifact under components/component with a group, name and version. Regenerate the SDK verification file with Gradle.");
    }
    Ok(key)
}

// Gradle resolves a single copy of Guava, AndroidX and the transport runtime for the app.
pub(super) fn project<'a>(
    plan: &exact_plan::Plan,
    shared: Option<&'a SharedLock>,
) -> [(&'static str, &'a str); 5] {
    macro_rules! variant {
        ($partner:literal, $lock:literal) => {{
            let [plain, immediate, signal] = files!["prompt/": $lock,
                concat!($partner, "-immediate.lockfile"), concat!($partner, "-signal.lockfile")];
            match push::credential_manager(plan) {
                None => (concat!("partner=", $partner), plain.1),
                Some(Credentials::Immediate) => (concat!("partner=", $partner, "\npasskeys=immediate"), immediate.1),
                Some(Credentials::Signal) => (concat!("partner=", $partner, "\npasskeys=signal"), signal.1),
            }
        }};
    }
    let (options, lock) = match (maps::used(plan), push::used(plan)) {
        (false, false) => variant!("model", "gradle.lockfile"),
        (true, false) => variant!("maps", "maps.lockfile"),
        (false, true) => variant!("push", "push.lockfile"),
        (true, true) => variant!("both", "both.lockfile"),
    };
    let [build, settings] = files!["prompt/": "build.gradle", "settings.gradle"];
    let (lock, verification) = match shared {
        Some(sdk) => (sdk.lock.as_str(), sdk.verification.as_str()),
        None => (lock, REVIEWED),
    };
    [
        build,
        settings,
        (VERIFICATION, verification),
        ("gradle.properties", options),
        ("gradle.lockfile", lock),
    ]
}
pub(super) const MANIFEST: &str = files!["prompt/": "AndroidManifest.xml"][0].1;
const SOURCES: [(&str, &str); 4] =
    files!["": "Model.kt", "Download.kt", "Availability.kt", "Prompt.kt"];

pub(super) fn provider(plan: &exact_plan::Plan) -> Option<&str> {
    local::provider_ids(plan).find(|id| local::provider_interface(id) == ID)
}

pub(super) fn sources(schema: &ModuleSchema) -> Result<BTreeMap<&str, &'static str>> {
    let mut files = BTreeMap::new();
    for slice in &schema.slices {
        for path in slice
            .adapter_sources(Target::Android)
            .ok_or("Missing ML Kit adapter")?
        {
            let name = path
                .strip_prefix("android/")
                .ok_or("Expected a Kotlin source")?;
            let (_, text) = SOURCES
                .iter()
                .find(|(n, _)| *n == name)
                .ok_or_else(|| format!("Unknown ML Kit source {path}"))?;
            files.insert(name, *text);
        }
    }
    Ok(files)
}

pub(super) fn record(
    plan: &exact_plan::Plan,
    id: &str,
    project: &[(&str, &str)],
) -> Result<(ModuleSchema, BTreeMap<String, String>)> {
    let schema = language_model::linked(plan, id)?;
    let mut hash = Sha256::new();
    for text in project
        .iter()
        .map(|&(_, text)| text)
        .chain([MANIFEST])
        .chain(sources(&schema)?.into_values())
    {
        hash.update(Sha256::digest(text));
    }
    Ok((
        schema,
        [(ID.into(), format!("{:x}", hash.finalize()))].into(),
    ))
}

pub(super) fn link(
    libraries: &mut Libraries,
    app: &Path,
    plan: &exact_plan::Plan,
    dir: &Path,
    min_sdk: u32,
) -> Result<()> {
    let shared = shared_lock(app, plan)?;
    let mut packages = Vec::new();
    if push::used(plan) {
        packages.push((
            notifications::ANDROID_PUSH_MANIFEST,
            // A shared SDK supplies its own approval for the DataStore version it locks.
            shared
                .is_none()
                .then_some(notifications::ANDROID_PUSH_NATIVE),
        ));
    }
    if maps::used(plan) {
        packages.push((maps::REVIEWED[0].1, Some(maps::NATIVE)));
    }
    if let Some(credentials) = push::credential_manager(plan) {
        packages.push((credentials.manifest(), None));
    }
    packages.push((MANIFEST, None));
    libraries
        .link_packages(ID, &project(plan, shared.as_ref()), &packages, dir, min_sdk)
        .map_err(|e| format!("The language model links ML Kit with Gradle. {e}"))
}

#[cfg(test)]
mod tests;

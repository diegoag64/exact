//! Build an app-specific Linux presenter from the installed SDK (LLP 1231.000 D29).
use crate::ops::providers::{quoted, sdk_identity, Sdk, Stage};
use exact_linux_api as api;
use exact_module_schema::{codegen, local, Target};
use exact_plan::Plan;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
struct Sources {
    camera: bool,
    clipboard: bool,
    /// The app copies HTML or an address, which takes the sanitizer.
    rich: bool,
    stage: Stage,
}

impl Sources {
    fn collect(root: &Path, plan: &Plan) -> Result<Self, String> {
        let mut out = Self {
            clipboard: exact_core_link::app_clipboard_writer(plan, &root.join("app.json"))?,
            ..Self::default()
        };
        // Planning works without the SDK. Link binds the installed source.
        let (release, standard) = local::linux_providers(root, plan, &[], |id| match id {
            local::NOTIFICATIONS => Some(exact_pkg_notifications::schema()),
            local::clipboard::PACKAGE_ID => Some(exact_pkg_clipboard::schema()),
            local::local_network::PACKAGE_ID => Some(exact_pkg_local_network::schema()),
            _ => None,
        })?;
        for schema in standard {
            let rich = [local::clipboard::WRITE_HTML, local::clipboard::WRITE_URL];
            let mut calls = schema.operations.iter().map(|op| op.name.as_str());
            out.rich |= calls.any(|name| rich.contains(&name));
            let file = match schema.package_id.as_str() {
                local::NOTIFICATIONS => REMINDERS,
                local::local_network::PACKAGE_ID => NEARBY,
                _ => READER,
            };
            out.stage.files.insert(
                file.into(),
                serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
            );
        }
        if !release.protocol_routes.is_empty() {
            return Err("Linux modules do not support protocol callbacks".into());
        }
        for (id, digest) in &release.implementations {
            if !id.starts_with("local/") {
                continue;
            }
            let schema = local::load(root, id, Target::Linux)?;
            let host = "exact_linux::providers";
            if out.stage.load(&schema, Target::Linux, digest, host)? {
                continue;
            }
            out.camera |= local::linux_access(&schema)? == local::LinuxAccess::Camera;
            let api = codegen::generate_linux(&schema)?;
            out.stage
                .add(root, &schema, Target::Linux, (PACKAGE, api))?;
        }
        if release.implementations.is_empty() && !out.clipboard {
            return Err("no Linux packages selected".into());
        }
        out.stage.files.insert(
            "src/release.json".into(),
            serde_json::to_vec(&release).map_err(|e| e.to_string())?,
        );
        Ok(out)
    }

    fn verified(root: &Path, plan: &Plan, app: &api::App) -> Result<(Self, [u8; 32]), String> {
        let sources = Self::collect(root, plan)?;
        let input = sources.identity();
        if !matches!(&app.payload, Some(api::Payload::Providers(data)) if data.input == input) {
            return Err("Linux provider inputs changed during the build".into());
        }
        Ok((sources, input))
    }

    fn bind_standard(&mut self, host: &Path) -> Result<(), String> {
        for (file, id, source) in [
            (
                REMINDERS,
                local::NOTIFICATIONS,
                "src/providers/notifications.rs",
            ),
            (
                READER,
                local::clipboard::PACKAGE_ID,
                "src/desktop/clipboard_read.rs",
            ),
            (
                NEARBY,
                local::local_network::PACKAGE_ID,
                "src/providers/nearby.rs",
            ),
        ] {
            if self.stage.files.contains_key(file) {
                let rich = (self.rich && file == READER).then_some(RICH);
                let sources = [Some(source), rich].into_iter().flatten();
                self.bind(id, sources.map(|source| host.join(source)))?;
            }
        }
        Ok(())
    }

    fn bind(&mut self, id: &str, paths: impl Iterator<Item = PathBuf>) -> Result<(), String> {
        let mut bytes = Vec::new();
        for path in paths {
            let source = fs::read(&path);
            bytes.extend(source.map_err(|e| format!("Linux SDK {}: {e}", path.display()))?);
        }
        let file = self
            .stage
            .files
            .get_mut("src/release.json")
            .ok_or("Missing Linux release")?;
        let mut release: local::Release =
            serde_json::from_slice(file).map_err(|e| e.to_string())?;
        let digest = release
            .implementations
            .get_mut(id)
            .ok_or_else(|| format!("Missing Linux provider for {id}"))?;
        *digest = exact_module_schema::digest::sha256_hex(&bytes);
        *file = serde_json::to_vec(&release).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn identity(&self) -> [u8; 32] {
        self.stage.identity(&api::Provider::Providers.protocol())
    }

    fn main(&mut self, data: &[u8]) {
        let mut main = String::new();
        let mut packages = String::new();
        let mut views = String::new();
        let reminders = self.stage.files.contains_key(REMINDERS);
        // The release lists its packages by name, and `@exact/` comes before `local/`.
        if self.stage.files.contains_key(READER) {
            packages.push_str(
                "exact_linux::providers::Package::clipboard_reader(include_bytes!(\"clipboard.json\"))?,\n",
            );
        }
        if self.stage.files.contains_key(NEARBY) {
            packages.push_str(
                "exact_linux::providers::Package::nearby_services(include_bytes!(\"nearby.json\"))?,\n",
            );
        }
        if reminders {
            packages.push_str("reminders,");
        }
        for name in &self.stage.packages {
            main.push_str(&format!("mod {name};\n"));
            if self.stage.files.contains_key(&format!("src/{name}/api.rs")) {
                views.push_str(&format!("{name}::api::UI,"));
            }
            packages.push_str(&format!("{name}::package()?,\n"));
        }
        let digest: [u8; 32] = Sha256::digest(data).into();
        let run = format!(
            r#"exact_linux::desktop::run_providers(
        {digest:?},
        include_bytes!("release.json"),
        vec![{packages}],
        &[{views}],
    )"#
        );
        let run = if reminders {
            format!(
                r#"exact_linux::providers::Package::with_reminders(include_bytes!("reminders.json"), |reminders| {run})"#
            )
        } else {
            run
        };
        main.push_str(&format!(
            "fn main() -> Result<(), String> {{\n    {run}\n}}\n"
        ));
        self.stage
            .files
            .insert("src/main.rs".into(), main.into_bytes());
    }
}

const REMINDERS: &str = "src/reminders.json";
const READER: &str = "src/clipboard.json";
const NEARBY: &str = "src/nearby.json";
const RICH: &str = "src/desktop/clipboard_read/rich.rs";

const PACKAGE: &str = r#"
pub mod api;
mod implementation;
use exact_linux::providers::Package;
pub fn package()->Result<Package,String>{
    Package::linked(include_bytes!("schema.json"),||Box::new(api::Provider::default()))
}
"#;

pub(super) fn describe(
    map: &contract::SourceMap,
    plan: &Plan,
    dev: bool,
    release: bool,
) -> Result<api::App, String> {
    let root = map.compiled_app_root();
    if root.join("app.ibc").exists() {
        return Err("Use app.ts without app.ibc in a Linux app with native modules.".into());
    }
    let sources = Sources::collect(root, plan)?;
    let script = root.join("app.ts").exists();
    if script {
        let omit = if sources.camera {
            "a module that uses the camera"
        } else if sources.clipboard || sources.stage.files.contains_key(READER) {
            "copyText and @exact/clipboard"
        } else if !contract::kept_secret_names(root).is_empty() {
            "kept secrets"
        } else {
            ""
        };
        if !omit.is_empty() {
            return Err(format!(
                "To call native modules beside app.ts on Linux, omit {omit}."
            ));
        }
    }
    let linked = api::providers::Linked {
        input: sources.identity(),
        collection: None,
        module: script
            .then(|| super::compile_script(super::calls::compile, map, plan, &[], release))
            .transpose()?,
    };
    linked.describe(root, plan, dev)
}

pub(super) fn check_settings(plan: &Plan, drawing: bool) -> Result<(), String> {
    if drawing {
        return Err(
            "To use scheduleLocal, cancelLocal or setAppBadge on Linux, omit host.linux.drawing from app.json."
                .into(),
        );
    }
    if api::services::sends(plan) {
        return Err("To use scheduleLocal, cancelLocal or setAppBadge on Linux, remove startActivity, updateActivity and endActivity.".into());
    }
    Ok(())
}

pub(super) fn reminders(
    map: &contract::SourceMap,
    plan: &Plan,
    dev: bool,
    release: bool,
    collection: Option<Vec<u8>>,
) -> Result<api::App, String> {
    let root = map.compiled_app_root();
    if root.join("app.ibc").exists()
        || exact_static_web::rust_snapshot::package(root)
            .map_err(|e| e.detail)?
            .is_some()
    {
        return Err("To use scheduleLocal, cancelLocal or setAppBadge on Linux, omit app.ibc and rust.module.package. Use app.ts for application calls.".into());
    }
    if !contract::kept_secret_names(root).is_empty() {
        return Err(
            "Use scheduleLocal, cancelLocal or setAppBadge without kept secrets on Linux.".into(),
        );
    }
    let script = root.join("app.ts").exists();
    api::providers::ReminderLinks::select(collection.is_some(), script).check(plan, false)?;
    let linked = api::providers::Linked {
        input: Sources::collect(root, plan)?.identity(),
        collection,
        module: script
            .then(|| super::compile_script(super::calls::compile, map, plan, &[], release))
            .transpose()?,
    };
    if let Some(envelope) = linked.envelope()? {
        if envelope.plan() != plan {
            return Err("The Linux collection changed during the build.".into());
        }
    }
    linked.describe(root, plan, dev)
}

const MANIFEST: &str = r#"
[workspace]
resolver = "2"

[package]
name = "exact-linux-provider"
version = "0.1.0"
edition = "2021"
publish = false

[dependencies]
exact-linux = { path = HOSTPATH, features = ["providers", "TRANSPORT"] }

[profile.dev]
debug = 0
panic = "unwind"
incremental = false

[profile.release]
opt-level = 2
panic = "unwind"
strip = true
"#;

#[test]
fn seeded_linux_reminder_binds_the_installed_sdk_source() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("app.json"),r#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#).unwrap();
    fs::write(
        root.join("app.contract"),
        r#"use cancelLocal from "@exact/notifications"
component Notes:
  action clear:
    cancelLocal(id="one")
  view:
    button "Dismiss" press=clear
"#,
    )
    .unwrap();
    let (app, plan, _) = super::compile(root, false, None).unwrap();
    let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
    let source = "src/providers/notifications.rs";
    binds_installed_source(&mut sources, root, local::NOTIFICATIONS, source);
}

/// The release holds the digest of the source that the app links, so another SDK changes it.
#[cfg(test)]
fn binds_installed_source(sources: &mut Sources, root: &Path, id: &str, source: &str) {
    let host = root.join("linux-sdk/host/linux");
    let source = host.join(source);
    let missing = sources.bind_standard(&host).unwrap_err();
    assert!(missing.contains(source.to_str().unwrap()), "{missing}");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    for body in ["original", "replacement"] {
        fs::write(&source, body).unwrap();
        sources.bind_standard(&host).unwrap();
        let release: local::Release =
            serde_json::from_slice(&sources.stage.files["src/release.json"]).unwrap();
        let digest = exact_module_schema::digest::sha256_hex(body.as_bytes());
        assert_eq!(release.implementations[id], digest);
    }
}

#[test]
fn an_app_links_only_the_clipboard_calls_that_it_uses() {
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/clipboard/tests");
    let source = |app| fs::read_to_string(fixtures.join(app).join("app.contract")).unwrap();
    let writer = r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one")
  view:
    button "Copy" press=copy
"#;
    for (source, reads, rich) in [
        (source("paste"), true, false),
        (source("copy"), true, true),
        (writer.to_owned(), false, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::copy(fixtures.join("paste/app.json"), root.join("app.json")).unwrap();
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = super::compile(root, false, None).unwrap();
        let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
        assert!(sources.clipboard);
        assert_eq!(sources.rich, rich);
        assert_eq!(sources.stage.files.contains_key(READER), reads);
        sources.main(b"");
        let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
        assert_eq!(main.contains("Package::clipboard_reader"), reads, "{main}");
        if reads {
            let source = "src/desktop/clipboard_read.rs";
            assert!(Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../host/linux")
                .join(source)
                .exists());
            let host = root.join("linux-sdk/host/linux");
            if rich {
                fs::create_dir_all(host.join(RICH).parent().unwrap()).unwrap();
                fs::write(host.join(RICH), "").unwrap();
            }
            binds_installed_source(&mut sources, root, local::clipboard::PACKAGE_ID, source);
            if rich {
                fs::remove_file(host.join(RICH)).unwrap();
                assert!(sources.bind_standard(&host).unwrap_err().contains(RICH));
            }
        }
    }
}

#[test]
fn seeded_an_app_draws_beside_its_modules() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["@exact/clipboard"],"grants":["clipboard.write"],"surfaces":{"meter":"meter::Meter"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    let entry = root.join("app.contract");
    let source = r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one")
  view:
    column:
      canvas surface=meter width=100 height=40
      button "Copy" press=copy
"#;
    fs::write(&entry, source).unwrap();
    let compiled = contract::CompileSession::new()
        .compile_path_ported_for_target(&entry, "linux")
        .unwrap();
    let contract::PortCompiled::Ordinary(plan, map) = compiled else {
        panic!("the app has no collection");
    };
    let app = describe(&map, &plan, false, false).unwrap();
    assert!(app.surfaces.unwrap().names.contains("meter"));
}

#[test]
fn seeded_an_app_draws_beside_its_collection() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest =
        r#"{"app":{"id":"org.example.meter","name":"Meter"},"surfaces":{"meter":"meter::Meter"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  view:
    column:
      canvas surface=meter width=100 height=40
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
"#;
    fs::write(root.join("app.contract"), source).unwrap();
    let (app, _, extras) = super::compile(root, false, None).unwrap();
    assert!(app.surfaces.unwrap().names.contains("meter"));
    assert!(extras.surfaces.is_some(), "the build writes no library");
}

#[test]
fn an_app_links_the_search_for_nearby_services() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/local-network/tests");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in ["app.json", "app.contract"] {
        fs::copy(fixture.join("speakers").join(file), root.join(file)).unwrap();
    }
    let (app, plan, _) = super::compile(root, false, None).unwrap();
    let recommended = super::recommends(&app.images, &plan);
    assert_eq!(recommended, "Recommends: avahi-daemon\n");
    let (mut sources, _) = Sources::verified(root, &plan, &app).unwrap();
    sources.main(b"");
    let main = String::from_utf8_lossy(&sources.stage.files["src/main.rs"]);
    assert!(main.contains("Package::nearby_services(include_bytes!(\"nearby.json\"))"));
    assert!(sources.stage.files.contains_key(NEARBY));
    let source = "src/providers/nearby.rs";
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/linux");
    assert!(sdk.join(source).exists());
    let id = local::local_network::PACKAGE_ID;
    binds_installed_source(&mut sources, root, id, source);
}

pub(super) fn camera(root: &Path, plan: &Plan, app: &api::App) -> Result<bool, String> {
    let (sources, _) = Sources::verified(root, plan, app)?;
    Ok(sources.camera)
}

pub(super) fn link(
    root: &Path,
    app: &api::App,
    plan: &Plan,
    release: bool,
    output: &Path,
) -> Result<(), String> {
    let (mut sources, input) = Sources::verified(root, plan, app)?;
    if !sources.stage.libraries.is_empty() {
        let cache = root.join("target/exact-linux/modules/rust");
        for library in &sources.stage.libraries {
            library.build(root, &cache, exact_toolchain_api::TARGET, output)?;
        }
        // Cargo read the app's own files.
        Sources::verified(root, plan, app)?;
    }
    let sdk = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("linux-sdk");
    let io = |e: std::io::Error| format!("Linux module SDK {}: {e}", sdk.display());
    let host = sdk.join("host/linux");
    sources.bind_standard(&host)?;
    use api::providers::Transport;
    let (extra, lock) = match api::providers::transport(app, plan) {
        Transport::Offline => ("desktop", "Provider.lock"),
        Transport::Reads => ("reads", "reads.lock"),
        Transport::Sends => ("sends", "sends.lock"),
    };
    let mut bound = app.clone();
    let Some(api::Payload::Providers(data)) = &mut bound.payload else {
        unreachable!()
    };
    let mut features = extra.to_owned();
    let mut lock = lock.to_owned();
    if let Some(row) = api::providers::ReminderLinks::for_app(app, plan) {
        for name in row.features {
            features.push_str(&format!(r#"", "{name}"#));
        }
        lock = row.lock.to_owned();
    } else if data.module.is_some() {
        // app.ts takes no HTTP source beside a package, so its lockfile needs no transport.
        features.push_str(r#"", "script"#);
        lock = "script-Provider.lock".into();
    }
    if sources.stage.files.contains_key(READER) {
        features.push_str(r#"", "clipboard-read"#);
    }
    if sources.rich {
        features.push_str(r#"", "clipboard-rich"#);
    }
    if sources.stage.files.contains_key(NEARBY) {
        features.push_str(r#"", "nearby"#);
    }
    let menus = data.collection.is_some() && api::menus(plan);
    if api::context_menus(plan) || menus {
        features.push_str(r#"", "context-menus"#);
    }
    if api::status_item(plan) {
        features.push_str(r#"", "tray"#);
    }
    if app.surfaces.is_some() {
        features.push_str(r#"", "surfaces"#);
    }
    // The sanitizer is in the package that the writer of `copyText` links, so one lockfile fits both.
    for (name, feature, package) in [
        ("camera", sources.camera, sources.camera),
        (
            "clipboard",
            sources.clipboard,
            sources.clipboard || sources.rich,
        ),
    ] {
        if feature {
            features.push_str(&format!(r#"", "{name}"#));
        }
        if package {
            lock = format!("{name}-{lock}");
        }
    }
    let manifest = MANIFEST
        .replace("TRANSPORT", &features)
        .replace("HOSTPATH", &quoted(&host)?);
    let lock = fs::read(sdk.join(&lock)).map_err(|e| format!("Linux SDK {lock}: {e}"))?;
    let toolchain = fs::read(sdk.join("rust-toolchain.toml")).map_err(io)?;
    let version = sdk_identity(&sdk).map_err(io)?;
    let mut hash = Sha256::new();
    for part in [
        &input[..],
        &lock,
        &toolchain,
        &version,
        features.as_bytes(),
        MANIFEST.as_bytes(),
        &[release as u8, !plan.views.is_empty() as u8],
    ] {
        hash.update(Sha256::digest(part));
    }
    data.input = hash.finalize().into();
    let data = api::encode(&bound, plan)?;
    sources.main(&data);
    let sdk = Sdk {
        host: "Linux",
        root: &sdk,
        lock: &lock,
        manifest: &manifest,
        builds: &root.join("target/exact-linux/modules/v1"),
        key: version,
    };
    let built = ("exact-linux-provider", &*output.join("app"));
    sdk.build(&sources.stage, "cargo".as_ref(), release, built, |cargo| {
        cargo.arg("--locked");
        if !plan.views.is_empty() {
            cargo.env("RUSTFLAGS", "--cfg exact_native");
        }
    })?;
    fs::write(output.join("app.exact"), data).map_err(|e| format!("app.exact: {e}"))
}

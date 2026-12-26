use super::*;
use serde_json::json;

const METER: &str = "meter_view::Meter";

fn rows(manifest: serde_json::Value) -> std::result::Result<Rows, String> {
    publication::worlds(&manifest).map_err(|e| e.to_string())
}
fn meter() -> Rows {
    BTreeMap::from([("meter".into(), METER.into())])
}
fn scratch(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(name).tempdir().unwrap()
}

#[test]
fn app_json_names_each_drawer_once() {
    let both = json!({"surfaces": {"meter": METER}, "worlds": {"garden": "exact-game-greybox"}});
    let both = rows(both).unwrap();
    let is_drawer: Vec<_> = both.values().map(|row| drawer(row).is_some()).collect();
    assert_eq!(is_drawer, [false, true]);
    for (manifest, why) in [
        (
            json!({"surfaces": {"terminal": METER}, "worlds": {"terminal": "exact-game-greybox"}}),
            r#""terminal" is in "surfaces" and in "worlds". Keep one."#,
        ),
        (
            json!({"surfaces": {"meter": "meter-view"}}),
            "surfaces.meter must name a crate and its type, such as meter_view::Meter",
        ),
        (
            json!({"surfaces": {"meter": "meter_view::Meter()"}}),
            "surfaces.meter must name a crate and its type, such as meter_view::Meter",
        ),
        (
            json!({"worlds": {"meter": METER}}),
            "worlds.meter names a Rust type. Move it to surfaces.",
        ),
    ] {
        assert_eq!(rows(manifest).unwrap_err(), why);
    }
    let two_fingers =
        json!({"surfaces": {"meter": METER}, "apple": {"twoFingerWorlds": ["meter"]}});
    assert!(check_worlds(Path::new("."), &two_fingers).is_err());
}

#[test]
fn a_canvas_needs_a_declared_drawer_and_passes_it_no_arguments() {
    let refusals = |canvas: &str, rows: &Rows| {
        let source =
            format!("component App:\n  view:\n    canvas surface={canvas} width=9 height=9\n");
        canvas_refusals(&contract::compile(&source).unwrap(), rows)
    };
    assert_eq!(refusals("meter()", &meter()), [""; 0]);
    assert_eq!(
        refusals("terminal()", &meter()),
        ["surface \"terminal\" has no drawer. Name its Rust type under \"surfaces\" in app.json."]
    );
    assert_eq!(
        refusals("meter(level=1)", &meter()),
        ["surface \"meter\" cannot take arguments yet. Send the setting with postMessage."]
    );
    let worlds = BTreeMap::from([("garden".into(), "exact-game-greybox".into())]);
    assert_eq!(refusals("terminal()", &worlds), [""; 0]);
}

/// The manifest and the rows of the table that the build writes.
fn table(app: &Path, out: &Path, rows: &Rows) -> (toml::Value, String) {
    let manifest = super::world::table_crate(&root(), app, rows, out).unwrap();
    let doc: toml::Value = toml::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
    let source = fs::read_to_string(manifest.with_file_name("lib.rs")).unwrap();
    (doc, source)
}

#[test]
fn a_table_of_surfaces_links_no_game_session() {
    let out = scratch("surface-table");
    let app = root().join("apps/surface-meter");
    let (doc, source) = table(&app, out.path(), &meter());
    let world = &doc["dependencies"]["exact-apple-world"];
    assert_eq!(world["default-features"], false.into());
    assert_eq!(world["features"], vec!["surface"].into());
    assert!(doc["dependencies"].get("meter-view").is_some());
    let release = |doc: &toml::Value| doc["profile"]["release"].get("lto").cloned();
    assert_eq!(release(&doc), Some("fat".into()));
    let row =
        "    ;\n    \"meter\" => meter_view::Meter => include_bytes!(\"surface-0.shaders\"),\n";
    assert!(source.contains(row), "{source}");

    let mut both = meter();
    both.insert("garden".into(), "exact-game-greybox".into());
    let (doc, source) = table(&app, out.path(), &both);
    let world = &doc["dependencies"]["exact-apple-world"];
    assert!(
        world.get("default-features").is_none(),
        "a world uses its session"
    );
    assert_eq!(release(&doc), None);
    assert!(source.contains("surface-1.shaders"), "{source}");
}

#[cfg(unix)]
#[test]
fn a_linked_checkout_keeps_the_path_that_the_surface_crate_uses() {
    let app = scratch("surface-engine");
    let krate = app.path().join("terminal");
    fs::create_dir(&krate).unwrap();
    std::os::unix::fs::symlink(root(), app.path().join("engine")).unwrap();
    let listed = "[dependencies]\nterminal-view = { path = \"terminal\" }\n";
    fs::write(app.path().join("Cargo.toml"), listed).unwrap();
    let own = "[package]\nname = \"terminal-view\"\n[dependencies]\nexact-gpu-surface = { path = \"../engine/gpu/surface\" }\n";
    fs::write(krate.join("Cargo.toml"), own).unwrap();
    let rows = BTreeMap::from([("terminal".into(), "terminal_view::Terminal".into())]);
    let (doc, _) = table(app.path(), app.path(), &rows);
    let dependencies = &doc["dependencies"];
    let path = dependencies["exact-apple-world"]["path"].as_str().unwrap();
    assert!(path.ends_with("engine/apple/world"), "{path}");
    assert_eq!(
        dependencies["terminal-view"]["path"].as_str(),
        krate.to_str()
    );
}

/// Bakes a surface whose crate asks a registry for a package that only the app's patch has.
#[test]
#[ignore = "builds the shader baker"]
fn a_bake_uses_the_patches_of_the_app() {
    let scratch = scratch("surface-patch");
    let app = scratch.path().canonicalize().unwrap();
    let write = |file: &str, text: &str| {
        let file = app.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write("src/lib.rs", "");
    write("Cargo.toml", "[package]\nname = \"terminal\"\n[dependencies]\nterminal-view = { path = \"view\" }\n[patch.crates-io]\nexact-only-patched = { path = \"patched\" }\n");
    write(
        "patched/Cargo.toml",
        "[package]\nname = \"exact-only-patched\"\nversion = \"0.1.0\"\n",
    );
    write("patched/src/lib.rs", "");
    let surface = root().join("gpu/surface");
    write("view/Cargo.toml", &format!("[package]\nname = \"terminal-view\"\nedition = \"2024\"\n[dependencies]\nexact-only-patched = \"0.1\"\nexact-gpu-surface = {{ path = {surface:?} }}\n"));
    write(
        "view/src/lib.rs",
        "use exact_gpu_surface::*;
use exact_only_patched as _;
pub struct Terminal;
impl Surface for Terminal {
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(_cx: &mut Cx) -> Result<Self, Refusal> { Ok(Self) }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> { Ok(()) }
    fn draw(&mut self, _view: &View, _gpu: &mut Gpu<'_>) -> Result<Next, Refusal> { Ok(Next::Rest) }
}
",
    );
    let rows = BTreeMap::from([("terminal".into(), "terminal_view::Terminal".into())]);
    let dirs = BTreeMap::from([("terminal".into(), app.join("view"))]);
    let manifest = super::world::table_crate(&root(), &app, &rows, &app).unwrap();
    let lock = manifest.with_file_name("Cargo.lock");
    let out = manifest.parent().unwrap();
    let bundles = bake(&root(), &rows, &dirs, Some(&lock), "macos", out).unwrap();
    assert_eq!(bundles.len(), 1);
}

/// Runs Cargo on a crate that uses a name only a device has.
#[test]
#[ignore = "builds the shader baker"]
fn a_crate_that_does_not_build_here_is_refused_by_name() {
    let app = scratch("surface-host");
    let surface = root().join("gpu/surface");
    let own = format!("[package]\nname = \"terminal-view\"\nedition = \"2024\"\n[dependencies]\nexact-gpu-surface = {{ path = {surface:?} }}\n");
    fs::write(app.path().join("Cargo.toml"), own).unwrap();
    fs::create_dir(app.path().join("src")).unwrap();
    fs::write(app.path().join("src/lib.rs"), "use uikit_only::View;\n").unwrap();
    let rows = BTreeMap::from([("terminal".into(), "terminal_view::Terminal".into())]);
    let dirs = BTreeMap::from([("terminal".into(), app.path().to_path_buf())]);
    let manifest = super::world::table_crate(&root(), app.path(), &rows, app.path()).unwrap();
    let lock = manifest.with_file_name("Cargo.lock");
    let out = manifest.parent().unwrap();
    let why = bake(&root(), &rows, &dirs, Some(&lock), "macos", out).unwrap_err();
    assert_eq!(why.to_string(), "terminal_view must also build on this machine, which bakes its shaders. Move device-only dependencies under [target.…dependencies].");
}

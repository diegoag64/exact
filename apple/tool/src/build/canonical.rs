//! The canonical renderer's archive (LLP 1172.023.007): the same object for every app that
//! chooses it, and none for the others. It exports only what `Canonical.h` declares.
use super::*;

/// The switches that the scene's generator reads. The renderer reads the rows of the app's engine,
/// so both are built with the same ones.
const SCENE: [&str; 30] = [
    "access_sets",
    "advisory",
    "apple_backdrop",
    "audio",
    "canvas_field_events",
    "canvas_images",
    "field_decorations",
    "geometry_observers",
    "hatches",
    "host_appkit",
    "hover_look",
    "interest",
    "mac_table",
    "native",
    "no_scene_colours",
    "popover_side",
    "popovers",
    "scene_admission",
    "scroll_clip",
    "scroll_zoom",
    "sdui",
    "shortcuts",
    "slider_limits",
    "suggestions",
    "text_language",
    "text_root",
    "tier2_text",
    "typography",
    "vector_images",
    "vectors",
];

/// The switches of [`SCENE`] in the recipe of the app's engine.
fn scene_flags(recipe: &[String]) -> Vec<String> {
    let engine: Vec<&str> = recipe.iter().flat_map(|arg| arg.split('\'')).collect();
    let flags = SCENE.map(|name| format!("exact_{name}"));
    let chosen = |flag: &String| engine.contains(&flag.as_str());
    let chosen = flags.into_iter().filter(chosen);
    chosen.map(|flag| format!("--cfg={flag}")).collect()
}

/// What a shipped app's object is built with. What draws text, pictures and the page itself is
/// built for speed, and the rest for size.
const RELEASE: [&str; 6] = [
    "lto=\"fat\"",
    "codegen-units=1",
    "opt-level=\"s\"",
    "package.exact-canonical.opt-level=3",
    "package.exact-canonical-text.opt-level=3",
    "package.exact-painted.opt-level=3",
];

/// Builds the object that draws the scenes of `engine` into `out`. Apps of a checkout share the
/// work.
#[cfg(target_os = "macos")]
pub fn canonical_archive(
    engine: &CoreArchivePlan,
    minimum_os: &str,
    release: bool,
    out: &Path,
) -> Result<PathBuf> {
    let manifest = root().join("canonical/apple/Cargo.toml");
    let target = engine.target.as_str();
    let flags = scene_flags(&core_archive_recipe("out", engine, Some("links.rs"))?);
    let mut command = std::process::Command::new("cargo");
    // Cargo skips `lto` for a library that it also builds for Rust, as the crate's manifest asks.
    command.args(["rustc", "--lib", "--crate-type", "staticlib"]);
    command.args(["--release", "--locked", "--target", target]);
    command.args([
        "--message-format=json-render-diagnostics",
        "--manifest-path",
    ]);
    let settings = RELEASE.iter().filter(|_| release);
    let settings = settings.flat_map(|one| ["--config".into(), format!("profile.release.{one}")]);
    let output = command
        .arg(&manifest)
        .args(["--config", "profile.release.panic=\"abort\""])
        .args(settings)
        .env("CARGO_TARGET_DIR", root().join("target/canonical"))
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
        .env(
            match target.contains("-ios") {
                true => "IPHONEOS_DEPLOYMENT_TARGET",
                false => "MACOSX_DEPLOYMENT_TARGET",
            },
            minimum_os,
        )
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo for the canonical renderer: {e}"))?;
    reject_if!(!output.status.success() =>
        "the canonical renderer did not build (Cargo's output is above)");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let archive = core_product::archives(&stdout, "exact_canonical_apple")
        .next()
        .ok_or("Cargo did not report the canonical renderer's archive")?;
    let object = out.join("canonical.o");
    let select = ["-exported_symbol", "_exact_canonical_*", "-force_load"];
    world::prelink(&archive, target, Some(minimum_os), &select, &object)?;
    Ok(object)
}

#[cfg(not(target_os = "macos"))]
pub fn canonical_archive(engine: &CoreArchivePlan, _: &str, _: bool, _: &Path) -> Result<PathBuf> {
    let _ = RELEASE;
    let _ = scene_flags(&core_archive_recipe("out", engine, Some("links.rs"))?);
    Err("the canonical renderer's archive needs a Mac"
        .to_owned()
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switches_are_those_of_the_scenes_generator() {
        let folder = root().join("scene/images/generator");
        let sources = std::fs::read_dir(folder).unwrap().map(|file| {
            let file = file.unwrap().path();
            std::fs::read_to_string(file).unwrap()
        });
        let source = sources.collect::<String>();
        let (_, list) = source.split_once("for cfg in [").unwrap();
        let (list, _) = list.split_once(']').unwrap();
        let mut names: Vec<String> = list.split('"').skip(1).step_by(2).map(Into::into).collect();
        for before in ["CARGO_CFG_EXACT_", "named(\"", "_fields\", \""] {
            names.extend(source.split(before).skip(1).filter_map(|rest| {
                let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
                Some(rest[..end].to_ascii_lowercase())
            }));
        }
        names.retain(|name| !name.is_empty());
        names.sort();
        names.dedup();
        // The generator sets the first itself. The others are of an engine without the standard
        // library and of Android, neither of which this renderer reads.
        let others = [
            "scene_colours",
            "core_no_std",
            "core_product",
            "android_canvas",
        ];
        names.retain(|name| !others.contains(&name.as_str()));
        // Rows with a feature of their own are chosen by its name.
        names.extend(["advisory", "shortcuts"].map(String::from));
        names.sort();
        assert_eq!(names, SCENE);
    }

    #[test]
    fn the_flags_are_the_engines_that_choose_rows() {
        let recipe = ["--config", "build.rustflags=['--cfg','exact_native','--cfg','exact_vectors','--cfg','exact_no_reads']"];
        assert_eq!(
            scene_flags(&recipe.map(String::from)),
            ["--cfg=exact_native", "--cfg=exact_vectors"]
        );
    }
}

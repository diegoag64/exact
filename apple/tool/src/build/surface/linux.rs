//! The library that a Linux window loads for an app's surfaces (LLP 1231.000 D11). Its crate
//! links the same rows as the world table of an Apple app.
use super::super::core_archive::artifacts;
use super::super::world::{linked, Linked};
use super::*;

pub(super) const TARGET: &str = "linux";
const PACKAGE: &str = "exact-surface-library";

/// The target of `bake_surface`, with the validator that the games' bakes use.
pub(super) fn shaders() -> String {
    let tool = std::env::var("EXACT_SPIRV_VAL").unwrap_or_else(|_| "spirv-val".into());
    format!("exact_gpu_bake::Spirv({tool:?})")
}

/// Bakes the shaders of the app's surfaces and links their crates under `out`. Answers the
/// library, and the files of those crates that it was built from.
pub fn library(
    root: &Path,
    app_dir: &Path,
    rows: &Rows,
    given: &Given,
    out: &Path,
) -> Result<(PathBuf, BTreeSet<PathBuf>)> {
    let Linked {
        dirs,
        mut dependencies,
        engine,
        patches,
        lock,
    } = linked(root, app_dir, rows)?;
    let host = path_dependency(&engine.join("game/surface/linux"));
    dependencies.insert("exact-linux-surface".into(), host);
    let mut manifest = toml::toml! {
        [workspace]

        [package]
        name = PACKAGE
        version = "0.1.0"
        edition = "2021"
        publish = false

        [lib]
        path = "lib.rs"
        crate-type = ["cdylib"]

        [profile.release]
        overflow-checks = true
        panic = "unwind"
        codegen-units = 1
        strip = "debuginfo"
    };
    manifest.insert("dependencies".into(), dependencies.into());
    if !patches.is_empty() {
        manifest.insert("patch".into(), patches.into());
    }
    let mut table = String::from("exact_linux_surface::surface_table! {\n");
    for (index, (name, path)) in rows.iter().enumerate() {
        let file = shader_file(index);
        writeln!(table, "    {name:?} => {path} => include_bytes!({file:?}),").unwrap();
    }
    table.push_str("}\n");
    fs::create_dir_all(out)?;
    let out = &out.canonicalize()?;
    let written = toml::to_string(&manifest).map_err(|e| e.to_string())?;
    fs::write(out.join("Cargo.toml"), written)?;
    fs::write(out.join("lib.rs"), table)?;
    if let Some(lock) = lock.as_ref().filter(|_| !out.join("Cargo.lock").exists()) {
        fs::copy(lock, out.join("Cargo.lock"))?;
    }
    bake(root, (rows, given), &dirs, lock.as_deref(), TARGET, out)?;
    let flags = crate::build::world::world_audit::merged_encoded_rustflags(
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        std::env::var("RUSTFLAGS").ok().as_deref(),
        &["--cfg=exact_baked_shaders"],
    );
    let output = cargo(root)?
        .args(["build", "--release"])
        .args([
            "--message-format=json-render-diagnostics",
            "--manifest-path",
        ])
        .arg(out.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", out.join("target"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo to build the app's surfaces: {e}"))?;
    reject_if!(!output.status.success() =>
        "The app's surfaces did not build for Linux. Cargo's output is above.");
    let library = built(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| Failure::Internal("Cargo reported no library of the surfaces".into()))?;
    let inputs = fs::read_to_string(library.with_extension("d"))?;
    let inputs = sources(&inputs).filter(|file| !file.starts_with(out));
    Ok((library, inputs.collect()))
}

/// The library, where Cargo's messages say it wrote it.
fn built(messages: &str) -> Option<PathBuf> {
    let name = PACKAGE.replace('-', "_");
    let file = format!("lib{name}.so");
    artifacts(messages, &name)
        .filter_map(|row| {
            let mut files = row["filenames"]
                .as_array()?
                .iter()
                .filter_map(|f| f.as_str());
            files
                .find(|f| Path::new(f).ends_with(&file))
                .map(PathBuf::from)
        })
        .last()
}

/// The files that Cargo's record of a build lists, where a space in a name has a backslash.
fn sources(record: &str) -> impl Iterator<Item = PathBuf> + '_ {
    let files = record.split_once(": ").map_or("", |(_, files)| files);
    let files = files.trim_end().replace("\\ ", "\0");
    let files: Vec<_> = files.split(' ').map(|f| f.replace('\0', " ")).collect();
    files
        .into_iter()
        .filter(|f| !f.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_record_keeps_a_name_with_a_space_whole() {
        let record = "/out/lib.so: /app/src/lib.rs /my\\ app/bar.wgsl\n";
        let files: Vec<_> = super::sources(record).collect();
        assert_eq!(
            files,
            ["/app/src/lib.rs", "/my app/bar.wgsl"].map(Into::<std::path::PathBuf>::into)
        );
    }
}

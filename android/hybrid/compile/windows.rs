//! The Windows build of the hybrid host. The Android tool supplies the SDK and
//! a private directory, then verifies the resulting code in the signed APK.
use crate::sdk;
use crate::Result;
use std::env::consts::EXE_SUFFIX;
use std::path::{Path, PathBuf};

pub fn check_plain_app(app: &Path) -> Result<()> {
    if app.join("app.ts").try_exists().map_err(|e| e.to_string())? {
        return Err("Windows Android builds do not support TypeScript.".into());
    }
    if crate::parse_app_worlds(app)?.is_some() {
        return Err("Windows Android builds do not support embedded worlds.".into());
    }
    Ok(())
}

pub(crate) const STAGED_HOST: &str = "unstripped/libexact_android.so";

const HOST_JARS: [&str; 2] = ["app-classes.jar", "kotlin-stdlib.jar"];

pub(crate) enum HostCode {
    Dex,
    Jars,
    Kotlin(PathBuf),
}

pub(crate) fn host_code(dir: &Path) -> Result<HostCode> {
    let absent = |name: &str| {
        dir.join(name)
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    // Never fall back to another input when a higher priority set is incomplete.
    if !cfg!(windows) || !absent("dex") {
        return Ok(HostCode::Dex);
    }
    if !absent(HOST_JARS[0]) || !absent(HOST_JARS[1]) || absent("kotlin") {
        return Ok(HostCode::Jars);
    }
    kotlin_lib(&dir.join("kotlin")).map(HostCode::Kotlin)
}

fn kotlin_lib(dir: &Path) -> Result<PathBuf> {
    if !dir.join("ExactActivity.kt").is_file() {
        return Err(format!("Missing ExactActivity.kt in {}.", dir.display()));
    }
    let lib = std::env::var_os("KOTLIN_HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join("lib"))
        .filter(|lib| {
            ["kotlin-compiler.jar", "kotlin-stdlib.jar"]
                .iter()
                .all(|jar| lib.join(jar).is_file())
        })
        .ok_or("Set KOTLIN_HOME to the absolute path of a Kotlin compiler distribution.")?;
    if !sdk::java_home()?
        .join(format!("bin/jar{EXE_SUFFIX}"))
        .is_file()
    {
        return Err("Set JAVA_HOME to a JDK with bin/jar.exe.".into());
    }
    Ok(lib)
}

/// Inspect a trusted stage without invoking any tools or opening an output.
pub fn check_stage(dir: &Path) -> Result<()> {
    let code: &[&str] = match host_code(dir)? {
        HostCode::Dex => &["dex/classes.dex"],
        HostCode::Jars => &HOST_JARS,
        HostCode::Kotlin(_lib) => &[],
    };
    for file in ["unsigned.apk"].iter().chain(code).chain([&STAGED_HOST]) {
        if !dir.join(file).is_file() {
            return Err(format!("Missing {file} in the Android host pack."));
        }
    }
    Ok(())
}

#[cfg(any(windows, test))]
mod compiler {
    use super::*;
    use crate::build::{cargo, io};
    use crate::hybrid_verify::HYBRID_MIN_SDK;
    use crate::sdk::{run, tool_path, Sdk, RUST_TARGET};
    use std::fs;

    /// The native library and the DEX inputs must come from the same host.
    pub(crate) fn prepare(
        sdk: &Sdk,
        stage: Option<&Path>,
        dir: &Path,
        assets: Option<&Path>,
    ) -> Result<Option<[PathBuf; 2]>> {
        let (src, lib) = if let Some(pack) = stage {
            io(
                fs::copy(pack.join(STAGED_HOST), dir.join("host.so")),
                "stage Android library",
            )?;
            let absolute =
                || tool_path(&io(std::path::absolute(pack), "resolve Android host pack")?);
            match host_code(pack)? {
                HostCode::Dex => return Ok(None),
                HostCode::Jars => {
                    let pack = absolute()?;
                    return Ok(Some(HOST_JARS.map(|name| pack.join(name))));
                }
                HostCode::Kotlin(lib) => (absolute()?.join("kotlin"), lib),
            }
        } else {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let src = tool_path(&root.join(KOTLIN))?;
            let lib = kotlin_lib(&src)?;
            let plan = assets
                .ok_or("Missing Android assets")?
                .join("assets/app.plan");
            compile_rust(&root, sdk, dir, &plan)?;
            (src, lib)
        };
        compile_kotlin(sdk, &src, dir, &tool_path(&lib)?).map(Some)
    }

    const KOTLIN: &str = "android/hybrid/app/src/main/java/exact/android";
    const BASE: [&str; 3] = [
        "--cfg=exact_android_canvas",
        "--cfg=exact_native",
        "--cfg=exact_no_scene_colours",
    ];

    fn linker(sdk: &Sdk) -> Result<PathBuf> {
        let clang = sdk
            .clang
            .with_file_name(format!("{RUST_TARGET}{HYBRID_MIN_SDK}-clang"));
        sdk::executable(clang, "install the Android NDK")
    }

    pub(crate) fn check_source(root: &Path, sdk: &Sdk) -> Result<()> {
        linker(sdk)?;
        kotlin_lib(&root.join(KOTLIN)).map(drop)
    }

    fn compile_rust(root: &Path, sdk: &Sdk, dir: &Path, input: &Path) -> Result<()> {
        let clang = linker(sdk)?;
        let step = "prepare Android source inputs";
        let links = dir.join("core-links.rs");
        let map = dir.join("jni.map");
        io(
            fs::write(&map, "{ global: Java_exact_android_Native_*; local: *; };"),
            step,
        )?;
        let target = dir.join("target");
        let command = |op: &str, package: &str| {
            let mut cmd = cargo(root, sdk);
            cmd.args([op, "--frozen", "--profile", "host-dev", "-p", package])
                .arg("--target-dir")
                .arg(&target)
                .env_remove("RUSTFLAGS")
                .env_remove("EXACT_CORE_LINKS");
            cmd
        };
        run(
            command("run", "exact-core-link")
                .env("CARGO_ENCODED_RUSTFLAGS", BASE.join("\x1f"))
                .arg("--")
                .arg(input)
                .arg(&links),
            "generate Android core links",
        )?;
        let script = format!("-Clink-arg=--version-script={}", map.display());
        let mut flags = BASE.to_vec();
        flags.extend([
            "--cfg=exact_core_product",
            "-Cforce-unwind-tables=no",
            "-Clink-arg=-Wl,--gc-sections,--icf=all,--no-eh-frame-hdr",
            "-Clink-arg=-Wl,--pack-dyn-relocs=android+relr,--use-android-relr-tags",
            "-Clink-arg=-Wl,--exclude-libs,ALL,-z,max-page-size=16384,--build-id=sha1",
            "-Clink-arg=-Xlinker",
            &script,
        ]);
        run(
            command("build", "exact-android")
                .args(["--target", RUST_TARGET])
                .args(["--config", "profile.host-dev.strip=false"])
                .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", clang)
                .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
                .env("EXACT_CORE_LINKS", links),
            "compile Android Rust host",
        )?;
        let lib = target
            .join(RUST_TARGET)
            .join("host-dev/libexact_android.so");
        io(fs::rename(lib, dir.join("host.so")), step)
    }

    fn compile_kotlin(sdk: &Sdk, src: &Path, dir: &Path, lib: &Path) -> Result<[PathBuf; 2]> {
        let mut sources = Vec::new();
        let stub = src.join("Tier2HostStub.kt").is_file();
        for entry in io(fs::read_dir(src), "list Kotlin sources")? {
            let file = io(entry, "read Kotlin source")?.path();
            if file.extension().is_some_and(|ext| ext == "kt")
                && !(stub && file.ends_with("Tier2Shaper.kt"))
                && file.is_file()
            {
                sources.push(file);
            }
        }
        sources.sort();
        let runtime = lib.join("kotlin-stdlib.jar");
        let cp = std::env::join_paths([&sdk.jar, &runtime]).map_err(|e| e.to_string())?;
        let compiler = std::env::join_paths([lib.join("*")]).map_err(|e| e.to_string())?;
        let jdk = |tool| sdk.javac.with_file_name(format!("{tool}{EXE_SUFFIX}"));
        run(
            sdk.command(&jdk("java"))
                .current_dir(dir)
                .arg("-cp")
                .arg(compiler)
                .args([
                    "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                    "-jvm-target",
                    "17",
                    "-no-stdlib",
                    "-no-reflect",
                    "-classpath",
                ])
                .arg(cp)
                .args(["-d", "classes"])
                .args(sources),
            "compile Android host Kotlin",
        )?;
        // Match the compile-only facades removed by the hybrid builder before D8.
        let classes = dir.join("classes/exact/android");
        let omit = |name: &str| -> Result<()> {
            let file = classes.join(format!("{name}.class"));
            if file.is_file() {
                io(fs::remove_file(file), "remove Kotlin stub")?;
            }
            Ok(())
        };
        for stub in [
            "ImageEvents",
            "images/ImageResults",
            "Settings",
            "ScrollSnap",
            "orientation/ScreenActivity",
            "power/WakeActivity",
            "OpenUrl",
            "ExactGradients",
            "ExactPickerHost",
            "FieldCommands",
            "SceneOverflow",
            "ListReveals",
            "Placement",
            "ExactLocalCalls",
            "ExactWallClock",
            "ExactPage",
            "ExactNativeViewHost",
            "GrowingField",
        ] {
            omit(&format!("{stub}StubKt"))?;
        }
        if src.join("PlacementStub.kt").is_file() {
            omit("PlacementStub")?;
            omit("PlacementNative")?;
        }
        if src.join("FieldCommandsStub.kt").is_file() && src.join("ListRevealsStub.kt").is_file() {
            omit("SceneCommandsKt")?;
        }
        run(
            sdk.command(&jdk("jar")).current_dir(dir).args([
                "cf",
                "app-classes.jar",
                "-C",
                "classes",
                ".",
            ]),
            "archive Android host classes",
        )?;
        Ok(["app-classes.jar".into(), runtime])
    }
}
#[cfg(any(windows, test))]
pub(crate) use compiler::{check_source, prepare};

//! Build the hybrid ARM64 library and its core links in the APK staging directory.
use crate::build::{cargo, io};
use crate::hybrid_verify::HYBRID_MIN_SDK;
use crate::sdk::{self, run, Sdk, RUST_TARGET};
use crate::Result;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const KOTLIN: &str = "android/hybrid/app/src/main/java/exact/android";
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
    crate::kotlin_lib(&root.join(KOTLIN)).map(drop)
}

pub(crate) fn compile_rust(root: &Path, sdk: &Sdk, dir: &Path, input: &Path) -> Result<()> {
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

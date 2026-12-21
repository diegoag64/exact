use super::*;
use crate::build::cargo;
use crate::sdk::RUST_TARGET;

const KOTLIN: &str = "android/hybrid/app/src/main/java/exact/android";
const BASE: [&str; 3] = [
    "--cfg=exact_android_canvas",
    "--cfg=exact_native",
    "--cfg=exact_no_scene_colours",
];

fn linker(sdk: &Sdk) -> PathBuf {
    sdk.clang
        .with_file_name(format!("{RUST_TARGET}{HYBRID_MIN_SDK}-clang.cmd"))
}

pub(crate) fn check(root: &Path, sdk: &Sdk) -> Result<()> {
    if !linker(sdk).is_file() {
        return Err(format!(
            "Missing {}. Install the Android NDK.",
            linker(sdk).display()
        ));
    }
    crate::kotlin_lib(&root.join(KOTLIN))?;
    Ok(())
}

pub(super) fn compile(dir: &Path, plan: &Plan) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sdk = &Sdk::for_verification(Some(&root))?;
    check(&root, sdk)?;
    let step = "prepare Android source inputs";
    let images = exact_core_link::plan_uses_images(plan);
    let mut flags = BASE.to_vec();
    if images {
        flags.extend(["--cfg=exact_typography", "--cfg=exact_canvas_images"]);
    }
    let input = dir.join("app.plan");
    let links = dir.join("core-links.rs");
    let map = dir.join("jni.map");
    io(fs::write(&input, plan.encode()), step)?;
    io(
        fs::write(&map, "{ global: Java_exact_android_Native_*; local: *; };"),
        step,
    )?;
    let target = dir.join("target");
    let command = |op: &str, package: &str| {
        let mut cmd = cargo(&root, sdk);
        cmd.args([
            op,
            "--locked",
            "--offline",
            "--profile",
            "host-dev",
            "-p",
            package,
        ])
        .arg("--target-dir")
        .arg(&target)
        .env_remove("RUSTFLAGS")
        .env_remove("EXACT_CORE_LINKS");
        cmd
    };
    run(
        command("run", "exact-core-link")
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .arg("--")
            .arg(input)
            .arg(&links)
            .args(images.then_some("--images")),
        "generate Android core links",
    )?;
    flags.extend([
        "--cfg=exact_core_product",
        "-Cforce-unwind-tables=no",
        "-Clink-arg=-Wl,--gc-sections",
        "-Clink-arg=-Wl,--icf=all",
        "-Clink-arg=-Wl,--no-eh-frame-hdr",
        "-Clink-arg=-Wl,--pack-dyn-relocs=android+relr",
        "-Clink-arg=-Wl,--use-android-relr-tags",
        "-Clink-arg=-Wl,--exclude-libs,ALL",
        "-Clink-arg=-Wl,-z,max-page-size=16384",
        "-Clink-arg=-Wl,--build-id=sha1",
        "-Clink-arg=-Xlinker",
    ]);
    let script = format!("-Clink-arg=--version-script={}", map.display());
    flags.push(&script);
    run(
        command("build", "exact-android")
            .args([
                "--target",
                RUST_TARGET,
                "--config",
                "profile.host-dev.strip=false",
            ])
            .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", linker(sdk))
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .env("EXACT_CORE_LINKS", links),
        "compile Android Rust host",
    )?;
    let lib = target
        .join(RUST_TARGET)
        .join("host-dev/libexact_android.so");
    io(fs::create_dir(dir.join("unstripped")), step)?;
    io(fs::rename(lib, dir.join(crate::STAGED_HOST)), step)
}

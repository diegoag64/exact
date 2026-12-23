//! Source-only Windows development package (LLP 1197 D6).
use super::*;
use std::{fs, process::Command};

pub(super) fn input(root: &Path, app: &Path) -> Result<Vec<u8>, String> {
    let hello = root.join("apps/hello").canonicalize().ok();
    if !root.join("host/windows/hello.rs").is_file()
        || hello.is_none()
        || hello != app.canonicalize().ok()
    {
        return Err("Run this source build in apps/hello. For a loose plan use exact-windows app.plan. See host/windows/README.md.".into());
    }
    let manifest: serde_json::Value =
        read_json(&app.join("app.json")).map_err(|e| format!("app.json: {e}"))?;
    if manifest["app"]["id"] != "com.exact.hello"
        || manifest["app"]["name"] != "Hello"
        || manifest.get("grants").is_some()
        || manifest.pointer("/host/windows").is_some()
        || manifest.pointer("/deploy/store/windows").is_some()
        || manifest["start_url"] != "/"
        || app.join("app.ts").exists()
    {
        return Err("Use the plain Hello app.json without a Windows store or TypeScript.".into());
    }
    let entry = app.join("app.contract");
    let source = fs::read_to_string(&entry).map_err(|e| format!("app.contract: {e}"))?;
    // Refuse what `contract build --target windows` refuses. The host compiles the source alone.
    contract::compile_path_ported_for_target(&entry, "windows").map_err(|e| e[0].to_string())?;
    contract::compile(&source)
        .map(|p| p.encode())
        .map_err(|e| format!("app.contract:{e}"))
}

pub(super) fn build(request: &Request, profile: DistributionProfile) -> Outcome {
    let release = request.flag("release");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut blockers = Vec::new();
    if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
        blockers
            .push("Installed toolchains have no Windows packager. Use a source checkout.".into());
    }
    if release {
        blockers.push("Windows release packaging and signing are unavailable. Omit --release for a local Hello build.".to_owned());
    }
    let plan = if blockers.is_empty() {
        input(&root, &request.cwd)
            .map_err(|e| blockers.push(e))
            .ok()
    } else {
        None
    };
    let mode = plan_host(ReleasePlatform::Windows, None, None)
        .map_err(|e| blockers.push(e.reason))
        .ok();
    let mut outcome = Outcome::new(
        json!({
            "target":"windows", "profile":profile.as_str(), "release":release,
            "permits_native_code_ota":false, "build_mode":mode,
            "privacy_manifest":null, "symbol_archive":null, "signed":false,
            "distributable":false, "blockers":blockers,
            "plan_digest":plan.as_deref().map(exact_toolchain::digest),
        }),
        "Windows Hello development build (unsigned).",
    );
    let finding = |message| Diagnostic::new(ids::BUILD_PRODUCER_UNAVAILABLE, message);
    if request.flag("plan") {
        outcome.result["state"] = if blockers.is_empty() {
            json!("prepared")
        } else {
            outcome.text = format!("build windows --plan blocked. {}", blockers.join(" "));
            json!("blocked")
        };
        return outcome;
    }
    let Some(plan) = plan.filter(|_| blockers.is_empty()) else {
        return package_refusal("windows", profile, release, finding(blockers.join(" ")));
    };
    let out = request
        .cwd
        .join(request.string("out").unwrap_or(".exact/build/windows"));
    match package(&root, &request.cwd, &out, &plan) {
        Ok(artifact) => {
            outcome.text = format!("Unsigned Windows development app: {}", artifact.path);
            outcome.result["bundle"] = json!(artifact.path);
            outcome.artifacts.push(artifact);
            outcome
        }
        Err(e) => Outcome::refused(vec![finding(e)
            .lost("No new Windows executable was published.")
            .fix(Fix::command(
                "Rebuild after correcting the error",
                Applicability::None,
                request.argv.clone(),
            ))]),
    }
}

pub(crate) fn checkout() -> Result<PathBuf, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if !cfg!(all(windows, target_arch = "x86_64", target_env = "msvc")) {
        return Err("Use a source build of exact on Windows x64 with MSVC.".into());
    }
    if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some()
        || !root.join("host/windows/Cargo.toml").is_file()
    {
        return Err("Use exact built from a Windows source checkout.".into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in ["cargo.exe", "rustc.exe"] {
        if !std::env::split_paths(&path).any(|dir| dir.join(tool).is_file()) {
            return Err(format!("Install Rust for x64 MSVC and put {tool} on PATH."));
        }
    }
    Ok(root)
}

pub(crate) fn compile_host(
    root: &Path,
    bin: &str,
    features: &str,
    extra: &[&str],
) -> Result<PathBuf, String> {
    let build = Command::new("cargo")
        .current_dir(root)
        .args([
            "rustc",
            "--locked",
            "--offline",
            "-p",
            "exact-windows",
            "--features",
            features,
            "--bin",
            bin,
            "--message-format=json-render-diagnostics",
        ])
        .args(extra)
        .output()
        .map_err(|e| format!("Cannot start Cargo: {e}"))?;
    if !build.status.success() {
        return Err(format!(
            "Cannot build {bin} offline. Check MSVC and run cargo fetch --locked in the checkout: {}",
            String::from_utf8_lossy(&build.stderr)
        ));
    }
    build
        .stdout
        .split(|&b| b == b'\n')
        .find_map(|line| {
            let row: serde_json::Value = serde_json::from_slice(line).ok()?;
            if row["reason"] != "compiler-artifact" || row["target"]["name"] != bin {
                return None;
            }
            row["executable"].as_str().map(PathBuf::from)
        })
        .ok_or_else(|| format!("Cargo did not report {bin}."))
}

fn package(root: &Path, app: &Path, out: &Path, plan: &[u8]) -> Result<exact_op::Artifact, String> {
    let exe = compile_host(
        root,
        "exact-hello",
        "hello",
        &[
            "--",
            // Keep VC support local and use the system Universal CRT (LLP 1197 D6).
            "-Ctarget-feature=+crt-static",
            "-Clink-arg=/NODEFAULTLIB:libucrt.lib",
            "-Clink-arg=/DEFAULTLIB:ucrt.lib",
        ],
    )?;
    let bytes = fs::read(exe).map_err(|e| format!("Cannot read Hello: {e}"))?;
    let stage = tempfile::tempdir().map_err(|e| e.to_string())?;
    let candidate = stage.path().join("Hello.exe");
    fs::write(&candidate, &bytes).map_err(|e| e.to_string())?;
    let check = Command::new(&candidate)
        .arg("--verify")
        .current_dir(stage.path())
        .output()
        .map_err(|e| format!("Cannot run Hello: {e}"))?;
    let admitted = verified_plan(check)?;
    if input(root, app)? != plan {
        return Err("app.contract changed while building Hello. Rebuild it.".into());
    }
    publish_exe(out, &bytes, plan, &admitted)
        .map_err(|e| format!("Cannot publish Hello.exe in {}: {e}", out.display()))
}

pub(super) fn verified_plan(check: std::process::Output) -> Result<Vec<u8>, String> {
    if !check.status.success() {
        let diagnostic = String::from_utf8_lossy(&check.stderr);
        let reason = diagnostic.trim();
        return Err(if reason.is_empty() {
            format!("Hello could not load its embedded plan ({}).", check.status)
        } else {
            format!("Hello rejected app.contract: {reason}")
        });
    }
    Ok(check.stdout)
}

pub(super) fn publish_exe(
    out: &Path,
    bytes: &[u8],
    expected: &[u8],
    admitted: &[u8],
) -> std::io::Result<exact_op::Artifact> {
    if admitted != expected {
        return Err(std::io::Error::other(
            "The embedded plan does not match app.contract",
        ));
    }
    fs::create_dir_all(out)?;
    let dest = out.join("Hello.exe");
    if dest.is_symlink() {
        return Err(std::io::Error::other("Refusing a linked Hello.exe"));
    }
    let mut file = tempfile::NamedTempFile::new_in(out)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    if fs::read(file.path())? != bytes {
        return Err(std::io::Error::other(
            "Windows package changed during staging",
        ));
    }
    file.persist(&dest)?;
    Ok(exact_op::Artifact {
        path: dest.display().to_string(),
        revision: exact_toolchain::digest(bytes),
        bytes: bytes.len() as u64,
    })
}

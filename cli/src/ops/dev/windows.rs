//! Windows loose-plan preview from a source checkout (LLP 1197 D1).
use super::*;

pub(crate) fn checkout() -> Result<PathBuf, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    if !cfg!(all(windows, target_arch = "x86_64", target_env = "msvc")) {
        return Err("Run exact dev windows on Windows x64 with MSVC.".into());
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

pub(super) fn run(r: &Request) -> Outcome {
    match develop(r) {
        Ok(n) => Outcome::new(
            json!({"host":"windows","url":null,"rebuilds":n,"simulator":null,"interactive":false}),
            format!("Windows preview completed {n} build(s)"),
        ),
        Err(e) => Outcome::refused(vec![refused(e, None)]),
    }
}

fn develop(r: &Request) -> Result<u64, String> {
    if r.flag("lan") || r.flag("pick") || r.integer("port").is_some() || r.string("sim").is_some() {
        return Err("Omit --lan, --port, --pick and --sim for the Windows preview.".into());
    }
    let root = checkout()?;
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut inputs = InputWatch::new(&r.cwd);
    let mut session = contract::CompileSession::new();
    let mut compile = |watch: &mut InputWatch| {
        if r.cwd.join("app.ts").exists() {
            return Err("Use a dedicated Windows host for app.ts.".to_owned());
        }
        let (result, paths) = session.observe_source_paths(|cx| {
            cx.compile_path_ported_for_target(&r.cwd.join("app.contract"), "windows")
        });
        watch.observe(SourceTarget::Native, paths, result.is_ok());
        match result.map_err(|errors| contract::format_compile_errors(&errors))? {
            contract::PortCompiled::Ordinary(plan, _) => Ok(plan.encode()),
            contract::PortCompiled::Collection(_) => {
                Err("Use a dedicated Windows host for collections.".into())
            }
        }
    };
    let mut current = compile(&mut inputs)?;
    let exe = super::super::release::windows::compile_host(
        &root,
        "exact-windows",
        "directwrite,fields,web-pictures",
        &[],
    )?;
    let check = |plan: &[u8], generation: u64| {
        let file = scratch.path().join(format!("{}.plan", generation % 2));
        fs::write(&file, plan).map_err(|e| e.to_string())?;
        let out = Command::new(&exe)
            .arg("--check")
            .arg(&file)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!(
                "Windows refused app.contract ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(file)
    };
    let file = check(&current, 0)?;
    if r.flag("once") {
        return Ok(1);
    }
    let launch = |file: &Path| {
        Command::new(&exe)
            .arg(&file)
            .current_dir(&r.cwd)
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())
    };
    let mut child = launch(&file)?;
    let mut count = 1;
    let mut previous = None;
    loop {
        thread::sleep(Duration::from_millis(180));
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return if status.success() {
                Ok(count)
            } else {
                Err(format!("Windows preview exited {status}"))
            };
        }
        inputs.rebuild(false, |watch| {
            let mut reload = || -> Result<(), String> {
                let next = compile(watch)?;
                if next == current {
                    return Ok(());
                }
                let file = check(&next, count)?;
                if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                    return Ok(());
                }
                let replacement = launch(&file)?;
                let _ = child.kill();
                let _ = child.wait();
                child = replacement;
                current = next;
                count += 1;
                Ok(())
            };
            report(&mut previous, reload().err(), |e| eprintln!("{e}"));
        });
    }
}

// A redirected diagnostic can itself be a watched file.
fn report(previous: &mut Option<String>, error: Option<String>, emit: impl FnOnce(&str)) {
    if error != *previous {
        if let Some(message) = &error {
            emit(message);
        }
        *previous = error;
    }
}

#[cfg(test)]
mod tests;

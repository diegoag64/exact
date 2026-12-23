//! Windows loose-plan preview from a source checkout (LLP 1197 D1).
use super::super::release::windows::{checkout, compile_host};
use super::*;

pub(super) fn run(r: &Request) -> Outcome {
    match develop(r) {
        Ok(n) => Outcome::new(
            json!({"host":"windows","url":null,"rebuilds":n,"simulator":null,"interactive":false}),
            format!("Windows preview completed {n} build(s)"),
        ),
        Err(e) => Outcome::refused(vec![refused(e, None)]),
    }
}

fn compiler(app: &Path) -> impl FnMut(&mut InputWatch) -> Result<Vec<u8>, String> + '_ {
    let mut session = contract::CompileSession::new();
    move |watch| {
        if app.join("app.ts").exists() {
            return Err("Use a dedicated Windows host for app.ts.".to_owned());
        }
        let (result, paths) = session.observe_source_paths(|cx| {
            cx.compile_path_ported_for_target(&app.join("app.contract"), "windows")
        });
        watch.observe(SourceTarget::Native, paths, result.is_ok());
        match result.map_err(|errors| contract::format_compile_errors(&errors))? {
            contract::PortCompiled::Ordinary(plan, _) => Ok(plan.encode()),
            contract::PortCompiled::Collection(_) => {
                Err("Use a dedicated Windows host for collections.".into())
            }
        }
    }
}

fn reload(
    current: &mut Vec<u8>,
    candidate: Result<Vec<u8>, String>,
    replace: impl FnOnce(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let next = candidate?;
    if next != *current {
        replace(&next)?;
        *current = next;
    }
    Ok(())
}

struct Window(Child);

impl Window {
    fn closed(&mut self) -> Result<Option<ExitStatus>, String> {
        self.0.try_wait().map_err(|e| e.to_string())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Build after each edit. Once the window closes, report no build and start no other.
fn pass(
    inputs: &mut InputWatch,
    window: &mut Window,
    mut build: impl FnMut(&mut InputWatch, &mut Window) -> Result<(), String>,
    mut report: impl FnMut(Option<String>),
) -> Result<Option<ExitStatus>, String> {
    let mut end = window.closed().transpose();
    inputs.rebuild(false, |watch| {
        if end.is_none() {
            let result = build(watch, window);
            end = window.closed().transpose();
            if end.is_none() {
                report(result.err());
            }
        }
    });
    end.transpose()
}

fn develop(r: &Request) -> Result<u64, String> {
    if r.flag("lan") || r.flag("pick") || r.integer("port").is_some() || r.string("sim").is_some() {
        return Err("Omit --lan, --port, --pick and --sim for the Windows preview.".into());
    }
    let root = checkout()?;
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut inputs = InputWatch::new(&r.cwd);
    let mut compile = compiler(&r.cwd);
    let mut current = compile(&mut inputs)?;
    let exe = compile_host(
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
            .arg(file)
            .current_dir(&r.cwd)
            .stdout(Stdio::null())
            .spawn()
            .map(Window)
            .map_err(|e| e.to_string())
    };
    let mut window = launch(&file)?;
    let mut count = 1;
    let mut previous = None;
    loop {
        thread::sleep(Duration::from_millis(180));
        let build = |watch: &mut InputWatch, window: &mut Window| {
            reload(&mut current, compile(watch), |next| {
                let file = check(next, count)?;
                if window.closed()?.is_none() {
                    *window = launch(&file)?;
                    count += 1;
                }
                Ok(())
            })
        };
        let report = |error| report(&mut previous, error, |e| eprintln!("{e}"));
        if let Some(status) = pass(&mut inputs, &mut window, build, report)? {
            return if status.success() {
                Ok(count)
            } else {
                Err(format!("Windows preview exited {status}"))
            };
        }
    }
}

// A redirected diagnostic can itself be a watched file.
fn report(previous: &mut Option<String>, error: Option<String>, emit: impl FnOnce(&str)) {
    if error != *previous {
        emit(error.as_deref().unwrap_or("Windows preview is up to date."));
        *previous = error;
    }
}

#[cfg(test)]
mod tests;

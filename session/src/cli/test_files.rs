//! `exact test`: the files that a command names, each reported by itself. Files of one app
//! share its build, or its published page.
use super::*;
use crate::test_driver::{self, messages, SuitePlan, TestResult};
use crate::Carrying;
use contract_syntax::TestDecl;
use std::collections::{BTreeMap, BTreeSet};

const ENDING: &str = ".test.contract";

/// The files to run, each once. A folder stands for every test file below it, in name
/// order, and is refused if it has none.
fn named(request: &Request) -> Vec<(PathBuf, Result<(), Diagnostic>)> {
    let Some(first) = &request.target else {
        return vec![("app.test.contract".into(), Ok(()))];
    };
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for target in std::iter::once(first).chain(&request.more) {
        let mut found = Vec::new();
        let refusal = if !request.cwd.join(target).is_dir() {
            found.push(target.into());
            None
        } else if let Err(error) = below(&request.cwd, target.into(), &mut found) {
            Some(error.to_string())
        } else {
            let empty = || format!("no file in this folder ends in {ENDING}");
            found.is_empty().then(empty)
        };
        found.sort();
        for file in found {
            let path = request.cwd.join(&file);
            if seen.insert(path.canonicalize().unwrap_or(path)) {
                files.push((file, Ok(())));
            }
        }
        if let Some(why) = refusal {
            files.push((target.into(), Err(refused(Path::new(target), &why))));
        }
    }
    files
}

/// Hidden folders and installed packages hold no tests of the app.
fn below(cwd: &Path, folder: PathBuf, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(cwd.join(&folder))? {
        let entry = entry?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.starts_with('.') || text == "node_modules" {
            continue;
        }
        if entry.file_type()?.is_dir() {
            below(cwd, folder.join(&name), found)?;
        } else if text.ends_with(ENDING) {
            found.push(folder.join(&name));
        }
    }
    Ok(())
}

struct TestFile {
    /// The path as the command names it.
    name: PathBuf,
    text: String,
    tests: Vec<TestDecl>,
    /// The app's folder, or this file if it declares the component under test.
    app: PathBuf,
    component: Option<String>,
    fixtures: PathBuf,
}

impl TestFile {
    // The file is read and classified before any app is looked for, so a
    // named file that is missing, does not parse or has a root that takes
    // props is refused for itself, app or none. A file that declares a
    // component is run standalone: its first component is the root, and
    // the session compiles the file itself.
    fn read(request: &Request, name: PathBuf) -> Result<Self, Diagnostic> {
        let path = request.cwd.join(&name);
        let text = std::fs::read_to_string(&path).map_err(|e| refused(&name, &e.to_string()));
        let component = match &text {
            Ok(text) => contract::standalone_root(text).map_err(|error| match error.pass {
                "syntax" => test_driver::syntax_finding(&name, text, &error),
                _ => refused(&name, &error.to_string()),
            })?,
            Err(why) if request.target.is_some() => return Err(why.clone()),
            Err(_) => None,
        };
        let fixtures = path.parent().unwrap_or(&request.cwd).to_owned();
        let holds_app = |folder: &&Path| folder.join("app.contract").is_file();
        let app = match &component {
            Some(_) => path.clone(),
            None if holds_app(&fixtures.as_path()) => fixtures.clone(),
            None => app(request).or_else(|mut missing| {
                if request.target.is_none() {
                    return Err(missing);
                }
                let nearest = fixtures.ancestors().find(holds_app);
                missing.message =
                    format!("{}: no app.contract here or above the file", name.display());
                nearest.map(Path::to_owned).ok_or(missing)
            })?,
        };
        let text = text?;
        let tests = contract::app_tests(&text, &test_driver::entry(&app))
            .map_err(|why| refused(&name, &why.to_string()))?;
        if tests.is_empty() {
            return Err(refused(&name, "declare at least one test"));
        }
        Ok(Self {
            name,
            text,
            tests,
            app,
            component,
            fixtures,
        })
    }

    fn admit(&self, plan: Option<&exact_plan::Plan>) -> Result<(), Diagnostic> {
        if let (Some(component), Some(plan)) = (&self.component, plan) {
            test_driver::standalone(component, plan).map_err(|why| refused(&self.name, &why))?;
        }
        test_driver::check_calls(&self.tests, &self.app, MODE, plan)
            .map_err(|why| refused(&self.name, &why))
    }
}

const MODE: test_driver::CompileMode = test_driver::CompileMode::Authored;

fn refused(file: &Path, why: &str) -> Diagnostic {
    explained(ids::SESSION_REFUSED, format!("{}: {why}", file.display()))
}

/// The builds of the apps under test. `None` for an app that does not compile.
struct Builds {
    builder: Option<AppBuilder>,
    /// Whether more than one session may open a build.
    shared: bool,
    apps: BTreeMap<PathBuf, Option<(Carrying, SuitePlan<'static>)>>,
}

impl Builds {
    fn of(
        &mut self,
        cwd: &Path,
        file: &TestFile,
        findings: &mut Vec<Diagnostic>,
    ) -> Result<Option<&(Carrying, SuitePlan<'static>)>, Diagnostic> {
        if let Some(built) = self.apps.get(&file.app) {
            if let Some((_, suite)) = built {
                file.admit(suite.shared_plan())?;
            }
        } else {
            let mut admitted = Ok(());
            let built = match crate::startup::suite_source(&file.app, MODE) {
                Err(error) if file.component.is_some() => {
                    return Err(refused(&file.name, &error.to_string()))
                }
                Err(error) => {
                    findings.push(compile_finding(cwd, &file.app, error));
                    None
                }
                Ok(compiled) => {
                    admitted = file.admit(Some(test_driver::test_plan(&compiled)));
                    let suite = SuitePlan::new(compiled, self.shared, self.builder)
                        .with_offline_images(offline_images());
                    Some((crate::built_carrier(), suite))
                }
            };
            self.apps.insert(file.app.clone(), built);
            admitted?;
        }
        Ok(self.apps[&file.app].as_ref())
    }
}

fn compile_finding(cwd: &Path, app: &Path, error: contract::CompileError) -> Diagnostic {
    let entry = crate::test_driver::entry(app);
    let file = error.file.as_deref().unwrap_or(&entry);
    let relative = file
        .strip_prefix(cwd)
        .ok()
        .or_else(|| file.strip_prefix(cwd.canonicalize().ok()?).ok())
        .unwrap_or(file);
    let fix = Fix::command("Check the app", Applicability::None, ["exact", "check"]);
    let message = format!("[{}] {}", error.id, error.message);
    let mut finding = record(ids::SESSION_REFUSED, message, fix);
    if let Ok(text) = std::fs::read_to_string(file) {
        finding.range =
            contract::edits::diagnostic_ranges(relative.display().to_string(), &text)(error.span);
    }
    finding
}

#[derive(Default)]
struct Count {
    tests: usize,
    failed: usize,
    unknown: usize,
}

impl Count {
    fn add(&mut self, other: &Self) {
        self.tests += other.tests;
        self.failed += other.failed;
        self.unknown += other.unknown;
    }

    fn summary(&self) -> String {
        let mut text = format!("{} tests, {} failed", self.tests, self.failed);
        if self.unknown > 0 {
            text.push_str(&format!(", {} unknown", self.unknown));
        }
        text
    }
}

type Ran = (TestResult, Vec<String>);

/// Runs the files of each app on one published page.
fn browsed(publish: &web_test::Publish, files: &[&TestFile]) -> Vec<Vec<Ran>> {
    let mut ran: Vec<_> = files.iter().map(|_| Vec::new()).collect();
    for (first, file) in files.iter().enumerate() {
        if files[..first].iter().any(|before| before.app == file.app) {
            continue;
        }
        let members = (first..files.len()).filter(|&at| files[at].app == file.app);
        let cases = members.clone().flat_map(|at| {
            let file = files[at];
            file.tests.iter().map(|test| web_test::Case {
                root: &file.fixtures,
                source: &file.text,
                test,
            })
        });
        let mut results = web_test::run(publish, &file.app, &cases.collect::<Vec<_>>());
        for at in members {
            ran[at] = results.by_ref().take(files[at].tests.len()).collect();
        }
    }
    ran
}

pub(super) fn run_tests(
    request: &Request,
    build: Option<AppBuilder>,
    web: Option<&web_test::Publish>,
) -> Outcome {
    let read = |(name, listed): (PathBuf, Result<(), Diagnostic>)| {
        let file = listed.and_then(|()| TestFile::read(request, name.clone()));
        (name, file)
    };
    let files: Vec<_> = named(request).into_iter().map(read).collect();
    let read: Vec<_> = files.iter().filter_map(|(_, f)| f.as_ref().ok()).collect();
    let mut browser = web.map(|publish| browsed(publish, &read).into_iter());
    let mut tests = read.iter().flat_map(|file| &file.tests);
    let mut builds = Builds {
        builder: build,
        shared: tests.clone().count() > 1 || tests.any(test_driver::reloads),
        apps: BTreeMap::new(),
    };
    let mut rows = Vec::new();
    let mut findings = Vec::new();
    let mut all = Count::default();
    let mut lines = Vec::new();
    for (name, file) in files {
        let ran = file.and_then(|file| {
            let ran = browser.as_mut().and_then(Iterator::next);
            let needs_host = |test| test_driver::host_requirement_at(test).is_some();
            let build = match ran.is_some() || file.tests.iter().all(needs_host) {
                true => None,
                false => builds.of(&request.cwd, &file, &mut findings)?,
            };
            Ok(report(&file, build, ran, &mut rows, &mut findings))
        });
        let count = ran.map_err(|refusal| findings.push(refusal)).ok();
        count.iter().for_each(|count| all.add(count));
        lines.push((name, count));
    }
    if rows.is_empty() {
        return Outcome::refused(findings);
    }
    let mut result = Outcome::new(json!({ "tests": rows }), summary(&lines, &all));
    if lines.len() > 1 {
        let nothing = |finding: &&mut Diagnostic| finding.lost.as_deref() == Some("Nothing ran.");
        for finding in findings.iter_mut().filter(nothing) {
            finding.lost = Some("Its tests did not run.".into());
        }
    }
    result.findings = findings;
    result
}

/// The sum, after one line for each file when there are several.
fn summary(lines: &[(PathBuf, Option<Count>)], all: &Count) -> String {
    if lines.len() == 1 {
        return all.summary();
    }
    let mut text = String::new();
    for (name, count) in lines {
        let count = count.as_ref().map(Count::summary);
        let count = count.as_deref().unwrap_or("did not run");
        text.push_str(&format!("{}: {count}\n", name.display()));
    }
    text.push_str(&all.summary());
    match lines.iter().filter(|(_, count)| count.is_none()).count() {
        0 => {}
        unread => text.push_str(&format!(", {unread} of {} files did not run", lines.len())),
    }
    text
}

fn report(
    file: &TestFile,
    hostless: Option<&(Carrying, SuitePlan<'static>)>,
    browser: Option<Vec<Ran>>,
    rows: &mut Vec<Value>,
    findings: &mut Vec<Diagnostic>,
) -> Count {
    let name = file.name.display().to_string();
    let mut range = contract::edits::diagnostic_ranges(name.clone(), &file.text);
    let mut count = Count::default();
    let mut unusable = BTreeSet::new();
    let mut browser = browser.map(Vec::into_iter);
    for test in &file.tests {
        let explain = |id, why: &str| explained(id, format!("{}: {why}", test.name));
        let mut inputs = Vec::new();
        let (mut result, mut said) = (TestResult::default(), vec![]);
        if let Some(rows) = &mut browser {
            (result, inputs) = rows.next().expect("one browser result per test");
            if let Some((span, why)) = &mut result.unknown {
                *why = format!("{name}:{span}: {why}");
            }
        } else if let Some(reason) = test_driver::host_requirement_at(test) {
            result.unknown = Some(reason);
        } else if let Some((carrying, suite)) = hostless {
            let cases = test_driver::TestApp {
                path: &file.app,
                fixtures: &file.fixtures,
                carrying,
                suite: Some(suite),
            };
            match cases.authored(test) {
                Ok(ran) => (result, said) = ran,
                Err(failure) => result.failures.push(failure),
            }
        }
        let mut asides = said.clone();
        // No step fails when the app cannot use a reply, so say it beside the test.
        for cause in result.watch.unusable {
            if unusable.insert(cause.clone()) {
                asides.push(format!("the app could not use a reply: {cause}"));
            }
        }
        inputs.extend(result.turns.into_iter().map(|turn| turn.input.to_string()));
        let hits: Vec<_> = result
            .hits
            .into_iter()
            .map(|hit| json!({"ticket": hit.work.capability.ticket, "reply": hit.reply}))
            .collect();
        result.failures.append(&mut result.assertions);
        // What the session's end said that fails nothing: beside the test's row, and a
        // warning.
        for sentence in &asides {
            let mut finding = explain(ids::SESSION_REFUSED, sentence);
            finding.severity = exact_diag::Severity::Warning;
            findings.push(finding);
        }
        // A launch preference can fail at the initial checkpoint, before any input.
        let end = result.checkpoint.as_deref().filter(|_| !inputs.is_empty());
        let trace = |checkpoint| format!("{} -> checkpoint {checkpoint}", inputs.join("; "));
        for (index, (span, why)) in result.failures.iter().enumerate() {
            let mut finding = explain(ids::VERIFY_FALSE, why);
            finding.range = range(*span);
            if let Some(checkpoint) = end {
                finding = finding.lost("The test failed.");
                if index == 0 {
                    finding = finding.actual(trace(checkpoint));
                }
            }
            findings.push(finding);
        }
        let failures = messages(result.failures);
        let mut row = json!({
            "file": name, "name": test.name, "failures": failures, "injected": hits,
            "carrier_asks": result.carrier_asks, "inputs": inputs, "checkpoint": result.checkpoint,
        });
        if !result.held_sends.is_empty() {
            row["held_sends"] = json!(result.held_sends);
        }
        if let Some((span, reason)) = result.unknown {
            count.unknown += 1;
            let mut finding = explain(ids::VERIFY_INCOMPLETE, &reason);
            if let Some(checkpoint) = end {
                finding = finding.lost("The test did not finish.");
                if failures.is_empty() {
                    finding = finding.actual(trace(checkpoint));
                }
            } else if !inputs.is_empty() {
                finding = finding.lost("The browser test did not finish.");
            }
            finding.range = range(span);
            findings.push(finding);
            row["unknown"] = json!(reason);
        } else if browser.is_none() && hostless.is_none() {
            count.unknown += 1;
            row["unknown"] = json!("The app did not compile.");
        } else if !failures.is_empty() {
            count.failed += 1;
        }
        if !said.is_empty() {
            row["closed"] = json!(said);
        }
        rows.push(row);
    }
    count.tests = file.tests.len();
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "component App\n  view\n    text \"Hello\" testId=\"title\"\n";
    const GOOD: &str = "test \"greets\"\n  expect text \"title\" == \"Hello\"\n";
    const TWO: &str = "test \"greets\"\n  expect text \"title\" == \"Hello\"\n\
        test \"parts\"\n  expect text \"title\" == \"Bye\"\n";

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn request(cwd: &Path, targets: &[&str]) -> Request {
        let mut targets = targets.iter().map(|target| target.to_string());
        Request {
            verb: "test",
            host: None,
            target: targets.next(),
            more: targets.collect(),
            flags: Default::default(),
            args: Default::default(),
            argv: vec![],
            cwd: cwd.into(),
        }
    }

    /// The file and line of each finding.
    fn places(outcome: &Outcome) -> Vec<(&str, usize)> {
        let ranges = outcome.findings.iter().map(|f| f.range.as_ref().unwrap());
        ranges.map(|r| (r.file.as_str(), r.line)).collect()
    }

    #[test]
    fn a_folder_reports_each_of_its_test_files() {
        let dir = folder(&[
            ("app.contract", APP),
            ("tests/b.test.contract", GOOD),
            ("tests/a.test.contract", TWO),
            (
                "tests/deep/c.test.contract",
                "test \"broken\"\n  expect text ==\n",
            ),
            ("tests/notes.txt", "no test"),
            ("tests/.kept/x.test.contract", GOOD),
            ("tests/node_modules/x.test.contract", GOOD),
        ]);
        let named = ["tests/b.test.contract", "./tests/b.test.contract", "tests"];
        let out = run_tests(&request(dir.path(), &named), None, None);
        assert_eq!(
            out.text,
            "tests/b.test.contract: 1 tests, 0 failed\n\
             tests/a.test.contract: 2 tests, 1 failed\n\
             tests/deep/c.test.contract: did not run\n\
             3 tests, 1 failed, 1 of 3 files did not run",
            "{:?}",
            out.findings
        );
        assert_eq!(
            places(&out),
            [
                ("tests/a.test.contract", 4),
                ("tests/deep/c.test.contract", 2)
            ]
        );
        let rows = out.result["tests"].as_array().unwrap();
        let rows: Vec<_> = rows
            .iter()
            .map(|row| (&row["file"], &row["name"]))
            .collect();
        assert_eq!(
            json!(rows),
            json!([
                ["tests/b.test.contract", "greets"],
                ["tests/a.test.contract", "greets"],
                ["tests/a.test.contract", "parts"],
            ])
        );
        std::fs::create_dir(dir.path().join("empty")).unwrap();
        let empty = run_tests(&request(dir.path(), &["empty", "tests/.kept"]), None, None);
        assert!(empty
            .text
            .starts_with("empty: did not run\ntests/.kept/x.test.contract: 1 tests, 0 failed\n"));
        assert!(empty.findings[0].message.contains("empty: no file"));
    }

    #[test]
    fn the_files_of_one_app_share_its_build() {
        let dir = folder(&[
            ("app.contract", APP),
            ("a.test.contract", GOOD),
            ("tests/b.test.contract", TWO),
        ]);
        let mut builds = Builds {
            builder: None,
            shared: true,
            apps: BTreeMap::new(),
        };
        let request = request(dir.path(), &[]);
        let built = ["a.test.contract", "tests/b.test.contract"].map(|name| {
            let file = TestFile::read(&request, name.into()).unwrap();
            let build = builds.of(dir.path(), &file, &mut vec![]).unwrap().unwrap();
            std::ptr::from_ref(build)
        });
        assert!(std::ptr::eq(built[0], built[1]));
    }

    #[test]
    fn an_app_that_does_not_compile_is_reported_once() {
        let dir = folder(&[
            ("app.contract", "component App\n  view\n    text missing\n"),
            ("a.test.contract", GOOD),
            ("b.test.contract", GOOD),
            ("Card.contract", &format!("{APP}{GOOD}")),
        ]);
        let named = ["a.test.contract", "Card.contract", "b.test.contract"];
        let out = run_tests(&request(dir.path(), &named), None, None);
        assert_eq!(places(&out), [("app.contract", 3)], "{:?}", out.findings);
        assert!(
            out.text.ends_with("3 tests, 0 failed, 2 unknown"),
            "{}",
            out.text
        );
        assert!(out.text.contains("Card.contract: 1 tests, 0 failed\n"));
    }
}

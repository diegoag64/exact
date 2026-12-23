use super::*;
use crate::spec::{Cancellation, Progress, TargetSpec};
use exact_op::Outcome;

fn nothing(_: &Request) -> Outcome {
    Outcome::default()
}

fn op(verb: &'static str, hosts: &'static [&'static str], target: Option<TargetSpec>) -> OpSpec {
    OpSpec {
        verb,
        summary: "s",
        description: "d",
        handler: nothing,
        hosts,
        engine: false,
        without_host: None,
        target,
        flags: &[],
        args: &[],
        side_effects: &[],
        progress: Progress::None,
        cancellation: Cancellation::Instant,
        refusals: &[],
        output: "{}",
        refused: None,
    }
}

static GRAMMAR: std::sync::LazyLock<Grammar> = std::sync::LazyLock::new(|| {
    let ops: &'static [OpSpec] = Box::leak(Box::new([
        op("help", &[], None),
        op("version", &[], None),
        op(
            "run",
            &["web", "ios"],
            Some(TargetSpec {
                name: "app",
                required: false,
                help: "h",
            }),
        ),
    ]));
    Grammar {
        ops,
        hosts: &["web", "ios", "watchos"],
        global_flags: &[FlagSpec {
            name: "help",
            help: "h",
        }],
    }
});

fn parse_line(line: &str) -> Result<Request, Vec<String>> {
    let args: Vec<String> = line.split_whitespace().skip(1).map(String::from).collect();
    parse(&GRAMMAR, &args, Path::new("."))
        .map(|(_, r)| r)
        .map_err(|ds| ds.into_iter().map(|d| d.id).collect())
}

#[test]
fn a_verb_with_hosts_reads_its_host_then_its_target() {
    let r = parse_line("exact run ios shop").unwrap();
    assert_eq!((r.host, r.target.as_deref()), (Some("ios"), Some("shop")));
}

#[test]
fn a_verb_with_hosts_needs_one() {
    assert_eq!(
        parse_line("exact run").unwrap_err(),
        ["cli.missing-argument"]
    );
    assert_eq!(
        parse_line("exact run shop").unwrap_err(),
        ["cli.missing-argument"]
    );
}

#[test]
fn a_host_the_row_does_not_name_is_refused_by_name() {
    let args: Vec<String> = ["run", "watchos"].map(String::from).to_vec();
    let errors = parse(&GRAMMAR, &args, Path::new(".")).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].id, "cli.host-unsupported");
    assert_eq!(errors[0].message, "`run` does not run on `watchos`");
    assert_eq!(errors[0].host_fact.as_ref().unwrap().host, "watchos");
}

#[test]
fn every_problem_in_a_command_is_reported() {
    let errors = parse_line("exact help ios extra --nope").unwrap_err();
    assert_eq!(
        errors,
        [
            "cli.host-unsupported",
            "cli.unexpected-argument",
            "cli.unknown-flag"
        ]
    );
}

#[test]
fn help_flag_runs_help_for_the_verb() {
    let r = parse_line("exact run --help").unwrap();
    assert_eq!((r.verb, r.target.as_deref()), ("help", Some("run")));
}

#[test]
fn version_flag_runs_version_verb() {
    let r = parse_line("exact --version").unwrap();
    assert_eq!((r.verb, r.target.as_deref()), ("version", None));
}

#[test]
fn help_is_refused_for_what_the_verb_is_refused_for_but_needs_no_host() {
    assert_eq!(parse_line("exact run --help").unwrap().verb, "help");
    assert_eq!(
        parse_line("exact run watchos --help").unwrap_err(),
        ["cli.host-unsupported"]
    );
    assert_eq!(
        parse_line("exact run ios shop extra --help").unwrap_err(),
        ["cli.unexpected-argument"]
    );
    assert_eq!(
        parse_line("exact --help --nope").unwrap_err(),
        ["cli.unknown-flag"]
    );
}

#[test]
fn nearest_finds_a_slip_and_nothing_else() {
    assert_eq!(nearest("verison", ["help", "version"]), Some("version"));
    assert_eq!(nearest("deploy", ["help", "version"]), None);
    assert_eq!(nearest("h字lp", ["help"]), Some("help"));
    let long = "a".repeat(65);
    assert_eq!(nearest(&long[1..], [long.as_str()]), Some(long.as_str()));
}

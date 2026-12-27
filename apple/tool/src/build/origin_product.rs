//! A qualified origin product links a session archive of its own.

use super::*;
use crate::selection::{OriginArchive, OriginCollection};

pub(super) const RESOURCE: &str = "origin.plan";
const ARCHIVE: &str = "exact_apple_origin";
pub(super) const START: &str = "_exact_apple_origin_start";

impl OriginArchive {
    pub(crate) fn with_updates(mut self, updates: bool) -> Self {
        self.code.paged |= updates;
        self.code.rereads |= updates;
        self.code.shared_answers |= updates;
        self.bundle_version |= updates;
        self
    }
}

/// Both the registry reader and the nested account reader use this archive's code storage.
pub(super) fn select_code(cargo: &mut std::process::Command, archive: OriginArchive) {
    cargo.env("EXACT_ORIGIN_CODE", archive.code.to_string());
}

/// Link the Notebook origin product for SDK qualification and size recording.
#[doc(hidden)]
pub fn build(options: Options) -> Result<Product> {
    reject_if!(options.reference || options.development =>
        "origin qualification requires a release host");
    link_notebook(options, BuildAction::LinkOrigin)
}

#[derive(Clone, Copy)]
pub(super) struct Probe<'a> {
    pub name: &'a str,
    pub source: &'a Path,
}

/// Build simulator-only instrumentation with the release flags and a separate bundle identity.
#[doc(hidden)]
pub fn build_probe(name: &str, source: &Path) -> Result<Product> {
    reject_if!(name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-') =>
        "choose a nonempty probe name with lowercase letters, digits or hyphens".into());
    link_notebook(
        Options::release(true),
        BuildAction::LinkOriginProbe(Probe { name, source }),
    )
}

fn link_notebook(options: Options, action: BuildAction<'_>) -> Result<Product> {
    let source = root().join("apps/notes/fixtures/local/app.contract");
    options.link_standalone("notebook", &source, action)
}

pub(super) fn target_flags(plan: &CoreArchivePlan) -> Vec<&'static str> {
    let mut flags = Vec::new();
    catalogue_flags(&mut flags, &plan.catalogue, plan.images);
    let markdown = plan.appkit_host && flags.contains(&"exact_native");
    flags.extend(core_product::plan_cfgs(plan));
    flags.extend(cfgs([
        (
            !(plan.system_spacing || plan.development),
            super::NO_SYSTEM_SPACING,
        ),
        (plan.root_settings, "exact_root_settings"),
        (markdown, "exact_apple_markdown"),
        (plan.interest, "exact_invokers"),
    ]));
    flags
}

pub(super) fn target_directory(
    out: &Path,
    collection: OriginCollection,
    timer: bool,
    plan: &CoreArchivePlan,
    flags: &[&str],
) -> PathBuf {
    let private = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").map(PathBuf::from);
    let mut directory = archive_directory(out, private.as_deref(), false, (collection, timer));
    if !flags.is_empty() || plan.debug_info {
        // Each set of choices has a folder of its own, so a change of plan rebuilds nothing else.
        let choices = [
            plan.development,
            plan.debug_info,
            plan.app_module_views,
            plan.account_windows,
        ];
        let set = format!("{flags:?}{choices:?}");
        let set = exact_apple_stamp::host_manifest::sha256_hex(set.as_bytes());
        directory
            .as_mut_os_string()
            .push(format!("-{}-{}", plan.catalogue, &set[..12]));
    }
    directory
        .as_mut_os_string()
        .push(super::streams::archive_suffix(&plan.event_streams));
    directory
}

/// Build the `exact-apple-origin` staticlib archive for a specific target triple (`aarch64-apple-darwin`
/// on macOS) with the plan's selected scene catalogue (`vectors`, `images`, `native_hints`,
/// `typography`, `scene_admission`) and return its path (`LLP 1252` Slice 2).
pub fn build_target_origin_archive_with_options(
    out: &Path,
    envelope: &[u8],
    timer: bool,
    plan: &CoreArchivePlan,
) -> Result<(PathBuf, String, String)> {
    let selected = OriginArchive::for_envelope(envelope)?;
    let mut flags = target_flags(plan);
    let directory = target_directory(out, selected.collection, timer, plan, &flags);
    let dir_str = directory
        .to_str()
        .ok_or("the origin output path is not UTF-8")?;
    let account = plan.piece == "account-origin";
    let (package, library) = if account {
        ("exact-apple-account-origin", "exact_apple_account_origin")
    } else {
        ("exact-apple-origin", ARCHIVE)
    };
    let mut args = rust_archive_in(&plan.target, dir_str, package);
    if !account {
        args.extend(strings(selected.collection.features()));
        if timer {
            args.extend(strings(&["--features", "timer"]));
        }
        if plan.app_module_views {
            args.extend(strings(&[
                "--features",
                "exact-apple-session/app-module-views",
            ]));
        }
    }
    super::streams::archive(&plan.event_streams, &mut args, &mut flags);
    if plan.account_windows {
        args.extend(strings(&["--features", "windows"]));
    }
    if plan.debug_info {
        args.push("--config".into());
        args.push("profile.release.debug=\"line-tables-only\"".into());
    }
    flags.extend_from_slice(release_size_flags(&plan.target, plan.development));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, &plan.target, plan.development);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), Path::new(dir_str), &mut args)?;
    select_code(&mut cargo, selected);
    if let Some(deploy) = &plan.deployment_target {
        cargo.env("MACOSX_DEPLOYMENT_TARGET", deploy);
    }
    let archive_path = core_product::run_archive(cargo, &args, library)?;
    return_if!(account => Ok((archive_path, String::new(), String::new())));
    let ((reg_h, reg_swift), _) = crate::selection::swift_origin_registry(envelope)?;
    let reg_swift = reg_swift
        .replace("import UIKit\n", "import AppKit\n")
        .replace(
            "extension SessionView { func presentEntries() throws {} }\n",
            "",
        );
    Ok((archive_path, reg_h, reg_swift))
}

/// The archive an origin product links: an account product's own unit in place of the
/// origin archive, so one origin archive carries the session's entries.
pub(super) fn product_archive(
    out: &Path,
    target: &str,
    catalogue: &str,
    piece: &str,
    (probe, origin, hooks): (bool, &origin::Origin, &swift_hooks::SwiftHooks),
    updates: bool,
    development: bool,
) -> Result<PathBuf> {
    let selected = origin.archive.with_updates(updates);
    match origin.account {
        Some(_) => delivery::build_archive(
            target,
            "account-origin",
            Some(account_archive(catalogue, selected, origin, hooks)),
            development,
        ),
        None => archive(
            out,
            (target, development),
            catalogue,
            piece,
            (probe, selected, hooks),
        ),
    }
}

pub(super) fn account_archive<'a>(
    catalogue: &'a str,
    archive: OriginArchive,
    origin: &'a origin::Origin,
    hooks: &swift_hooks::SwiftHooks,
) -> delivery::AccountArchive<'a> {
    delivery::AccountArchive {
        catalogue,
        archive,
        origin,
        button_hints: hooks.button_hints,
        access_options: hooks.access_options,
        access_focus: hooks.access_focus,
        press_detail: hooks.press_detail,
        pointer_events: hooks.pointer_events,
        context_events: hooks.context_events,
        apple_backdrop: hooks.apple_backdrop,
        popover_side: hooks.popover_side,
        popover_anchor: hooks.popover_anchor,
        background_layers: hooks.background_layers,
        live_options: hooks.live_options,
    }
}

pub(super) fn archive(
    out: &Path,
    target: (&str, bool),
    catalogue: &str,
    piece: &str,
    selection: (bool, OriginArchive, &swift_hooks::SwiftHooks),
) -> Result<PathBuf> {
    let (cargo, args) = command(out, target, (catalogue, piece), selection)?;
    core_product::run_archive(cargo, &args, ARCHIVE)
}

pub(super) fn command(
    out: &Path,
    (target, development): (&str, bool),
    (catalogue, piece): (&str, &str),
    (probe, selected, hooks): (bool, OriginArchive, &swift_hooks::SwiftHooks),
) -> Result<(std::process::Command, Vec<String>)> {
    let mut flags = Vec::new();
    let images = selected.list_selection && hooks.images;
    catalogue_flags(&mut flags, catalogue, images);
    let supported = if selected.list_selection
        || selected.slider_limits
        || selected.suggestions
        || hooks.apple_backdrop
    {
        flags.contains(&"exact_native")
    } else if hooks.press_detail
        || hooks.context_events
        || hooks.pointer_events
        || hooks.access_focus
    {
        catalogue == "rust-native"
    } else if selected.system_spacing || selected.text_language {
        // A system gap counts on the line height of a text style, which only typography measures.
        // A text in a language is drawn there too.
        catalogue == "rust-typography"
    } else {
        catalogue == "rust"
    };
    reject_if!(!supported || !matches!(piece, "shown" | "inputs") =>
        "origin qualification needs the shown or inputs Rust archive, but this plan selects {catalogue}/{piece}");
    let private = std::env::var_os("EXACT_HOURLY_PRIVATE_TARGET").map(PathBuf::from);
    let mut directory = archive_directory(
        out,
        private.as_deref(),
        probe,
        (selected.collection, hooks.clock),
    );
    if hooks.press_detail {
        directory.as_mut_os_string().push("-press-detail");
    }
    if hooks.apple_backdrop {
        directory.as_mut_os_string().push("-apple-backdrop");
    }
    if hooks.popover_side {
        directory.as_mut_os_string().push("-popover-side");
    }
    if hooks.popover_anchor {
        directory.as_mut_os_string().push("-popover-anchor");
    }
    if hooks.background_layers {
        directory.as_mut_os_string().push("-background-layers");
    }
    if hooks.pointer_events {
        directory.as_mut_os_string().push("-pointer");
    }
    if hooks.context_events {
        directory.as_mut_os_string().push("-context");
    }
    if hooks.button_hints {
        directory.as_mut_os_string().push("-advisory");
    }
    if hooks.access_options {
        directory.as_mut_os_string().push("-access");
    }
    if hooks.access_focus {
        directory.as_mut_os_string().push("-access-focus");
    }
    if images {
        directory.as_mut_os_string().push("-img");
    }
    if selected.list_selection {
        directory
            .as_mut_os_string()
            .push(format!("-{catalogue}-list-selection"));
    }
    if selected.localized {
        directory.as_mut_os_string().push("-localized");
    }
    if selected.conditional_pan || development {
        directory.as_mut_os_string().push("-conditional-pan");
    }
    if selected.slider_limits {
        directory.as_mut_os_string().push("-slider-limits");
    }
    if selected.suggestions {
        directory.as_mut_os_string().push("-suggestions");
    }
    if selected.text_language {
        directory.as_mut_os_string().push("-language");
    }
    if selected.bundle_version {
        directory.as_mut_os_string().push("-version");
    }
    if selected.system_spacing {
        directory.as_mut_os_string().push("-spacing");
    }
    let directory = directory
        .to_str()
        .ok_or("the origin output path is not UTF-8")?;
    let mut args = rust_archive_in(target, directory, "exact-apple-origin");
    if probe {
        args.extend(strings(&["--features", "startup-probe"]));
    }
    args.extend(strings(selected.collection.features()));
    if hooks.clock {
        args.extend(strings(&["--features", "timer"]));
    }
    flags.extend(cfgs([
        (hooks.press_detail, "exact_press_detail"),
        (hooks.apple_backdrop, "exact_apple_backdrop"),
        (hooks.popover_side, "exact_popover_side"),
        (hooks.popover_anchor, "exact_popover_anchor"),
        (hooks.background_layers, "exact_background_layers"),
        (hooks.pointer_events, "exact_pointer_events"),
        (hooks.context_events, "exact_context_events"),
        (hooks.button_hints, "exact_advisory"),
        (hooks.access_options, "exact_access_options"),
        (hooks.access_focus, "exact_access_focus"),
        (selected.localized, "exact_localized"),
        (selected.text_language, "exact_text_language"),
        (selected.conditional_pan || development, "exact_layout_pan"),
        (selected.slider_limits, "exact_slider_limits"),
        (selected.suggestions, "exact_suggestions"),
        (selected.bundle_version, "exact_bundle_version"),
        (!selected.system_spacing, super::NO_SYSTEM_SPACING),
        (selected.list_selection, "exact_list_selection"),
    ]));
    push_rustflags(&mut args, &flags);
    push_own_std(&mut args, target, development);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), Path::new(directory), &mut args)?;
    select_code(&mut cargo, selected);
    Ok((cargo, args))
}

pub(super) fn archive_directory(
    out: &Path,
    private: Option<&Path>,
    probe: bool,
    (collection, timer): (OriginCollection, bool),
) -> PathBuf {
    let name = match collection {
        OriginCollection::Flat => "rust-origin",
        OriginCollection::Projected => "rust-origin-projected",
        OriginCollection::Notebook => "rust-origin-notebook",
    };
    let name = if timer {
        format!("{name}-timer")
    } else {
        name.to_owned()
    };
    match private {
        Some(private) if probe => private.join(format!("{name}-probes")),
        Some(private) => private.join(name),
        None if probe => product_directory("simulator-notebook-origin-probes").join(name),
        None => out.join(name),
    }
}

pub(super) fn link(args: &mut Vec<String>, bundle: &Path, origin: &origin::Origin) -> Result<()> {
    let start = match origin.account {
        Some(_) => super::account_origin::START,
        None => START,
    };
    args.extend(strings(&["-Xlinker", "-u", "-Xlinker", start]));
    fs::write(bundle.join(RESOURCE), &origin.envelope).map_err(Into::into)
}

pub fn identifiers(header: &mut String, swift: &mut String) {
    *header += "ExactIdentifierCursor *exact_origin_view_identifiers(void *, ExactIdentifierCursor *, void *, ExactIdentifierReceive);\n";
    *swift += "let exact_session_identifiers = exact_origin_view_identifiers\n";
}

/// Session aliases shared by the AppKit and UIKit Origin hosts.
pub fn origin_session_links(header: &mut String, swift: &mut String, clock: bool) {
    *header += "#include \"Origin.h\"\n";
    if clock {
        *header += "bool exact_origin_view_live_clock(void *, double (*)(void));\n";
        *header += "bool exact_origin_view_deadline(void *, double, double *, double *);\n";
        *header += "bool exact_origin_view_wake(void *, double);\n";
    }
    let mut alias = |name: &str| {
        use std::fmt::Write;
        let _ = writeln!(swift, "let exact_session_{name} = exact_origin_view_{name}");
    };
    for name in [
        "resize",
        "run",
        "take",
        "free",
        "error",
        "acknowledge",
        "refuse",
        "scrolled",
        "press",
        "text",
    ] {
        alias(name);
    }
    if clock {
        for name in ["live_clock", "deadline", "wake"] {
            alias(name);
        }
    }
}

pub(super) fn startup(
    header: &mut String,
    swift: &mut String,
    sources: &mut Vec<PathBuf>,
    simulator: bool,
    clock: bool,
    probe: Option<Probe<'_>>,
    account: Option<(&str, bool)>,
) {
    if let Some((record, windows)) = account {
        return super::account_origin::startup(header, swift, sources, record, windows);
    }
    origin_session_links(header, swift, clock);
    *swift += r#"@inline(__always) func appSceneDelegate(_: SceneDelegate.Type) -> AnyClass { OriginStartup.self }
@inline(__always) func defersAppSession(_: SessionView.Type) -> Bool { true }
func createAppSession(_ b: UnsafePointer<UInt8>?, _ n: Int, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? { preconditionFailure("mount a certified origin session") }
let exact_session_scroll_quiet = exact_origin_view_scroll_quiet
let exact_session_scroll_interactive = exact_origin_view_scroll_interactive
let exact_session_take_renewed = exact_origin_view_take_renewed
"#;
    if simulator {
        *header += "#include \"Clock.h\"\n";
        sources.push(root().join("apple/tool/tests/origin/Observe.swift"));
    } else {
        *swift += "@inline(__always) func originStartupWitness(_ startup: OriginStartup, _ event: String) {}\n";
    }
    if let Some(probe) = probe {
        *header += include_str!("../../tests/origin/Probe.h");
        sources.push(probe.source.to_owned());
    } else {
        sources.push(root().join("apple/swift/OriginStartup.swift"));
        if simulator {
            *swift += "@inline(__always) func originProbeControl(_ startup: OriginStartup, _ control: OriginProbeControl) {}\n";
            *swift += "@inline(__always) func originProbeDraft(_ app: SessionView, _ draft: UITextField) {}\n";
            *swift +=
                "@inline(__always) func originProbeTouch(_ app: SessionView, _ name: String) {}\n";
            *swift += "@inline(__always) func originProbeBackground(_ app: SessionView) {}\n";
        }
        *swift += "@inline(__always) func originProbeReading(_ startup: OriginStartup) -> [String: Any] { [:] }\n@inline(__always) func originProbeTeardown(_ startup: OriginStartup, _ write: @escaping () -> Void) {}\n";
    }
}
